"""Focused Dark Appearance journeys for the native Settings page."""

from offline import SETTINGS, key, visible
from scenarios import tap


class SettingsAppearanceJourney:
    def test_dark_appearance_heading_hover_explains_theme_pack_controls(self):
        settings = self.root / "settings.json"
        initial = b'{"ui":{"language":"en","themeMode":"dark"},"keep":"sentinel"}'
        settings.write_bytes(initial)
        mark = "appearance-section-title-hint-mark"
        scheme = "appearance-color-scheme-select-trigger"
        pack = "appearance-theme-select-trigger"
        route = [SETTINGS, tap(1.4, "settings-nav-appearance")]
        hover = [*route, {"t": 2.4, "type": "move", "key": mark}]

        idle = self.replay(route, until=2.2, theme="dark")
        self.assertNotIn("tooltip", idle)
        scheme_box = self._settled_rect(idle, scheme)
        pack_box = self._settled_rect(idle, pack)
        self.assertAlmostEqual(pack_box[1] - scheme_box[1] - scheme_box[3], 16, delta=1)

        shown = self.replay(hover, until=4.0, theme="dark")
        self.assertEqual(
            shown["tooltip"]["text"],
            "Themes come from installed extensions. Click a card to apply it; "
            "manage installation on the Extensions page.",
        )
        x, y, width, height = shown["tooltip"]["rect"]
        self.assertGreater(width, 0)
        self.assertGreater(height, 0)
        self.assertGreaterEqual(x, 0)
        self.assertGreaterEqual(y, 0)
        self.assertLessEqual(y + height, self._settled_rect(shown, mark)[1])
        self.expect_rendered(shown, text="Dark", within=scheme)
        self.expect_rendered(shown, text="Built-in default", within=pack)
        self.assertEqual(settings.read_bytes(), initial)

        moved = self.replay(
            [*hover, {"t": 4.1, "type": "move", "x": 1408, "y": 870}],
            until=4.8,
            theme="dark",
        )
        self.assertNotIn("tooltip", moved)
        self.assertEqual(self._settled_rect(moved, scheme), scheme_box)
        self.assertEqual(self._settled_rect(moved, pack), pack_box)
        self.assertEqual(settings.read_bytes(), initial)

    def test_dark_appearance_mode_menu_anchors_and_escape_restores_focus(self):
        settings = self.root / "settings.json"
        initial = b'{"ui":{"language":"en","themeMode":"dark"},"keep":"sentinel"}'
        settings.write_bytes(initial)
        trigger = "appearance-color-scheme-select-trigger"
        popup = "appearance-color-scheme-select-content"
        opened = [SETTINGS, tap(1.4, "settings-nav-appearance"), tap(2.3, trigger)]

        widths = []
        for size in ("1440x900", "800x660"):
            tree = self.replay(opened, until=3.1, size=size, theme="dark")
            field = self._settled_rect(tree, trigger)
            menu = self._settled_rect(tree, popup)
            widths.append(field[2])
            self.assertAlmostEqual(menu[0], field[0], delta=0.5)
            self.assertAlmostEqual(menu[2], field[2], delta=0.5)
            self.assertAlmostEqual(menu[1] - field[1] - field[3], 4, delta=0.5)
            self.expect_rendered(tree, text="Light", within="option0")
            self.expect_rendered(tree, text="Dark", within="option1")
            self.expect_rendered(tree, text="System", within="option2")
            self.assertTrue(any(
                node.get("key") == "option1" and node.get("focused")
                for node in tree["elements"]
            ))
            popup_node = next(
                node for node in tree["elements"]
                if node.get("key") == popup and not node.get("exiting")
            )
            self.assertEqual(popup_node.get("fill"), "#0e121bff")
        self.assertLess(widths[1], widths[0], "the narrower viewport resizes the real field")
        self.assertEqual(settings.read_bytes(), initial)

        cancelled = self.replay([*opened, key(3.1, "Escape")], until=4.0, theme="dark")
        self.assertFalse(visible(cancelled, key=popup))
        self.assertTrue(any(
            node.get("key") == trigger and node.get("focused")
            for node in cancelled["elements"]
        ))
        self.assertEqual(settings.read_bytes(), initial)
