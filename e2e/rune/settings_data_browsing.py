"""Native Data Browsing journeys whose persistence lives outside legacy UI prefs."""
import json

from offline import DATA_SETTINGS, SETTINGS, fill, key
from scenarios import tap, visible


class DataBrowsingJourneys:
    def test_settings_light_appearance_persists_across_relaunch(self):
        settings = self.root / "settings.json"
        initial = {
            "ui": {"language": "en", "themeMode": "system"},
            "appearanceFixture": {"keep": [19, "unchanged"]},
        }
        settings.write_text(json.dumps(initial), encoding="utf-8")
        trigger = "appearance-color-scheme-select-trigger"
        popup = "appearance-color-scheme-select-content"
        route = [SETTINGS, tap(1.4, "settings-nav-appearance")]
        opened = [*route, tap(2.3, trigger)]

        choices = self.replay(opened, until=3.1)
        self.expect_rendered(choices, text="System", within=trigger)
        for index, label in enumerate(("Light", "Dark", "System")):
            self.expect_rendered(choices, text=label, within=f"option{index}")
        self.assertIsInstance(choices.get("dark_system"), bool,
                              "the native host exposes its current system appearance")
        system_fill = "#0a0d14ff" if choices["dark_system"] else "#ffffffff"
        titlebar = next(node for node in choices["elements"]
                        if node.get("key") == "datazen-titlebar" and not node.get("exiting"))
        self.assertEqual(titlebar["fill"], system_fill,
                         "System mode must paint from the current native system appearance")
        self.assertEqual(json.loads(settings.read_text(encoding="utf-8")), initial,
                         "opening the menu must not write a preference")

        cancelled = self.replay([*opened, key(3.2, "Escape")], until=4.0)
        self.assertFalse(visible(cancelled, key=popup))
        self.assertTrue(any(node.get("key") == trigger and node.get("focused")
                            and not node.get("exiting") for node in cancelled["elements"]))
        self.assertEqual(json.loads(settings.read_text(encoding="utf-8")), initial,
                         "Escape must leave the persisted System preference unchanged")

        selected = self.replay([*opened, tap(3.4, "option0")], until=4.6)
        self.expect_rendered(selected, text="Light", within=trigger)
        saved = json.loads(settings.read_text(encoding="utf-8"))
        self.assertEqual(saved, {
            "ui": {"language": "en", "themeMode": "light"},
            "appearanceFixture": {"keep": [19, "unchanged"]},
        })
        self.assertNotIn("themeDark", saved["ui"], "mode writes use the canonical setting")

        restarted = self.replay(route, until=2.8)
        self.expect_rendered(restarted, text="Light", within=trigger)
        trigger_node = next(node for node in restarted["elements"]
                            if node.get("key") == trigger and not node.get("exiting"))
        self.assertEqual(trigger_node["fill"], "#ffffffff",
                         "a fresh process must apply the saved Light palette")
        self.assertEqual(json.loads(settings.read_text(encoding="utf-8")), saved,
                         "relaunch must read the preference without rewriting it")

    def test_settings_new_profile_pool_default_validates_and_restarts(self):
        settings = self.root / "settings.json"
        initial = {
            "ui": {"language": "en", "themeMode": self.env.get("DATAZEN_NATIVE_THEME", "light")},
            "execution": {"connectionPoolSize": 23, "keep": True},
            "other": {"sentinel": 91},
        }
        settings.write_text(json.dumps(initial), encoding="utf-8")
        original = settings.read_bytes()
        trigger = "settings-new-profile-pool-trigger"
        editor = "settings-new-profile-pool-editor"
        input_key = "settings-new-profile-pool-input"
        save = "settings-new-profile-pool-set"
        route = [SETTINGS, DATA_SETTINGS,
                 {"t": 1.9, "type": "wheel", "key": "settings-content-scroll-area", "dy": -700}]

        def expect_default(tree, value):
            self.expect_rendered(tree, key=trigger)

            def walk(node):
                yield node
                for child in node.get("children", ()):
                    yield from walk(child)

            matches = [node for node in walk(tree["accessibility"])
                       if node.get("key") == trigger and not node.get("disabled")]
            self.assertEqual(len(matches), 1)
            self.assertEqual(matches[0].get("name"), f"Default connection pool size: {value}")

        idle = self.replay(route, until=2.5)
        expect_default(idle, 23)
        self.assertFalse(visible(idle, key=editor))
        self.assertEqual(settings.read_bytes(), original)

        open_editor = [*route, tap(2.1, trigger)]
        opened = self.replay(open_editor, until=3.1)
        self.expect_rendered(opened, key=editor)
        self.expect_rendered(opened, key=input_key)
        self.assertTrue(any(input_key in node.get("path", "") and node.get("focused")
                            and not node.get("exiting") for node in opened["elements"]))
        self.assertEqual(settings.read_bytes(), original)

        rejected_actions = [
            *open_editor,
            *fill(3.2, input_key, "101"),
            tap(4.4, save),
        ]
        rejected = self.replay(rejected_actions, until=5.3)
        self.expect_rendered(rejected, key=editor)
        self.expect_rendered(rejected, key=f"{editor}-error",
                             text="Enter a whole number from 1 to 100.")
        self.assertEqual(settings.read_bytes(), original)

        cancelled = self.replay([*rejected_actions, key(5.6, "Escape")], until=6.5)
        self.assertFalse(visible(cancelled, key=editor))
        expect_default(cancelled, 23)
        self.assertTrue(any(node.get("key") == trigger and node.get("focused")
                            and not node.get("exiting") for node in cancelled["elements"]))
        self.assertEqual(settings.read_bytes(), original)

        saved = self.replay([
            *route,
            tap(2.1, trigger),
            *fill(2.8, input_key, "37"),
            tap(4.1, save),
        ], until=5.0)
        self.assertFalse(visible(saved, key=editor))
        expect_default(saved, 37)
        expected = {
            **initial,
            "execution": {"connectionPoolSize": 37, "keep": True},
        }
        self.assertEqual(json.loads(settings.read_text(encoding="utf-8")), expected)

        restarted = self.replay(route, until=2.5)
        expect_default(restarted, 37)
        self.assertEqual(json.loads(settings.read_text(encoding="utf-8")), expected)

    def test_settings_migrated_table_and_value_presentation_sections_persist(self):
        settings = self.root / "settings.json"
        initial = {
            "ui": {"language": "en", "themeMode": self.env.get("DATAZEN_NATIVE_THEME", "light")},
            "rowCountMode": "auto",
            "rowCountEstimateThreshold": 200000,
            "defaultTableSort": "primaryKeyAsc",
            "gridDensity": "standard",
            "gridAlternatingRows": True,
            "gridRowNumbers": True,
            "gridAutoHideScrollbar": False,
            "valuePresentation": {
                "version": 1,
                "renderers": {
                    "other.renderer": {"enabled": True, "options": {"keep": 17}},
                    "datazen.timestamp": {
                        "enabled": False,
                        "options": {
                            "interpretation": {"kind": "native"},
                            "format": "iso",
                            "displayTimeZone": {"kind": "local"},
                        },
                    },
                },
                "rules": [],
                "columnOverrides": {"kept-column": {"mode": "raw"}},
                "futureField": {"preserve": [1, 2, 3]},
            },
            "unrelated": {"sentinel": 91},
        }
        settings.write_text(json.dumps(initial), encoding="utf-8")
        original = settings.read_bytes()
        route = [SETTINGS, DATA_SETTINGS]

        idle = self.replay(route, until=2.5)
        self.expect_rendered(idle, key="table-data-settings-section")
        self.expect_rendered(idle, key="settings-row-count-threshold")
        self.expect_rendered(idle, key="value-presentation-settings")
        self.expect_rendered(idle, key="value-presentation-format-trigger")
        self.expect_rendered(idle, key="value-presentation-timezone-trigger")
        self.assertEqual(settings.read_bytes(), original)

        rejected = self.replay([
            *route,
            *fill(2.7, "settings-row-count-threshold", "-1"),
        ], until=3.8)
        self.assertTrue(visible(rejected, key="settings-row-count-threshold"))
        self.assertEqual(settings.read_bytes(), original,
                         "a negative estimate threshold must not be persisted")

        threshold_saved = self.replay([
            *route,
            *fill(2.7, "settings-row-count-threshold", "262000"),
        ], until=3.8)
        self.assertTrue(visible(threshold_saved, key="settings-row-count-threshold"))
        expected = json.loads(original)
        expected["rowCountEstimateThreshold"] = 262000
        persisted_threshold = json.loads(settings.read_text(encoding="utf-8"))
        self.assertEqual(persisted_threshold.get("rowCountEstimateThreshold"), 262000)
        self.assertEqual(
            {key: value for key, value in persisted_threshold.items()
             if key != "rowCountEstimateThreshold"},
            {key: value for key, value in expected.items()
             if key != "rowCountEstimateThreshold"},
            "the threshold edit must preserve all unrelated settings",
        )

        format_and_zone = self.replay([
            *route,
            tap(2.7, "value-presentation-enable-switch"),
            tap(3.2, "value-presentation-format-trigger"),
            tap(3.7, "option1"),
            tap(4.2, "value-presentation-timezone-trigger"),
            tap(4.7, "option2"),
            *fill(5.2, "value-presentation-iana-name", "Not/AZone"),
            {"t": 6.0, "type": "wheel", "key": "settings-content-scroll-area", "dy": -900},
            tap(6.6, "value-presentation-save"),
        ], until=7.5)
        self.expect_rendered(format_and_zone, key="value-presentation-iana-error")
        after_rejected = json.loads(settings.read_text(encoding="utf-8"))
        self.assertEqual(after_rejected["valuePresentation"], expected["valuePresentation"],
                         "invalid IANA zone must leave the stored presentation untouched")
        self.assertEqual(after_rejected["rowCountEstimateThreshold"], 262000)

        corrected = self.replay([
            *route,
            tap(2.7, "value-presentation-enable-switch"),
            tap(3.2, "value-presentation-format-trigger"),
            tap(3.7, "option1"),
            tap(4.2, "value-presentation-timezone-trigger"),
            tap(4.7, "option2"),
            *fill(5.2, "value-presentation-iana-name", "Asia/Shanghai"),
            {"t": 6.0, "type": "wheel", "key": "settings-content-scroll-area", "dy": -900},
            tap(6.6, "value-presentation-rules-toggle"),
            tap(7.2, "value-presentation-rule-add"),
            *fill(8.4, "value-presentation-rule-name", "created-at-milliseconds"),
            *fill(9.7, "value-presentation-rule-column-value", "created_at"),
            {"t": 10.6, "type": "wheel", "x": 1300, "y": 800, "dy": -1200},
            tap(11.2, "value-presentation-rule-save"),
            tap(12.0, "value-presentation-save"),
        ], until=13.0)
        self.expect_rendered(corrected, key="value-presentation-saved")
        persisted = json.loads(settings.read_text(encoding="utf-8"))
        expected_presentation = expected["valuePresentation"]
        expected_presentation["renderers"]["datazen.timestamp"] = {
            "enabled": True,
            "options": {
                "interpretation": {"kind": "native"},
                "format": "iso-tz",
                "displayTimeZone": {"kind": "iana", "name": "Asia/Shanghai"},
            },
        }
        expected_presentation["rules"] = [{
            "name": "created-at-milliseconds",
            "enabled": True,
            "match": {"column": {"kind": "regex", "source": "created_at"}},
            "options": {
                "interpretation": {"kind": "unix", "unit": "milliseconds"},
                "format": "iso-tz",
                "displayTimeZone": {"kind": "local"},
            },
        }]
        self.assertEqual(persisted["rowCountEstimateThreshold"], 262000)
        self.assertEqual(persisted["valuePresentation"], expected_presentation)
        self.assertEqual(persisted["valuePresentation"]["renderers"]["other.renderer"],
                         {"enabled": True, "options": {"keep": 17}})
        self.assertEqual(persisted["valuePresentation"]["columnOverrides"],
                         {"kept-column": {"mode": "raw"}})
        self.assertEqual(persisted["valuePresentation"]["futureField"],
                         {"preserve": [1, 2, 3]})
        self.assertEqual(persisted["unrelated"], {"sentinel": 91})

        restarted = self.replay(route, until=2.5)
        self.expect_rendered(restarted, key="value-presentation-settings")
        self.assertEqual(json.loads(settings.read_text(encoding="utf-8")), persisted)
