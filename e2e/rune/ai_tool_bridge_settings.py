#!/usr/bin/env python3
"""SET.ai: real mounted allowlist settings (no model or tool invocation)."""

import argparse
import json
from pathlib import Path
import unittest

import run as native
from ai_memory_settings import MemorySettingsJourney
from scenarios import tap


class AiToolBridgeJourney(native.NativeJourneys):
    def seed_plugin(self, identifier, name, *, enabled, tools):
        package = self.root / "wapps" / identifier
        package.mkdir(parents=True)
        manifest = {
            "id": identifier,
            "name": name,
            "version": "1.0.0",
            "apiVersion": 2,
            "contributes": {},
            "permissions": ["command:invoke"],
        }
        if tools:
            manifest["ai"] = {"tools": [{
                "name": "read_marker",
                "readOnly": True,
                "command": "query",
                "connection": "unused-fixture-connection",
                "inputSchema": {"type": "object"},
                "input": {"sql": "SELECT 1"},
            }]}
        (package / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")
        if enabled:
            (package / ".enabled").write_bytes(b"1\n")

    def test_mounted_bridge_allowlists_survive_restart(self):
        self.env["HOME"] = str(self.root)
        settings = self.root / "settings.json"
        original = {
            "ui": {"language": "en", "themeMode": "light"},
            "aiPluginToolIds": ["retained-unknown-plugin"],
            "aiWorkflowToolIds": ["retained-unknown-workflow"],
            "future": {"opaque": ["preserve", 3]},
        }
        settings.write_text(json.dumps(original), encoding="utf-8")
        MemorySettingsJourney.seed_builtin_workflows(self)
        self.seed_plugin("fixture.enabled", "A fixture enabled", enabled=True, tools=True)
        self.seed_plugin("fixture.disabled", "B fixture disabled", enabled=False, tools=True)
        self.seed_plugin("fixture.plain", "C fixture without tools", enabled=True, tools=False)
        workflow = self.root / "workflows.json"
        initial_workflow = workflow.read_bytes()
        initial_settings = settings.read_bytes()
        package_files = {
            file: file.read_bytes()
            for file in (self.root / "wapps").rglob("*")
            if file.is_file()
        }

        enabled = "ai-plugin-tool-fixture.enabled-switch"
        disabled = "ai-plugin-tool-fixture.disabled-switch"
        selected_workflow = "ai-workflow-tool-memory-layout-1-switch"
        other_workflow = "ai-workflow-tool-memory-layout-2-switch"
        route = [
            tap(0.5, "rail-settings"),
            tap(1.4, "settings-nav-ai"),
            {"t": 2.2, "type": "wheel", "key": "settings-content", "dy": -2600},
        ]

        def replay(extra=(), *, suffix, until=3.8):
            snap = (self.artifacts / f"bridge-{suffix}.png") if self.artifacts else None
            return self.replay(
                [*route, *extra], until=until, size="1440x900", theme="light", snap=snap,
            )

        def states(tree, key):
            self.expect_rendered(tree, key=key)
            return MemorySettingsJourney.accessibility_states(tree, key)

        def verify(tree, chosen):
            self.expect_rendered(tree, key="ai-tool-bridge-section")
            self.assertNotIn("disabled", states(tree, enabled))
            self.assertEqual("checked" in states(tree, enabled), chosen)
            self.assertIn("disabled", states(tree, disabled))
            self.assertNotIn("checked", states(tree, disabled))
            self.assertEqual("checked" in states(tree, selected_workflow), chosen)
            self.assertNotIn("checked", states(tree, other_workflow))
            self.assertFalse(any(
                row.get("key") == "ai-plugin-tool-fixture.plain-switch"
                for row in tree["elements"]
            ), "packages without declared tools are not offered")

        def verify_stored(chosen):
            document = json.loads(settings.read_text(encoding="utf-8"))
            plugin_ids = original["aiPluginToolIds"] + (["fixture.enabled"] if chosen else [])
            workflow_ids = original["aiWorkflowToolIds"] + (["memory-layout-1"] if chosen else [])
            self.assertEqual(document["aiPluginToolIds"], plugin_ids)
            self.assertEqual(document["aiWorkflowToolIds"], workflow_ids)
            self.assertEqual(document["future"], original["future"])
            self.assertEqual(document["ui"], original["ui"])

        baseline = replay(suffix="initial")
        verify(baseline, False)
        self.assertEqual(settings.read_bytes(), initial_settings, "opening must not save settings")

        rejected = replay([tap(3.2, disabled)], suffix="disabled", until=4.2)
        verify(rejected, False)
        self.assertEqual(settings.read_bytes(), initial_settings, "disabled switch must not save")

        chosen = replay(
            [tap(3.2, enabled), tap(4.4, selected_workflow)], suffix="enabled", until=5.4,
        )
        verify(chosen, True)
        verify_stored(True)
        after_enable = settings.read_bytes()

        restarted = replay(suffix="restarted")
        verify(restarted, True)
        self.assertEqual(settings.read_bytes(), after_enable, "reload must not save")

        cleared = replay(
            [tap(3.2, enabled), tap(4.4, selected_workflow)], suffix="cleared", until=5.4,
        )
        verify(cleared, False)
        verify_stored(False)
        after_clear = settings.read_bytes()
        verify(replay(suffix="cleared-restarted"), False)
        self.assertEqual(settings.read_bytes(), after_clear)
        self.assertEqual(workflow.read_bytes(), initial_workflow,
                         "a selection is not a workflow update or run")
        self.assertEqual({
            file: file.read_bytes()
            for file in (self.root / "wapps").rglob("*")
            if file.is_file()
        }, package_files, "a selection is not plugin enablement, installation or execution")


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
        AiToolBridgeJourney("test_mounted_bridge_allowlists_survive_restart"),
    ])
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    if args.status_json:
        args.status_json.write_text(json.dumps({
            "run": result.testsRun,
            "passed": result.testsRun - len(result.failures) - len(result.errors),
            "failed": len(result.failures) + len(result.errors),
            "theme": "light",
        }) + "\n", encoding="utf-8")
    return 0 if result.wasSuccessful() else 1


if __name__ == "__main__":
    raise SystemExit(main())
