#!/usr/bin/env python3
"""Exercise the real Native Editor font-family selector in either theme."""
import argparse
import json
import os
from pathlib import Path
import unittest

import run as native
from offline import SETTINGS, key
from scenarios import tap, visible


TRIGGER = "settings-editor-font-family-trigger"
MENU = "settings-editor-font-family-content"
BUNDLED = "Bundled monospace (IBM Plex Mono)"
SYSTEM = "System monospace (bundled fallback)"
THEME = "light"


class EditorFontFamilyJourney(native.NativeJourneys):
    def test_font_family_cancel_preserves_unknown_then_explicit_choice_survives_restart(self):
        prefs = self.root / "settings.json"
        initial = {
            "ui": {"themeMode": THEME, "language": "en"},
            "editorFontFamily": "Example Custom, monospace",
            "editorFontSize": 17,
            "unrelated": {"keep": ["sentinel"]},
        }
        prefs.write_text(json.dumps(initial, indent=2), encoding="utf-8")
        original = prefs.read_bytes()
        route = [SETTINGS, tap(1.4, "settings-nav-editor")]
        opened = self.replay([*route, tap(2.4, TRIGGER)], until=3.1, size="960x640")

        # An unrecognized React font remains opaque until an explicit choice.
        self.expect_rendered(opened, text=BUNDLED, within=TRIGGER)
        self.assertEqual(prefs.read_bytes(), original)
        self.expect_rendered(opened, key=MENU)
        self.expect_rendered(opened, text=SYSTEM, within="option1")

        canceled = self.replay(
            [*route, tap(2.4, TRIGGER), key(3.1, "Escape")], until=3.9, size="960x640"
        )
        self.assertFalse(visible(canceled, key=MENU))
        self.expect_rendered(canceled, text=BUNDLED, within=TRIGGER)
        self.assertTrue(
            any(
                element.get("key") == TRIGGER and element.get("focused") and not element.get("exiting")
                for element in canceled["elements"]
            )
        )
        self.assertEqual(prefs.read_bytes(), original)

        chosen = self.replay(
            [*route, tap(2.4, TRIGGER), tap(3.2, "option1")], until=4.1, size="960x640"
        )
        self.expect_rendered(chosen, text=SYSTEM, within=TRIGGER)
        expected = {**initial, "editorFontFamily": "monospace"}
        self.assertEqual(json.loads(prefs.read_bytes()), expected)

        restarted = self.replay(route, until=2.2, size="960x640")
        self.expect_rendered(restarted, text=SYSTEM, within=TRIGGER)
        self.assertEqual(json.loads(prefs.read_bytes()), expected)
        self.assertFalse(self.db.exists(), "changing editor font must not create a database")


def main():
    global THEME
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", nargs="?", type=Path)
    parser.add_argument("--theme", choices=["light", "dark"], default="light")
    parser.add_argument("--artifacts", type=Path)
    parser.add_argument("--list-tests", action="store_true")
    args = parser.parse_args()
    if args.list_tests:
        print(
            "test_font_family_cancel_preserves_unknown_then_explicit_choice_survives_restart"
        )
        return 0
    if not args.binary:
        parser.error("a Native executable is required")
    THEME = args.theme
    os.environ["DATAZEN_NATIVE_THEME"] = args.theme
    native.BINARY = args.binary.resolve(strict=True)
    native.ARTIFACTS = None
    if args.artifacts:
        native.ARTIFACTS = args.artifacts.resolve()
        native.ARTIFACTS.mkdir(parents=True, exist_ok=True)
    case = EditorFontFamilyJourney(
        "test_font_family_cancel_preserves_unknown_then_explicit_choice_survives_restart"
    )
    return int(
        not unittest.TextTestRunner(verbosity=2)
        .run(unittest.TestSuite([case]))
        .wasSuccessful()
    )


if __name__ == "__main__":
    raise SystemExit(main())
