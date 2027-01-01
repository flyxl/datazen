"""Verify Native Ask execution scope against isolated SQLite; Dark by default."""

import argparse
import json
from pathlib import Path
import sqlite3
import unittest

import run as native
from offline import key
from scenarios import fixture, tap, visible


class QueryExecutionAskDarkJourney(native.NativeJourneys):
    theme = "dark"

    def prepare_ask(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            json.dumps({
                "ui": {"language": "zh-CN", "themeMode": self.theme},
                "safeMode": False,
            }),
            encoding="utf-8",
        )

    def open_script(self, sql):
        return [
            tap(0.5, "conn-open-e2e-sqlite"),
            tap(3.0, "home-quick-new-query"),
            tap(4.0, "sql-editor-scroll"),
            tap(4.2, "editor-execution-strategy-button"),
            tap(4.4, "sql-editor-scroll"),
            key(4.6, "a", cmd=True),
            {"t": 4.9, "type": "paste", "text": sql},
            tap(8.5, "sql-run"),
        ]

    def assert_modal_geometry(self, tree, width, height):
        modal = self._settled_rect(tree, "execution-strategy-ask-modal")
        x, y, w, h = modal
        self.assertAlmostEqual(x + w / 2, width / 2, delta=1.0)
        self.assertAlmostEqual(y + h / 2, height / 2, delta=1.0)
        self.assertGreaterEqual(x, 0)
        self.assertGreaterEqual(y, 0)
        self.assertLessEqual(x + w, width)
        self.assertLessEqual(y + h, height)
        current = self._settled_rect(tree, "execution-strategy-run-current")
        entire = self._settled_rect(tree, "execution-strategy-run-entire")
        cancel = self._settled_rect(tree, "execution-strategy-cancel")
        print(
            f"R28 Native {self.theme.capitalize()} {width}x{height}: "
            + json.dumps({"dialog": modal, "current": current, "entire": entire, "cancel": cancel})
        )
        self.assertLess(current[1], entire[1], "Current must precede Entire in the option stack")
        self.assertLess(entire[1], cancel[1], "Cancel must follow both execution options")

    def assert_run_focus(self, tree):
        self.assertTrue(
            any(
                node.get("key") == "sql-run" and node.get("focused") and not node.get("exiting")
                for node in tree["elements"]
            ),
            "Closing Ask must restore focus to Run",
        )

    def history(self):
        path = self.root / "query-history.json"
        return json.loads(path.read_text(encoding="utf-8")) if path.exists() else []

    def test_dark_layout_escape_and_cancel_have_no_execution(self):
        self.prepare_ask()
        marker = "r28_native_cancel"
        sql = f"SELECT 9101 AS {marker}_first;\nSELECT 9102 AS {marker}_current;"
        opened = self.replay(self.open_script(sql), until=9.5, size="960x640", theme=self.theme)
        self.expect_rendered(opened, key="execution-strategy-ask-modal")
        self.expect_rendered(opened, key="execution-strategy-run-current-preview", text=f"SELECT 9102 AS {marker}_current")
        self.expect_rendered(opened, key="execution-strategy-run-entire-preview", text=sql)
        self.assert_modal_geometry(opened, 960, 640)

        narrow = self.replay(self.open_script(sql), until=9.5, size="700x560", theme=self.theme)
        self.expect_rendered(narrow, key="execution-strategy-ask-modal")
        self.assert_modal_geometry(narrow, 700, 560)

        escaped = self.replay(
            [*self.open_script(sql), key(9.7, "Escape")], until=10.2,
            size="960x640", theme=self.theme,
        )
        self.assertFalse(visible(escaped, key="execution-strategy-ask-modal"))
        self.assert_run_focus(escaped)
        self.assertEqual(self.history(), [], "Escape must not execute or record the draft")

        cancelled = self.replay(
            [*self.open_script(sql), tap(9.7, "execution-strategy-cancel")], until=10.2,
            size="960x640", theme=self.theme,
        )
        self.assertFalse(visible(cancelled, key="execution-strategy-ask-modal"))
        self.assert_run_focus(cancelled)
        self.assertEqual(self.history(), [], "Cancel must not execute or record the draft")

    def test_tab_enter_runs_current_statement_only(self):
        self.prepare_ask()
        marker = "r28_native_current"
        sql = f"SELECT 9201 AS {marker}_first;\nSELECT 9202 AS {marker}_current;"
        tree = self.replay(
            [*self.open_script(sql), key(9.2, "Tab"), key(9.6, "Enter")],
            until=14.0, size="960x640", theme=self.theme,
        )
        self.expect_rendered(tree, key="query-result-statement")
        records = self.history()
        self.assertEqual(len(records), 1)
        self.assertTrue(records[0]["success"])
        self.assertIn(f"{marker}_current", records[0]["sql"])
        self.assertNotIn(f"{marker}_first", records[0]["sql"])

    def test_run_entire_returns_both_results(self):
        self.prepare_ask()
        marker = "r28_native_entire"
        sql = f"SELECT 9301 AS {marker}_first; SELECT 9302 AS {marker}_second;"
        tree = self.replay(
            [*self.open_script(sql), tap(9.7, "execution-strategy-run-entire")],
            until=14.0, size="960x640", theme=self.theme,
        )
        self.expect_rendered(tree, key="query-result-tab-1")
        self.expect_rendered(tree, key="query-result-tab-2")
        records = self.history()
        self.assertEqual(len(records), 1)
        self.assertTrue(records[0]["success"])
        self.assertIn(f"{marker}_first", records[0]["sql"])
        self.assertIn(f"{marker}_second", records[0]["sql"])
        with sqlite3.connect(f"file:{self.db}?mode=ro", uri=True) as database:
            self.assertEqual(database.execute("SELECT count(*) FROM customers").fetchone(), (2,))

    def test_run_entire_surfaces_a_real_sqlite_failure(self):
        self.prepare_ask()
        marker = "r28_native_error"
        missing = f"{marker}_missing_relation"
        sql = f"SELECT 9401 AS {marker}_first; SELECT * FROM {missing};"
        tree = self.replay(
            [*self.open_script(sql), tap(9.7, "execution-strategy-run-entire")],
            until=14.0, size="960x640", theme=self.theme,
        )
        self.expect_rendered(tree, key="query-error-message")
        message = next(
            node.get("text", "") for node in tree["elements"]
            if node.get("key") == "query-error-message" and not node.get("exiting")
        )
        self.assertIn(missing, message)
        records = self.history()
        self.assertEqual(len(records), 1)
        self.assertFalse(records[0]["success"])
        self.assertIn(missing, records[0]["sql"])

    def test_single_statement_bypasses_ask(self):
        self.prepare_ask()
        marker = "r28_native_single"
        sql = f"SELECT 9501 AS {marker};"
        tree = self.replay(self.open_script(sql), until=13.0, size="960x640", theme=self.theme)
        self.assertFalse(visible(tree, key="execution-strategy-ask-modal"))
        self.expect_rendered(tree, key="query-result-statement")
        records = self.history()
        self.assertEqual(len(records), 1)
        self.assertTrue(records[0]["success"])
        self.assertIn(marker, records[0]["sql"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--artifacts", type=Path)
    parser.add_argument("--theme", choices=("dark", "light"), default="dark")
    args = parser.parse_args()
    native.BINARY = args.binary.resolve(strict=True)
    QueryExecutionAskDarkJourney.theme = args.theme
    native.ARTIFACTS = args.artifacts.resolve() if args.artifacts else None
    if native.ARTIFACTS:
        native.ARTIFACTS.mkdir(parents=True, exist_ok=True)
    names = (
        "test_dark_layout_escape_and_cancel_have_no_execution",
        "test_tab_enter_runs_current_statement_only",
        "test_run_entire_returns_both_results",
        "test_run_entire_surfaces_a_real_sqlite_failure",
        "test_single_statement_bypasses_ask",
    )
    suite = unittest.TestSuite(QueryExecutionAskDarkJourney(name) for name in names)
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    return int(not result.wasSuccessful())


if __name__ == "__main__":
    raise SystemExit(main())
