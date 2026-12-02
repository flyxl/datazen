#!/usr/bin/env python3
"""Exercise regular Linux Native Query soft wrap, without Rust test witnesses."""

import argparse
import json
from pathlib import Path
import unittest

import run as native
from offline import key
from scenarios import fixture, query_steps, tap, type_text, visible

SWITCH = "settings-editor-soft-wrap-switch"
WRAPPED = "query-wrap-authored-0"
SELECTION = "query-wrap-selection-0"


def node(tree, ident):
    return next((row for row in tree["elements"] if row.get("key") == ident and row["rect"][3] > 0), None)


def draft(sql):
    return [tap(.6, "conn-open-e2e-sqlite"), tap(3, "conn-toolbar-new-query"),
            tap(4, "sql-editor-scroll"), {"t": 4.5, "type": "paste", "text": sql}]


class SoftWrapJourney(native.NativeJourneys):
    def setUp(self):
        super().setUp()
        fixture(self.store, self.db)
        self.prefs = self.root / "settings.json"
        self.prefs.write_text(json.dumps({"ui": {"themeMode": THEME, "language": "en"},
                                         "unchangedFixture": ["keep"]}))

    def assert_line(self, tree, sql, *, wrap=True):
        line = node(tree, WRAPPED if wrap else "sql-line-0")
        self.assertIsNotNone(line, "expected regular native Query editor")
        actual = line.get("text")
        if actual is None:
            actual = "".join(row.get("text") or "" for row in tree["elements"]
                             if row["path"].startswith(line["path"] + "/"))
        self.assertEqual(actual, sql)
        self.assertFalse(visible(tree, key="result-workspace"))
        return line["rect"]

    def test_default_on_live_off_retains_selection_and_restarts_off(self):
        sql = "SELECT '" + "ab e\u0301 界 " * 65 + "';"
        settings = [tap(.6, "rail-settings"), tap(1.5, "settings-nav-editor")]
        before = self.prefs.read_bytes()
        self.expect_rendered(self.replay(settings, until=3, size="960x720"), key=SWITCH)
        self.assertEqual(self.prefs.read_bytes(), before, "default must not seed settings")

        setup = draft(sql)
        narrow = self.assert_line(self.replay(setup, until=6, size="960x720"), sql)
        self.assertGreater(narrow[3], 25)
        shifts = [{**key(6.4 + i * .045, "Left"), "shift": True} for i in range(105)]
        selected = self.replay([*setup, *shifts], until=12, size="960x720")
        self.assert_line(selected, sql)
        segment = node(selected, SELECTION)
        self.assertIsNotNone(segment)
        chosen = segment.get("text") or ""
        self.assertGreater(len(chosen), 90)
        self.assertTrue(sql.endswith(chosen))

        actions = [*setup, *shifts, tap(12.3, "rail-settings"), tap(13.2, "settings-nav-editor"),
                   tap(14.3, SWITCH), tap(15.5, "settings-back")]
        toggled = self.replay(actions, until=17, size="960x720")
        self.assertLess(self.assert_line(toggled, sql, wrap=False)[3], 22)
        painted = "".join(row.get("text") or "" for row in toggled["elements"]
                          if row.get("key", "").startswith("sql-selected-0-"))
        self.assertEqual(painted, chosen)
        self.assertEqual(json.loads(self.prefs.read_bytes()), {
            **json.loads(before), "editorSoftWrap": False})
        self.assert_line(self.replay(setup, until=6, size="960x720"), sql, wrap=False)
        self.assertFalse((self.root / "query-history.json").exists())

    def test_a_b_a_remount_repaints_first_click_and_vertical_selection(self):
        a = "SELECT '" + "alpha 界 e\u0301 " * 45 + "';"
        b = "SELECT '" + "beta 後 e\u0301 " * 50 + "';"
        first = draft(a)
        tabs = [*first, tap(5.6, "conn-toolbar-new-query"), tap(6.4, "sql-editor-scroll"),
                {"t": 6.9, "type": "paste", "text": b}, tap(8.5, "tab-1")]
        mounted = self.replay(tabs, until=9.6, size="960x720")
        x, y, _, _ = self.assert_line(mounted, a)
        self.assert_line(self.replay(tabs[:-1], until=8.4, size="960x720"), b)
        click = {"t": 9.8, "type": "tap", "x": x + 101, "y": y + 8.5}
        before = self.replay([*first, {**click, "t": 6.8}, {**key(7.4, "Down"), "shift": True}], until=8.3, size="960x720")
        pointer = self.replay([*tabs, click], until=10.7, size="960x720")
        self.assertIsNotNone(node(pointer, "sql-caret"))
        after = self.replay([*tabs, click, {**key(10.4, "Down"), "shift": True}], until=11.3, size="960x720")
        self.assert_line(after, a)
        original, remounted = node(before, SELECTION), node(after, SELECTION)
        self.assertIsNotNone(original)
        self.assertIsNotNone(remounted)
        self.assertEqual(original.get("text"), remounted.get("text"))
        self.assertTrue(remounted.get("text"))

    def test_resize_preserves_caret_and_undo(self):
        sql = "SELECT '" + "ab 界 e\u0301 " * 57 + "';"
        initial = draft(sql)
        changed = [*initial, {"t": 6.1, "type": "resize", "dw": 310, "dh": 0, "dur": .5},
                   type_text(7.5, "x")]
        narrow = self.replay(initial, until=6, size="960x720")
        wide = self.replay(changed, until=8.25, size="960x720")
        self.assertTrue(visible(wide, key="sql-caret"))
        thin_height = self.assert_line(narrow, sql)[3]
        wide_height = self.assert_line(wide, sql + "x")[3]
        self.assertLess(wide_height, thin_height)
        undo = self.replay([*changed, key(8.4, "z", cmd=True)], until=9.3, size="960x720")
        self.assertTrue(visible(undo, key="sql-caret"))
        self.assertAlmostEqual(self.assert_line(undo, sql)[3], wide_height, delta=.5)
        self.assertFalse((self.root / "query-history.json").exists())


    def test_select_snippet_placeholder_traversal_coexists_with_wrap(self):
        start = query_steps("sel*")[:-1]
        tab = lambda at, shift=False: {**key(at, "Tab"), "shift": shift}
        opened = [*start, tab(5.6)]
        edited = [*opened, {"t": 6.4, "type": "type", "text": "orders", "every": .06},
                  tab(7.1)]
        back = [*edited, tab(7.9, shift=True)]
        expected = [("1", "5", "table_name"), ("2", "6", "condition"), ("1", "5", "orders")]
        wrapped = lambda line, _: f"query-wrap-selection-{line}"
        unwrapped = lambda line, span: f"sql-selected-{line}-{span}"

        def check(selection_key, mode):
            for (line, span, text), (actions, end) in zip(expected,
                    [(opened, 6.2), (edited, 7.6), (back, 8.6)]):
                tree = self.replay(actions, until=end)
                self.expect_rendered(tree, key=mode)
                self.expect_rendered(tree, key=selection_key(line, span), text=text)
            undo = self.replay([*opened, key(6.6, "z", cmd=True)], until=7.3)
            self.expect_rendered(undo, text="sel*")
            self.assertFalse((self.root / "query-history.json").exists())

        # On the same package, require actual wrap marks (not accept fallback)
        # and ordinary exact selection marks when the user preference is off.
        check(wrapped, WRAPPED)
        configured = json.loads(self.prefs.read_bytes())
        self.prefs.write_text(json.dumps({**configured, "editorSoftWrap": False}))
        check(unwrapped, "sql-line-0")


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
        parser.error("requires the packaged Linux Native executable")
    THEME = args.theme
    native.BINARY = args.binary.resolve(strict=True)
    if args.artifacts:
        native.ARTIFACTS = args.artifacts.resolve()
        native.ARTIFACTS.mkdir(parents=True, exist_ok=True)
    result = unittest.TextTestRunner(verbosity=2).run(unittest.TestSuite(SoftWrapJourney(case) for case in cases))
    return int(not result.wasSuccessful())


if __name__ == "__main__":
    raise SystemExit(main())
