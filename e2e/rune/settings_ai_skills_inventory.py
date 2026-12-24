#!/usr/bin/env python3
"""SET.ai: exercise Native Skills persistence with isolated local fixtures."""

import argparse
import json
import os
from pathlib import Path
import unittest

import run as native
from scenarios import tap, visible

THEME_MODE = os.environ.get("DATAZEN_NATIVE_THEME", "light")
if THEME_MODE not in ("light", "dark"):
    raise ValueError("DATAZEN_NATIVE_THEME must be light or dark")


class SkillsInventoryJourney(native.NativeJourneys):
    def test_set_ai_skills_settings(self):
        # The real Rune host resolves the default user root from HOME. Point it
        # at this journey's disposable directory, never the developer account.
        self.env["HOME"] = str(self.root)
        self.root.mkdir(parents=True, exist_ok=True)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME_MODE}}),
            encoding="utf-8",
        )
        user_root = self.root / ".agents" / "skills"
        custom_root = self.root / "custom-skills"
        user_skill = user_root / "fixture-user"
        custom_skill = custom_root / "fixture-custom"
        user_skill.mkdir(parents=True)
        custom_skill.mkdir(parents=True)
        (user_skill / "SKILL.md").write_text(
            "---\nname: UserSample\ndescription: Synthetic user summary\n---\n"
            "private user body marker\n",
            encoding="utf-8",
        )
        (custom_skill / "SKILL.md").write_text(
            "---\nname: CustomSample\ndescription: Synthetic custom summary\n---\n"
            "private custom body marker\n",
            encoding="utf-8",
        )
        custom_root = custom_root.resolve(strict=True)
        profile_store = self.root / "ai" / "profiles.enc"
        enabled = "ai-skills-enabled-switch"
        auto_use = "ai-skills-auto-use-switch"
        user_check = "ai-skills-select-user:fixture-user"
        custom_check = "ai-skills-select-custom:fixture-custom"
        route = [
            tap(.5, "rail-settings"),
            tap(1.3, "settings-nav-ai"),
            {"t": 1.8, "type": "wheel", "key": "settings-content", "dy": -500},
        ]

        baseline = self.replay(route, until=2.5, size="960x640", theme=THEME_MODE)
        self.assertTrue(visible(baseline, key="ai-skills-disabled"))
        self.assertFalse(visible(baseline, key="ai-skills-row-user:fixture-user"))
        self.assertFalse(profile_store.exists(), "disabled discovery does not write settings")

        saved = self.replay([
            *route,
            tap(2.7, enabled),
            tap(3.8, user_check),
            tap(4.3, auto_use),
            tap(4.8, "ai-skills-dir-browse"),
            {"t": 5.3, "type": "file-dialog", "path": str(custom_root)},
            tap(5.9, "ai-skills-save-dir"),
        ], until=7.0, size="960x640", theme=THEME_MODE)
        self.assertTrue(visible(saved, key="ai-skills-row-user:fixture-user"))
        self.assertTrue(visible(saved, key="ai-skills-row-custom:fixture-custom"))
        self.assertTrue(visible(saved, text="UserSample"))
        self.assertTrue(visible(saved, text="CustomSample"))
        self.assertNotIn("private user body marker", json.dumps(saved, ensure_ascii=False))
        self.assertNotIn("private custom body marker", json.dumps(saved, ensure_ascii=False))
        self.assertTrue(profile_store.is_file(), "Native Skills settings were persisted")
        encrypted = profile_store.read_bytes()
        for secret in (str(custom_root).encode(), b"UserSample", b"CustomSample"):
            self.assertNotIn(secret, encrypted, "settings are encrypted at rest")

        # A second real Native process reads the encrypted settings and does a
        # fresh inventory from the same isolated user/custom roots.
        restarted = self.replay(route, until=3.5, size="960x640", theme=THEME_MODE)
        self.assertTrue(visible(restarted, key="ai-skills-row-user:fixture-user"))
        self.assertTrue(visible(restarted, key="ai-skills-row-custom:fixture-custom"))
        self.assertIn("checked", self.accessibility_states(restarted, enabled))
        self.assertIn("checked", self.accessibility_states(restarted, auto_use))
        self.assertIn("checked", self.accessibility_states(restarted, user_check))
        self.assertIn("checked", self.accessibility_states(restarted, custom_check))

    @staticmethod
    def accessibility_states(tree, key):
        def walk(node):
            yield node
            for child in node.get("children", ()):
                yield from walk(child)

        matches = [
            node for node in walk(tree["accessibility"])
            if node.get("key") == key
        ]
        if len(matches) != 1:
            raise AssertionError(f"expected one accessibility node for {key}, got {len(matches)}")
        return matches[0].get("states", ())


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
        SkillsInventoryJourney("test_set_ai_skills_settings")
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
