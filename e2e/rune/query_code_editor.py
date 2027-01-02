#!/usr/bin/env python3
"""Exercise selection, undo, and SQL dispatch in the wrapped Rune CodeEditor."""

import argparse
import json
from pathlib import Path
import sqlite3
import unittest

import run as native
from offline import key
from scenarios import tap, visible


EDITOR = "query-code-editor"
VIEWPORT = "960x720"


class QueryCodeEditorJourney(native.NativeJourneys):
    def editor_element(self, tree, child):
        self.expect_rendered(tree, key=EDITOR)
        parent_key = "query-code-editor-layout" if child in {"gutter", "gutter-numbers"} else EDITOR
        if child == "gutter":
            self.expect_rendered(tree, key=child, within=parent_key)
        elif child == "gutter-numbers":
            self.expect_rendered(tree, key=child, within="gutter")
        else:
            self.expect_rendered(tree, key=child, within=EDITOR)
        roots = [node["path"] for node in tree["elements"]
                 if node.get("key") == parent_key and not node.get("exiting")]
        self.assertEqual(len(roots), 1)
        matches = [node for node in tree["elements"]
                   if node.get("key") == child and not node.get("exiting")
                   and node["path"].startswith(roots[0] + "/")]
        self.assertEqual(len(matches), 1, child)
        return matches[0]

    def test_short_query_editor_fills_pane_with_compact_gutter(self):
        self.sql_fixture_before()
        profiles = json.loads(self.store.read_text(encoding="utf-8"))
        profiles["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        (self.root / "settings.json").write_text(json.dumps({
            "ui": {"language": "en", "themeMode": self.theme},
        }), encoding="utf-8")
        query = "SELECT\n  id,\n  customer_name\nFROM customers\nWHERE id = 1"
        snap = self.artifacts / f"short-query-editor-{self.theme}.png" if self.artifacts else None
        tree = self.replay([
            tap(.5, "conn-open-e2e-sqlite"), tap(3, "home-quick-new-query"),
            tap(4, "sql-editor-scroll"), {"t": 4.5, "type": "paste", "text": query},
        ], until=5.5, size=VIEWPORT, theme=self.theme, snap=snap)

        pane = next(node for node in tree["elements"]
                    if node.get("key") == "query-editor-pane" and not node.get("exiting"))
        gutter = self.editor_element(tree, "gutter")
        editor = self.editor_element(tree, "input")
        self.assertEqual(editor["text"], query)
        self.assertLess(gutter["rect"][2], 28.0, "short SQL should reserve one line-number digit")
        self.assertAlmostEqual(gutter["rect"][3], pane["rect"][3], delta=1.0)
        self.assertGreaterEqual(editor["rect"][3], pane["rect"][3] - 20.0)
        toolbar = next(node for node in tree["elements"]
                       if node.get("key") == "query-toolbar-scroll" and not node.get("exiting"))
        refresh = next(node for node in tree["elements"]
                       if node.get("key") == "editor-refresh-completion-button"
                       and not node.get("exiting"))
        self.assertTrue(refresh["path"].startswith(toolbar["path"] + "/"),
                        "completion refresh must reuse the connected query toolbar")
        library_controls = next(node for node in tree["elements"]
                                if node.get("key") == "query-library-controls" and not node.get("exiting"))
        self.assertTrue(library_controls["path"].startswith(toolbar["path"] + "/"),
                        "History/Favorites must live in the horizontally scrollable toolbar")
        action_keys = [node.get("key") for node in tree["elements"]
                       if not node.get("exiting") and node.get("key")
                       and node["path"].startswith(toolbar["path"] + "/")]
        common_action_order = (
            "sql-run",
            "editor-execution-strategy-button",
            "editor-save-button",
            "editor-favorite-button",
            "query-nl2sql-toggle",
            "query-toolbar-format-divider",
            "sql-format",
            "sql-explain",
            "editor-snippets-button",
            "editor-refresh-completion-button",
        )
        positions = [action_keys.index(key) for key in common_action_order]
        self.assertEqual(positions, sorted(positions),
                         "Native common actions should follow React toolbar order")
        # Keep the 12px leading inset, 28px actions, 8px gaps and divider margins.
        # The connected Native toolbar also has its explicit Favorite action between
        # Save and NL2SQL. Its 28px hit target and 8px gap shift the later common
        # actions by exactly 36px; the initial three React-aligned actions stay put.
        native_relative_x = {
            "sql-run": 12.0,
            "editor-execution-strategy-button": 48.0,
            "editor-save-button": 84.0,
            "editor-favorite-button": 120.0,
            "query-nl2sql-toggle": 156.0,
            "sql-format": 205.0,
            "sql-explain": 241.0,
            "editor-snippets-button": 277.0,
            "editor-refresh-completion-button": 313.0,
        }
        toolbar_left = toolbar["rect"][0]
        for key, expected_left in native_relative_x.items():
            control = next(node for node in tree["elements"]
                           if node.get("key") == key and not node.get("exiting"))
            self.assertAlmostEqual(control["rect"][0] - toolbar_left, expected_left, delta=1.0,
                                   msg=f"{key} should align with the connected {self.theme} toolbar")
            self.assertAlmostEqual(control["rect"][2], 28.0, delta=0.5,
                                   msg=f"{key} should preserve its full toolbar hit target")
        self.assertAlmostEqual(refresh["rect"][2], 28.0, delta=0.5,
                               msg="completion refresh should use React's full toolbar hit target")
        self.assertGreater(action_keys.index("sql-run-script"),
                           action_keys.index("editor-refresh-completion-button"),
                           "Native-only script action should follow shared editor actions")
        self.assertIn("sql-tx-begin", action_keys)
        self.assertNotIn("sql-tx-commit", action_keys,
                         "Commit is only available while the selected query owns a transaction")
        self.assertNotIn("sql-tx-rollback", action_keys,
                         "Rollback is only available while the selected query owns a transaction")
        self.assertIn("query-safe-mode", action_keys)
        self.assertIn("query-toolbar-spacer", action_keys)
        for key in ("query-library-history-toggle", "query-library-favorites-toggle"):
            control = next(node for node in tree["elements"]
                           if node.get("key") == key and not node.get("exiting"))
            self.assertTrue(control["path"].startswith(library_controls["path"] + "/"), key)
        toolbar_right = toolbar["rect"][0] + toolbar["rect"][2]
        for key in (
            "sql-run",
            "editor-execution-strategy-button",
            "editor-save-button",
            "editor-favorite-button",
            "query-nl2sql-toggle",
            "sql-format",
            "sql-explain",
            "editor-snippets-button",
            "editor-refresh-completion-button",
            "sql-run-script",
            "sql-tx-begin",
            "sql-find-open",
            "query-library-history-toggle",
            "query-library-favorites-toggle",
        ):
            control = next(node for node in tree["elements"]
                           if node.get("key") == key and not node.get("exiting"))
            self.assertLessEqual(control["rect"][0] + control["rect"][2], toolbar_right + 0.5,
                                 f"{key} should remain visible in the toolbar scroll viewport")
        favorite = next(node for node in tree["elements"]
                        if node.get("key") == "query-library-favorites-toggle"
                        and not node.get("exiting"))
        self.assertAlmostEqual(favorite["rect"][0] + favorite["rect"][2], toolbar_right - 12.0, delta=1.0,
                               msg="History/Favorites should align with React's trailing toolbar controls")

        narrow = self.replay([
            tap(.5, "conn-open-e2e-sqlite"), tap(3, "home-quick-new-query"),
        ], until=4.0, size="720x640", theme=self.theme)
        narrow_toolbar = next(node for node in narrow["elements"]
                              if node.get("key") == "query-toolbar-scroll" and not node.get("exiting"))
        narrow_controls = next(node for node in narrow["elements"]
                               if node.get("key") == "query-library-controls" and not node.get("exiting"))
        self.assertTrue(narrow_controls["path"].startswith(narrow_toolbar["path"] + "/"),
                        "narrow-window library actions must remain in the scrollable toolbar")
        narrow_right = narrow_toolbar["rect"][0] + narrow_toolbar["rect"][2]
        favorites = next(node for node in narrow["elements"]
                         if node.get("key") == "query-library-favorites-toggle"
                         and not node.get("exiting"))
        self.assertGreater(favorites["rect"][0] + favorites["rect"][2], narrow_right,
                           "narrow viewport should require scrolling to reach the toolbar tail")
        scrolled = self.replay([
            tap(.5, "conn-open-e2e-sqlite"), tap(3, "home-quick-new-query"),
            {"t": 4.3, "type": "wheel", "key": "query-toolbar-scroll", "dx": -1200},
        ], until=5.1, size="720x640", theme=self.theme)
        scrolled_toolbar = next(node for node in scrolled["elements"]
                                if node.get("key") == "query-toolbar-scroll" and not node.get("exiting"))
        scrolled_right = scrolled_toolbar["rect"][0] + scrolled_toolbar["rect"][2]
        for key in (
            "editor-refresh-completion-button",
            "query-library-history-toggle",
            "query-library-favorites-toggle",
        ):
            control = next(node for node in scrolled["elements"]
                           if node.get("key") == key and not node.get("exiting"))
            self.assertGreaterEqual(control["rect"][0], scrolled_toolbar["rect"][0] - 0.5, key)
            self.assertLessEqual(control["rect"][0] + control["rect"][2], scrolled_right + 0.5,
                                 f"horizontal toolbar scrolling must reveal {key}")

    def test_nl2sql_unconfigured_panel_uses_the_connected_editor_toolbar(self):
        self.sql_fixture_before()
        profiles = json.loads(self.store.read_text(encoding="utf-8"))
        profiles["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        (self.root / "settings.json").write_text(json.dumps({
            "ui": {"language": "en", "themeMode": self.theme},
        }), encoding="utf-8")
        query = "SELECT\n  id,\n  customer_name\nFROM customers\nWHERE id = 1"
        snap = (
            self.artifacts / f"native-query-editor-nl2sql-unconfigured-{self.theme}-960x720.png"
            if self.artifacts else None
        )
        tree = self.replay([
            tap(.5, "conn-open-e2e-sqlite"),
            tap(3.0, "home-quick-new-query"),
            tap(4.0, "sql-editor-scroll"),
            {"t": 4.35, "type": "paste", "text": query},
            tap(5.4, "query-nl2sql-toggle"),
        ], until=6.4, size=VIEWPORT, theme=self.theme, snap=snap)
        self.assertEqual(self.editor_element(tree, "input")["text"], query)

        keys = (
            "query-toolbar-scroll",
            "query-nl2sql-toggle",
            "nl2sql-panel-not-configured",
            "nl2sql-panel-not-configured-text",
            "nl2sql-panel-open-settings",
        )
        elements = {}
        for key in keys:
            matches = [node for node in tree["elements"]
                       if node.get("key") == key and not node.get("exiting")]
            self.assertEqual(len(matches), 1, key)
            elements[key] = matches[0]["rect"]
        toolbar = elements["query-toolbar-scroll"]
        panel = elements["nl2sql-panel-not-configured"]
        self.assertAlmostEqual(panel[0], toolbar[0], delta=0.5)
        self.assertAlmostEqual(panel[2], toolbar[2], delta=0.5)
        if self.artifacts:
            (self.artifacts / f"native-query-editor-nl2sql-unconfigured-{self.theme}-960x720.json").write_text(
                json.dumps({"viewport": tree["viewport"], "themeMode": self.theme, "geometry": elements}, indent=2),
                encoding="utf-8",
            )

    def test_sql_editor_ime_preedit_commit_and_cancel_headlessly(self):
        self.sql_fixture_before()
        profiles = json.loads(self.store.read_text(encoding="utf-8"))
        profiles["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        (self.root / "settings.json").write_text(json.dumps({
            "ui": {"language": "en", "themeMode": self.theme},
        }), encoding="utf-8")
        base = "SELECT 1 -- "
        db_before = self.db.read_bytes()

        def replay_ime(events, until):
            return self.replay([
                tap(.5, "conn-open-e2e-sqlite"),
                tap(3.0, "home-quick-new-query"),
                tap(4.0, "sql-editor-scroll"),
                {"t": 4.35, "type": "paste", "text": base},
                *events,
            ], until=until, size=VIEWPORT, theme=self.theme)

        preedit = replay_ime([
            {"t": 5.1, "type": "ime", "preedit": "zhongwen",
             "cursor": [8, 8], "clauses": [[0, 8, True]]},
        ], until=5.8)
        self.assertEqual(preedit.get("preedit"), {
            "text": "zhongwen", "cursor": [8, 8],
        })
        self.assertEqual(self.editor_element(preedit, "input")["text"], base + "zhongwen",
                         "the field should display the active IME preedit")

        committed = replay_ime([
            {"t": 5.1, "type": "ime", "preedit": "zhongwen",
             "cursor": [8, 8], "clauses": [[0, 8, True]]},
            {"t": 5.6, "type": "ime", "commit": "中文"},
        ], until=6.2)
        self.assertEqual(self.editor_element(committed, "input")["text"], base + "中文")
        self.assertNotIn("preedit", committed, "committing should end the composition")

        cancelled = replay_ime([
            {"t": 5.1, "type": "ime", "preedit": "zhongwen",
             "cursor": [8, 8], "clauses": [[0, 8, True]]},
            {"t": 5.6, "type": "ime", "preedit": ""},
        ], until=6.2)
        self.assertEqual(self.editor_element(cancelled, "input")["text"], base,
                         "cancelling composition must preserve the SQL document")
        self.assertNotIn("preedit", cancelled, "cancel should close the composition")
        self.assertEqual(self.db.read_bytes(), db_before,
                         "headless IME input must not execute or modify the SQLite fixture")

    def test_completion_refresh_picks_up_a_table_created_outside_datazen(self):
        original_rows = self.sql_fixture_before()
        profiles = json.loads(self.store.read_text(encoding="utf-8"))
        profiles["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        history = self.root / "query-history.json"

        def create_table_outside_datazen():
            with sqlite3.connect(self.db) as database:
                database.execute(
                    "CREATE TABLE created_outside_datazen (id INTEGER PRIMARY KEY, value TEXT)"
                )

        actions = [
            tap(.5, "conn-open-e2e-sqlite"),
            tap(3.0, "home-quick-new-query"),
            tap(4.0, "sql-editor-scroll"),
            {"t": 5.0, "type": "mark", "name": "create-table", "key": "editor-refresh-completion-button"},
            tap(5.7, "editor-refresh-completion-button"),
            tap(6.5, "sql-editor-scroll"),
            {"t": 6.9, "type": "paste", "text": "SELECT * FROM created_outside_"},
            {"t": 7.5, "type": "key", "name": " ", "code": "Space", "base": " ", "ctrl": True},
        ]
        tree = self.replay(
            actions,
            until=8.2,
            size=VIEWPORT,
            theme=self.theme,
            marker_callbacks={"create-table": create_table_outside_datazen},
        )

        self.expect_rendered(
            tree,
            text="main.created_outside_datazen",
            within="sql-completion-item-0",
        )
        self.assertFalse(visible(tree, key="result-workspace"), "refresh must not execute SQL")
        self.assertFalse(history.exists(), "refresh must not write query history")
        self.assertEqual(self.sql_customer_rows(), original_rows)
        with sqlite3.connect(self.db) as database:
            self.assertEqual(
                database.execute(
                    "SELECT name FROM sqlite_master WHERE type='table' AND name='created_outside_datazen'"
                ).fetchone(),
                ("created_outside_datazen",),
            )

    def test_mod_bracket_indent_more_undo_and_redo_without_running_sql(self):
        self.sql_fixture_before()
        profiles = json.loads(self.store.read_text(encoding="utf-8"))
        profiles["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        original = "SELECT 1;\nSELECT 2;\nSELECT 3"
        indented = "  SELECT 1;\n  SELECT 2;\n  SELECT 3"
        db_bytes = self.db.read_bytes()
        history = self.root / "query-history.json"
        open_editor = [
            tap(.5, "conn-open-e2e-sqlite"), tap(3, "home-quick-new-query"),
            tap(4, "sql-editor-scroll"), {"t": 4.5, "type": "paste", "text": original},
            key(5.0, "a", cmd=True), key(5.4, "]", cmd=True),
        ]

        changed = self.replay(open_editor, until=6.1, size=VIEWPORT)
        self.assertEqual(self.editor_element(changed, "input")["text"], indented)

        undone = self.replay([*open_editor, key(6.3, "z", cmd=True)], until=7.1, size=VIEWPORT)
        self.assertEqual(self.editor_element(undone, "input")["text"], original)

        redone = self.replay([
            *open_editor, key(6.3, "z", cmd=True),
            {"t": 6.7, "type": "key", "name": "z", "cmd": True, "shift": True},
        ], until=7.5, size=VIEWPORT)
        self.assertEqual(self.editor_element(redone, "input")["text"], indented)
        self.assertFalse(visible(redone, key="result-workspace"))
        self.assertFalse(history.exists())
        self.assertEqual(self.db.read_bytes(), db_bytes)

    def test_wrapped_utf8_selection_and_undo_stay_with_their_query_tabs(self):
        original_rows = self.sql_fixture_before()
        profiles = json.loads(self.store.read_text(encoding="utf-8"))
        profiles["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        (self.root / "settings.json").write_text(json.dumps({
            "ui": {"language": "en", "themeMode": self.theme},
            "editorSoftWrap": True,
        }), encoding="utf-8")
        db_bytes = self.db.read_bytes()
        history = self.root / "query-history.json"

        selected = "SELECT '界;é' AS picked"
        sibling = "SELECT '" + "unselected e\u0301 sibling " * 18 + "' UNION ALL "
        a = "UPDATE customers SET customer_name='must-not-run' WHERE id=1;\n" + sibling + selected
        b = "SELECT '另一个标签' AS picked"
        select_a = [
            tap(.5, "conn-open-e2e-sqlite"), tap(3, "home-quick-new-query"),
            tap(4, "sql-editor-scroll"), {"t": 4.8, "type": "paste", "text": a},
            *[{**key(6.0 + index * .07, "Left"), "shift": True}
              for index in range(len(selected))],
        ]
        tabs = [
            *select_a, tap(8.3, "conn-toolbar-new-query"), tap(9.0, "sql-editor-scroll"),
            {"t": 9.35, "type": "paste", "text": b},
            {"t": 10.85, "type": "paste", "text": "\nSELECT 'wrong-tab-b' AS picked"},
            tap(12.0, "tab-1"),
        ]
        remounted = self.replay(tabs, until=12.75, size=VIEWPORT)
        self.assertEqual(self.editor_element(remounted, "input")["text"], a)
        self.assertTrue(any(node.get("focused") and node.get("key") == "tab-1"
                            and not node.get("exiting") for node in remounted["elements"]))
        numbers = self.editor_element(remounted, "gutter-numbers")["text"].split("\n")
        self.assertEqual([line for line in numbers if line], ["1", "2"])
        self.assertEqual(numbers[:2], ["1", "2"])
        self.assertGreater(len(numbers), 3, "the second SQL line must wrap into visual rows")
        self.assertFalse(visible(remounted, key="result-workspace"))
        self.assertFalse(history.exists())

        # Running the selected UNION fragment produces only its own row.
        # Losing the selection during remount would run the entire UNION.
        result = self.replay([
            *tabs, tap(13.0, "sql-run"), tap(15.7, "tab-2"), tap(16.6, "sql-editor-scroll"),
            key(17.15, "z", cmd=True), key(17.8, "End", cmd=True), key(18.2, "Enter", cmd=True),
        ], until=20.5, size=VIEWPORT)
        self.assertEqual(self.editor_element(result, "input")["text"], b)
        self.expect_rendered(result, text="另一个标签", within="result-cell-0-0")
        self.expect_result_grid_shape(result, 1, 1)
        entries = json.loads(history.read_text(encoding="utf-8"))
        self.assertCountEqual([(entry["success"], entry["sql"]) for entry in entries],
                              [(True, selected), (True, b)])
        self.assertEqual(self.sql_customer_rows(), original_rows)
        self.assertEqual(self.db.read_bytes(), db_bytes)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--theme", choices=["light", "dark"], default="light")
    parser.add_argument("--artifacts", type=Path)
    args = parser.parse_args()
    native.BINARY = args.binary.resolve(strict=True)
    native.ARTIFACTS = None
    if args.artifacts:
        native.ARTIFACTS = args.artifacts.resolve()
        native.ARTIFACTS.mkdir(parents=True, exist_ok=True)
    suite = unittest.TestSuite()
    for name in (
        "test_short_query_editor_fills_pane_with_compact_gutter",
        "test_nl2sql_unconfigured_panel_uses_the_connected_editor_toolbar",
        "test_sql_editor_ime_preedit_commit_and_cancel_headlessly",
        "test_completion_refresh_picks_up_a_table_created_outside_datazen",
        "test_wrapped_utf8_selection_and_undo_stay_with_their_query_tabs",
        "test_mod_bracket_indent_more_undo_and_redo_without_running_sql",
    ):
        case = QueryCodeEditorJourney(name)
        case.theme = args.theme
        suite.addTest(case)
    return int(not unittest.TextTestRunner(verbosity=2).run(suite).wasSuccessful())


if __name__ == "__main__":
    raise SystemExit(main())
