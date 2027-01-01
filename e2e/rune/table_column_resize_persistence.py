#!/usr/bin/env python3
"""Real non-last column resize, trailing fill, and persistence in SQLite."""
import argparse
from contextlib import closing
from hashlib import file_digest
import json
from pathlib import Path
import sqlite3
import unittest

import run
from scenarios import fixture, tap


class NativeColumnResizePersistence(run.NativeJourneys):
    def test_non_last_width_persists_without_changing_database_or_tail_fill(self):
        fixture(self.store, self.db)
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("ALTER TABLE customers ADD COLUMN trailing_value TEXT")
            db.execute("UPDATE customers SET trailing_value='read-only fixture'")
        profile = json.loads(self.store.read_text())
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile))
        settings = self.root / "settings.json"
        settings.write_text(json.dumps({
            "ui": {"language": "zh-CN", "themeMode": "light"},
            "unrelated": {"keep": "fixture"},
        }))
        def rows():
            with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
                return db.execute(
                    "SELECT id,customer_name,trailing_value FROM customers ORDER BY id"
                ).fetchall()
        expected_rows = rows()
        size = "960x640"
        opened = [tap(.65, "conn-open-e2e-sqlite"), tap(3.0, "tree-table-customers")]
        drag = {
            "t": 4.6, "type": "drag", "key": "table-head-resize-1",
            "dx": 42, "dy": 0, "dur": .35,
        }
        def rects(tree):
            return {key: self._settled_rect(tree, key) for key in (
                "head-rownum", "head-0", "head-1", "head-2", "cell-0-1", "cell-0-2"
            )}
        before = self.replay(opened, until=4.45, size=size, theme="light",
                             snap=run.ARTIFACTS / "before.png")
        initial = rects(before)
        self.expect_rendered(before, key="table-head-resize-1")
        self.assertAlmostEqual(initial["head-rownum"][2], 40, delta=1)
        self.assertAlmostEqual(initial["head-0"][2], 90, delta=1)
        self.assertAlmostEqual(initial["head-1"][2], 150, delta=1)
        self.assertAlmostEqual(initial["head-1"][2], initial["cell-0-1"][2], delta=1)
        self.assertAlmostEqual(initial["head-2"][2], initial["cell-0-2"][2], delta=1)
        db_before = self.db.read_bytes()
        connections_before = self.store.read_bytes()
        prefs_before = json.loads(settings.read_text())

        resized = self.replay([*opened, drag], until=5.65, size=size, theme="light",
                              snap=run.ARTIFACTS / "resized.png")
        changed = rects(resized)
        self.assertAlmostEqual(changed["head-1"][2] - initial["head-1"][2], 42, delta=2)
        self.assertAlmostEqual(changed["head-1"][2], changed["cell-0-1"][2], delta=1)
        self.assertAlmostEqual(changed["head-2"][2], changed["cell-0-2"][2], delta=1)
        self.assertAlmostEqual(changed["head-2"][0] - initial["head-2"][0], 42, delta=2)
        self.assertAlmostEqual(changed["head-2"][2] - initial["head-2"][2], -42, delta=2)
        self.assertAlmostEqual(changed["head-2"][0] + changed["head-2"][2],
                               initial["head-2"][0] + initial["head-2"][2], delta=1)
        self.assertEqual(changed["head-rownum"], initial["head-rownum"])
        self.assertEqual(changed["head-0"], initial["head-0"])
        self.assertEqual(rows(), expected_rows)
        self.assertEqual(self.db.read_bytes(), db_before)
        self.assertEqual(self.store.read_bytes(), connections_before)
        prefs_bytes = settings.read_bytes()
        prefs_after = json.loads(prefs_bytes)
        old_layout = prefs_before["ui"].get("layout", {})
        new_layout = prefs_after["ui"]["layout"]
        delta = {k: v for k, v in new_layout.items() if old_layout.get(k) != v}
        self.assertEqual(len(delta), 1)
        key, width = next(iter(delta.items()))
        self.assertTrue(key.startswith("colw-"), key)
        self.assertAlmostEqual(width, 192, delta=2)
        self.assertEqual({k: v for k, v in new_layout.items() if k != key}, old_layout)
        self.assertEqual({k: v for k, v in prefs_after.items() if k != "ui"},
                         {k: v for k, v in prefs_before.items() if k != "ui"})
        self.assertEqual({k: v for k, v in prefs_after["ui"].items() if k != "layout"},
                         {k: v for k, v in prefs_before["ui"].items() if k != "layout"})

        reopened = self.replay(opened, until=4.45, size=size, theme="light",
                               snap=run.ARTIFACTS / "reopened.png")
        restored = rects(reopened)
        for key, value in changed.items():
            for actual, expected in zip(restored[key], value):
                self.assertAlmostEqual(actual, expected, delta=1, msg=key)
        self.assertEqual(settings.read_bytes(), prefs_bytes, "restart must not rewrite")
        self.assertEqual(rows(), expected_rows)
        self.assertEqual(self.db.read_bytes(), db_before)
        self.assertEqual(self.store.read_bytes(), connections_before)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--sha256", required=True)
    parser.add_argument("--artifacts", required=True, type=Path)
    parser.add_argument("--status-json", required=True, type=Path)
    args = parser.parse_args()
    run.BINARY = args.binary.resolve(strict=True)
    with run.BINARY.open("rb") as stream:
        if file_digest(stream, "sha256").hexdigest() != args.sha256:
            parser.error("binary SHA-256 mismatch")
    run.ARTIFACTS = args.artifacts.resolve()
    run.ARTIFACTS.mkdir(parents=True)
    result = unittest.TextTestRunner(verbosity=2).run(unittest.TestSuite([
        NativeColumnResizePersistence("test_non_last_width_persists_without_changing_database_or_tail_fill")
    ]))
    args.status_json.write_text(json.dumps({
        "run": result.testsRun,
        "passed": result.testsRun - len(result.failures) - len(result.errors) - len(result.skipped),
        "failed": len(result.failures) + len(result.errors), "skipped": len(result.skipped),
    }) + "\n")
    return 0 if result.wasSuccessful() and not result.skipped else 1


if __name__ == "__main__":
    raise SystemExit(main())
