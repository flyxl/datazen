#!/usr/bin/env python3
"""SET.ai: exercise Native memory settings with an isolated local profile."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import unittest

import run as native
from scenarios import tap, visible

THEME_MODE = os.environ.get("DATAZEN_NATIVE_THEME", "light")
if THEME_MODE not in ("light", "dark"):
    raise ValueError("DATAZEN_NATIVE_THEME must be light or dark")


class MemorySettingsJourney(native.NativeJourneys):
    full_page_layout = None

    def test_memory_enable_privacy_gate_and_encrypted_restart(self):
        self.env["HOME"] = str(self.root)
        self.env["DATAZEN_NATIVE_CONNECTIONS"] = str(
            self.root.resolve() / "connections.json"
        )
        self.root.mkdir(parents=True, exist_ok=True)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "zh-CN", "themeMode": THEME_MODE}}),
            encoding="utf-8",
        )
        self.seed_builtin_workflows()
        profiles = self.root / "ai" / "profiles.enc"
        route = [
            tap(0.5, "rail-settings"),
            tap(1.4, "settings-nav-ai"),
            {"t": 1.8, "type": "wheel", "key": "settings-content", "dy": -600},
        ]

        top_page = self.replay(
            route[:-1], until=2.5, size="960x640", theme=THEME_MODE,
            snap=(self.artifacts / f"native-ai-settings-{THEME_MODE}-960x640.png")
            if self.artifacts else None,
        )
        full_page_keys = [
            "settings-native-ai-dir",
            "settings-native-ai-dir-input",
            "settings-native-ai-dir-browse",
            "settings-native-ai-dir-save",
            "settings-native-ai-context",
            "ai-skills-section",
            "ai-memory-settings",
            "ai-tool-bridge-section",
            "settings-native-ai-models-header",
        ]
        bounds = self.bounds_by_key(top_page, full_page_keys)
        self.assertEqual(list(bounds), full_page_keys)
        self.__class__.full_page_layout = {
            "viewport": top_page["viewport"],
            "sections": bounds,
            "contextElements": self.bounds_by_prefix(
                top_page, ("ai-context-", "ai-global-", "ai-templates-")
            ),
            "skillsElements": self.bounds_by_prefix(top_page, "ai-skills-"),
            "memoryElements": self.bounds_by_prefix(top_page, "ai-memory-"),
            "toolBridgeElements": self.bounds_by_prefix(
                top_page, ("ai-tool-bridge-", "ai-plugin-tool-", "ai-workflow-tool-")
            ),
            "modelElements": self.bounds_by_prefix(
                top_page, ("ai-models-", "settings-native-ai-models-")
            ),
        }

        baseline = self.replay(route, until=2.5, size="960x640", theme=THEME_MODE)
        self.assertTrue(visible(baseline, key="ai-memory-settings"))
        self.assertTrue(visible(baseline, key="ai-memory-enabled"))
        self.assertFalse(profiles.exists(), "rendering an empty page does not write settings")

        cancelled = self.replay(
            [*route, tap(2.7, "ai-memory-enabled-switch"), tap(3.5, "ai-memory-first-use-cancel")],
            until=4.1,
            size="960x640",
            theme=THEME_MODE,
        )
        self.assertFalse(profiles.exists(), "canceling first use does not persist memory settings")
        self.assertFalse(visible(cancelled, key="ai-memory-first-use"))

        enabled = self.replay(
            [*route, tap(2.7, "ai-memory-enabled-switch"), tap(3.5, "ai-memory-first-use-confirm")],
            until=4.2,
            size="960x640",
            theme=THEME_MODE,
        )
        self.assertTrue(profiles.is_file(), "confirmed memory settings are encrypted and persisted")
        encrypted = profiles.read_bytes()
        self.assertNotIn(b'"privacyAcknowledged":true', encrypted)
        self.assertNotIn(b'"enabled":true', encrypted)
        self.assertIn("checked", self.accessibility_states(enabled, "ai-memory-enabled-switch"))

        restarted = self.replay(route, until=2.5, size="960x640", theme=THEME_MODE)
        self.assertIn("checked", self.accessibility_states(restarted, "ai-memory-enabled-switch"))
        self.assertFalse(visible(restarted, key="ai-memory-first-use"))

        chosen_context_dir = str(self.root / "chosen-context")
        context_dir_saved = self.replay(
            [
                *route[:-1],
                tap(2.7, "settings-native-ai-dir-input"),
                {"t": 3.0, "type": "key", "name": "a", "cmd": True},
                {"t": 3.15, "type": "paste", "text": chosen_context_dir},
                tap(4.0, "settings-native-ai-dir-save"),
            ],
            until=4.4,
            size="960x640",
            theme=THEME_MODE,
        )
        persisted_settings = json.loads((self.root / "settings.json").read_text(encoding="utf-8"))
        self.assertEqual(persisted_settings["contextDir"], chosen_context_dir)
        self.assertTrue(visible(context_dir_saved, key="settings-native-ai-dir-save"))

        self.seed_memory_management_fixture()
        memory_route = [
            *route,
            {"t": 2.2, "type": "wheel", "key": "settings-content", "dy": -520},
        ]
        memory_baseline = self.replay(
            memory_route, until=3.6, size="960x640", theme=THEME_MODE
        )
        for key in (
            "ai-memory-row-fixture-candidate-confirm",
            "ai-memory-row-fixture-candidate-reject",
            "ai-memory-row-fixture-active-edit",
            "ai-memory-row-fixture-active-delete",
        ):
            self.assertTrue(visible(memory_baseline, key=key), f"missing seeded Native row {key}")

        edited_subject = "Fixture active edit updated"
        managed = self.replay(
            [
                *memory_route,
                tap(3.0, "ai-memory-confirm-fixture-candidate-confirm"),
                tap(4.2, "ai-memory-reject-fixture-candidate-reject"),
                tap(5.3, "ai-memory-edit-fixture-active-edit"),
                tap(5.6, "ai-memory-edit-subject"),
                {"t": 5.7, "type": "key", "name": "a", "cmd": True},
                {"t": 5.8, "type": "paste", "text": edited_subject},
                tap(6.3, "ai-memory-edit-content"),
                {"t": 6.4, "type": "key", "name": "a", "cmd": True},
                {"t": 6.5, "type": "paste", "text": "Synthetic content after the Native edit."},
                tap(7.1, "ai-memory-edit-save"),
                tap(8.2, "ai-memory-delete-fixture-active-delete"),
            ],
            until=9.0,
            size="960x640",
            theme=THEME_MODE,
        )
        self.assertFalse(visible(managed, key="ai-memory-confirm-fixture-candidate-confirm"))
        self.assertFalse(visible(managed, key="ai-memory-reject-fixture-candidate-reject"))
        self.assertFalse(visible(managed, key="ai-memory-edit-form-fixture-active-edit"))
        self.assertTrue(visible(managed, text=edited_subject))
        self.assertFalse(visible(managed, key="ai-memory-row-fixture-active-delete"))

        persisted = self.replay(
            memory_route, until=3.0, size="960x640", theme=THEME_MODE
        )
        self.assertTrue(visible(persisted, text=edited_subject))
        self.assertFalse(visible(persisted, key="ai-memory-edit-form-fixture-active-edit"))
        self.assertFalse(visible(persisted, key="ai-memory-row-fixture-active-delete"))
        self.__class__.management_results = {
            "candidateConfirm": not visible(
                persisted, key="ai-memory-confirm-fixture-candidate-confirm"
            ),
            "candidateReject": not visible(
                persisted, key="ai-memory-reject-fixture-candidate-reject"
            ),
            "editPersistsAfterRestart": visible(persisted, text=edited_subject),
            "deletePersistsAfterRestart": not visible(
                persisted, key="ai-memory-row-fixture-active-delete"
            ),
        }

    def seed_memory_management_fixture(self):
        fixture_path = Path(__file__).resolve().parents[1] / "fixtures/ai-memory-management.json"
        entries = json.loads(fixture_path.read_text(encoding="utf-8"))
        script = r"""
const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const dir = process.argv[1];
const entries = JSON.parse(fs.readFileSync(0, 'utf8'));
fs.mkdirSync(dir, { recursive: true, mode: 0o700 });
const keyPath = path.join(dir, '.key');
let key;
try {
  key = Buffer.from(fs.readFileSync(keyPath, 'utf8').trim(), 'base64');
} catch (error) {
  if (error.code !== 'ENOENT') throw error;
  key = crypto.randomBytes(32);
  fs.writeFileSync(keyPath, key.toString('base64'), { mode: 0o600, flag: 'wx' });
}
if (key.length !== 32) throw new Error('invalid isolated fixture key length');
const timestamp = new Date().toISOString();
const complete = entries.map((entry) => ({
  ...entry,
  connectionId: null,
  databaseName: null,
  schemaName: null,
  tableName: null,
  columnName: null,
  structuredJson: null,
  sourceRef: null,
  conflict: null,
  pinned: false,
  useCount: 0,
  lastUsedAt: null,
  expiresAt: null,
  createdAt: timestamp,
  updatedAt: timestamp,
}));
const nonce = crypto.randomBytes(12);
const cipher = crypto.createCipheriv('aes-256-gcm', key, nonce);
const ciphertext = Buffer.concat([
  cipher.update(JSON.stringify({ entries: complete }), 'utf8'),
  cipher.final(),
  cipher.getAuthTag(),
]);
fs.writeFileSync(path.join(dir, 'memories.enc'), Buffer.concat([nonce, ciphertext]).toString('base64'), { mode: 0o600 });
"""
        result = subprocess.run(
            ["node", "-e", script, str(self.root / "ai")],
            input=json.dumps(entries),
            text=True,
            capture_output=True,
            check=False,
            timeout=15,
        )
        self.assertEqual(result.returncode, 0, result.stderr)

    def seed_builtin_workflows(self):
        # Unrelated tool-bridge rows keep the full AI settings layout occupied.
        # These disposable workflows are never run; make the fixture independent
        # of the removed Tauri desktop resources.
        records = []
        for i, name in enumerate(("Fixture AI summary", "Fixture cross-database", "Fixture query"), 1):
            workflow_id = f"memory-layout-{i}"
            description = "Synthetic settings layout fixture"
            definition = (
                f"id: {workflow_id}\nname: {name}\ndescription: {description}\n"
                "steps:\n  - type: query\n    id: query\n    sql: SELECT 1\n"
            )
            records.append({
                "id": workflow_id,
                "name": name,
                "description": description,
                "visibility": "user",
                "definitionYaml": definition,
                "createdAt": "2026-12-21T00:00:00Z",
                "updatedAt": "2026-12-21T00:00:00Z",
            })
        (self.root / "workflows.json").write_text(
            json.dumps(records, ensure_ascii=False, indent=2), encoding="utf-8"
        )

    @staticmethod
    def bounds_by_key(tree, keys):
        found = {}

        def walk(node):
            key = node.get("key")
            if key in keys:
                found[key] = node.get("bounds")
            for child in node.get("children", ()):
                walk(child)

        walk(tree["accessibility"])
        missing = [key for key in keys if key not in found]
        if missing:
            raise AssertionError(f"missing native AI page layout keys: {missing}")
        return {key: found[key] for key in keys}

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

    @staticmethod
    def bounds_by_prefix(tree, prefix):
        prefixes = (prefix,) if isinstance(prefix, str) else prefix
        found = {}

        def walk(node):
            key = node.get("key")
            if isinstance(key, str) and key.startswith(prefixes):
                found[key] = node.get("bounds")
            for child in node.get("children", ()):
                walk(child)

        walk(tree["accessibility"])
        return found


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
        MemorySettingsJourney("test_memory_enable_privacy_gate_and_encrypted_restart")
    ])
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    if args.status_json:
        args.status_json.write_text(json.dumps({
            "run": result.testsRun,
            "passed": result.testsRun - len(result.failures) - len(result.errors),
            "failed": len(result.failures) + len(result.errors),
            "theme": THEME_MODE,
            "fullPageLayout": MemorySettingsJourney.full_page_layout,
            "management": getattr(MemorySettingsJourney, "management_results", {}),
        }) + "\n", encoding="utf-8")
    return 0 if result.wasSuccessful() else 1


if __name__ == "__main__":
    raise SystemExit(main())
