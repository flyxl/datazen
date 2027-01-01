#!/usr/bin/env python3
"""Headless Native table-data export dialog open/cancel regression."""
import argparse
import csv
from hashlib import file_digest
import json
import os
from pathlib import Path
import sqlite3
import unittest
from contextlib import closing

import run
from offline import key, scroll_settings
from scenarios import fixture, tap, type_text, visible

THEME = os.environ.get("DATAZEN_NATIVE_THEME", "light")


class TableDataExportLight(run.NativeJourneys):
    def test_table_export_dialog_opens_and_cancels_without_writing(self):
        fixture(self.store, self.db)
        profiles = json.loads(self.store.read_text(encoding="utf-8"))
        profiles["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME}}),
            encoding="utf-8",
        )
        with sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True) as database:
            rows_before = database.execute(
                "SELECT id, customer_name FROM customers ORDER BY id"
            ).fetchall()
        db_before = self.db.read_bytes()
        opened = [tap(.65, "conn-open-e2e-sqlite"), tap(3.0, "tree-table-customers")]
        review = self.replay(
            [*opened, tap(5.0, "table-data-export")],
            until=6.15,
            size="960x640",
            theme=THEME,
        )
        self.expect_rendered(review, key="data-export-dialog")
        self.expect_rendered(review, key="data-export-dialog-summary")
        self.assertFalse(visible(review, key="data-export-dialog-error"))
        files_before_cancel = {path.name for path in self.root.iterdir()}

        cancelled = self.replay(
            [*opened, tap(5.0, "table-data-export"), tap(6.5, "data-export-dialog-footer-cancel")],
            until=7.6,
            size="960x640",
            theme=THEME,
        )
        self.assertFalse(visible(cancelled, key="data-export-dialog"))
        self.assertTrue(
            any(
                node.get("key") == "table-data-export" and node.get("focused")
                for node in cancelled["elements"]
            )
        )
        self.assertEqual({path.name for path in self.root.iterdir()}, files_before_cancel)
        self.assertEqual(self.db.read_bytes(), db_before)
        with sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True) as database:
            self.assertEqual(
                database.execute(
                    "SELECT id, customer_name FROM customers ORDER BY id"
                ).fetchall(),
                rows_before,
            )

    def test_table_export_writes_loaded_rows_and_reports_destination_failure(self):
        fixture(self.store, self.db)
        profiles = json.loads(self.store.read_text(encoding="utf-8"))
        profiles["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME}}),
            encoding="utf-8",
        )
        rows_before = self.db.read_bytes()
        opened = [tap(.65, "conn-open-e2e-sqlite"), tap(3.0, "tree-table-customers")]
        destination = self.root / "customers.csv"
        saved = self.replay(
            [
                *opened,
                tap(5.0, "table-data-export"),
                tap(6.5, "data-export-dialog-footer-export"),
                {"t": 7.8, "type": "file-dialog", "path": str(destination)},
            ],
            until=10.0,
            size="960x640",
            theme=THEME,
        )
        self.expect_rendered(saved, key="data-export-dialog-success")
        self.assertTrue(
            any(
                node.get("key") == "data-export-dialog-footer-close" and node.get("focused")
                for node in saved["elements"]
            )
        )
        with destination.open(newline="", encoding="utf-8") as stream:
            self.assertEqual(
                list(csv.reader(stream)),
                [["id", "customer_name"], ["1", "fixture-ada"], ["2", "fixture-lin"]],
            )
        self.assertEqual(self.db.read_bytes(), rows_before)

        missing_parent = self.root / "missing-export-parent"
        failed_path = missing_parent / "failed.csv"
        failed = self.replay(
            [
                *opened,
                tap(5.0, "table-data-export"),
                tap(6.5, "data-export-dialog-footer-export"),
                {"t": 7.8, "type": "file-dialog", "path": str(failed_path)},
            ],
            until=12.0,
            size="960x640",
            theme=THEME,
        )
        self.expect_rendered(failed, key="data-export-dialog-error")
        self.assertTrue(
            any(
                node.get("key") == "data-export-dialog-footer-export"
                and node.get("focused")
                and not node.get("exiting")
                for node in failed["elements"]
            )
        )
        self.assertFalse(missing_parent.exists())
        self.assertEqual(self.db.read_bytes(), rows_before)

    def test_grid_entire_table_and_settings_write_the_same_sqlite_data(self):
        fixture(self.store, self.db)
        with closing(sqlite3.connect(self.db)) as db, db:
            db.executemany("INSERT INTO customers VALUES (?, ?)", [
                (i, f'fixture-{i}, "quoted"\rcontinuation') for i in range(3, 502)
            ])
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        (self.root / "settings.json").write_text('{"ui":{"language":"en"},"rowCountMode":"exact"}',
                                                  encoding="utf-8")
        source_before = self.db.read_bytes()

        opened = [tap(.65, "conn-open-e2e-sqlite"), tap(3, "tree-table-customers")]
        range_selector = "data-export-dialog-range-field-trigger"
        pick_scope = [*opened, tap(5, "table-data-export"), tap(6, range_selector)]
        choices = self.replay(pick_scope, until=6.7, theme=THEME)
        self.expect_rendered(choices, text="Entire Table (501 rows)", within="option3")
        current_page = next(node["text"] for node in choices["elements"]
                            if "/option0/" in node["path"]
                            and (node.get("text") or "").startswith("Current Page ("))
        self.assertLess(int(current_page.split(" (", 1)[1].split(" ", 1)[0]), 501)
        grid = self.root / "entire-grid.csv"
        chosen = [*pick_scope, tap(7, "option3"), tap(8.3, "data-export-dialog-footer-export")]
        saved = self.replay([*chosen, {"t": 9.1, "type": "file-dialog", "path": str(grid)}],
                            until=12, theme=THEME)
        self.expect_rendered(saved, key="data-export-dialog-success")

        settings = self.root / "entire-settings.csv"
        self.replay([*opened, tap(4.4, "rail-settings"), tap(5.2, "settings-nav-dataBrowsing"),
                     scroll_settings(5.8), tap(6.6, "export-start"),
                     {"t": 7.4, "type": "file-dialog", "path": str(settings)}],
                    until=10.5, theme=THEME)
        self.assertEqual(grid.read_bytes(), settings.read_bytes())
        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
            expected = [[str(i), name] for i, name in db.execute(
                "SELECT id, customer_name FROM customers ORDER BY id")]
        with grid.open(newline="", encoding="utf-8") as stream:
            self.assertEqual(list(csv.reader(stream)), [["id", "customer_name"], *expected])
        self.assertEqual(self.db.read_bytes(), source_before)


    def test_grid_filtered_export_keeps_applied_filter_and_explicit_order(self):
        fixture(self.store, self.db)
        with closing(sqlite3.connect(self.db)) as db, db:
            db.executemany("INSERT INTO customers VALUES (?, ?)", [
                (i, f"{'drop' if i % 5 == 0 else 'keep'}-{i:02}") for i in range(3, 48)
            ])
        profiles = json.loads(self.store.read_text(encoding="utf-8"))
        profiles["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        (self.root / "settings.json").write_text(json.dumps({
            "ui": {"language": "en", "themeMode": THEME, "tablePageSize": 25}, "rowCountMode": "exact",
        }), encoding="utf-8")
        source_before = self.db.read_bytes()
        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
            expected = [["id", "customer_name"], *map(list, db.execute(
                "SELECT CAST(id AS TEXT), customer_name FROM customers "
                "WHERE customer_name LIKE ? ORDER BY customer_name DESC", ("keep-%",),
            ))]
        self.assertEqual(len(expected) - 1, 36, "the filtered export must span beyond the 25-row page")
        self.assertEqual(expected[1], ["47", "keep-47"])
        self.assertEqual(expected[-1], ["3", "keep-03"])

        destination = self.root / "filtered.csv"
        operand = "filter-condition-value"
        script = [
            tap(.65, "conn-open-e2e-sqlite"), tap(3, "tree-table-customers"),
            tap(5, "head-1"), tap(6.35, "head-1"), tap(7.75, "table-filter-toggle"),
            tap(8.5, "filter-condition-column-trigger"), tap(9.1, "option1"),
            tap(9.65, operand), type_text(10.15, "keep-"), tap(11.15, "filter-apply"),
            tap(12.7, operand), key(13, "a", cmd=True), type_text(13.4, "drop-"),
            tap(14.9, "table-filter-export"), tap(16.35, "data-export-dialog-footer-export"),
            {"t": 17.75, "type": "file-dialog", "path": str(destination)},
        ]
        try:
            saved = self.replay(script, until=21, theme=THEME, checkpoints=(14.4, 15.8), timeout=135)
        finally:
            if self.artifacts:
                for i, name in enumerate(("applied-filter", "filtered-review")):
                    snap = self.root / f"tree.{i}.json"
                    if snap.is_file():
                        (self.artifacts / f"{name}.tree.json").write_bytes(snap.read_bytes())
        grid, review = (json.loads((self.root / f"tree.{i}.json").read_bytes()) for i in (0, 1))
        self._expect_table_header_sort(grid, 1, "customer_name", "descending")
        self.expect_rendered(grid, text="keep-47", within="cell-0-1")
        self.expect_rendered(grid, text="drop-", within=operand)
        self.expect_rendered(review, text="Current filter results (entire table, streamed)",
                             within="data-export-dialog-range-field-trigger")
        self.expect_rendered(saved, key="data-export-dialog-success")
        with destination.open(newline="", encoding="utf-8") as file:
            self.assertEqual(list(csv.reader(file)), expected)
        self.assertEqual(self.db.read_bytes(), source_before)
        if self.artifacts:
            (self.artifacts / "filtered-result.csv").write_bytes(destination.read_bytes())


if __name__ == "__main__":
    cli = argparse.ArgumentParser()
    cli.add_argument("--binary", required=True, type=Path)
    cli.add_argument("--sha256", required=True)
    cli.add_argument("--artifacts", required=True, type=Path)
    args = cli.parse_args()
    run.BINARY = args.binary.resolve(strict=True)
    with run.BINARY.open("rb") as stream:
        if file_digest(stream, "sha256").hexdigest() != args.sha256:
            cli.error("binary SHA-256 mismatch")
    run.ARTIFACTS = args.artifacts.resolve()
    run.ARTIFACTS.mkdir()
    suite = unittest.TestSuite(
        [
            TableDataExportLight("test_table_export_dialog_opens_and_cancels_without_writing"),
            TableDataExportLight(
                "test_table_export_writes_loaded_rows_and_reports_destination_failure"
            ),
            TableDataExportLight("test_grid_entire_table_and_settings_write_the_same_sqlite_data"),
            TableDataExportLight("test_grid_filtered_export_keeps_applied_filter_and_explicit_order"),
        ]
    )
    raise SystemExit(not unittest.TextTestRunner(verbosity=2).run(suite).wasSuccessful())
