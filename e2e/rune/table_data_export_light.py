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

import run
from scenarios import fixture, tap, visible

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
        ]
    )
    raise SystemExit(not unittest.TextTestRunner(verbosity=2).run(suite).wasSuccessful())
