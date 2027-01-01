"""Headless Native Settings → Behavior journey over an isolated profile."""
import json

from offline import SETTINGS
from scenarios import tap, visible


class SettingsBehaviorJourney:
    def test_behavior_preferences_keep_react_order_and_persist_across_restart(self):
        settings = self.root / "settings.json"
        initial = {
            "ui": {"language": "en", "themeMode": "light"},
            "confirmOnDelete": True,
            "autoCommit": True,
            "safeMode": True,
            "confirmDangerousExecution": True,
            "behaviorFixture": {"keep": ["exact", 29]},
        }
        settings.write_text(json.dumps(initial), encoding="utf-8")
        original = settings.read_bytes()
        route = [SETTINGS, tap(1.4, "settings-nav-behavior")]
        switches = [
            "settings-confirm-delete-switch",
            "settings-auto-commit-switch",
            "settings-safe-mode-switch",
            "settings-confirm-dangerous-switch",
        ]

        def assert_switches(tree, checked):
            self.expect_rendered(tree, key="settings-section-behavior")
            nodes = [
                next(node for node in tree["elements"]
                     if node.get("key") == switch and not node.get("exiting"))
                for switch in switches
            ]
            self.assertEqual(
                [node["rect"][1] for node in nodes],
                sorted(node["rect"][1] for node in nodes),
                "Native reuses the shared Behavior field order",
            )

            def states(node, switch):
                if node.get("key") == switch:
                    return node.get("states", [])
                for child in node.get("children", []):
                    result = states(child, switch)
                    if result is not None:
                        return result
                return None

            for switch in switches:
                self.expect_rendered(tree, key=switch)
                self.assertIn(
                    "checked" if checked else "unchecked",
                    states(tree["accessibility"], switch) or [],
                    f"wrong accessibility state for {switch}",
                )
            self.assertFalse(visible(tree, key="settings-behavior-error"))

        opened = self.replay(route, until=3.2)
        assert_switches(opened, True)
        self.assertEqual(settings.read_bytes(), original, "reading Behavior must not write settings")

        changed = self.replay([
            *route,
            tap(2.4, switches[0]),
            tap(2.9, switches[1]),
            tap(3.4, switches[2]),
            tap(3.9, switches[3]),
        ], until=4.7)
        assert_switches(changed, False)
        expected = {**initial, **{key: False for key in (
            "confirmOnDelete", "autoCommit", "safeMode", "confirmDangerousExecution")}}
        self.assertEqual(json.loads(settings.read_text(encoding="utf-8")), expected)

        persisted = settings.read_bytes()
        restarted = self.replay(route, until=3.2)
        assert_switches(restarted, False)
        self.assertEqual(settings.read_bytes(), persisted, "relaunch must not rewrite the profile")

        restored = self.replay([
            *route,
            tap(2.4, switches[0]),
            tap(2.9, switches[1]),
            tap(3.4, switches[2]),
            tap(3.9, switches[3]),
        ], until=4.7)
        assert_switches(restored, True)
        self.assertEqual(json.loads(settings.read_text(encoding="utf-8")), initial)
