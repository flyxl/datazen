#!/usr/bin/env python3
"""Verify the Native Editor table-prefix preference and live completion."""

import argparse
import json
from pathlib import Path
import sqlite3
import unittest

import run as native
from offline import SETTINGS, key
from query_code_editor import QueryCodeEditorJourney
from scenarios import tap, visible


SQL = "SELECT cust FROM customers AS c"
SUFFIX = " FROM customers AS c"
PREFIX_SWITCH = "settings-completion-table-prefix-switch"
CTRL_SPACE = {"type": "key", "name": " ", "code": "Space", "base": " ", "ctrl": True}


def completion_steps(start: float = 0.5):
    caret_back = len(SUFFIX)
    return [
        tap(start, "conn-open-e2e-sqlite"),
        tap(start + 2.5, "home-quick-new-query"),
        tap(start + 3.5, "sql-editor-scroll"),
        {"t": start + 4.0, "type": "paste", "text": SQL},
        *[key(start + 4.5 + index * 0.03, "Left") for index in range(caret_back)],
        {"t": start + 5.3, **CTRL_SPACE},
    ]


def states(node, key_name):
    if node.get("key") == key_name:
        return node.get("states", [])
    for child in node.get("children", []):
        found = states(child, key_name)
        if found is not None:
            return found
    return None


class EditorCompletionPrefixJourney(QueryCodeEditorJourney):
    def test_editor_prefix_preference_changes_safe_single_table_completion_and_restarts(self):
        self.sql_fixture_before()
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")

        settings = self.root / "settings.json"
        initial = {"ui": {"language": "en", "themeMode": self.theme}, "keep": ["editor"]}
        settings.write_text(json.dumps(initial), encoding="utf-8")
        initial_bytes = settings.read_bytes()
        db_before = self.db.read_bytes()

        default = self.replay(completion_steps(), until=7.4, size="960x720", theme=self.theme)
        self.expect_rendered(default, text="c.customer_name", within="sql-completion-item-0")
        self.assertEqual(json.loads(settings.read_text(encoding="utf-8")), initial,
                         "reading the default must not seed the preference")
        self.assertFalse(visible(default, key="result-workspace"))
        self.assertFalse((self.root / "query-history.json").exists())

        editor_settings = [SETTINGS, tap(1.4, "settings-nav-editor")]
        mounted = self.replay(editor_settings, until=2.4, size="960x720", theme=self.theme)
        self.expect_rendered(mounted, key=PREFIX_SWITCH)
        self.assertIn("checked", states(mounted["accessibility"], PREFIX_SWITCH) or [])
        self.assertEqual(settings.read_bytes(), initial_bytes, "mount must not write settings")

        disabled = self.replay(
            [*editor_settings, tap(2.5, PREFIX_SWITCH)],
            until=3.2,
            size="960x720",
            theme=self.theme,
        )
        self.expect_rendered(disabled, key=PREFIX_SWITCH)
        self.assertIn("unchecked", states(disabled["accessibility"], PREFIX_SWITCH) or [])
        expected_settings = {**initial, "editorCompletionIncludeTablePrefix": False}
        committed = settings.read_bytes()
        self.assertEqual(json.loads(committed), expected_settings)

        restarted_settings = self.replay(editor_settings, until=2.4, size="960x720", theme=self.theme)
        self.assertIn("unchecked", states(restarted_settings["accessibility"], PREFIX_SWITCH) or [])
        self.assertEqual(settings.read_bytes(), committed)

        unqualified = self.replay(completion_steps(), until=7.4, size="960x720", theme=self.theme)
        self.expect_rendered(unqualified, text="customer_name", within="sql-completion-item-0")
        self.assertFalse(visible(unqualified, text="c.customer_name", within="sql-completion"))
        self.assertFalse(visible(unqualified, key="result-workspace"))
        self.assertFalse((self.root / "query-history.json").exists())
        self.assertEqual(self.db.read_bytes(), db_before)
        self.assertEqual(settings.read_bytes(), committed)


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
    case = EditorCompletionPrefixJourney(
        "test_editor_prefix_preference_changes_safe_single_table_completion_and_restarts"
    )
    case.theme = args.theme
    return int(not unittest.TextTestRunner(verbosity=2).run(unittest.TestSuite([case])).wasSuccessful())


if __name__ == "__main__":
    raise SystemExit(main())
