#!/usr/bin/env python3
"""Exercise Native SQLite Safe Mode and dangerous SQL review in a disposable file."""

import argparse
from contextlib import closing
import json
from pathlib import Path
import sqlite3
import unittest
import uuid

import run as native
from scenarios import fixture, tap, visible

THEME = "light"


class QueryExecutionSafetyJourney(native.NativeJourneys):
    def test_auto_commit_preference_controls_native_query_transaction(self):
        fixture(self.store, self.db)
        relation = f"rune_autocommit_{uuid.uuid4().hex[:12]}"
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute(f"CREATE TABLE {relation} (id INTEGER PRIMARY KEY, value TEXT NOT NULL)")
        settings = self.root / "settings.json"

        def rows():
            with closing(sqlite3.connect(f"file:{self.db}?mode=ro", uri=True)) as db:
                return db.execute(f"SELECT id FROM {relation} ORDER BY id").fetchall()

        settings.write_text(json.dumps({
            "ui": {"language": "en", "themeMode": THEME},
            "autoCommit": False,
            "safeMode": False,
        }), encoding="utf-8")
        insert_first = f"INSERT INTO {relation} VALUES (1, 'transactional');"
        actions = [
            tap(.5, "conn-open-e2e-sqlite"),
            tap(3, "home-quick-new-query"),
            tap(4, "sql-editor-scroll"),
            {"t": 4.5, "type": "key", "name": "a", "cmd": True},
            {"t": 4.8, "type": "paste", "text": insert_first},
            tap(6.8, "sql-run"),
            {"t": 9.0, "type": "mark", "name": "autocommit-disabled-pending"},
            tap(9.5, "sql-tx-commit"),
            {"t": 14.0, "type": "mark", "name": "autocommit-disabled-committed"},
        ]
        observed = {}
        self.replay(actions, until=14.5, marker_callbacks={
            "autocommit-disabled-pending": lambda: observed.setdefault("pending", rows()),
            "autocommit-disabled-committed": lambda: observed.setdefault("committed", rows()),
        })
        self.assertEqual(observed.get("pending"), [],
                         "AutoCommit=false must keep the first write uncommitted. "
                         + self._last_marker_replay.stderr)
        self.assertEqual(observed.get("committed"), [(1,)],
                         "COMMIT must publish the pending write. " + self._last_marker_replay.stderr)
        self.assertEqual(rows(), [(1,)])

        settings.write_text(json.dumps({
            "ui": {"language": "en", "themeMode": THEME},
            "autoCommit": True,
            "safeMode": False,
        }), encoding="utf-8")
        insert_second = f"INSERT INTO {relation} VALUES (2, 'automatic');"
        self.replay([
            tap(.5, "conn-open-e2e-sqlite"),
            tap(3, "home-quick-new-query"),
            tap(4, "sql-editor-scroll"),
            {"t": 4.5, "type": "key", "name": "a", "cmd": True},
            {"t": 4.8, "type": "paste", "text": insert_second},
            tap(6.8, "sql-run"),
            {"t": 9.0, "type": "mark", "name": "autocommit-enabled-published"},
        ], until=9.5, marker_callbacks={
            "autocommit-enabled-published": lambda: self.assertEqual(
                rows(), [(1,), (2,)], "AutoCommit=true must publish writes without explicit COMMIT"),
        })
        self.assertEqual(rows(), [(1,), (2,)])

    def test_sqlite_safe_mode_cancel_and_confirm_are_scoped_to_the_exact_sql(self):
        fixture(self.store, self.db)
        relation = f"rune_query_risk_{uuid.uuid4().hex[:12]}"
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute(f"CREATE TABLE {relation} (id INTEGER PRIMARY KEY, value TEXT NOT NULL)")
            db.executemany(f"INSERT INTO {relation} VALUES (?, ?)", [(1, "first"), (2, "second")])
        statement = f"DROP TABLE {relation};"
        settings = self.root / "settings.json"

        def configure(*, safe_mode):
            settings.write_text(json.dumps({
                "ui": {"language": "zh-CN", "themeMode": THEME},
                "safeMode": safe_mode,
                "confirmDangerousExecution": True,
            }), encoding="utf-8")

        def execute(*, after_run=()):
            return [
                tap(.5, "conn-open-e2e-sqlite"),
                tap(3, "home-quick-new-query"),
                tap(4, "sql-editor-scroll"),
                {"t": 4.5, "type": "key", "name": "a", "cmd": True},
                {"t": 4.8, "type": "paste", "text": statement},
                tap(6.8, "sql-run"),
                *after_run,
            ]

        def table_exists():
            with closing(sqlite3.connect(f"file:{self.db}?mode=ro", uri=True)) as db:
                return db.execute(
                    "SELECT 1 FROM sqlite_master WHERE type='table' AND name=?", (relation,)
                ).fetchone() is not None

        configure(safe_mode=True)
        blocked = self.replay(execute(), until=8.8, size="960x720", theme=THEME)
        self.expect_rendered(blocked, key="query-safe-mode-result-message")
        self.expect_rendered(blocked, key="query-safe-mode-result-message-text")
        self.assertFalse(visible(blocked, key="query-dangerous-review"))
        self.assertTrue(table_exists(), "Safe Mode must leave the disposable table intact")

        configure(safe_mode=False)
        cancelled = self.replay(
            execute(after_run=(
                tap(8.0, "query-dangerous-review-copy"),
                tap(8.35, "query-dangerous-review-cancel"),
            )),
            until=9.35,
            size="960x720",
            theme=THEME,
            checkpoints=(7.6, 8.15),
        )
        pending = json.loads((self.root / "tree.0.json").read_bytes())
        copied = json.loads((self.root / "tree.1.json").read_bytes())
        self.expect_rendered(pending, key="query-dangerous-review")
        self.expect_rendered(pending, key="query-dangerous-review-sql", text=statement)
        self.expect_rendered(pending, key="query-dangerous-review-preview")
        self.expect_rendered(pending, key="query-dangerous-review-preview-head")
        self.expect_rendered(pending, key="query-dangerous-review-preview-pre")
        self.expect_rendered(pending, key="query-dangerous-review-copy")
        self.expect_rendered(pending, key="query-dangerous-review-badge")
        self.expect_rendered(copied, key="query-dangerous-review")
        self.expect_rendered(copied, key="query-dangerous-review-copy")
        review = next(
            node for node in pending["elements"]
            if node.get("key") == "query-dangerous-review" and not node.get("exiting")
        )
        cancel = next(
            node for node in pending["elements"]
            if node.get("key") == "query-dangerous-review-cancel" and not node.get("exiting")
        )
        confirm = next(
            node for node in pending["elements"]
            if node.get("key") == "query-dangerous-review-confirm" and not node.get("exiting")
        )
        x, y, width, height = review["rect"]
        self.assertGreaterEqual(x, 0)
        self.assertGreaterEqual(y, 0)
        self.assertLessEqual(x + width, 960)
        self.assertLessEqual(y + height, 720)
        self.assertAlmostEqual(x + width / 2, 480, delta=1)
        self.assertAlmostEqual(y + height / 2, 360, delta=1)
        self.assertLess(cancel["rect"][0], confirm["rect"][0])
        self.assertAlmostEqual(cancel["rect"][1], confirm["rect"][1], delta=1)
        print("R27_REVIEW_LAYOUT=" + json.dumps({
            "dialog": review["rect"],
            "cancel": cancel["rect"],
            "confirm": confirm["rect"],
            "cancel_label": cancel.get("name"),
            "confirm_label": confirm.get("name"),
        }))
        self.assertFalse(visible(cancelled, key="query-dangerous-review"))
        self.assertTrue(any(node.get("key") == "sql-run" and node.get("focused")
                            and not node.get("exiting") for node in cancelled["elements"]))
        self.assertTrue(table_exists(), "Cancelling review must leave the disposable table intact")

        self.replay(
            execute(),
            until=7.6,
            size="640x480",
            theme=THEME,
            checkpoints=(7.4,),
        )
        narrow = json.loads((self.root / "tree.0.json").read_bytes())
        narrow_dialog = next(
            node for node in narrow["elements"]
            if node.get("key") == "query-dangerous-review" and not node.get("exiting")
        )
        narrow_cancel = next(
            node for node in narrow["elements"]
            if node.get("key") == "query-dangerous-review-cancel" and not node.get("exiting")
        )
        narrow_confirm = next(
            node for node in narrow["elements"]
            if node.get("key") == "query-dangerous-review-confirm" and not node.get("exiting")
        )
        nx, ny, nw, nh = narrow_dialog["rect"]
        self.assertGreaterEqual(nx, 0)
        self.assertGreaterEqual(ny, 0)
        self.assertLessEqual(nx + nw, 640)
        self.assertLessEqual(ny + nh, 480)
        self.assertLess(narrow_cancel["rect"][0], narrow_confirm["rect"][0])
        self.assertTrue(table_exists(), "Opening a narrow review must not execute SQL")

        escaped = self.replay(
            execute(after_run=({"t": 8.0, "type": "key", "name": "Escape"},)),
            until=9.0,
            size="960x720",
            theme=THEME,
            checkpoints=(7.6,),
        )
        pending = json.loads((self.root / "tree.0.json").read_bytes())
        self.expect_rendered(pending, key="query-dangerous-review")
        self.expect_rendered(pending, key="query-dangerous-review-sql", text=statement)
        self.assertFalse(visible(escaped, key="query-dangerous-review"))
        self.assertTrue(
            any(node.get("key") == "sql-run" and node.get("focused") and not node.get("exiting")
                for node in escaped["elements"]),
            "Escape must restore focus to the Run control",
        )
        self.assertTrue(table_exists(), "Escape must leave the disposable table intact")

        approved = self.replay(
            execute(after_run=(tap(8.0, "query-dangerous-review-confirm"),)),
            until=9.6,
            size="960x720",
            theme=THEME,
            checkpoints=(7.6,),
        )
        pending = json.loads((self.root / "tree.0.json").read_bytes())
        self.expect_rendered(pending, key="query-dangerous-review")
        self.expect_rendered(pending, key="query-dangerous-review-sql", text=statement)
        self.expect_rendered(approved, key="query-result-statement", text=statement)
        self.assertFalse(visible(approved, key="query-dangerous-review"))
        self.assertFalse(table_exists(), "Confirming review must execute the exact reviewed DROP")

    def test_confirm_dangerous_execution_opt_out_runs_without_review(self):
        fixture(self.store, self.db)
        relation = f"rune_query_no_review_{uuid.uuid4().hex[:12]}"
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute(f"CREATE TABLE {relation} (id INTEGER PRIMARY KEY)")
        settings = self.root / "settings.json"
        settings.write_text(json.dumps({
            "ui": {"language": "en", "themeMode": THEME},
            "safeMode": False,
            "confirmDangerousExecution": False,
        }), encoding="utf-8")
        statement = f"DROP TABLE {relation};"
        result = self.replay([
            tap(.5, "conn-open-e2e-sqlite"),
            tap(3, "home-quick-new-query"),
            tap(4, "sql-editor-scroll"),
            {"t": 4.5, "type": "key", "name": "a", "cmd": True},
            {"t": 4.8, "type": "paste", "text": statement},
            tap(6.8, "sql-run"),
        ], until=9.0, size="960x720", theme=THEME)
        self.expect_rendered(result, key="query-result-statement", text=statement.rstrip(";"))
        self.assertFalse(visible(result, key="query-dangerous-review"),
                         "confirmDangerousExecution=false must skip the review dialog")
        with closing(sqlite3.connect(f"file:{self.db}?mode=ro", uri=True)) as db:
            exists = db.execute(
                "SELECT 1 FROM sqlite_master WHERE type='table' AND name=?", (relation,)
            ).fetchone()
        self.assertIsNone(exists, "Opting out of review must execute the dangerous statement")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--artifacts", type=Path)
    parser.add_argument("--theme", choices=("light", "dark"), default="light")
    args = parser.parse_args()
    global THEME
    THEME = args.theme
    native.BINARY = args.binary.resolve(strict=True)
    native.ARTIFACTS = None
    if args.artifacts:
        native.ARTIFACTS = args.artifacts.resolve()
        native.ARTIFACTS.mkdir(parents=True, exist_ok=True)
    suite = unittest.TestSuite([
        QueryExecutionSafetyJourney("test_auto_commit_preference_controls_native_query_transaction"),
        QueryExecutionSafetyJourney("test_sqlite_safe_mode_cancel_and_confirm_are_scoped_to_the_exact_sql"),
        QueryExecutionSafetyJourney("test_confirm_dangerous_execution_opt_out_runs_without_review"),
    ])
    return int(not unittest.TextTestRunner(verbosity=2).run(suite).wasSuccessful())


if __name__ == "__main__":
    raise SystemExit(main())
