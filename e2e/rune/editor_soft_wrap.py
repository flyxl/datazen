#!/usr/bin/env python3
"""Exercise soft wrap in the stock Native Query CodeEditor."""

import argparse
import json
from pathlib import Path
import unittest

import run as native
from offline import key
from query_code_editor import QueryCodeEditorJourney
from query_editor_assertions import sql_textbox
from scenarios import fixture, tap, type_text, visible

SWITCH = "settings-editor-soft-wrap-switch"
VIEWPORT = "960x720"


def draft(sql):
    return [tap(.6, "conn-open-e2e-sqlite"), tap(3, "home-quick-new-query"),
            tap(4, "sql-editor-scroll"), {"t": 4.5, "type": "paste", "text": sql}]


def open_soft_wrap_settings(at):
    return [tap(at, "rail-settings"), tap(at + .9, "settings-nav-editor"),
            {"t": at + 1.5, "type": "wheel", "key": "settings-content", "dy": -1200}]


class SoftWrapJourney(QueryCodeEditorJourney):
    def setUp(self):
        super().setUp()
        fixture(self.store, self.db)
        self.prefs = self.root / "settings.json"
        self.prefs.write_text(json.dumps({"ui": {"themeMode": THEME, "language": "en"},
                                         "unchangedFixture": ["keep"]}))

    def expect_draft(self, tree, sql):
        self.assertEqual(self.editor_element(tree, "input")["text"], sql)
        numbers = self.editor_element(tree, "gutter-numbers")["text"].splitlines()
        self.assertEqual([line for line in numbers if line],
                         [str(n) for n in range(1, sql.count("\n") + 2)])
        return len(numbers)

    def test_default_on_live_off_retains_selection_and_restarts_off(self):
        selected = "SELECT 'wrap-selected' AS value"
        sql = "SELECT '" + "ab e\u0301 界 " * 65 + "' AS value UNION ALL\n" + selected
        before = self.prefs.read_bytes()
        self.expect_rendered(self.replay(open_soft_wrap_settings(.6), until=3, size=VIEWPORT), key=SWITCH)
        self.assertEqual(self.prefs.read_bytes(), before, "default must not seed settings")

        setup = draft(sql)
        self.assertGreater(self.expect_draft(self.replay(setup, until=6, size=VIEWPORT), sql), 2)
        shifts = [{**key(6.4 + i * .07, "Left"), "shift": True} for i in range(len(selected))]
        actions = [*setup, *shifts, *open_soft_wrap_settings(9.2),
                   tap(11.2, SWITCH), tap(12.3, "settings-back")]
        toggled = self.replay(actions, until=13.5, size=VIEWPORT)
        self.assertEqual(self.expect_draft(toggled, sql), 2)
        self.assertEqual(json.loads(self.prefs.read_bytes()), {
            **json.loads(before), "editorSoftWrap": False})
        reopened = self.replay(setup, until=6, size=VIEWPORT)
        self.assertEqual(self.expect_draft(reopened, sql), 2)
        self.assertFalse((self.root / "query-history.json").exists())

        # Replay the transition from ON so execution proves the selection survived it.
        self.prefs.write_bytes(before)
        result = self.replay([*actions, tap(14.1, "sql-run")], until=16, size=VIEWPORT)
        self.expect_rendered(result, text="wrap-selected", within="result-cell-0-0")
        history = json.loads((self.root / "query-history.json").read_text())
        self.assertEqual([(entry["sql"], entry["success"]) for entry in history], [(selected, True)])

    def test_resize_preserves_caret_and_undo(self):
        sql = "SELECT '" + "ab 界 e\u0301 " * 57 + "';"
        initial = draft(sql)
        changed = [*initial, {"t": 6.1, "type": "resize", "dw": 310, "dh": 0, "dur": .5},
                   type_text(7.5, "x")]
        narrow = self.replay(initial, until=6, size=VIEWPORT)
        wide = self.replay(changed, until=8.25, size=VIEWPORT)
        wide_rows = self.expect_draft(wide, sql + "x")
        self.assertLess(wide_rows, self.expect_draft(narrow, sql))
        undo = self.replay([*changed, key(8.4, "z", cmd=True)], until=9.3, size=VIEWPORT)
        self.assertEqual(self.expect_draft(undo, sql), wide_rows)
        self.assertFalse(visible(undo, key="result-workspace"))

    def test_down_moves_to_next_wrapped_visual_row_without_editing_sql(self):
        first_line = "SELECT '" + "abcdefghij" * 45 + "';"
        sql = first_line + "\nSELECT 'tail';"
        initial = draft(sql)
        before = self.replay(initial, until=6, size=VIEWPORT)
        self.assertGreater(self.expect_draft(before, sql), 2)
        database_before = self.db.read_bytes()

        moved = self.replay([
            *initial,
            key(6.1, "Home", cmd=True),
            key(6.7, "Down"),
        ], until=7.5, size=VIEWPORT)

        field = sql_textbox(moved)
        self.assertEqual(field.get("text"), sql)
        caret = field.get("selection")
        self.assertIsNotNone(caret)
        self.assertEqual(caret[0], caret[1])
        self.assertGreater(caret[0], 0, "Down should advance to the next visual row")
        self.assertLess(caret[0], len(first_line.encode("utf-8")),
                        "Down should remain inside the first logical line")
        self.assertFalse((self.root / "query-history.json").exists())
        self.assertEqual(self.db.read_bytes(), database_before)

    def test_horizontal_scroll_recovers_to_end_after_wrap_toggle(self):
        sql = "SELECT '" + "0123456789" * 160 + "';"
        end = key(5.2, "End", cmd=True)
        off = {"ui": {"themeMode": THEME, "language": "en"}, "editorSoftWrap": False}

        self.prefs.write_text(json.dumps(off))
        initial = draft(sql)
        before = self.replay(
            [*initial, end],
            until=6.5,
            size=VIEWPORT,
            snap=self.artifacts / "wrap-horizontal-before-off.png" if self.artifacts else None,
        )
        before_field = sql_textbox(before)
        self.assertEqual(before_field.get("text"), sql)
        before_left = before_field["rect"][0]
        database_before = self.db.read_bytes()
        self.assertLess(before_left, 0.0, "the unwrapped editor should scroll its long line to the end caret")

        self.prefs.write_text(json.dumps(off))
        cycle = [
            *initial, end, *open_soft_wrap_settings(7.0),
            tap(8.8, SWITCH), tap(9.7, "settings-back"),
            *open_soft_wrap_settings(10.4),
            tap(12.2, SWITCH), tap(13.1, "settings-back"),
        ]
        cycled = self.replay(
            cycle,
            until=14.2,
            size=VIEWPORT,
            snap=self.artifacts / "wrap-horizontal-after-off.png" if self.artifacts else None,
        )
        cycled_field = sql_textbox(cycled)
        self.assertEqual(cycled_field.get("text"), sql)
        self.assertAlmostEqual(cycled_field["rect"][0], before_left, delta=2.0,
                               msg="turning wrap off should restore the prior horizontal scroll offset")
        self.assertEqual(json.loads(self.prefs.read_bytes())["editorSoftWrap"], False)
        self.assertEqual(self.db.read_bytes(), database_before)
        self.assertFalse((self.root / "query-history.json").exists())

    def test_snippet_placeholder_traversal_in_both_wrap_modes(self):
        expanded = "SELECT *\nFROM table_name\nWHERE condition;"
        opened = [*draft("sel*"), key(5.6, "Tab")]
        edited = [*opened, type_text(6.4, "orders"), key(7.1, "Tab"),
                  type_text(7.7, "1=1"), {**key(8.2, "Tab"), "shift": True},
                  type_text(8.8, "customers")]
        for wrap in (True, False):
            self.prefs.write_text(json.dumps({
                "ui": {"themeMode": THEME, "language": "en"}, "editorSoftWrap": wrap,
            }))
            self.expect_draft(self.replay(opened, until=6.2, size=VIEWPORT), expanded)
            self.expect_draft(self.replay(edited, until=10, size=VIEWPORT),
                              "SELECT *\nFROM customers\nWHERE 1=1;")
            undo = self.replay([*opened, key(6.6, "z", cmd=True)], until=7.3, size=VIEWPORT)
            self.expect_draft(undo, "sel*")
            self.assertFalse((self.root / "query-history.json").exists())

    def test_narrow_toolbar_scroll_keeps_find_action_reachable(self):
        profiles = json.loads(self.store.read_text(encoding="utf-8"))
        profiles["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        sql = "SELECT " + ", ".join(f"value_{index}" for index in range(90))
        database_before = self.db.read_bytes()
        actions = draft(sql)

        initial = self.replay(actions, until=6, size="760x640")
        toolbar = next(node for node in initial["elements"]
                       if node.get("key") == "query-toolbar-scroll" and not node.get("exiting"))
        run = next(node for node in initial["elements"]
                   if node.get("key") == "sql-run" and not node.get("exiting"))
        find = next(node for node in initial["elements"]
                    if node.get("key") == "sql-find-open" and not node.get("exiting"))
        toolbar_right = toolbar["rect"][0] + toolbar["rect"][2]
        self.assertEqual(self.editor_element(initial, "input")["text"], sql)
        self.assertLessEqual(run["rect"][0] + run["rect"][2], toolbar_right + .5)

        reachable = initial
        if find["rect"][0] + find["rect"][2] > toolbar_right + .5:
            reachable = self.replay([
                *actions, {"t": 6.2, "type": "wheel", "key": "query-toolbar-scroll", "dx": -1200},
            ], until=7.2, size="760x640")
            toolbar = next(node for node in reachable["elements"]
                           if node.get("key") == "query-toolbar-scroll" and not node.get("exiting"))
            find = next(node for node in reachable["elements"]
                        if node.get("key") == "sql-find-open" and not node.get("exiting"))
            toolbar_right = toolbar["rect"][0] + toolbar["rect"][2]

        self.assertLessEqual(find["rect"][0] + find["rect"][2], toolbar_right + .5,
                             "scrolling the narrow toolbar must reveal Find without clipping")
        self.assertEqual(self.editor_element(reachable, "input")["text"], sql)
        self.assertFalse(visible(reachable, key="result-workspace"))
        self.assertFalse((self.root / "query-history.json").exists())
        self.assertEqual(self.db.read_bytes(), database_before)


def main():
    global THEME
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", nargs="?", type=Path)
    parser.add_argument("--theme", choices=["light", "dark"], default="light")
    parser.add_argument("--artifacts", type=Path)
    parser.add_argument("--list-tests", action="store_true")
    args = parser.parse_args()
    cases = [name for name in SoftWrapJourney.__dict__ if name.startswith("test_")]
    if args.list_tests:
        print("\n".join(cases))
        return 0
    if not args.binary:
        parser.error("requires the stock Native executable")
    THEME = args.theme
    native.BINARY = args.binary.resolve(strict=True)
    native.ARTIFACTS = None
    if args.artifacts:
        native.ARTIFACTS = args.artifacts.resolve()
        native.ARTIFACTS.mkdir(parents=True, exist_ok=True)
    result = unittest.TextTestRunner(verbosity=2).run(unittest.TestSuite(SoftWrapJourney(case) for case in cases))
    return int(not result.wasSuccessful())


if __name__ == "__main__":
    raise SystemExit(main())
