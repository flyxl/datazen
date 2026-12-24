#!/usr/bin/env python3
"""R70: exercise the global AI egress confirmation in the Native app."""

import hashlib
import json
import argparse
import os
from pathlib import Path
import unittest

import run as native
from offline import key
from scenarios import tap, visible

THEME_MODE = os.environ.get("DATAZEN_NATIVE_THEME", "light")
if THEME_MODE not in ("light", "dark"):
    raise ValueError("DATAZEN_NATIVE_THEME must be light or dark")


TOGGLE = "settings-native-ai-egress-switch"
DIALOG = "confirm-dialog"
CANCEL = "confirm-dialog-cancel"
CONFIRM = "confirm-dialog-ok"


class AiEgressSettingsJourney(native.NativeJourneys):
    def test_r70_native_ai_egress_confirmation(self):
        settings = self.root / "settings.json"
        settings.write_text(json.dumps({
            "ui": {"language": "en", "themeMode": THEME_MODE},
            "aiStrictEgress": True,
            "r70Fixture": {"keep": [17, "native"]},
        }), encoding="utf-8")
        original = settings.read_bytes()
        metrics = {"theme": THEME_MODE, "viewports": []}

        def route(*, size="960x640", scroll=True):
            steps = [tap(.5, "rail-settings"), tap(1.3, "settings-nav-ai")]
            if scroll:
                steps.append({"t": 1.8, "type": "wheel", "key": "settings-content", "dy": -1600})
            return steps

        def opened(*, size="960x640", scroll=True):
            return [*route(size=size, scroll=scroll), tap(2.7, TOGGLE)]

        baseline = self.replay(route(), until=3.0, size="960x640", theme=THEME_MODE)
        self.assertIn("checked", self.accessibility_states(baseline, TOGGLE))
        wide = self.replay(opened(), until=3.5, size="960x640", theme=THEME_MODE)
        self.assertTrue(visible(wide, key=DIALOG), "Native mounts the actual warning dialog")
        self.assertTrue(visible(wide, text="Allow more data to leave this device?", within=DIALOG))
        self.assertTrue(visible(
            wide,
            text="Disabling strict egress may send query result rows, file contents, and tool outputs to your configured AI provider. Only turn this off if you accept that data may leave your machine.",
            within=DIALOG,
        ))
        self.assert_focused(wide, "confirm-dialog-close")
        wide_layout = self.layout(wide, 960, 640)
        metrics["viewports"].append(wide_layout)

        tabbed = self.replay([*opened(), key(3.0, "Tab")], until=3.4,
                             size="960x640", theme=THEME_MODE)
        self.assert_focused(tabbed, CANCEL)
        wrapped_back = self.replay([
            *opened(), key(3.0, "Tab"), {**key(3.2, "Tab"), "shift": True},
            {**key(3.4, "Tab"), "shift": True},
        ], until=3.8, size="960x640", theme=THEME_MODE)
        self.assert_focused(wrapped_back, CONFIRM)
        wrapped_forward = self.replay([
            *opened(), key(3.0, "Tab"), {**key(3.2, "Tab"), "shift": True},
            {**key(3.4, "Tab"), "shift": True}, key(3.6, "Tab"),
        ], until=4.0, size="960x640", theme=THEME_MODE)
        self.assert_focused(wrapped_forward, "confirm-dialog-close")
        keyboard = self.replay([
            *opened(), key(3.0, "Escape"),
        ], until=3.8, size="960x640", theme=THEME_MODE)
        self.assertFalse(visible(keyboard, key=DIALOG))
        self.assert_focused(keyboard, TOGGLE)
        self.assertEqual(settings.read_bytes(), original, "Escape must not persist the relaxed policy")
        metrics["escapeNoWriteAndFocusReturn"] = True

        narrow = self.replay(
            opened(size="640x640"), until=3.5, size="640x640", theme=THEME_MODE
        )
        narrow_layout = self.layout(narrow, 640, 640)
        metrics["viewports"].append(narrow_layout)
        cancelled = self.replay([
            *opened(size="640x640"),
            tap(3.0, CANCEL),
        ], until=3.8, size="640x640", theme=THEME_MODE)
        self.assertFalse(visible(cancelled, key=DIALOG))
        self.assert_focused(cancelled, TOGGLE)
        self.assertEqual(settings.read_bytes(), original, "Cancel must not persist the relaxed policy")
        metrics["cancelNoWriteAndFocusReturn"] = True

        confirmed = self.replay([
            *opened(),
            tap(3.0, CONFIRM),
        ], until=4.0, size="960x640", theme=THEME_MODE)
        self.assertFalse(visible(confirmed, key=DIALOG))
        self.assert_focused(confirmed, TOGGLE)
        saved = json.loads(settings.read_text(encoding="utf-8"))
        self.assertIs(saved.get("aiStrictEgress"), False)
        self.assertEqual(saved.get("r70Fixture"), {"keep": [17, "native"]})
        self.assertIn("unchecked", self.accessibility_states(confirmed, TOGGLE))

        restarted = self.replay(route(), until=3.0, size="960x640", theme=THEME_MODE)
        self.assertIn("unchecked", self.accessibility_states(restarted, TOGGLE))
        self.assertIs(
            json.loads(settings.read_text(encoding="utf-8")).get("aiStrictEgress"),
            False,
        )
        metrics["confirmPersistedAndRestartReadback"] = True
        metrics["settingsSHA256"] = hashlib.sha256(settings.read_bytes()).hexdigest()
        if self.artifacts:
            (self.artifacts / "r70-native-ai-egress-metrics.json").write_text(
                json.dumps(metrics, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
            )

    @staticmethod
    def node(tree, key):
        return next(
            node for node in tree["elements"]
            if node.get("key") == key and not node.get("exiting")
        )

    def layout(self, tree, width, height):
        dialog = self.node(tree, DIALOG)["rect"]
        cancel = self.node(tree, CANCEL)["rect"]
        confirm = self.node(tree, CONFIRM)["rect"]
        message = self.node(tree, "confirm-dialog-message")["rect"]
        x, y, dialog_width, dialog_height = dialog
        for rect in (message, cancel, confirm):
            self.assertGreaterEqual(rect[0], x)
            self.assertGreaterEqual(rect[1], y)
            self.assertLessEqual(rect[0] + rect[2], x + dialog_width)
            self.assertLessEqual(rect[1] + rect[3], y + dialog_height)
        self.assertGreaterEqual(x, 0.0)
        self.assertGreaterEqual(y, 0.0)
        self.assertLessEqual(x + dialog_width, width)
        self.assertLessEqual(y + dialog_height, height)
        self.assertLess(cancel[0], confirm[0], "Cancel precedes Confirm in the footer")
        return {
            "viewport": [width, height],
            "dialog": dialog,
            "message": message,
            "cancel": cancel,
            "confirm": confirm,
        }

    def assert_focused(self, tree, key):
        self.assertTrue(any(
            node.get("focused") and not node.get("exiting") and node.get("key") == key
            for node in tree["elements"]
        ), key)

    def accessibility_states(self, tree, key):
        def find(node):
            if isinstance(node, dict):
                if node.get("key") == key:
                    return node.get("states", [])
                for child in node.values():
                    result = find(child)
                    if result is not None:
                        return result
            elif isinstance(node, list):
                for child in node:
                    result = find(child)
                    if result is not None:
                        return result
            return None

        states = find(tree["accessibility"])
        self.assertIsNotNone(states, f"accessibility node is missing: {key}")
        return states


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--artifacts", type=Path)
    parser.add_argument("--status-json", type=Path)
    args = parser.parse_args()
    native.BINARY = args.binary.resolve(strict=True)
    native.ARTIFACTS = args.artifacts.resolve() if args.artifacts else None
    if native.ARTIFACTS:
        native.ARTIFACTS.mkdir(parents=True, exist_ok=True)
    result = unittest.TextTestRunner(verbosity=2).run(unittest.TestSuite([
        AiEgressSettingsJourney("test_r70_native_ai_egress_confirmation")
    ]))
    if args.status_json:
        args.status_json.write_text(json.dumps({
            "run": result.testsRun,
            "passed": result.testsRun - len(result.failures) - len(result.errors),
            "failed": len(result.failures) + len(result.errors),
        }) + "\n", encoding="utf-8")
    return 0 if result.wasSuccessful() else 1


if __name__ == "__main__":
    raise SystemExit(main())
