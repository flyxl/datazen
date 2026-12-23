#!/usr/bin/env python3
"""Exercise the Native SQL bind-parameter panel in Rune's headless renderer."""

import argparse
import json
from pathlib import Path
import unittest

import run as native
from scenarios import fixture, tap


VIEWPORT = "960x720"


class QueryBindParamsJourney(native.NativeJourneys):
    def prepare(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(json.dumps({
            "ui": {"language": "en", "themeMode": self.theme},
        }), encoding="utf-8")

    def query_steps(self, sql):
        return [
            tap(.5, "conn-open-e2e-sqlite"),
            tap(3.0, "home-quick-new-query"),
            tap(4.0, "sql-editor-scroll"),
            {"t": 4.5, "type": "paste", "text": sql},
        ]

    @staticmethod
    def element(tree, key):
        matches = [node for node in tree["elements"]
                   if node.get("key") == key and not node.get("exiting")]
        if len(matches) != 1:
            raise AssertionError(f"expected one visible {key}, found {len(matches)}")
        return matches[0]

    def cell_text(self, tree, key):
        cell = self.element(tree, key)
        values = [node.get("text", "") for node in tree["elements"]
                  if node["path"].startswith(cell["path"] + "/") and node.get("text")]
        self.assertEqual(len(values), 1, f"expected one rendered value in {key}")
        return values[0]

    def input_text(self, tree, stable_id):
        field = self.element(tree, f"sql-bind-param-{stable_id}")
        matches = [node for node in tree["elements"]
                   if node.get("key") == "input" and not node.get("exiting")
                   and node["path"].startswith(field["path"] + "/")]
        self.assertEqual(len(matches), 1, f"expected one input for {stable_id}")
        return matches[0].get("text", "")

    def test_panel_layout_and_explicit_execution(self):
        self.prepare()
        capture_query = "SELECT :userId::integer AS user_id, :userName AS user_name"
        snapshot = (
            self.artifacts / "native-bind-param-light-960x720.png"
            if self.artifacts else None
        )
        rendered = self.replay(
            self.query_steps(capture_query), until=5.2, size=VIEWPORT,
            theme=self.theme, snap=snapshot,
        )
        self.element(rendered, "sql-bind-param-named:userId")
        self.element(rendered, "sql-bind-param-named:userName")

        query = "SELECT CAST(:userId AS INTEGER) AS user_id, :userName AS user_name"
        tree = self.replay([
            *self.query_steps(query),
            tap(5.3, "sql-bind-param-named:userId"),
            {"t": 5.5, "type": "paste", "text": "7"},
            tap(5.8, "sql-bind-param-named:userName"),
            {"t": 6.0, "type": "paste", "text": "fixture-ada"},
            tap(6.4, "sql-run"),
        ], until=9.2, size=VIEWPORT, theme=self.theme)

        panel = self.element(tree, "sql-bind-params")
        field = self.element(tree, "sql-bind-param-named:userName")
        toolbar = self.element(tree, "query-toolbar-scroll")
        editor = self.element(tree, "sql-editor-scroll")
        self.assertEqual(panel["rect"][0], toolbar["rect"][0])
        self.assertAlmostEqual(panel["rect"][2], toolbar["rect"][2], delta=1.0)
        self.assertGreaterEqual(panel["rect"][1], toolbar["rect"][1] + toolbar["rect"][3] - 1.0)
        self.assertLessEqual(panel["rect"][1] + panel["rect"][3], editor["rect"][1] + 1.0)
        self.assertGreater(field["rect"][2], 0)
        self.assertGreater(field["rect"][3], 0)
        self.assertEqual(self.cell_text(tree, "result-cell-0-0"), "7")
        self.assertEqual(self.cell_text(tree, "result-cell-0-1"), "fixture-ada")
        self.assertTrue((self.root / "query-history.json").is_file(),
                        "only explicit execution should create query history")
        history = json.loads((self.root / "query-history.json").read_text(encoding="utf-8"))
        self.assertTrue(any(entry["sql"] == query and entry["success"]
                            for entry in history))

    def test_missing_parameter_is_rejected_before_dispatch(self):
        self.prepare()
        tree = self.replay([
            *self.query_steps("SELECT :required AS value"),
            tap(5.4, "sql-run"),
        ], until=6.3, size=VIEWPORT, theme=self.theme)

        self.expect_rendered(tree, key="result-message-text", text="缺少参数 :required 的值")
        self.assertFalse((self.root / "query-history.json").exists(),
                         "missing values must be rejected before dispatch/history")
        self.assertFalse(any(node.get("key") == "result-cell-0-0" and not node.get("exiting")
                             for node in tree["elements"]))

    def test_sensitive_value_is_used_but_not_saved_in_query_history(self):
        self.prepare()
        marker = "native-sensitive-e2e-marker"
        tree = self.replay([
            *self.query_steps("SELECT :password AS value"),
            tap(5.3, "sql-bind-param-named:password"),
            {"t": 5.5, "type": "paste", "text": marker},
            tap(6.1, "sql-run"),
        ], until=9.2, size=VIEWPORT, theme=self.theme)

        cell = self.element(tree, "result-cell-0-0")
        cell_values = [node.get("text", "") for node in tree["elements"]
                       if node["path"].startswith(cell["path"] + "/")]
        self.assertIn(marker, cell_values, "the bound value should be the actual result cell")
        sensitive_field = self.element(tree, "sql-bind-param-named:password")
        self.assertNotIn(marker, sensitive_field.get("text", ""),
                         "secure parameter fields must redact their value in the UI tree")
        statement = self.element(tree, "query-result-statement")
        self.assertEqual(statement.get("text"), "SELECT :password AS value",
                         "result summaries must preserve placeholders for sensitive values")
        history = (self.root / "query-history.json").read_text(encoding="utf-8")
        self.assertIn("SELECT :password AS value", history)
        self.assertNotIn(marker, history, "sensitive parameter values must not enter query history")

    def test_history_escape_apply_and_clear_do_not_run_sql(self):
        self.prepare()
        stable_id = "named:value"
        input_key = f"sql-bind-param-{stable_id}"
        menu_key = f"sql-bind-param-history-{stable_id}"
        clear_key = f"sql-bind-param-history-clear-{stable_id}"
        tree = self.replay([
            *self.query_steps("SELECT :value AS result"),
            tap(5.3, input_key),
            {"t": 5.5, "type": "paste", "text": "41"},
            tap(6.1, "sql-run"),
            tap(9.0, "sql-editor-scroll"),
            {"t": 9.2, "type": "key", "name": "a", "cmd": True},
            {"t": 9.4, "type": "paste", "text": "SELECT :value + 1 AS result"},
            tap(10.5, input_key),
            {"t": 10.7, "type": "key", "name": "a", "cmd": True},
            {"t": 10.9, "type": "paste", "text": "draft"},
            {"t": 11.5, "type": "key", "name": "Down"},
            {"t": 12.2, "type": "key", "name": "Escape"},
            {"t": 13.0, "type": "key", "name": "Down"},
            {"t": 13.3, "type": "key", "name": "Enter"},
            tap(14.2, "sql-run"),
            tap(17.0, input_key),
            {"t": 17.2, "type": "key", "name": "Down"},
            tap(17.6, clear_key),
            tap(18.1, input_key),
            {"t": 18.3, "type": "key", "name": "Down"},
        ], until=19.2, size=VIEWPORT, theme=self.theme,
           checkpoints=(12.0, 12.8, 13.9, 16.7, 19.0))
        cancelled, escaped, applied, executed, cleared = [
            json.loads((self.root / f"tree.{index}.json").read_bytes()) for index in range(5)
        ]
        self.element(cancelled, menu_key)
        self.assertFalse(any(node.get("key") == menu_key and not node.get("exiting")
                             for node in escaped["elements"]))
        self.assertEqual(self.input_text(escaped, stable_id), "draft",
                         "Escape closes history without applying the draft")
        self.assertFalse(any(node.get("key") == menu_key and not node.get("exiting")
                             for node in applied["elements"]))
        self.assertEqual(self.input_text(applied, stable_id), "41",
                         "Enter applies the previous submitted value")
        self.assertEqual(self.cell_text(applied, "result-cell-0-0"), "41",
                         "applying a history value must not run SQL")
        self.assertEqual(self.cell_text(executed, "result-cell-0-0"), "42",
                         "SQL runs only after the explicit Run action")
        self.assertFalse(any(node.get("key") == menu_key and not node.get("exiting")
                             for node in cleared["elements"]))



def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--theme", choices=["light", "dark"], default="light")
    parser.add_argument("--artifacts", type=Path)
    parser.add_argument("--case")
    args = parser.parse_args()
    native.BINARY = args.binary.resolve(strict=True)
    native.ARTIFACTS = args.artifacts.resolve() if args.artifacts else None
    if native.ARTIFACTS:
        native.ARTIFACTS.mkdir(parents=True, exist_ok=True)
    suite = unittest.TestSuite()
    names = (
        "test_panel_layout_and_explicit_execution",
        "test_missing_parameter_is_rejected_before_dispatch",
        "test_sensitive_value_is_used_but_not_saved_in_query_history",
        "test_history_escape_apply_and_clear_do_not_run_sql",
    )
    selected = (args.case,) if args.case else names
    if any(name not in names for name in selected):
        parser.error(f"--case must be one of: {', '.join(names)}")
    for name in selected:
        case = QueryBindParamsJourney(name)
        case.theme = args.theme
        suite.addTest(case)
    return int(not unittest.TextTestRunner(verbosity=2).run(suite).wasSuccessful())


if __name__ == "__main__":
    raise SystemExit(main())
