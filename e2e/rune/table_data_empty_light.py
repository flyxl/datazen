#!/usr/bin/env python3
"""Headless empty-table acceptance for the production Native binary."""
import argparse
from hashlib import file_digest
import json
import os
from pathlib import Path
import sqlite3
import unittest

import run
from offline import key
from scenarios import fixture, tap, type_text, visible

THEME = os.environ.get("DATAZEN_NATIVE_THEME", "light")


class TableDataEmptyLight(run.NativeJourneys):
    def test_empty_live_table_has_no_phantom_rows_or_pages(self):
        fixture(self.store, self.db)
        with sqlite3.connect(self.db) as database:
            database.execute(
                "CREATE TABLE empty_customers "
                "(id INTEGER PRIMARY KEY, customer_name TEXT NOT NULL)"
            )

        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        settings = self.root / "settings.json"
        settings.write_text(
            json.dumps({"ui": {"language": "zh-CN", "themeMode": THEME}}),
            encoding="utf-8",
        )
        protected = {path: path.read_bytes() for path in (self.db, self.store, settings)}

        for size in ("700x560", "960x640", "1440x900"):
            with self.subTest(size=size):
                screenshot = run.ARTIFACTS / f"empty-customers-native-{size}.png"
                tree = self.replay(
                    [
                        tap(0.5, "conn-open-e2e-sqlite"),
                        tap(3.0, "tree-table-empty_customers"),
                    ],
                    until=6.5,
                    size=size,
                    theme=THEME,
                    snap=screenshot,
                )

                self.expect_rendered(tree, key="data-grid-empty-status")
                self.expect_rendered(tree, key="data-grid-empty-text", text="暂无可显示的行")
                self.expect_rendered(
                    tree,
                    key="data-grid-empty-hint",
                    text="此查询没有返回任何行。",
                )
                self.expect_rendered(tree, key="grid-page-range", text="0–0 / 0")
                self.expect_rendered(tree, key="grid-page-label", text="Page 1 / 1")
                self.expect_rendered(tree, key="page-prev")
                self.expect_rendered(tree, key="page-next")
                self.assertFalse(visible(tree, key="cell-0-0"))
                self.assertFalse(visible(tree, key="table-loading"))
                status = self._settled_rect(tree, "data-grid-empty-status")
                surface = self._settled_rect(tree, "table-data-surface")
                self.assertAlmostEqual(
                    status[0] + status[2] / 2,
                    surface[0] + surface[2] / 2,
                    delta=1.0,
                )
                self.assertAlmostEqual(status[1] - surface[1], 69.0, delta=1.0)
                self.assertAlmostEqual(status[3], 112.0, delta=1.0)
                self.assertTrue(screenshot.is_file(), f"missing empty-table screenshot at {size}")
        self.assertEqual({path: path.read_bytes() for path in protected}, protected)

    def test_filtered_table_with_zero_rows_uses_the_empty_overlay(self):
        fixture(self.store, self.db)
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        settings = self.root / "settings.json"
        settings.write_text(
            json.dumps({"ui": {"language": "zh-CN", "themeMode": THEME}}),
            encoding="utf-8",
        )
        before = self.db.read_bytes()

        tree = self.replay(
            [
                tap(0.5, "conn-open-e2e-sqlite"),
                tap(3.0, "tree-table-customers"),
                tap(4.8, "table-quick-filter"),
                type_text(5.1, "customer_name = 'missing-customer'"),
                key(5.9, "Enter"),
            ],
            until=7.2,
            size="960x640",
            theme=THEME,
        )

        self.expect_rendered(tree, key="data-grid-empty-text", text="暂无可显示的行")
        self.expect_rendered(
            tree,
            key="data-grid-empty-hint",
            text="此查询没有返回任何行。",
        )
        self.expect_rendered(tree, key="grid-page-range", text="0–0 / 0")
        self.expect_rendered(tree, key="grid-page-label", text="Page 1 / 1")
        self.assertFalse(visible(tree, key="cell-0-0"))
        self.assertEqual(self.db.read_bytes(), before)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--sha256", required=True)
    parser.add_argument("--artifacts", required=True, type=Path)
    args = parser.parse_args()

    run.BINARY = args.binary.resolve(strict=True)
    with run.BINARY.open("rb") as binary:
        if file_digest(binary, "sha256").hexdigest() != args.sha256:
            parser.error("binary SHA-256 mismatch")
    run.ARTIFACTS = args.artifacts.resolve()
    run.ARTIFACTS.mkdir(parents=True, exist_ok=True)

    suite = unittest.TestSuite(
        [
            TableDataEmptyLight("test_empty_live_table_has_no_phantom_rows_or_pages"),
            TableDataEmptyLight("test_filtered_table_with_zero_rows_uses_the_empty_overlay"),
        ]
    )
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    return 0 if result.wasSuccessful() else 1


if __name__ == "__main__":
    raise SystemExit(main())
