#!/usr/bin/env python3
"""Headless Native/React companion check for table data column resizing."""
import argparse
from hashlib import file_digest
import json
import os
from pathlib import Path
import sqlite3
import unittest

import run
from scenarios import fixture, tap

THEME = os.environ.get("DATAZEN_NATIVE_THEME", "light")


class TableDataColumnResizeLight(run.NativeJourneys):
    def _assert_customer_column_resize(self, size):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "zh-CN", "themeMode": THEME}}),
            encoding="utf-8",
        )
        with sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True) as database:
            rows_before = database.execute(
                "SELECT id, customer_name FROM customers ORDER BY id"
            ).fetchall()
        opened = [tap(.65, "conn-open-e2e-sqlite"), tap(3.0, "tree-table-customers")]
        drag = {
            "t": 4.6,
            "type": "drag",
            "key": "table-head-resize-1",
            "dx": 42,
            "dy": 0,
            "dur": .35,
        }

        before = self.replay(
            opened,
            until=4.45,
            size=size,
            theme=THEME,
            snap=run.ARTIFACTS / f"table-data-resize-native-{size}.png",
        )
        before_header = self._settled_rect(before, "head-1")
        before_cell = self._settled_rect(before, "cell-0-1")
        db_before = self.db.read_bytes()
        self.expect_rendered(before, key="table-head-resize-1")
        self.assertAlmostEqual(self._settled_rect(before, "head-rownum")[2], 40, delta=1)
        self.assertAlmostEqual(self._settled_rect(before, "head-0")[2], 90, delta=1)
        self.assertAlmostEqual(before_header[2], 150, delta=1)
        self.assertAlmostEqual(before_header[2], before_cell[2], delta=1)

        resized = self.replay(
            [*opened, drag],
            until=5.65,
            size=size,
            theme=THEME,
        )
        after_header = self._settled_rect(resized, "head-1")
        after_cell = self._settled_rect(resized, "cell-0-1")
        self.assertAlmostEqual(after_header[2] - before_header[2], 42, delta=2)
        self.assertAlmostEqual(after_header[2], after_cell[2], delta=1)
        self.assertEqual(self.db.read_bytes(), db_before)
        with sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True) as database:
            self.assertEqual(
                database.execute(
                    "SELECT id, customer_name FROM customers ORDER BY id"
                ).fetchall(),
                rows_before,
            )

    def test_customer_column_resize_matches_react_at_960x640(self):
        self._assert_customer_column_resize("960x640")

    def test_customer_column_resize_matches_react_at_700x560(self):
        self._assert_customer_column_resize("700x560")

    def test_customer_column_resize_matches_react_at_1440x900(self):
        self._assert_customer_column_resize("1440x900")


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
            TableDataColumnResizeLight("test_customer_column_resize_matches_react_at_960x640"),
            TableDataColumnResizeLight("test_customer_column_resize_matches_react_at_700x560"),
            TableDataColumnResizeLight("test_customer_column_resize_matches_react_at_1440x900"),
        ]
    )
    raise SystemExit(not unittest.TextTestRunner(verbosity=2).run(suite).wasSuccessful())
