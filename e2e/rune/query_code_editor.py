#!/usr/bin/env python3
"""Exercise selection, undo, and SQL dispatch in the wrapped Rune CodeEditor."""

import argparse
import json
from pathlib import Path
import unittest

import run as native
from offline import key
from scenarios import tap, visible


EDITOR = "query-code-editor"
VIEWPORT = "960x720"


class QueryCodeEditorJourney(native.NativeJourneys):
    def editor_element(self, tree, child):
        self.expect_rendered(tree, key=EDITOR)
        self.expect_rendered(tree, key=child, within=EDITOR)
        roots = [node["path"] for node in tree["elements"]
                 if node.get("key") == EDITOR and not node.get("exiting")]
        self.assertEqual(len(roots), 1)
        matches = [node for node in tree["elements"]
                   if node.get("key") == child and not node.get("exiting")
                   and node["path"].startswith(roots[0] + "/")]
        self.assertEqual(len(matches), 1, child)
        return matches[0]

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
    case = QueryCodeEditorJourney("test_wrapped_utf8_selection_and_undo_stay_with_their_query_tabs")
    case.theme = args.theme
    return int(not unittest.TextTestRunner(verbosity=2).run(case).wasSuccessful())


if __name__ == "__main__":
    raise SystemExit(main())
