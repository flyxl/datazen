#!/usr/bin/env python3
"""Exercise Native Settings → Editor in a dark, isolated replay."""

import argparse
import json
import os
from pathlib import Path
import unittest

import run as native
from offline import SETTINGS, fill, key
from scenarios import tap, visible


class DarkEditorJourneys(native.NativeJourneys):
    def test_dark_editor_font_and_fk_preferences_fit_change_and_survive_restart(self):
        settings = self.root / "settings.json"
        initial = {
            "editorFontSize": 17,
            "enableFkPrediction": False,
            "ui": {"language": "en", "themeMode": "dark"},
            "keep": {"sentinel": 23},
        }
        settings.write_text(json.dumps(initial), encoding="utf-8")
        route = [SETTINGS, tap(1.4, "settings-nav-editor")]

        for size in ("960x640", "1440x900"):
            screenshot = (
                self.artifacts / f"settings-editor-dark-{size}.png" if self.artifacts else None
            )
            tree = self.replay(route, until=2.3, size=size, snap=screenshot)
            titlebar = [
                node for node in tree["elements"]
                if node.get("key") == "datazen-titlebar" and not node.get("exiting")
            ]
            self.assertEqual([node.get("fill") for node in titlebar], ["#0a0d14ff"])
            self.expect_rendered(tree, key="settings-font-size")
            self.expect_rendered(tree, text="17px", within="settings-font-size-row")
            content = self._settled_rect(tree, "settings-content")
            slider = self._settled_rect(tree, "settings-font-size")
            self.assertGreaterEqual(slider[0], content[0] - 1)
            self.assertLessEqual(slider[0] + slider[2], content[0] + content[2] + 1)
        self.assertEqual(json.loads(settings.read_text(encoding="utf-8")), initial)

        slider = "settings-font-size"
        changed = self.replay(
            [*route, tap(2.4, slider), key(3.1, "End")], until=4.0, size="960x640"
        )
        self.expect_rendered(changed, text="24px", within="settings-font-size-row")
        saved_font = {**initial, "editorFontSize": 24}
        self.assertEqual(json.loads(settings.read_text(encoding="utf-8")), saved_font)
        restarted = self.replay(route, until=2.3, size="960x640")
        self.expect_rendered(restarted, text="24px", within="settings-font-size-row")
        self.assertEqual(json.loads(settings.read_text(encoding="utf-8")), saved_font)

        fk_route = [
            *route,
            {"t": 2.0, "type": "wheel", "key": "settings-content", "dy": -1200},
        ]
        row = "settings-toggle-enableFkPrediction"
        switch = f"{row}-switch"

        def checked(tree, expected):
            self.expect_rendered(tree, key=row)

            def find_states(node):
                if node.get("key") == switch:
                    return node.get("states", [])
                for child in node.get("children", []):
                    found = find_states(child)
                    if found is not None:
                        return found
                return None

            states = find_states(tree["accessibility"])
            self.assertIn("checked" if expected else "unchecked", states or [])

        checked(self.replay(fk_route, until=3.0, size="960x640"), False)
        before_toggle = settings.read_bytes()
        self.assertEqual(json.loads(before_toggle), saved_font)
        enabled = self.replay(
            [*fk_route, tap(3.1, switch)], until=4.0, size="960x640"
        )
        checked(enabled, True)
        saved_fk = {**saved_font, "enableFkPrediction": True}
        self.assertEqual(json.loads(settings.read_text(encoding="utf-8")), saved_fk)
        checked(self.replay(fk_route, until=3.0, size="960x640"), True)
        self.assertEqual(json.loads(settings.read_text(encoding="utf-8")), saved_fk)
        disabled = self.replay(
            [*fk_route, tap(3.1, switch)], until=4.0, size="960x640"
        )
        checked(disabled, False)
        self.assertEqual(json.loads(settings.read_text(encoding="utf-8")), saved_font)
        checked(self.replay(fk_route, until=3.0, size="960x640"), False)
        self.assertEqual(json.loads(settings.read_text(encoding="utf-8")), saved_font)

    def test_dark_editor_snippets_cancel_persist_edit_and_delete_after_restart(self):
        settings = self.root / "settings.json"
        original = {"ui": {"language": "en", "themeMode": "dark"}, "keep": "sentinel"}
        settings.write_text(json.dumps(original), encoding="utf-8")
        before_settings = settings.read_bytes()
        store = self.root / "snippets.json"
        route = [
            SETTINGS,
            tap(1.4, "settings-nav-editor"),
            {"t": 2.05, "type": "wheel", "key": "settings-content", "dy": -1200},
        ]
        add = [*route, tap(2.3, "snippet-add")]
        draft = [
            *add,
            *fill(3.2, "snippet-name-input", "rune_dark_snippet"),
            *fill(4.6, "snippet-sql-input", "SELECT 42;"),
        ]
        pending = self.replay(add, until=3.0)
        self.expect_rendered(pending, key="snippet-edit-dialog")
        canceled = self.replay([*draft, key(5.85, "Escape")], until=6.6)
        self.assertFalse(visible(canceled, key="snippet-edit-dialog"))
        self.assertFalse(store.exists())
        self.assertEqual(settings.read_bytes(), before_settings)

        added = self.replay([*draft, tap(5.85, "snippet-save")], until=6.6)
        self.assertFalse(visible(added, key="snippet-edit-dialog"))
        self.assertIn("SELECT 42;", store.read_text(encoding="utf-8"))
        browse = [
            SETTINGS,
            tap(1.4, "settings-nav-editor"),
            {"t": 2.2, "type": "wheel", "key": "settings-content", "dy": -1200},
        ]
        reopened = self.replay(browse, until=3.0)
        self.expect_rendered(reopened, text="rune_dark_snippet", within="settings-snippets")

        opened = [*browse, tap(3.1, "snippet-delete-0")]
        confirm = self.replay(opened, until=3.9)
        self.expect_rendered(confirm, key="confirm-dialog")
        self.expect_rendered(confirm, text="Delete Snippet", within="confirm-dialog")
        untouched = store.read_bytes()
        canceled_delete = self.replay(
            [*opened, tap(4.1, "confirm-dialog-cancel")], until=4.9
        )
        self.assertFalse(visible(canceled_delete, key="confirm-dialog"))
        self.expect_rendered(canceled_delete, text="rune_dark_snippet", within="settings-snippets")
        self.assertEqual(store.read_bytes(), untouched)

        deleted = self.replay([*opened, tap(4.1, "confirm-dialog-ok")], until=4.9)
        self.assertFalse(visible(deleted, key="confirm-dialog"))
        self.assertFalse(visible(deleted, text="rune_dark_snippet", within="settings-snippets"))
        self.assertEqual(json.loads(store.read_text(encoding="utf-8")), [])
        self.expect_rendered(self.replay(browse, until=3.0), key="settings-snippets-empty")
        self.assertEqual(settings.read_bytes(), before_settings)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--artifacts", type=Path)
    parser.add_argument("--list-tests", action="store_true")
    args = parser.parse_args()
    if args.list_tests:
        print("\n".join(name for name in DarkEditorJourneys.__dict__ if name.startswith("test_")))
        return 0
    native.BINARY = args.binary.resolve(strict=True)
    native.ARTIFACTS = None
    if args.artifacts:
        native.ARTIFACTS = args.artifacts.resolve()
        native.ARTIFACTS.mkdir(parents=True, exist_ok=True)
    os.environ["DATAZEN_NATIVE_THEME"] = "dark"
    cases = [name for name in DarkEditorJourneys.__dict__ if name.startswith("test_")]
    result = unittest.TextTestRunner(verbosity=2).run(
        unittest.TestSuite(DarkEditorJourneys(name) for name in cases)
    )
    return int(not result.wasSuccessful())


if __name__ == "__main__":
    raise SystemExit(main())
