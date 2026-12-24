#!/usr/bin/env python3
"""R68: exercise the real Settings → AI profile editor in the headless Native app."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import unittest

from offline import key
import run as native
from scenarios import tap, visible

THEME_MODE = os.environ.get("DATAZEN_NATIVE_THEME", "light")
if THEME_MODE not in ("light", "dark"):
    raise ValueError("DATAZEN_NATIVE_THEME must be light or dark")


NAME = "ai-profile-form-name"
API_KEY = "ai-profile-form-api-key"
ENDPOINT = "ai-profile-form-endpoint"
MODEL = "ai-profile-form-model"
SAVE = "ai-profile-save"
CANCEL = "ai-profile-cancel"
DIALOG = "model-profile-dialog"


class ModelProfileDialogJourney(native.NativeJourneys):
    def test_r68_settings_ai_profile_dialog(self):
        self.write_theme(THEME_MODE)
        encrypted = self.root / "ai" / "profiles.enc"
        original_ciphertext = encrypted.read_bytes() if encrypted.exists() else None
        metrics = {"theme": THEME_MODE, "viewports": []}

        def route(size, *, wheel=False, open_dialog=True):
            actions = [tap(.5, "rail-settings"), tap(1.3, "settings-nav-ai")]
            if wheel:
                actions.append({"t": 1.8, "type": "wheel", "key": "settings-content", "dy": -1500})
            if open_dialog:
                actions.append(tap(2.5, "add-ai-model-button"))
            return actions

        for size, wheel in (("960x640", True), ("640x640", True)):
            width, height = (int(part) for part in size.split("x"))
            opened = self.replay(
                route(size, wheel=wheel), until=3.5, size=size, theme=THEME_MODE
            )
            dialog = self.node(opened, DIALOG)
            form = self.node(opened, "ai-profile-form")
            close = self.node(opened, "model-profile-dialog-close")
            self.assert_dialog_bounds(dialog["rect"], width, height)
            self.assertTrue(close["focused"], "dialog initially focuses its close button")
            self.assertTrue(visible(opened, key="ai-profile-form-name"))
            self.assertTrue(visible(opened, key="ai-profile-form-tab-basic"))
            self.assertTrue(visible(opened, key="ai-profile-form-tab-safety"))
            metrics["viewports"].append({
                "size": size,
                "dialog": dialog["rect"],
                "form": form["rect"],
                "close": close["rect"],
                "cancel": self.node(opened, CANCEL)["rect"],
                "save": self.node(opened, SAVE)["rect"],
                "fields": {
                    field: self.node(opened, field)["rect"]
                    for field in (NAME, API_KEY, ENDPOINT, MODEL)
                },
            })

            backwards = self.replay([
                *route(size, wheel=wheel),
                {**key(3.0, "Tab"), "shift": True},
            ], until=3.5, size=size, theme=THEME_MODE)
            self.assert_focused(backwards, SAVE)
            forwards = self.replay([
                *route(size, wheel=wheel),
                {**key(3.0, "Tab"), "shift": True},
                key(3.2, "Tab"),
            ], until=3.7, size=size, theme=THEME_MODE)
            self.assert_focused(forwards, "model-profile-dialog-close")

            draft_actions = route(size, wheel=wheel)
            draft_actions.extend([
                {"t": 2.8, "type": "tap", "key": NAME},
                {"t": 2.9, "type": "paste", "text": "R68 discarded draft"},
                key(3.1, "Escape"),
            ])
            cancelled = self.replay(
                draft_actions, until=3.8, size=size, theme=THEME_MODE
            )
            self.assertFalse(visible(cancelled, key=DIALOG))
            self.assert_focused(cancelled, "add-ai-model-button")
            self.assertEqual(
                encrypted.read_bytes() if encrypted.exists() else None,
                original_ciphertext,
            )

            form_cancelled = self.replay([
                *route(size, wheel=wheel),
                *self.fill(2.8, NAME, "R68 Cancel button discarded draft"),
                tap(3.2, CANCEL),
            ], until=3.9, size=size, theme=THEME_MODE)
            self.assertFalse(visible(form_cancelled, key=DIALOG))
            self.assert_focused(form_cancelled, "add-ai-model-button")
            self.assertEqual(
                encrypted.read_bytes() if encrypted.exists() else None,
                original_ciphertext,
            )

        risky_add_steps = [
            tap(.5, "rail-settings"),
            tap(1.3, "settings-nav-ai"),
            {"t": 1.8, "type": "wheel", "key": "settings-content", "dy": -1500},
            tap(2.0, "add-ai-model-button"),
            *self.fill(2.8, NAME, "R68 synthetic profile"),
            *self.fill(3.6, API_KEY, "r68-only-synthetic-secret"),
            *self.fill(4.4, ENDPOINT, "https://example.invalid/v1"),
            *self.fill(5.2, MODEL, "r68-fixture-model"),
            tap(6.2, "ai-profile-form-tab-safety"),
            tap(6.8, "ai-profile-form-preset-local_trust"),
            {"t": 7.1, "type": "wheel", "key": "model-profile-dialog-body", "dy": -900},
            tap(7.4, SAVE),
        ]
        risk_escaped = self.replay([
            *risky_add_steps,
            key(8.0, "Escape"),
        ], until=8.5, size="960x640", theme=THEME_MODE)
        self.assertTrue(visible(risk_escaped, key=DIALOG))
        self.assertFalse(visible(risk_escaped, key="ai-profile-high-risk"))
        self.assert_focused(risk_escaped, SAVE)
        self.assertFalse(encrypted.exists(), "high-risk Escape must not persist the profile")

        risk_cancelled = self.replay([
            *risky_add_steps,
            tap(8.0, "ai-profile-high-risk-cancel"),
        ], until=8.5, size="960x640", theme=THEME_MODE)
        self.assertTrue(visible(risk_cancelled, key=DIALOG))
        self.assertFalse(visible(risk_cancelled, key="ai-profile-high-risk"))
        self.assert_focused(risk_cancelled, SAVE)
        self.assertFalse(encrypted.exists(), "high-risk cancel must not persist the profile")

        saved = self.replay([
            tap(.5, "rail-settings"),
            tap(1.3, "settings-nav-ai"),
            {"t": 1.8, "type": "wheel", "key": "settings-content", "dy": -1500},
            tap(2.0, "add-ai-model-button"),
            *self.fill(2.8, NAME, "R68 synthetic profile"),
            *self.fill(3.6, API_KEY, "r68-only-synthetic-secret"),
            *self.fill(4.4, ENDPOINT, "https://example.invalid/v1"),
            *self.fill(5.2, MODEL, "r68-fixture-model"),
            tap(6.2, "ai-profile-form-tab-safety"),
            tap(6.8, "ai-profile-form-preset-local_trust"),
            {"t": 7.1, "type": "wheel", "key": "model-profile-dialog-body", "dy": -900},
            tap(7.4, SAVE),
            tap(8.0, "ai-profile-high-risk-cancel"),
            {"t": 8.3, "type": "wheel", "key": "model-profile-dialog-body", "dy": 900},
            tap(8.6, "ai-profile-form-preset-cloud_strict"),
            {"t": 8.9, "type": "wheel", "key": "model-profile-dialog-body", "dy": -900},
            tap(9.2, SAVE),
        ], until=10.5, size="960x640", theme=THEME_MODE)
        self.assertFalse(visible(saved, key=DIALOG))
        self.assertTrue(visible(saved, key="ai-models-list"))
        self.assertTrue(visible(saved, text="R68 synthetic profile", within="ai-models-list"))
        self.assertTrue(encrypted.is_file())
        ciphertext = encrypted.read_bytes()
        self.assertNotIn(b"r68-only-synthetic-secret", ciphertext)
        self.assertNotIn(b"R68 synthetic profile", ciphertext)

        after_restart = self.replay([
            tap(.5, "rail-settings"), tap(1.3, "settings-nav-ai"),
            {"t": 1.8, "type": "wheel", "key": "settings-content", "dy": -1500},
        ], until=3.1, size="960x640", theme=THEME_MODE)
        self.assertTrue(visible(after_restart, text="R68 synthetic profile", within="ai-models-list"))
        edit_key = next(
            node["key"] for node in after_restart["elements"]
            if node.get("key", "").startswith("model-profile-item-")
            and node.get("key", "").endswith("-edit")
        )
        before_edit = encrypted.read_bytes()
        edit_cancelled = self.replay([
            tap(.5, "rail-settings"),
            tap(1.3, "settings-nav-ai"),
            {"t": 1.8, "type": "wheel", "key": "settings-content", "dy": -1500},
            tap(2.2, edit_key),
            *self.fill(2.8, NAME, "R68 edit discarded"),
            key(3.7, "Escape"),
        ], until=4.2, size="960x640", theme=THEME_MODE)
        self.assertFalse(visible(edit_cancelled, key=DIALOG))
        self.assertTrue(visible(edit_cancelled, text="R68 synthetic profile", within="ai-models-list"))
        self.assertEqual(encrypted.read_bytes(), before_edit)

        edited = self.replay([
            tap(.5, "rail-settings"),
            tap(1.3, "settings-nav-ai"),
            {"t": 1.8, "type": "wheel", "key": "settings-content", "dy": -1500},
            tap(2.2, edit_key),
            *self.fill(2.8, NAME, "R68 synthetic profile edited"),
            tap(3.8, SAVE),
        ], until=4.7, size="960x640", theme=THEME_MODE)
        self.assertFalse(visible(edited, key=DIALOG))
        self.assertTrue(visible(
            edited, text="R68 synthetic profile edited", within="ai-models-list"
        ))
        edited_ciphertext = encrypted.read_bytes()
        self.assertNotIn(b"r68-only-synthetic-secret", edited_ciphertext)
        self.assertNotIn(b"R68 synthetic profile edited", edited_ciphertext)

        edit_after_restart = self.replay([
            tap(.5, "rail-settings"), tap(1.3, "settings-nav-ai"),
            {"t": 1.8, "type": "wheel", "key": "settings-content", "dy": -1500},
        ], until=3.1, size="960x640", theme=THEME_MODE)
        self.assertTrue(visible(
            edit_after_restart, text="R68 synthetic profile edited", within="ai-models-list"
        ))
        edited_profile_edit_key = next(
            node["key"] for node in edit_after_restart["elements"]
            if node.get("key", "").startswith("model-profile-item-")
            and node.get("key", "").endswith("-edit")
        )
        before_risk_confirm = encrypted.read_bytes()
        narrow_risk_steps = [
            *route("640x640", wheel=True, open_dialog=False),
            tap(2.5, edited_profile_edit_key),
            tap(3.2, "ai-profile-form-tab-safety"),
            tap(3.7, "ai-profile-form-preset-local_trust"),
            {"t": 4.0, "type": "wheel", "key": "model-profile-dialog-body", "dy": -900},
            tap(4.4, SAVE),
        ]
        narrow_risk = self.replay(
            narrow_risk_steps, until=5.0, size="640x640", theme=THEME_MODE
        )
        self.assertTrue(visible(narrow_risk, key=DIALOG))
        self.assertTrue(visible(narrow_risk, key="ai-profile-high-risk"))
        self.assertEqual(encrypted.read_bytes(), before_risk_confirm)
        risk_layout = {
            key: self.node(narrow_risk, key)["rect"]
            for key in (
                "ai-profile-high-risk",
                "ai-profile-high-risk-warning",
                "ai-profile-high-risk-message",
                "ai-profile-high-risk-cancel",
                "ai-profile-confirm-risk",
            )
        }
        self.assert_risk_dialog_bounds(risk_layout, 640, 640)
        confirmed = self.replay([
            *narrow_risk_steps,
            tap(5.2, "ai-profile-confirm-risk"),
        ], until=6.2, size="640x640", theme=THEME_MODE)
        self.assertFalse(visible(confirmed, key=DIALOG))
        self.assert_focused(confirmed, edited_profile_edit_key)
        self.assertTrue(visible(
            confirmed, text="Local Trust", within="ai-models-list"
        ))
        risk_confirmed_ciphertext = encrypted.read_bytes()
        self.assertNotEqual(risk_confirmed_ciphertext, before_risk_confirm)
        self.assertNotIn(b"r68-only-synthetic-secret", risk_confirmed_ciphertext)
        self.assertNotIn(b"R68 synthetic profile edited", risk_confirmed_ciphertext)

        confirmed_after_restart = self.replay([
            tap(.5, "rail-settings"), tap(1.3, "settings-nav-ai"),
            {"t": 1.8, "type": "wheel", "key": "settings-content", "dy": -1500},
        ], until=3.1, size="960x640", theme=THEME_MODE)
        self.assertTrue(visible(
            confirmed_after_restart, text="Local Trust", within="ai-models-list"
        ))

        metrics["savedProfile"] = "R68 synthetic profile edited"
        metrics["encryptedFileSHA256"] = hashlib.sha256(encrypted.read_bytes()).hexdigest()
        metrics["restartReadback"] = True
        metrics["editSave"] = True
        metrics["formCancelNoWrite"] = True
        metrics["riskEscapeNoWriteAndFocusReturn"] = True
        metrics["narrowRiskConfirm"] = True
        metrics["riskDialogLayout"] = risk_layout
        metrics["riskConfirmFocusReturn"] = True
        if self.artifacts:
            path = self.artifacts / "r68-native-profile-metrics.json"
            path.write_text(json.dumps(metrics, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

    def write_theme(self, theme):
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": theme}}),
            encoding="utf-8",
        )

    @staticmethod
    def node(tree, key):
        return next(
            node for node in tree["elements"]
            if node.get("key") == key and not node.get("exiting")
        )

    def assert_dialog_bounds(self, rect, width, height):
        x, y, dialog_width, dialog_height = rect
        self.assertEqual(dialog_width, 576.0)
        self.assertGreaterEqual(x, 0.0)
        self.assertGreaterEqual(y, 0.0)
        self.assertLessEqual(x + dialog_width, width)
        self.assertLessEqual(y + dialog_height, height)
        self.assertAlmostEqual(x + dialog_width / 2.0, width / 2.0, delta=1.0)
        self.assertAlmostEqual(y + dialog_height / 2.0, height / 2.0, delta=1.0)

    def assert_risk_dialog_bounds(self, layout, width, height):
        x, y, dialog_width, dialog_height = layout["ai-profile-high-risk"]
        self.assertEqual(dialog_width, 448.0)
        self.assertGreaterEqual(x, 0.0)
        self.assertGreaterEqual(y, 0.0)
        self.assertLessEqual(x + dialog_width, width)
        self.assertLessEqual(y + dialog_height, height)
        self.assertAlmostEqual(x + dialog_width / 2.0, width / 2.0, delta=1.0)
        self.assertAlmostEqual(y + dialog_height / 2.0, height / 2.0, delta=1.0)
        warning = layout["ai-profile-high-risk-warning"]
        message = layout["ai-profile-high-risk-message"]
        self.assertGreaterEqual(warning[0], x)
        self.assertGreaterEqual(warning[1], y)
        self.assertLessEqual(warning[0] + warning[2], x + dialog_width)
        self.assertLessEqual(warning[1] + warning[3], y + dialog_height)
        self.assertGreaterEqual(message[0], warning[0])
        self.assertGreaterEqual(message[1], warning[1])
        self.assertLessEqual(message[0] + message[2], warning[0] + warning[2])
        self.assertLessEqual(message[1] + message[3], warning[1] + warning[3])
        self.assertGreater(message[3], 20.0, "the warning text should wrap instead of overflowing")
        cancel = layout["ai-profile-high-risk-cancel"]
        confirm = layout["ai-profile-confirm-risk"]
        for button in (cancel, confirm):
            self.assertGreaterEqual(button[0], x)
            self.assertGreaterEqual(button[1], y)
            self.assertLessEqual(button[0] + button[2], x + dialog_width)
            self.assertLessEqual(button[1] + button[3], y + dialog_height)
        self.assertLess(cancel[0] + cancel[2], confirm[0])

    def assert_focused(self, tree, key):
        self.assertTrue(any(
            node.get("focused") and not node.get("exiting") and node.get("key") == key
            for node in tree["elements"]
        ), key)

    @staticmethod
    def fill(at, field, value):
        return [
            tap(at, field),
            key(at + .1, "a", cmd=True),
            {"t": at + .2, "type": "paste", "text": value},
        ]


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
    suite = unittest.TestSuite([
        ModelProfileDialogJourney("test_r68_settings_ai_profile_dialog")
    ])
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    if args.status_json:
        args.status_json.write_text(json.dumps({
            "run": result.testsRun,
            "passed": result.testsRun - len(result.failures) - len(result.errors),
            "failed": len(result.failures) + len(result.errors),
        }) + "\n", encoding="utf-8")
    return 0 if result.wasSuccessful() else 1


if __name__ == "__main__":
    raise SystemExit(main())
