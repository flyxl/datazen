"""App-side workflow deletion using an isolated native AI panel."""
import json

from offline import fill, key
from scenarios import fixture, tap, visible


class CompactWorkflowDeleteJourney:
    def test_native_compact_workflow_delete_targets_only_the_reviewed_saved_id(self):
        fixture(self.store, self.db)
        settings = self.root / "settings.json"
        workflows = self.root / "workflows.json"
        profiles = self.root / "ai" / "profiles.enc"
        def record(saved_id):
            return {
                "id": saved_id, "name": "Same workflow title", "description": "",
                "visibility": "user",
                "definitionYaml": f"id: {saved_id}\nname: Same workflow title\ndescription: ''\n"
                                  "steps:\n  - type: query\n    id: preview\n    sql: SELECT 1\n",
                "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-01T00:00:00Z",
            }

        target, neighbor = record("compact-target"), record("compact-neighbor")
        workflows.write_text(json.dumps([target, neighbor]), encoding="utf-8")
        original = workflows.read_bytes()
        aside = [tap(.5, "conn-open-e2e-sqlite"), tap(2.6, "home-quick-new-query"),
                 tap(3.4, "conn-toolbar-ai")]
        settings.write_text('{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8")
        configured = self.replay([
            *aside, tap(3.8, "ai-not-configured-settings"),
            {"t": 4.6, "type": "wheel", "key": "settings-content", "dy": -1600},
            tap(5.3, "add-ai-model-button"),
            *fill(6.3, "ai-profile-form-name", "Offline workflow fixture"),
            *fill(7.7, "ai-profile-form-api-key", "offline-fixture-key"),
            *fill(9.1, "ai-profile-form-model", "fixture-model"), tap(10.6, "ai-profile-save"),
        ], until=11.9, size="960x640")
        self.expect_rendered(configured, text="Offline workflow fixture", within="settings-native-ai")
        protected = {path: path.read_bytes() for path in (self.db, self.store, profiles)}
        panel = [*aside, tap(4.2, "ai-tab-workflows")]
        opener = "ai-workflow-delete-compact-target"
        peer = "ai-workflow-delete-compact-neighbor"
        ask = [*panel, tap(4.8, opener)]
        modal = "workflow-confirm-dialog"
        for theme, size in (("light", "1440x900"), ("dark", "960x640")):
            with self.subTest(theme=theme, size=size):
                settings.write_text(json.dumps({"ui": {"language": "en", "themeMode": theme}}),
                                    encoding="utf-8")
                review = self.replay(ask, until=5.8, size=size, theme=theme)
                self.expect_rendered(review, key=f"{modal}-confirm")
                self.assertEqual(self._settled_rect(review, modal)[2], 512)
                self.assertEqual(workflows.read_bytes(), original)
                cancelled = self.replay([*ask, key(6, "Escape")], until=7, size=size, theme=theme)
                self.assertFalse(visible(cancelled, key=modal))
                self.assertTrue(any(node.get("key") == opener and node.get("focused")
                                    for node in cancelled["elements"]))
                self.assertEqual(workflows.read_bytes(), original)

        replacement = dict(target, name="Replaced after review")
        replacement["definitionYaml"] = target["definitionYaml"].replace(
            "name: Same workflow title", "name: Replaced after review")
        changed = json.dumps([replacement, neighbor]).encode()

        def replace_target():
            workflows.write_bytes(changed)

        rejected = self.replay([
            *ask, {"t": 5.6, "type": "mark", "name": "replace-target"},
            tap(6, f"{modal}-confirm"),
        ], until=7.2, size="960x640", marker_callbacks={"replace-target": replace_target})
        self.expect_rendered(rejected, key="ai-workflow-history-error")
        self.assertEqual(workflows.read_bytes(), changed)
        workflows.write_bytes(original)

        removed = self.replay([*ask, tap(6, f"{modal}-confirm")], until=7.2, size="960x640")
        self.assertFalse(visible(removed, key=opener))
        self.expect_rendered(removed, key=peer)
        self.assertEqual(json.loads(workflows.read_bytes()), [neighbor])
        reopened = self.replay(panel, until=5.2, size="960x640")
        self.assertFalse(visible(reopened, key=opener))
        self.expect_rendered(reopened, key=peer)
        for path, expected in protected.items():
            self.assertEqual(path.read_bytes(), expected, path.name)
