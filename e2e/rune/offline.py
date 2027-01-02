"""Rune migrations of legacy settings, grid, catalog and local file journeys."""
import csv
import json
import os
import socket
import sqlite3
import sys
import unittest

from contextlib import closing
from pathlib import Path

from scenarios import IN_WINDOW_TOOLS_MENU, fixture, native_menu, open_tool_steps, query_steps, tap, type_text, visible

OPEN = (tap(.5, "conn-open-e2e-sqlite"), tap(3, "tree-table-customers"))
SETTINGS = tap(.5, "rail-settings")
DATA_SETTINGS = tap(1.4, "settings-nav-dataBrowsing")
PAGE_SIZE = "settings-page-size-preset-trigger"
CUSTOM_PAGE_SIZE = "settings-page-size-custom"
RESULT_LIMIT = "settings-query-result-limit-trigger"


def key(t, name, *, cmd=False):
    return {"t": t, "type": "key", "name": name, "cmd": cmd}


def open_custom_page_size(t):
    return [tap(t, PAGE_SIZE), tap(t + .65, "option5")]


def open_custom_result_limit(t):
    return [tap(t, RESULT_LIMIT), tap(t + .65, "option4")]


def fill(t, element, value):
    return [tap(t, element), key(t + .25, "a", cmd=True),
            type_text(t + .45, value)]


def scroll_settings(t):
    """Bring the lower Data Browsing rows (export/import) into view."""
    return {"t": t, "type": "wheel", "key": "settings-content", "dy": -600}


class OfflineJourneys:
    """Mix into the native replay harness; no externally hosted service."""

    @unittest.skipUnless(sys.platform.startswith("linux") or sys.platform == "darwin",
                         "stock reviewed language-pack installation is Linux/macOS only")
    def test_settings_reviewed_language_pack_installs_only_on_explicit_confirmation(self):
        self._assert_reviewed_language_pack_install("light")

    @unittest.skipUnless(sys.platform.startswith("linux") or sys.platform == "darwin",
                         "stock reviewed language-pack installation is Linux/macOS only")
    def test_settings_reviewed_language_pack_installs_only_on_explicit_confirmation_dark(self):
        self._assert_reviewed_language_pack_install("dark")

    def _assert_reviewed_language_pack_install(self, theme):
        import zipfile

        settings = self.root / "settings.json"
        before = ('{"ui":{"language":"en","themeMode":"%s"},"untouched":"keep"}' % theme).encode("utf-8")
        settings.write_bytes(before)
        source = self.root / "synthetic-language.zip"
        messages = '{"common.cancel":"キャンセル"}'.encode("utf-8")
        with zipfile.ZipFile(source, "w") as archive:
            archive.writestr("manifest.json",
                             '{"packVersion":1,"code":"ja","label":"Japanese","version":"1.0.0"}')
            archive.writestr("core.json", messages)
        source_before = source.read_bytes()
        target = self.root / "language-packs" / "ja" / "core.json"
        opener = "native-language-pack-preview-pick"
        dialog = "install-language-pack-dialog"
        choose = [SETTINGS, tap(1.5, opener), tap(2.2, "language-pack-install-pick")]
        picked = [*choose, {"t": 2.9, "type": "file-dialog", "path": str(source)}]
        review = self.replay(picked, until=3.7)
        self.expect_rendered(review, key="language-pack-review")
        self.expect_rendered(review, key="language-pack-review-name", text="Japanese")
        self.expect_rendered(review, text="core · 1", within="language-pack-review-domains")
        self.expect_rendered(review, key="language-pack-review-file", text=source.name)
        self.assertFalse(target.exists(), "review never installs")
        returned = self.replay([*picked, key(4.0, "Enter")], until=4.75)
        self.expect_rendered(returned, key="language-pack-install-pick")
        self.assertFalse(visible(returned, key="language-pack-review"))
        self.assertFalse(target.exists())
        cancelled = self.replay([*picked, key(4.0, "Escape")], until=4.75)
        self.assertFalse(visible(cancelled, key=dialog))
        self.assertTrue(any(node.get("key") == opener and node.get("focused")
                            and not node.get("exiting") for node in cancelled["elements"]))
        self.assertFalse(target.exists())
        self.assertEqual(settings.read_bytes(), before)

        installed = [*picked, key(4.0, "Tab"), key(4.4, "Enter")]
        result = self.replay([*installed, tap(5.5, "native-language-sample-ja")], until=6.5)
        self.assertFalse(visible(result, key=dialog))
        self.expect_rendered(result, key="native-language-sample-text-cancel", text="キャンセル")
        self.expect_rendered(result, text="Appearance", within="settings-nav-appearance")
        self.assertEqual(target.read_bytes(), messages)
        self.assertEqual(settings.read_bytes(), before)
        self.assertEqual(source.read_bytes(), source_before)
        self.expect_rendered(self.replay(installed, until=5.1), key="language-pack-install-error")
        self.assertEqual(target.read_bytes(), messages, "reinstall must preserve the installed package")

    def _language_pack_for_removal(self, code, label):
        pack = self.root / "language-packs" / code
        pack.mkdir(parents=True)
        (pack / "manifest.json").write_text(json.dumps({
            "packVersion": 1, "code": code, "label": label, "version": "1.0.0",
        }), encoding="utf-8")
        (pack / "core.json").write_text('{"common.cancel":"Cancel"}', encoding="utf-8")
        return pack

    @unittest.skipUnless(sys.platform.startswith("linux") or sys.platform == "darwin",
                         "stock reviewed language-pack removal is Linux/macOS only")
    def test_settings_language_pack_remove_confirms_only_the_reviewed_pack(self):
        settings = self.root / "settings.json"
        before = b'{"ui":{"language":"en","themeMode":"dark"},"keep":7}'
        settings.write_bytes(before)
        pack = self._language_pack_for_removal("ja", "Japanese")
        other = self._language_pack_for_removal("ko", "Korean")
        backup = pack.with_name("ja.old.bak")
        backup.mkdir()
        (backup / "sentinel").write_text("previous version", encoding="utf-8")
        snapshots = {path: path.read_bytes() for path in
                     [*pack.iterdir(), *other.iterdir(), *backup.iterdir()]}
        opener = "language-pack-remove-ja"
        dialog = "language-pack-remove-dialog"
        cancel = "language-pack-remove-cancel"
        confirm = "language-pack-remove-confirm"
        open_review = [SETTINGS, tap(1.8, opener)]
        review = self.replay(open_review, until=3.2, size="720x660")
        self.expect_rendered(review, key=dialog)
        self.expect_rendered(review, text='Remove the "Japanese" language pack from this device?')
        self.expect_rendered(review, key="language-pack-remove-hint-mark")
        self.assertTrue(any(node.get("key") == f"{dialog}-close" and node.get("focused")
                            for node in review["elements"]))
        panel = self._settled_rect(review, dialog)
        self.assertGreaterEqual(panel[0], 0)
        self.assertLessEqual(panel[0] + panel[2], 720)
        self.assertLess(self._settled_rect(review, cancel)[0], self._settled_rect(review, confirm)[0])

        help_open = [*open_review, key(3.4, "Tab")]
        help_tree = self.replay(help_open, until=4.3, size="720x660")
        self.expect_rendered(help_tree, key="language-pack-remove-hint-tooltip-tooltip")
        help_closed = self.replay([*help_open, key(4.4, "Escape")], until=5.2, size="720x660")
        self.expect_rendered(help_closed, key=dialog)
        self.assertFalse(visible(help_closed, key="language-pack-remove-hint-tooltip-tooltip"))

        dismissed = self.replay([*open_review, key(3.4, "Escape")], until=4.7)
        self.assertFalse(visible(dismissed, key=dialog))
        self.assertTrue(any(node.get("key") == opener and node.get("focused")
                            for node in dismissed["elements"]))
        self.assertEqual(settings.read_bytes(), before)
        self.assertEqual({path: path.read_bytes() for path in snapshots}, snapshots)

        removed = self.replay([*open_review, key(3.4, "Escape"), key(4.0, "Enter"),
                               {**key(4.8, "Tab"), "shift": True}, key(5.1, "Enter")], until=6.4)
        self.assertFalse(visible(removed, key=dialog))
        self.assertFalse(visible(removed, key=opener))
        self.assertTrue(any(node.get("key") == "language-pack-remove-ko" and node.get("focused")
                            for node in removed["elements"]))
        self.assertFalse(pack.exists())
        self.assertFalse(backup.exists())
        self.assertEqual({path: path.read_bytes() for path in other.iterdir()},
                         {path: content for path, content in snapshots.items() if path.parent == other})
        self.assertEqual(settings.read_bytes(), before)

    @unittest.skipUnless(sys.platform.startswith("linux") or sys.platform == "darwin",
                         "stock reviewed language-pack removal is Linux/macOS only")
    def test_settings_active_language_pack_remove_requires_saved_english_fallback(self):
        self._assert_active_language_pack_remove_requires_saved_english_fallback("light")

    @unittest.skipUnless(sys.platform.startswith("linux") or sys.platform == "darwin",
                         "stock reviewed language-pack removal is Linux/macOS only")
    def test_settings_active_language_pack_remove_requires_saved_english_fallback_dark(self):
        self._assert_active_language_pack_remove_requires_saved_english_fallback("dark")

    def _assert_active_language_pack_remove_requires_saved_english_fallback(self, theme):
        settings = self.root / "settings.json"
        original = {"ui": {"language": "zh-CN", "nativeCustomLanguage": "ja",
                           "themeMode": theme, "keep": 7}, "other": 8}
        settings.write_text(json.dumps(original), encoding="utf-8")
        pack = self._language_pack_for_removal("ja", "Japanese")
        opener = "language-pack-remove-ja"
        dialog = "language-pack-remove-dialog"
        confirm = "language-pack-remove-confirm"
        review = [SETTINGS, tap(1.8, opener)]
        blocked_write = self.root / "settings.json.tmp"
        blocked_write.mkdir()
        failed = self.replay([*review, tap(3.4, confirm)], until=4.7)
        self.expect_rendered(failed, key=dialog)
        self.expect_rendered(failed, key="language-pack-remove-error")
        self.expect_rendered(failed, key="language-pack-active-ja")
        self.assertTrue(pack.is_dir())
        self.assertEqual(json.loads(settings.read_bytes()), original)

        blocked_write.rmdir()
        removed = self.replay([*review, tap(3.4, confirm)], until=4.7)
        self.assertFalse(visible(removed, key=dialog))
        self.assertFalse(visible(removed, key=opener))
        self.expect_rendered(removed, text="Appearance", within="settings-nav-appearance")
        self.assertTrue(any(node.get("key") == "native-language-pack-preview-pick"
                            and node.get("focused") for node in removed["elements"]))
        self.assertFalse(pack.exists())
        expected = {"ui": {"language": "en", "themeMode": theme, "keep": 7}, "other": 8}
        self.assertEqual(json.loads(settings.read_bytes()), expected)
        restarted = self.replay([SETTINGS], until=2.0)
        self.expect_rendered(restarted, text="Appearance", within="settings-nav-appearance")
        self.assertEqual(json.loads(settings.read_bytes()), expected)
        empty_hint = self.replay([SETTINGS], until=2.0)
        # Native `El::help` is hover-triggered (AppKit owns the macOS surface); the
        # Rune replay tree exposes its copy as help metadata, not a persistent tooltip node.
        installed_row = next(
            node for node in empty_hint["elements"]
            if node.get("key") == "settings-language-packs-installed"
        )
        self.assertEqual(installed_row.get("help"), "No external language packs installed yet.")

    @unittest.skipUnless(sys.platform.startswith("linux") or sys.platform == "darwin",
                         "stock installed-language sample host is Linux/macOS only")
    def test_settings_installed_language_samples_translate_only_the_preview(self):
        self._assert_installed_language_samples_translate_only_the_preview("light")

    @unittest.skipUnless(sys.platform.startswith("linux") or sys.platform == "darwin",
                         "stock installed-language sample host is Linux/macOS only")
    def test_settings_installed_language_samples_translate_only_the_preview_dark(self):
        self._assert_installed_language_samples_translate_only_the_preview("dark")

    def _assert_installed_language_samples_translate_only_the_preview(self, theme):
        settings = self.root / "settings.json"
        settings.write_bytes((
            '{"ui":{"language":"en","nativeCustomLanguage":"ja","themeMode":"%s"}}' % theme
        ).encode("utf-8"))
        pack = self.root / "language-packs" / "ja"
        pack.mkdir(parents=True)
        manifest = pack / "manifest.json"
        core = pack / "core.json"
        manifest.write_text('{"packVersion":1,"code":"ja","label":"Japanese","version":"1.0.0"}',
                            encoding="utf-8")
        core.write_text('{"common.cancel":"キャンセル"}', encoding="utf-8")
        before = {file: file.read_bytes() for file in (settings, manifest, core)}
        row_id = "native-language-sample-ja"
        owned = [SETTINGS, tap(1.8, row_id)]
        tree = self.replay(owned, until=3.2)
        self.expect_rendered(tree, key=row_id)
        self.expect_rendered(tree, key="native-language-sample-text-cancel", text="キャンセル")
        self.expect_rendered(tree, key="native-language-sample-text-save", text="Save")
        self.expect_rendered(tree, key="native-language-sample-only")
        self.expect_rendered(tree, text="Appearance", within="settings-nav-appearance")
        other = self.replay([*owned, tap(3.5, "settings-nav-appearance")], until=4.9)
        self.assertFalse(visible(other, key="native-language-sample-result"))
        self.expect_rendered(other, text="Appearance", within="settings-nav-appearance")
        self.assertEqual({file: file.read_bytes() for file in before}, before)

    def test_settings_general_displays_the_desktop_release_version(self):
        self._assert_general_displays_the_desktop_release_version("light")

    def test_settings_general_displays_the_desktop_release_version_dark(self):
        self._assert_general_displays_the_desktop_release_version("dark")

    def _assert_general_displays_the_desktop_release_version(self, theme):
        # Independent oracle: the Tauri desktop app reads this product version;
        # the native executable must not display the Rune host crate's version.
        repo = Path(__file__).resolve().parents[2]
        config = repo / "crates" / "datazen-desktop" / "tauri.conf.json"
        version = json.loads(config.read_text(encoding="utf-8"))["version"]
        self.assertIsInstance(version, str)
        self.assertTrue(version.strip())
        settings = self.root / "settings.json"
        original = ('{"ui":{"language":"en","themeMode":"%s"},"keep":"sentinel"}' % theme).encode("utf-8")
        settings.write_bytes(original)

        general = self.replay([SETTINGS], until=2.2)
        self.expect_rendered(general, key="settings-app-version", within="settings-section-general")
        self.expect_rendered(general, text=f"DataZen v{version}", within="settings-app-version")
        self.expect_rendered(general, key="update-section", within="settings-section-general")
        self.expect_rendered(general, key="update-variant", text="Current build: custom",
                             within="update-section")
        self.expect_rendered(general, key="update-open-releases", within="update-section")
        language = self._settled_rect(general, "settings-language-row")
        update = self._settled_rect(general, "update-section")
        update_title = self._settled_rect(general, "update-section-title")
        variant = self._settled_rect(general, "update-variant")
        releases = self._settled_rect(general, "update-open-releases")
        about = self._settled_rect(general, "settings-app-version")
        self.assertGreaterEqual(about[1], language[1] + language[3])
        self.assertGreaterEqual(about[1], update[1] + update[3])
        self.assertAlmostEqual(variant[1], update_title[1] + update_title[3] + 20.0, delta=0.1)
        self.assertAlmostEqual(releases[1], variant[1] + variant[3] + 20.0, delta=0.1)
        self.assertAlmostEqual(about[1], releases[1] + releases[3] + 20.0, delta=0.1)
        self.assertFalse(visible(general, key="settings-favorites"))

        release_link = self.replay(
            [SETTINGS, tap(1.5, "update-open-releases")],
            until=2.2,
            stderr_contains=(
                "rune: open_url https://github.com/flyxl/datazen/releases "
                "(headless: not opened)"
            ),
        )
        self.expect_rendered(release_link, key="update-open-releases")

        appearance = self.replay([SETTINGS, tap(1.5, "settings-nav-appearance")], until=2.8)
        self.expect_rendered(appearance, key="appearance-color-scheme-select-trigger")
        self.assertFalse(visible(appearance, key="settings-app-version"))
        self.assertEqual(settings.read_bytes(), original, "reading the app version is read-only")

    def test_settings_language_changes_other_ui_labels_and_survives_restart(self):
        settings = self.root / "settings.json"
        trigger = "settings-language-select-trigger"
        appearance = "settings-nav-appearance"
        opened = [SETTINGS, tap(1.5, trigger)]
        choices = self.replay(opened, until=2.5)
        self.expect_rendered(choices, text="外观", within=appearance)
        self.expect_rendered(choices, text="简体中文", within=trigger)
        self.expect_rendered(choices, key="option0")
        self.expect_rendered(choices, text="English", within="option0")
        self.expect_rendered(choices, key="option1")
        self.assertFalse(visible(choices, key="option2"))
        self.assertFalse(settings.exists(), "opening the selector must not save")

        changed = self.replay([*opened, tap(2.8, "option0")], until=4.2)
        self.expect_rendered(changed, text="Appearance", within=appearance)
        self.assertFalse(visible(changed, text="外观", within=appearance))
        self.assertFalse(visible(changed, key="settings-error"))
        self.assertEqual(json.loads(settings.read_text())["ui"]["language"], "en")

        restarted = self.replay([SETTINGS, tap(1.5, appearance)], until=2.8)
        self.expect_rendered(restarted, key="appearance-color-scheme-select-trigger")
        self.expect_rendered(restarted, text="Appearance", within=appearance)

        back = self.replay([*opened, tap(2.8, "option1")], until=4.2)
        self.expect_rendered(back, text="外观", within=appearance)
        self.assertEqual(json.loads(settings.read_text())["ui"]["language"], "zh-CN")
        restored = self.replay([SETTINGS], until=2.2)
        self.expect_rendered(restored, text="外观", within=appearance)
        self.expect_rendered(restored, key="settings-language-packs-title")
        self.expect_rendered(restored, text="语言包", within="settings-language-packs-title")

    def test_settings_language_menu_tracks_the_trigger_in_light_mode(self):
        self._assert_language_menu_tracks_the_trigger("light", "#f1f5f9ff")

    def test_settings_language_menu_tracks_the_trigger_in_dark_mode(self):
        self._assert_language_menu_tracks_the_trigger("dark", "#0e121bff")

    def _assert_language_menu_tracks_the_trigger(self, theme, expected_fill):
        path = self.root / "settings.json"
        initial = ('{"ui":{"language":"en","themeMode":"%s"},"keep":"sentinel"}' % theme).encode("utf-8")
        path.write_bytes(initial)
        trigger = "settings-language-select-trigger"
        menu = "settings-language-select-content"
        opened = [SETTINGS, tap(1.5, trigger)]

        widths = []
        for size in ("1440x900", "800x660"):
            tree = self.replay(opened, until=2.5, size=size)
            field = self._settled_rect(tree, trigger)
            popup = self._settled_rect(tree, menu)
            widths.append(field[2])
            self.assertAlmostEqual(popup[0], field[0], delta=.5)
            self.assertAlmostEqual(popup[2], field[2], delta=.5)
            self.assertAlmostEqual(popup[1] - field[1] - field[3], 4, delta=.5)
            self.assertEqual([e["fill"] for e in tree["elements"]
                              if e.get("key") == menu and not e.get("exiting")],
                             [expected_fill])
            self.expect_rendered(tree, text="English", within="option0")
            self.expect_rendered(tree, text="简体中文", within="option1")
        self.assertLess(widths[1], widths[0], "the narrower viewport really resizes the field")
        self.assertEqual(path.read_bytes(), initial, "opening the fitted menu is read-only")

        cancelled = self.replay([*opened, key(2.4, "Escape")], until=3.2)
        self.assertFalse(visible(cancelled, key=menu))
        self.assertTrue(any(e.get("key") == trigger and e.get("focused")
                            for e in cancelled["elements"]))
        self.assertEqual(path.read_bytes(), initial)

    def test_light_log_level_return_opens_without_saving_then_keyboard_can_choose(self):
        self._assert_log_level_return_journey("light")

    def test_dark_log_level_return_opens_without_saving_then_keyboard_can_choose(self):
        self._assert_log_level_return_journey("dark")

    def _assert_log_level_return_journey(self, theme):
        path = self.root / "settings.json"
        initial = b'{"logLevel":"info","ui":{"language":"en","themeMode":"%s"},"keep":"sentinel"}' % theme.encode("ascii")
        path.write_bytes(initial)
        trigger = "settings-log-level-trigger"
        popup = "settings-log-level-content"
        # Pointer followed by Escape leaves the real closed combobox focused.
        focus = [SETTINGS, tap(1.4, "settings-nav-logging"), tap(2.3, trigger), key(3, "Escape")]
        opened = [*focus, key(3.7, "Enter")]
        widths = []
        for size in ("1440x900", "800x660"):
            tree = self.replay(opened, until=4.4, size=size)
            self.expect_rendered(tree, key=popup)
            self.assertTrue(any(e.get("role") == "option" and e.get("label") == "Info"
                                and e.get("focused") and not e.get("exiting")
                                for e in tree["elements"]))
            field = self._settled_rect(tree, trigger)
            menu = self._settled_rect(tree, popup)
            widths.append(field[2])
            self.assertAlmostEqual(menu[0], field[0], delta=.5)
            self.assertAlmostEqual(menu[2], field[2], delta=.5)
            self.assertAlmostEqual(menu[1] - field[1] - field[3], 4, delta=.5)
            self.assertEqual(path.read_bytes(), initial, "opening via Return must not write")
        self.assertLess(widths[1], widths[0], "native Logging popup follows a narrower actual field")

        canceled = self.replay([*opened, key(4.55, "Escape")], until=5.25)
        self.assertFalse(visible(canceled, key=popup))
        self.assertTrue(any(e.get("key") == trigger and e.get("focused")
                            for e in canceled["elements"]))
        self.assertEqual(path.read_bytes(), initial)

        chosen = self.replay(
            [*opened, key(4.5, "Home"), key(4.85, "Down"), key(5.2, "Enter")], until=6.0)
        self.assertFalse(visible(chosen, key=popup))
        self.expect_rendered(chosen, text="Debug", within=trigger)
        saved = json.loads(initial)
        saved["logLevel"] = "debug"
        self.assertEqual(json.loads(path.read_bytes()), saved)

    def test_stock_editor_font_size_slider_is_named_and_persists_keyboard_change(self):
        path = self.root / "settings.json"
        initial = b'{"editorFontSize":17,"ui":{"language":"en","themeMode":"light"},"keep":"sentinel"}'
        path.write_bytes(initial)
        slider = "settings-font-size"
        edit = [SETTINGS, tap(1.4, "settings-nav-editor")]
        before = self.replay(edit, until=2.2)
        named = [node for node in before["elements"]
                 if node.get("key") == slider and node.get("role") == "slider"
                 and node.get("label") == "Font Size" and not node.get("exiting")]
        self.assertEqual(len(named), 1, "the actual mounted range should have a localized name")
        self.expect_rendered(before, text="17px", within="settings-font-size-row")
        self.assertEqual(path.read_bytes(), initial)

        changed = self.replay([*edit, tap(2.3, slider), key(3.1, "End")], until=4.0)
        self.expect_rendered(changed, text="24px", within="settings-font-size-row")
        self.assertTrue(any(node.get("key") == slider and node.get("focused")
                            for node in changed["elements"]))
        expected = json.loads(initial)
        expected["editorFontSize"] = 24
        self.assertEqual(json.loads(path.read_bytes()), expected)
        restarted = self.replay(edit, until=2.2)
        self.expect_rendered(restarted, text="24px", within="settings-font-size-row")
        self.assertEqual(json.loads(path.read_bytes()), expected)

    def test_settings_unsupported_saved_locale_falls_back_without_rewriting_file(self):
        settings = self.root / "settings.json"
        previous = '{"ui":{"language":"fr","queryMaxRows":23},"keep":"sentinel"}'
        settings.write_text(previous, encoding="utf-8")
        tree = self.replay([SETTINGS], until=2.3)
        self.expect_rendered(tree, text="外观", within="settings-nav-appearance")
        self.expect_rendered(tree, text="简体中文", within="settings-language-select-trigger")
        self.assertEqual(settings.read_text(encoding="utf-8"), previous)

        choice = self.replay([
            SETTINGS, tap(1.5, "settings-language-select-trigger"), tap(2.8, "option0"),
        ], until=4.2)
        self.expect_rendered(choice, text="Appearance", within="settings-nav-appearance")
        self.assertEqual(json.loads(settings.read_text(encoding="utf-8")), {
            "ui": {"language": "en", "queryMaxRows": 23}, "keep": "sentinel",
        })

    def test_settings_language_failed_save_does_not_switch_rendered_language(self):
        blocked = self.root / "settings.json"
        blocked.mkdir()
        sentinel = blocked / "keep"
        sentinel.write_text("unchanged", encoding="utf-8")
        tree = self.replay([
            SETTINGS, tap(1.5, "settings-language-select-trigger"), tap(2.8, "option0"),
        ], until=4.4)
        self.expect_rendered(tree, key="settings-error")
        self.expect_rendered(tree, text="外观", within="settings-nav-appearance")
        self.expect_rendered(tree, text="简体中文", within="settings-language-select-trigger")
        self.assertFalse(visible(tree, key="option0"))
        self.assertEqual(sentinel.read_text(encoding="utf-8"), "unchanged")
        self.assertEqual(list(blocked.iterdir()), [sentinel])

    def test_light_appearance_heading_hover_explains_the_supported_theme_controls(self):
        path = self.root / "settings.json"
        initial = b'{"ui":{"language":"en","themeMode":"light"},"keep":"sentinel"}'
        path.write_bytes(initial)
        mark = "appearance-section-title-hint-mark"
        scheme = "appearance-color-scheme-select-trigger"
        label = (
            "Themes come from installed extensions. Click a card to apply it; "
            "manage installation on the Extensions page."
        )
        route = [SETTINGS, tap(1.4, "settings-nav-appearance")]
        hover = [*route, {"t": 2.4, "type": "move", "key": mark}]

        idle = self.replay(route, until=2.2)
        self.assertNotIn("tooltip", idle)
        field = self._settled_rect(idle, scheme)
        box = self._settled_rect(idle, mark)
        self.assertEqual(box[2:], [16, 16])

        shown = self.replay(hover, until=4.0)
        tooltip = shown["tooltip"]
        self.assertEqual(tooltip["text"], label)
        x, y, w, h = tooltip["rect"]
        self.assertGreater(w, 0)
        self.assertGreater(h, 0)
        self.assertGreaterEqual(x, 0)
        self.assertGreaterEqual(y, 0)
        self.assertLessEqual(y + h, box[1])
        self.assertEqual(self._settled_rect(shown, scheme), field)
        self.expect_rendered(shown, key="appearance-theme-select-trigger")
        self.expect_rendered(shown, text="Built-in default", within="appearance-theme-select-trigger")

        left = self.replay([*hover, {"t": 4.1, "type": "move", "x": 1408, "y": 870}], until=4.8)
        self.assertNotIn("tooltip", left)
        self.assertEqual(self._settled_rect(left, scheme), field)
        self.assertEqual(path.read_bytes(), initial, "informational help makes no settings write")

    def test_settings_color_scheme_menu_fits_its_light_trigger_and_escape_does_not_save(self):
        path = self.root / "settings.json"
        initial = b'{"ui":{"language":"en","themeMode":"light"},"keep":"sentinel"}'
        path.write_bytes(initial)
        scheme = "appearance-color-scheme-select-trigger"
        popup = "appearance-color-scheme-select-content"
        opened = [SETTINGS, tap(1.4, "settings-nav-appearance"), tap(2.3, scheme)]

        widths = []
        for size in ("1440x900", "800x660"):
            tree = self.replay(opened, until=3.1, size=size)
            field = self._settled_rect(tree, scheme)
            menu = self._settled_rect(tree, popup)
            widths.append(field[2])
            self.assertAlmostEqual(menu[0], field[0], delta=.5)
            self.assertAlmostEqual(menu[2], field[2], delta=.5)
            self.assertAlmostEqual(menu[1] - (field[1] + field[3]), 4, delta=.5)
            for index, label in enumerate(("Light", "Dark", "System")):
                self.expect_rendered(tree, text=label, within=f"option{index}")
            self.assertTrue(any(e.get("key") == "option0" and e.get("focused")
                                for e in tree["elements"]))
        self.assertLess(widths[1], widths[0], "the narrower viewport resizes the real field")
        self.assertEqual(path.read_bytes(), initial, "opening the menu does not save")

        cancelled = self.replay([*opened, key(3.1, "Escape")], until=4)
        self.assertFalse(visible(cancelled, key=popup))
        self.assertTrue(any(e.get("key") == scheme and e.get("focused")
                            for e in cancelled["elements"]))
        self.assertEqual(path.read_bytes(), initial, "Escape leaves the profile untouched")

    def test_behavior_safe_mode_is_default_on_and_persists_on_restart(self):
        """The real Behavior switch owns only the native safety preference."""
        config = self.root / "settings.json"
        ui = {"language": "en", "themeMode": "light"}
        sentinel = {"exact": ["leave", 17, {"ordered": True}]}
        config.write_text(json.dumps({"ui": ui, "unrelatedFixture": sentinel}), encoding="utf-8")
        before = config.read_bytes()
        route = [SETTINGS, tap(1.4, "settings-nav-behavior")]
        switch = "settings-safe-mode-switch"

        def checked(tree, expected):
            def walk(node):
                if node.get("key") == switch:
                    return node.get("states", [])
                for child in node.get("children", []):
                    result = walk(child)
                    if result is not None:
                        return result
                return None
            self.expect_rendered(tree, key=switch)
            self.assertIn("checked" if expected else "unchecked", walk(tree["accessibility"]) or [])
            self.assertFalse(visible(tree, key="settings-behavior-error"))

        checked(self.replay(route, until=3.3, size="960x640"), True)
        self.assertEqual(config.read_bytes(), before, "default read must not persist anything")
        checked(self.replay([*route, tap(2.7, switch)], until=4.0, size="960x640"), False)
        self.assertEqual(json.loads(config.read_text(encoding="utf-8")),
                         {"ui": ui, "unrelatedFixture": sentinel, "safeMode": False})
        saved = config.read_bytes()
        checked(self.replay(route, until=3.3), False)
        self.assertEqual(config.read_bytes(), saved, "fresh process must read the canonical key without rewriting")
        checked(self.replay([*route, tap(2.7, switch)], until=4.0), True)
        self.assertEqual(json.loads(config.read_text(encoding="utf-8")),
                         {"ui": ui, "unrelatedFixture": sentinel, "safeMode": True})
        restored = config.read_bytes()
        checked(self.replay(route, until=3.3), True)
        self.assertEqual(config.read_bytes(), restored)

    def test_settings_theme_persists_after_relaunch(self):
        path = self.root / "settings.json"
        path.write_text(json.dumps({"ui": {"language": "en", "themeMode": "light"}}),
                        encoding="utf-8")
        initial = path.read_bytes()
        appearance = tap(1.4, "settings-nav-appearance")
        scheme = "appearance-color-scheme-select-trigger"
        pack = "appearance-theme-select-trigger"
        closed = [SETTINGS, appearance]
        opened = [*closed, tap(2.3, scheme)]
        choices = self.replay(opened, until=3.1)
        self.expect_rendered(choices, text="Light", within=scheme)
        self.expect_rendered(choices, text="Light", within="option0")
        self.expect_rendered(choices, text="Dark", within="option1")
        self.expect_rendered(choices, text="System", within="option2")
        self.expect_rendered(choices, text="Built-in default", within=pack)
        self.assertEqual(path.read_bytes(), initial, "opening the real scheme selector does not save")

        dark = self.replay([*opened, tap(3.4, "option1")], until=4.6)
        self.assertFalse(visible(dark, key="option1"))
        self.expect_rendered(dark, text="Dark", within=scheme)
        settings = json.loads(path.read_text(encoding="utf-8"))
        self.assertEqual(settings["ui"]["themeMode"], "dark")
        self.assertEqual(settings["ui"]["language"], "en")
        self.assertNotIn("themeDark", settings["ui"], "the current selector writes the canonical mode")

        saved = path.read_bytes()
        relaunched = self.replay(closed, until=2.8)
        self.expect_rendered(relaunched, text="Dark", within=scheme)
        self.expect_rendered(relaunched, text="Built-in default", within=pack)
        titlebar = [node for node in relaunched["elements"] if node.get("key") == "datazen-titlebar"]
        self.assertEqual([node["fill"] for node in titlebar], ["#0a0d14ff"],
                         "the reopened host uses the saved mode, not only the select label")
        self.assertEqual(path.read_bytes(), saved, "relaunch reads, but does not rewrite, the selection")

    def test_settings_theme_failed_save_keeps_previous_choice_and_reports_error(self):
        blocked = self.root / "settings.json"
        blocked.mkdir()
        sentinel = blocked / "keep"
        sentinel.write_bytes(b"unchanged")
        scheme = "appearance-color-scheme-select-trigger"
        popup = "appearance-color-scheme-select-content"
        enter_appearance = [SETTINGS, tap(1.4, "settings-nav-appearance")]
        open_scheme = [*enter_appearance, tap(2.3, scheme)]

        def identity(path):
            info = path.lstat()
            return (info.st_dev, info.st_ino, info.st_mode, info.st_size,
                    info.st_mtime_ns, info.st_ctime_ns)

        blocked_identity, sentinel_identity = identity(blocked), identity(sentinel)

        def expect_file_blocker_intact():
            self.assertTrue(blocked.is_dir())
            self.assertEqual(identity(blocked), blocked_identity)
            self.assertEqual(identity(sentinel), sentinel_identity)
            self.assertEqual(sentinel.read_bytes(), b"unchanged")
            self.assertEqual(list(blocked.iterdir()), [sentinel])

        def expect_previous_scheme(tree):
            expected = [label for label in ("System", "跟随系统")
                        if visible(tree, text=label, within=scheme)]
            self.assertEqual(len(expected), 1, "missing settings default to actual System mode")
            self.assertIs(tree["dark_system"], True, "the native replay runs with dark system appearance")
            for selector in ("datazen-titlebar", scheme, "appearance-theme-select-trigger"):
                painted = [node["fill"] for node in tree["elements"]
                           if node.get("key") == selector and not node.get("exiting")
                           and node.get("opacity", 0) > .95 and min(node["rect"][2:]) > 0]
                self.assertEqual(painted, ["#0a0d14ff"], selector)
            return expected[0]

        before = self.replay(enter_appearance, until=2.2)
        self.expect_rendered(before, key="settings-section-appearance")
        before_label = expect_previous_scheme(before)
        self.assertFalse(visible(before, key="settings-error"))
        self.assertFalse(visible(before, key=popup))
        expect_file_blocker_intact()

        options = self.replay(open_scheme, until=3.1)
        self.expect_rendered(options, key="option0", within=popup)
        light_label = {"System": "Light", "跟随系统": "浅色"}[before_label]
        self.expect_rendered(options, text=light_label, within="option0")
        self.assertFalse(visible(options, key="settings-error"))
        expect_file_blocker_intact()

        tree = self.replay([*open_scheme, tap(3.4, "option0")], until=4.8)
        self.expect_rendered(tree, key="settings-error")
        self.expect_rendered(tree, key="appearance-error", within="settings-error")
        pack_box = self._settled_rect(tree, "appearance-theme-select-trigger")
        error_box = self._settled_rect(tree, "settings-error")
        footer = self._settled_rect(tree, "appearance-section-more")
        self.assertAlmostEqual(error_box[1] - pack_box[1] - pack_box[3], 12, delta=1)
        self.assertAlmostEqual(footer[1] - error_box[1] - error_box[3], 32, delta=1)
        error_text = next(node["text"] for node in tree["elements"]
                          if node.get("key") == "appearance-error" and not node.get("exiting"))
        self.assertIn("The preference could not be saved.", error_text)
        self.assertNotIn(str(blocked), error_text)
        self.assertEqual(expect_previous_scheme(tree), before_label)
        self.assertFalse(visible(tree, text=light_label, within=scheme))
        self.assertFalse(visible(tree, key=popup))
        expect_file_blocker_intact()

        # As in React, leaving unmounts Appearance and retires its error.
        revisit = self.replay([
            *open_scheme, tap(3.4, "option0"), tap(4.6, "settings-nav-general"),
            tap(5.7, "settings-nav-appearance"),
        ], until=6.7)
        self.assertFalse(visible(revisit, key="settings-error"))
        self.assertFalse(visible(revisit, key="appearance-error"))
        self.assertEqual(expect_previous_scheme(revisit), before_label)
        expect_file_blocker_intact()

    def test_native_simple_auto_chart_persists_and_keeps_unsupported_results_in_table(self):
        fixture(self.store, self.db)
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        before_db = self.db.read_bytes()
        config = self.root / "settings.json"
        original = {"ui": {"language": "en", "themeMode": self.env.get("DATAZEN_NATIVE_THEME", "light")},
                    "keep": {"sentinel": 61}}
        config.write_text(json.dumps(original), encoding="utf-8")
        before = config.read_bytes()
        route = [SETTINGS, DATA_SETTINGS]
        switch = "settings-auto-chart"

        def checked(tree, expected):
            self.expect_rendered(tree, key=switch)
            self.expect_rendered(tree, text="Auto-switch to chart (simple results)",
                                 within=f"{switch}-row")
            def walk(node):
                yield node
                for child in node.get("children", ()):
                    yield from walk(child)
            nodes = [node for node in walk(tree["accessibility"]) if node.get("key") == switch]
            self.assertEqual(len(nodes), 1)
            self.assertEqual(nodes[0]["role"], "switch")
            self.assertEqual("checked" in nodes[0].get("states", ()), expected)

        positive = query_steps("SELECT 'alpha' AS label, 2 AS total UNION ALL SELECT 'beta',5;")
        scroll_to_chart = {
            "t": 1.9, "type": "wheel", "key": "settings-content-scroll-area", "dy": -1200,
        }

        def open_chart_setting(actions=(), *, until=3.1):
            return self.replay([*route, scroll_to_chart, *actions], until=until)

        checked(open_chart_setting(), False)
        self.assertEqual(config.read_bytes(), before)
        default = self.replay(positive, until=10.6)
        self.expect_rendered(default, key="result-grid")
        self.assertFalse(visible(default, key="result-chart"))

        checked(open_chart_setting([tap(2.6, switch)], until=3.9), True)
        enabled = {**original, "autoChartOnQuery": True}
        self.assertEqual(json.loads(config.read_bytes()), enabled)
        checked(open_chart_setting(), True)
        chart = self.replay(positive, until=10.6)
        self.expect_rendered(chart, key="result-chart")
        self.expect_rendered(chart, key="pie-chart", within="result-chart")
        self.expect_rendered(chart, text="alpha", within="pie-chart-legend")
        self.expect_rendered(chart, text="beta", within="pie-chart-legend")
        self.assertFalse(visible(chart, key="result-grid"))
        self.assertFalse(visible(chart, key="data-table-export"))
        override = self.replay([*positive, tap(10.8, "result-workspace-view-table")], until=11.9)
        self.expect_rendered(override, text="2", within="result-cell-0-1")
        self.assertFalse(visible(override, key="result-chart"))
        self.assertEqual(json.loads(config.read_bytes()), enabled)

        for unsupported, expected in [
            ("SELECT 'text' AS label, '42' AS total;", "42"),
            ("SELECT 'signed' AS label, -2 AS total;", "-2"),
            ("SELECT 'decimal' AS label, 2.5 AS total;", "2.5"),
        ]:
            with self.subTest(sql=unsupported):
                table = self.replay(query_steps(unsupported), until=10.6)
                self.expect_rendered(table, text=expected, within="result-cell-0-1")
                self.assertFalse(visible(table, key="result-chart"))

        capped = {**enabled, "ui": {**enabled["ui"], "queryMaxRows": 1}}
        config.write_text(json.dumps(capped), encoding="utf-8")
        table = self.replay(positive, until=10.6)
        self.expect_rendered(table, key="result-truncated")
        self.expect_rendered(table, text="2", within="result-cell-0-1")
        self.assertFalse(visible(table, key="result-chart"))
        self.assertEqual(json.loads(config.read_bytes()), capped)
        config.write_text(json.dumps(enabled), encoding="utf-8")

        collision = config.with_suffix(".json.tmp")
        collision.mkdir()
        try:
            blocked = open_chart_setting([tap(2.6, switch)], until=3.9)
            checked(blocked, True)
            self.expect_rendered(blocked, text="Could not save the automatic chart setting.",
                                 within="settings-error")
            self.assertEqual(json.loads(config.read_bytes()), enabled)
        finally:
            collision.rmdir()
        checked(open_chart_setting([tap(2.6, switch)], until=3.9), False)
        self.assertEqual(json.loads(config.read_bytes()), {**original, "autoChartOnQuery": False})
        self.expect_rendered(self.replay(positive, until=10.6), key="result-grid")
        self.assertEqual(self.db.read_bytes(), before_db)

    def test_extensions_registered_redis_settings_persist_without_exposing_unknown_fields(self):
        theme = os.environ.get("DATAZEN_NATIVE_THEME", "light")
        if theme not in {"light", "dark"}:
            raise AssertionError("DATAZEN_NATIVE_THEME must be light or dark")
        path = self.root / "settings.json"
        checkbox = "driver-settings-capability-redis-0-toggle"
        routing = "driver-settings-capability-redis-1"
        trigger = f"{routing}-select-trigger"
        popup = f"{routing}-select-content"
        for locale, heading, routing_label, selected_label, alternate_label, flush_hint in [
            ("en", "EXTENSIONS", "Cluster routing", "Pinned node — target one cluster node",
             "Auto — follow MOVED / ASK", "Dangerous. Off by default."),
            ("zh-CN", "扩展", "集群路由", "固定节点 — 指向单个集群节点",
             "自动 — 跟随 MOVED / ASK", "此操作具有破坏性，默认关闭。"),
        ]:
            with self.subTest(locale=locale):
                before = json.dumps({"ui": {"language": locale, "themeMode": theme},
                                     "driverSettings": {"redis": {"clusterRouting": "pinnedNode",
                                                                  "allowFlush": True},
                                                        "unknown": {"enabled": True}},
                                     "other": [42]}).encode()
                path.write_bytes(before)
                tree = self.replay([SETTINGS, tap(1.4, "settings-nav-extensions")], until=2.6)
                self.expect_rendered(tree, text=heading, within="driver-settings-title")
                self.expect_rendered(tree, key="driver-settings-block-redis")
                self.expect_rendered(tree, key=checkbox)
                self.assertTrue(any(node.get("key") == checkbox and node.get("role") == "checkbox"
                                    and node.get("label") == ("Allow FLUSHDB / FLUSHALL" if locale == "en"
                                                                else "允许 FLUSHDB / FLUSHALL")
                                    and node.get("description") == flush_hint for node in tree["elements"]))
                self.expect_rendered(tree, key=f"{routing}-label", text=routing_label)
                self.expect_rendered(tree, key=trigger)
                self.expect_rendered(tree, text=selected_label, within=trigger)
                self.assertFalse(visible(tree, key="driver-settings-block-unknown"))
                self.assertFalse(visible(tree, key="driver-settings-empty"))
                self.assertFalse(visible(tree, key="driver-settings-saved"))
                driver_nodes = [e for e in tree["elements"] if
                                "driver-settings-block-redis" in e["path"] and not e.get("exiting")]
                self.assertTrue(driver_nodes)
                self.assertTrue(any(e.get("focusable") or e.get("role") == "checkbox"
                                    for e in driver_nodes))
                self.assertEqual(path.read_bytes(), before, "opening the form never normalizes settings")

                opened = self.replay(
                    [SETTINGS, tap(1.4, "settings-nav-extensions"), tap(2.2, trigger)],
                    until=3.1,
                )
                self.expect_rendered(opened, key=popup)
                self.expect_rendered(opened, text=alternate_label, within=popup)
                self.expect_rendered(opened, text=selected_label, within=popup)
                self.assertEqual(path.read_bytes(), before, "opening routing choices never writes")
                canceled = self.replay(
                    [SETTINGS, tap(1.4, "settings-nav-extensions"), tap(2.2, trigger),
                     key(3.0, "Escape")],
                    until=3.8,
                )
                self.assertFalse(visible(canceled, key=popup))
                self.assertTrue(any(e.get("key") == trigger and e.get("focused")
                                    for e in canceled["elements"]))
                self.assertEqual(path.read_bytes(), before, "Escape leaves routing unchanged")

                changed = self.replay(
                    [SETTINGS, tap(1.4, "settings-nav-extensions"), tap(2.2, checkbox)],
                    until=3.0,
                )
                self.assertFalse(visible(changed, key="driver-settings-error"))
                saved = json.loads(path.read_bytes())
                self.assertIs(saved["driverSettings"]["redis"]["allowFlush"], False)
                self.assertEqual(saved["driverSettings"]["redis"]["clusterRouting"], "pinnedNode")
                self.assertEqual(saved["driverSettings"]["unknown"], {"enabled": True})
                self.assertEqual(saved["other"], [42])

                restarted = self.replay(
                    [SETTINGS, tap(1.4, "settings-nav-extensions"), tap(2.2, checkbox)],
                    until=3.0,
                )
                saved_after_restart = json.loads(path.read_bytes())
                self.assertIs(saved_after_restart["driverSettings"]["redis"]["allowFlush"], True)
                self.assertEqual(saved_after_restart["driverSettings"]["redis"]["clusterRouting"], "pinnedNode")
                self.assertEqual(saved_after_restart["driverSettings"]["unknown"], {"enabled": True})
                self.assertEqual(saved_after_restart["other"], [42])
                self.expect_rendered(restarted, text=selected_label, within=trigger)

    def test_settings_page_size_and_query_limit_survive_restart(self):
        # These journeys assert the localized trigger caption as well as disk
        # values; pin English rather than depending on stock's locale fallback.
        self.root.joinpath("settings.json").write_text(
            json.dumps({"ui": {"language": "en"}}), encoding="utf-8")
        tree = self.replay([
            SETTINGS, DATA_SETTINGS, *open_custom_page_size(2.1),
            *fill(3.35, "settings-page-size-input", "17"), tap(4.45, "settings-page-size-set"),
            {"t": 4.8, "type": "wheel", "key": "settings-content", "dy": -1200},
            {"t": 5.2, "type": "wheel", "key": "settings-content", "dy": -1200},
            tap(5.55, "settings-limit-select-results"), *open_custom_result_limit(6.0),
            *fill(7.3, "settings-max-rows-input", "23"), tap(8.45, "settings-max-rows-set"),
        ], until=9.55)
        self.assertFalse(visible(tree, key="settings-error"))
        ui = json.loads((self.root / "settings.json").read_text())["ui"]
        self.assertEqual((ui["tablePageSize"], ui["queryMaxRows"]), (17, 23))
        tree = self.replay([SETTINGS, DATA_SETTINGS], until=2.5)
        self.expect_rendered(tree, text="17 rows", within=PAGE_SIZE)
        tree = self.replay([
            SETTINGS, DATA_SETTINGS,
            {"t": 1.9, "type": "wheel", "key": "settings-content", "dy": -1200},
        ], until=2.8)
        self.expect_rendered(tree, text="23 rows", within=RESULT_LIMIT)

    def test_settings_page_size_preset_persists_without_changing_the_query_limit(self):
        config = self.root / "settings.json"
        initial = json.dumps({"ui": {"language": "en", "tablePageSize": 17, "queryMaxRows": 23}})
        config.write_text(initial, encoding="utf-8")
        preset = "settings-page-size-preset-trigger"

        cancelled = self.replay([
            SETTINGS, DATA_SETTINGS, tap(2.1, preset), key(3.3, "Escape"),
        ], until=4.3)
        self.expect_rendered(cancelled, text="17 rows", within=PAGE_SIZE)
        self.assertEqual(config.read_text(encoding="utf-8"), initial)

        applied = self.replay([
            SETTINGS, DATA_SETTINGS, tap(2.1, preset),
            key(2.8, "Escape"), key(3.3, "Enter"), tap(4.1, "option1"),
        ], until=5.1)
        self.expect_rendered(applied, text="50 rows", within=PAGE_SIZE)
        ui = json.loads(config.read_text(encoding="utf-8"))["ui"]
        self.assertEqual((ui["tablePageSize"], ui["queryMaxRows"]), (50, 23))

        result_limit = self.replay([
            SETTINGS, DATA_SETTINGS,
            {"t": 1.9, "type": "wheel", "key": "settings-content-scroll-area", "dy": -1200},
        ], until=2.8)
        self.expect_rendered(result_limit, text="23 rows", within=RESULT_LIMIT)

        restarted = self.replay([SETTINGS, DATA_SETTINGS], until=2.5)
        self.expect_rendered(restarted, text="50 rows", within=PAGE_SIZE)
        self.expect_rendered(restarted, key=preset)

    def test_settings_navigation_changes_real_grid_page_boundary_after_restart(self):
        fixture(self.store, self.db)
        with sqlite3.connect(self.db) as connection:
            connection.execute("DELETE FROM customers")
            connection.executemany("INSERT INTO customers VALUES (?, ?)",
                                   [(i, f"row-{i:02}") for i in range(1, 53)])
            expected = {
                size: connection.execute(
                    "SELECT customer_name FROM customers ORDER BY id LIMIT 1 OFFSET ?",
                    (size,),
                ).fetchone()[0] for size in (17, 25)
            }
        self.root.joinpath("settings.json").write_text(
            json.dumps({"ui": {"language": "en", "tablePageSize": 17, "queryMaxRows": 23}}),
            encoding="utf-8")
        next_page = [*OPEN, tap(5.0, "page-next")]
        first = self.replay(next_page, until=6.9)
        self.expect_rendered(first, key="grid-page-label", text="Page 2 / 4")
        self.expect_rendered(first, text=expected[17], within="cell-0-1")

        changed = self.replay([SETTINGS, DATA_SETTINGS, *open_custom_page_size(2.1),
                               *fill(3.35, "settings-page-size-input", "25"),
                               tap(4.45, "settings-page-size-set")], until=5.7)
        self.expect_rendered(changed, text="25 rows", within=PAGE_SIZE)
        self.assertFalse(visible(changed, key="settings-error"))
        settings = json.loads(self.root.joinpath("settings.json").read_text())["ui"]
        self.assertEqual((settings["tablePageSize"], settings["queryMaxRows"]), (25, 23))

        second = self.replay(next_page, until=6.9)
        self.expect_rendered(second, key="grid-page-label", text="Page 2 / 3")
        self.expect_rendered(second, text=expected[25], within="cell-0-1")

    def test_settings_invalid_page_size_is_not_saved(self):
        tree = self.replay([
            SETTINGS, DATA_SETTINGS, *open_custom_page_size(2.1),
            *fill(3.35, "settings-page-size-input", "abc"),
            tap(4.45, "settings-page-size-set"),
        ], until=5.7)
        self.expect_rendered(tree, key="settings-page-size-custom-error",
                             text="table page size must be a number", within=CUSTOM_PAGE_SIZE)
        self.assertFalse((self.root / "settings.json").exists())

    def test_settings_custom_page_size_discloses_and_cancels_without_writes(self):
        config = self.root / "settings.json"
        initial = json.dumps({"ui": {"language": "en", "tablePageSize": 17, "queryMaxRows": 23}})
        config.write_text(initial, encoding="utf-8")
        route = [SETTINGS, DATA_SETTINGS]
        idle = self.replay(route, until=2.75)
        self.expect_rendered(idle, text="17 rows", within=PAGE_SIZE)
        self.assertFalse(visible(idle, key="settings-page-size-input"))
        self.assertEqual(config.read_text(encoding="utf-8"), initial)

        # Native listbox's End/Enter selects the last disclosed option. The
        # numeric field owns focus before any write or direct field tap.
        keyboard = route + [tap(2.1, PAGE_SIZE), key(2.75, "End"), key(3.1, "Enter")]
        opened = self.replay(keyboard, until=4.1)
        self.expect_rendered(opened, key=CUSTOM_PAGE_SIZE)
        self.assertTrue(any(n.get("focused") and not n.get("exiting")
                            and "settings-page-size-input/" in n["path"] for n in opened["elements"]))
        self.assertEqual(config.read_text(encoding="utf-8"), initial)

        typed = keyboard + [key(3.65, "a", cmd=True), type_text(3.9, "31")]
        for close in (key(4.75, "Escape"), {"t": 4.75, "type": "tap", "x": 1408, "y": 870}):
            dismissed = self.replay([*typed, close], until=5.65)
            self.assertFalse(visible(dismissed, key=CUSTOM_PAGE_SIZE))
            self.expect_rendered(dismissed, text="17 rows", within=PAGE_SIZE)
            self.assertTrue(any(n.get("focused") and not n.get("exiting") and n.get("key") == PAGE_SIZE
                                for n in dismissed["elements"]))
            self.assertEqual(config.read_text(encoding="utf-8"), initial)

        saved = self.replay([*typed, key(4.75, "Enter")], until=5.85)
        self.assertFalse(visible(saved, key=CUSTOM_PAGE_SIZE))
        self.expect_rendered(saved, text="31 rows", within=PAGE_SIZE)
        ui = json.loads(config.read_text(encoding="utf-8"))["ui"]
        self.assertEqual((ui["tablePageSize"], ui["queryMaxRows"]), (31, 23))
        restarted = self.replay(route, until=2.75)
        self.expect_rendered(restarted, text="31 rows", within=PAGE_SIZE)

    def test_filter_grid_matches_sqlite_predicate_and_can_be_cleared(self):
        fixture(self.store, self.db)
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        self.store.chmod(0o600)
        # A writable SQLite session may initialize WAL even if it only reads.
        # Match the read-only visual fixture and keep bytes as a strict oracle.
        self.addCleanup(self.db.chmod, 0o600)
        self.db.chmod(0o400)
        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
            expected = db.execute("SELECT customer_name FROM customers WHERE customer_name = ?",
                                  ("fixture-lin",)).fetchone()[0]
        original = self.db.read_bytes()
        filtered = [*OPEN, *fill(5, "table-quick-filter", "customer_name = 'fixture-lin'"),
                    key(6.1, "Enter")]
        tree = self.replay(filtered, until=7.8)
        self.expect_rendered(tree, key="grid-readonly")
        self.expect_rendered(tree, text=expected, within="data-grid")
        self.assertFalse(visible(tree, text="fixture-ada", within="data-grid"))

        tree = self.replay([*filtered, tap(8, "table-quick-filter"), key(8.35, "a", cmd=True),
                            key(8.6, "Backspace"), key(9, "Enter")], until=10.5)
        self.expect_rendered(tree, text="fixture-ada", within="data-grid")
        self.expect_rendered(tree, text=expected, within="data-grid")
        self.assertEqual(self.db.read_bytes(), original)
        for suffix in ("-wal", "-shm", "-journal"):
            self.assertFalse(self.db.with_name(self.db.name + suffix).exists())

    def _expect_table_header_sort(self, tree, col, name, direction=None):
        keyname = f"head-{col}"
        self.expect_rendered(tree, text=name, within=keyname)
        self.expect_rendered(tree, key=f"head-sort-{direction or 'neutral'}-{col}", within=keyname)

        def find(node):
            if node.get("key") == keyname:
                yield node
            for child in node.get("children", ()):
                yield from find(child)

        headers = list(find(tree["accessibility"]))
        self.assertEqual(len(headers), 1, keyname)
        self.assertEqual(headers[0].get("sort"), direction)

    def test_grid_header_cycles_sort_order(self):
        fixture(self.store, self.db)
        with sqlite3.connect(self.db) as db:
            db.execute("UPDATE customers SET customer_name='zulu' WHERE id=1")
            db.execute("UPDATE customers SET customer_name='alpha' WHERE id=2")
            db.execute("INSERT INTO customers VALUES (3,'mike')")
            for idx in range(15):
                db.execute(f"ALTER TABLE customers ADD COLUMN amount_{idx} INTEGER DEFAULT {idx}")
            expected = {
                tag: [row[0] for row in db.execute(sql)]
                for tag, sql in (
                    (None, "SELECT customer_name FROM customers ORDER BY id DESC"),
                    ("ascending", "SELECT customer_name FROM customers ORDER BY customer_name ASC"),
                    ("descending", "SELECT customer_name FROM customers ORDER BY customer_name DESC"),
                )
            }
        self.assertEqual(len({tuple(rows) for rows in expected.values()}), 3)
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        (self.root/"settings.json").write_text(json.dumps({
            "ui": {"language": "en"},
            "defaultTableSort": "primaryKeyDesc",
            "rowCountMode": "exact",
        }), encoding="utf-8")
        before = self.db.read_bytes()

        def header(tree, direction):
            self._expect_table_header_sort(tree, 1, "customer_name", direction)
            self._expect_table_header_sort(tree, 0, "id")
            self.expect_rendered(tree, key="head-type-1", text="TEXT", within="head-1")
            frame = self._settled_rect(tree, "data-grid-scroll")
            frozen = self._settled_rect(tree, "head-0")
            col = self._settled_rect(tree, "head-1")
            tx, ty, tw, th = self._settled_rect(tree, "head-type-1")
            gx, gy, gw, gh = self._settled_rect(tree, f"head-sort-{direction or 'neutral'}-1")
            self.assertEqual(col[3], 40)
            self.assertEqual((gw, gh), (14, 14))
            self.assertAlmostEqual(frozen[0], frame[0]+40, delta=.25)
            self.assertAlmostEqual(frozen[1], frame[1], delta=.25)
            self.assertGreaterEqual(gx + .25, tx + tw)
            self.assertLessEqual(gx + gw, col[0]+col[2])
            self.assertGreaterEqual(gy, col[1])
            self.assertLessEqual(gy + gh, col[1]+col[3])
            self.assertGreaterEqual(ty, col[1])
            self.assertLessEqual(ty + th, col[1]+col[3])
            for row, value in enumerate(expected[direction]):
                self.expect_rendered(tree, text=value, within=f"cell-{row}-1")
            return col

        actions = list(OPEN)
        baseline = header(self.replay(actions, until=4.8, size="1440x640"), None)
        for count, direction in enumerate(("ascending", "descending", None), 1):
            with self.subTest(direction=direction or "neutral"):
                at = 3.8 + count * 1.35
                actions.append(tap(at, "head-1"))
                tree = self.replay(actions, until=at + 1.2, size="1440x640")
                self.assertEqual(header(tree, direction), baseline)

        scrolled = self.replay([
            *actions,
            {"t": 9.35, "type": "secondary-click", "key": "head-0"},
            tap(10.1, "table-column-freeze-item0"),
            {"t": 10.8, "type": "drag", "key": "horizontal-scrollbar/thumb", "dx": 195, "dur": .4},
        ], until=12, size="1440x640")
        def walk(node):
            yield node
            for child in node.get("children", ()):
                yield from walk(child)

        grid = next(node for node in walk(scrolled["accessibility"])
                    if node.get("key") == "data-grid-scroll")
        self.assertGreater(grid["scroll"][0], 0)
        frame = self._settled_rect(scrolled, "data-grid-scroll")
        self.assertAlmostEqual(self._settled_rect(scrolled, "head-0")[0], frame[0]+40, delta=.25)
        self._expect_table_header_sort(scrolled, 0, "id")
        self.expect_rendered(scrolled, key="head-type-0", text="INTEGER", within="head-0")

        result = self.replay(query_steps("SELECT customer_name FROM customers ORDER BY id;"), until=10.5)
        self.expect_rendered(result, text="zulu", within="result-cell-0-0")
        self.assertFalse(any((node.get("key") or "").startswith("head-sort-")
                             for node in result["elements"]))
        self.assertEqual(self.db.read_bytes(), before)

    def test_legacy_table_cell_selection_clears_on_escape_and_page_change(self):
        """Migrate TC-SEL-001/004/006 on a real paged SQLite table."""
        fixture(self.store, self.db)
        self.root.joinpath("settings.json").write_text(
            json.dumps({"ui": {"tablePageSize": 1}}), encoding="utf-8")
        with sqlite3.connect(self.db) as db:
            first, second = [row[0] for row in db.execute(
                "SELECT customer_name FROM customers ORDER BY id")]

        def fill_color(tree):
            return next(node["fill"] for node in tree["elements"]
                        if node.get("key") == "cell-0-1" and node.get("role") == "gridcell")

        no_selection = "1×2 · window at column 0 · selection none · 0 dirty"
        initial = self.replay(OPEN, until=4.8)
        self.expect_rendered(initial, key="data-grid-status", text=no_selection)
        plain_fill = fill_color(initial)
        chosen = [*OPEN, tap(5, "cell-0-1")]
        first_tree = self.replay(chosen, until=6.3)
        self.expect_rendered(first_tree, text=first, within="cell-0-1")
        self.expect_rendered(first_tree, key="data-grid-status",
                             text="1×2 · window at column 0 · selection r0c1..r0c1 · 0 dirty")
        self.assertNotEqual(fill_color(first_tree), plain_fill)

        cleared = self.replay([*chosen, key(6.5, "Escape")], until=7.8)
        self.expect_rendered(cleared, key="data-grid-status", text=no_selection)
        self.assertEqual(fill_color(cleared), plain_fill)
        self.expect_rendered(cleared, text=first, within="cell-0-1")
        self.assertFalse(visible(cleared, key="grid-editor"))

        next_page = self.replay([*chosen, tap(6.5, "page-next")], until=8.2)
        self.expect_rendered(next_page, key="grid-page-label", text="Page 2 / 2")
        self.expect_rendered(next_page, key="data-grid-status", text=no_selection)
        self.assertEqual(fill_color(next_page), plain_fill)
        self.expect_rendered(next_page, text=second, within="cell-0-1")
        self.assertFalse(visible(next_page, text=first, within="data-grid"))

    def test_legacy_table_row_gutter_selects_exactly_one_complete_row(self):
        """Migrate TC-SEL-005 with a real three-column, paged SQLite table."""
        fixture(self.store, self.db)
        self.root.joinpath("settings.json").write_text(
            json.dumps({"ui": {"language": "en", "tablePageSize": 2}}), encoding="utf-8")
        with sqlite3.connect(self.db) as database:
            database.executescript(
                "ALTER TABLE customers ADD COLUMN score INTEGER NOT NULL DEFAULT 0;"
                "UPDATE customers SET score = 100 + id;"
                "INSERT INTO customers VALUES (3, 'fixture-next-page', 103);")
            expected = database.execute("SELECT * FROM customers ORDER BY id").fetchall()

        def paints(tree, index):
            grid = {node.get("key"): node["fill"] for node in tree["elements"]
                    if node.get("role") in {"rowheader", "gridcell"}}
            return [grid[f"cell-{index}-{col}"] for col in range(3)], grid[f"rownum-{index}"]

        plain = self.replay(OPEN, until=4.8)
        for row, values in enumerate(expected[:2]):
            self.expect_rendered(plain, text=str(row+1), within=f"rownum-{row}")
            for col, value in enumerate(values):
                self.expect_rendered(plain, text=str(value), within=f"cell-{row}-{col}")
        original = [paints(plain, i) for i in range(2)]
        selected = [*OPEN, tap(5, "rownum-1")]
        one = self.replay(selected, until=6.2)
        # A row-mode selection moves the grid status text out of the pager;
        # the selection bar reports exactly one of the two displayed rows.
        self.expect_rendered(one, text="1/2 selected", within="table-grid-selection-bar")
        self.assertEqual(paints(one, 0), original[0])
        target_cells, target_gutter = paints(one, 1)
        self.assertTrue(all(a != b for a, b in zip(target_cells, original[1][0])))
        self.assertNotEqual(target_gutter, original[1][1])
        self.assertEqual(target_cells, [target_gutter] * 3, "no distinct active cell in row mode")
        self.assertFalse(visible(one, key="grid-editor"))

        single = self.replay([*selected, tap(6.5, "cell-0-2")], until=7.6)
        self.expect_rendered(single, key="data-grid-status",
                             text="2×3 · window at column 0 · selection r0c2..r0c2 · 0 dirty")
        self.assertEqual(paints(single, 1), original[1])
        self.assertEqual(paints(single, 0)[0][:2], original[0][0][:2])
        self.assertNotEqual(paints(single, 0)[0][2], original[0][0][2])

        cleared = self.replay([*selected, key(6.5, "Escape")], until=7.6)
        self.expect_rendered(cleared, key="data-grid-status",
                             text="2×3 · window at column 0 · selection none · 0 dirty")
        self.assertEqual([paints(cleared, i) for i in range(2)], original)
        paged = self.replay([*selected, tap(6.5, "page-next")], until=8.2)
        self.expect_rendered(paged, key="grid-page-label", text="Page 2 / 2")
        self.expect_rendered(paged, key="data-grid-status",
                             text="1×3 · window at column 0 · selection none · 0 dirty")
        self.assertEqual(paints(paged, 0), original[0])
        self.expect_rendered(paged, text=expected[2][1], within="cell-0-1")
        with sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True) as database:
            self.assertEqual(database.execute("SELECT * FROM customers ORDER BY id").fetchall(), expected)

    def test_legacy_table_shift_click_extends_from_original_cell_anchor(self):
        """Port TC-SEL-003 with native modifier events and a real SQLite grid."""
        fixture(self.store, self.db)
        with sqlite3.connect(self.db) as db:
            db.executescript(
                "ALTER TABLE customers ADD COLUMN score INTEGER NOT NULL DEFAULT 0;"
                "UPDATE customers SET score=100+id;"
                "INSERT INTO customers VALUES (3, 'fixture-grace', 103), (4, 'fixture-decoy', 104);")
            expected = db.execute("SELECT * FROM customers ORDER BY id").fetchall()

        def paints(tree):
            return {node["key"]: node["fill"] for node in tree["elements"]
                    if node.get("role") == "gridcell" and (node.get("key") or "").startswith("cell-")}

        plain = self.replay(OPEN, until=4.8)
        normal = paints(plain)
        start = [*OPEN, tap(5.0, "cell-0-1")]
        shift = [{"t": 6.1, "hold": "shift"}, tap(6.4, "cell-2-2"),
                 {"t": 6.8, "hold": ""}]
        expanded = self.replay([*start, *shift], until=7.9)
        self.expect_rendered(expanded, key="data-grid-status",
                             text="4×3 · window at column 0 · selection r0c1..r2c2 · 0 dirty")
        actual = paints(expanded)
        self.assertEqual(set(actual), set(normal))
        self.assertEqual({name for name in actual if actual[name] != normal[name]},
                         {f"cell-{r}-{c}" for r in range(3) for c in (1, 2)})
        self.expect_rendered(expanded, text=str(expected[2][2]), within="cell-2-2")
        self.expect_rendered(expanded, text=expected[3][1], within="cell-3-1")
        self.assertFalse(visible(expanded, key="grid-editor"))

        shrink = [{"t": 8.0, "hold": "shift"}, tap(8.3, "cell-1-1"),
                  {"t": 8.7, "hold": ""}]
        shrunk = self.replay([*start, *shift, *shrink], until=9.7)
        self.expect_rendered(shrunk, key="data-grid-status",
                             text="4×3 · window at column 0 · selection r0c1..r1c1 · 0 dirty")
        shrunk_paints = paints(shrunk)
        self.assertEqual({name for name in normal if shrunk_paints[name] != normal[name]},
                         {"cell-0-1", "cell-1-1"})

        clicked = self.replay([*start, *shift, tap(8.1, "cell-3-0")], until=9.6)
        self.expect_rendered(clicked, key="data-grid-status",
                             text="4×3 · window at column 0 · selection r3c0..r3c0 · 0 dirty")
        with sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True) as db:
            self.assertEqual(db.execute("SELECT * FROM customers ORDER BY id").fetchall(), expected)

    def test_grid_next_and_previous_page_use_saved_page_size(self):
        fixture(self.store, self.db)
        self.root.joinpath("settings.json").write_text(
            json.dumps({"ui": {"tablePageSize": 1}}), encoding="utf-8")
        nxt = [*OPEN, tap(5, "page-next")]
        tree = self.replay(nxt, until=6.8)
        self.expect_rendered(tree, key="grid-page-label", text="Page 2 / 2")
        self.expect_rendered(tree, text="fixture-lin", within="cell-0-1")
        self.assertFalse(visible(tree, text="fixture-ada", within="data-grid"))
        tree = self.replay([*nxt, tap(7, "page-prev")], until=8.8)
        self.expect_rendered(tree, key="grid-page-label", text="Page 1 / 2")
        self.expect_rendered(tree, text="fixture-ada", within="cell-0-1")

    def test_sqlite_columns_and_indexes_match_catalog(self):
        fixture(self.store, self.db)
        with sqlite3.connect(self.db) as db:
            db.execute("CREATE INDEX idx_e2e_customer_name ON customers(customer_name)")
            column = db.execute("PRAGMA table_info(customers)").fetchall()[1][1]
            index = db.execute("PRAGMA index_list(customers)").fetchone()[1]
        for view, within, expected in (("columns", "columns-list", column),
                                       ("indexes", "indexes-list", index)):
            with self.subTest(view=view):
                tree = self.replay([*OPEN, tap(5, f"view-{view}")], until=6.8)
                self.expect_rendered(tree, text=expected, within=within)

    def test_sqlite_foreign_key_matches_catalog(self):
        fixture(self.store, self.db)
        with sqlite3.connect(self.db) as db:
            db.execute("CREATE TABLE orders (id INTEGER PRIMARY KEY, customer_id INTEGER "
                       "REFERENCES customers(id))")
            fk = db.execute("PRAGMA foreign_key_list(orders)").fetchone()
            target, target_column = fk[2], fk[4]
        tree = self.replay([OPEN[0], tap(3, "tree-table-orders"), tap(5, "view-fks")], until=6.8)
        self.expect_rendered(tree, text=target, within="connected-fk-target-table-0")
        self.expect_rendered(tree, text=target_column, within="connected-fk-target-columns-0")
        self.expect_rendered(tree, text="customer_id", within="fks-list")

    def test_sqlite_query_view_returns_real_rows(self):
        fixture(self.store, self.db)
        with sqlite3.connect(self.db) as db:
            db.execute("CREATE VIEW e2e_customer_view AS SELECT customer_name FROM customers WHERE id=2")
            expected = db.execute("SELECT * FROM e2e_customer_view").fetchone()[0]
        tree = self.replay(query_steps("SELECT * FROM e2e_customer_view;"), until=11)
        self.expect_rendered(tree, text=expected, within="result-workspace")
        self.assertFalse(visible(tree, text="fixture-ada", within="result-workspace"))

    def test_csv_export_matches_sqlite_and_cancel_writes_nothing(self):
        fixture(self.store, self.db)
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("ALTER TABLE customers ADD COLUMN payload BLOB")
            db.execute("ALTER TABLE customers ADD COLUMN optional TEXT")
            db.execute("UPDATE customers SET customer_name=?, payload=? WHERE id=1",
                       ("line one\rline two", bytes.fromhex("4143ff")))
            db.execute("UPDATE customers SET customer_name=?, payload=?, optional='' WHERE id=2",
                       ("+fixture-label", bytes.fromhex("00220d")))
        profiles = json.loads(self.store.read_text(encoding="utf-8"))
        profiles["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        source_before = self.db.read_bytes()
        destination = self.root / "customers.csv"
        actions = [*OPEN, tap(4.4, "rail-settings"), tap(5.2, "settings-nav-dataBrowsing"),
                   scroll_settings(5.8), tap(6.4, "export-start")]
        tree = self.replay([*actions, {"t": 7.2, "type": "file-dialog-cancel"}], until=8.6)
        self.expect_rendered(tree, text="the export was cancelled; nothing was written",
                             within="export-error")
        self.assertFalse(destination.exists())
        self.assertFalse(list(self.root.rglob("*.csv")))
        self.replay([*actions, {"t": 7.2, "type": "file-dialog", "path": str(destination)}], until=10)
        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
            expected = db.execute("SELECT CAST(id AS TEXT), customer_name, payload, optional FROM customers").fetchall()
        with destination.open(newline="", encoding="utf-8") as stream:
            rows = list(csv.reader(stream))
        self.assertEqual(rows[0], ["id", "customer_name", "payload", "optional"])
        self.assertTrue(all(row[2].startswith("datazen:bytes:hex:") for row in rows[1:]))
        self.assertCountEqual([(i, text, bytes.fromhex(payload.removeprefix("datazen:bytes:hex:")), option)
                               for i, text, payload, option in rows[1:]],
                              [(i, text, payload, "" if option is None else option)
                               for i, text, payload, option in expected])
        self.assertIn(b'"+fixture-label"', destination.read_bytes())

        occupied = self.root / "existing.csv"
        occupied.write_bytes(b"ordinary preexisting content\n")
        tree = self.replay([*actions, {"t": 7.2, "type": "file-dialog", "path": str(occupied)},
                            tap(9.3, "export-refresh"), scroll_settings(9.7)], until=10.8)
        self.expect_rendered(tree, text="failed · 10%", within="export-status")
        self.assertEqual(occupied.read_bytes(), b"ordinary preexisting content\n")
        self.assertCountEqual(self.root.glob("*.csv"), [destination, occupied])
        self.assertEqual(self.db.read_bytes(), source_before)

    def test_export_picker_does_not_redirect_to_another_open_connection(self):
        fixture(self.store, self.db)
        other = self.root / "dialog-other.sqlite"
        with closing(sqlite3.connect(other)) as db, db:
            db.executescript("CREATE TABLE customers(id INTEGER PRIMARY KEY, name TEXT);"
                             "INSERT INTO customers VALUES(99, 'wrong-connection-sentinel');")
        profiles = json.loads(self.store.read_text(encoding="utf-8"))
        profiles["connections"][0]["readOnly"] = True
        profiles["connections"].append({
            "id": "export-alt", "name": "Second source", "databaseType": "sqlite",
            "database": str(other), "readOnly": True, "connectionTimeout": 8,
        })
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        sources = {path: path.read_bytes() for path in (self.db, other)}
        output = self.root / "explicit.csv"
        picked = [*OPEN, tap(4.4, "rail-settings"), tap(5.2, "settings-nav-dataBrowsing"),
                  scroll_settings(5.8), tap(6.4, "export-start")]
        # A second real press receives the runtime's busy error. Do not
        # write a default file while the first picker is still unanswered.
        busy = [*picked, tap(7.2, "export-start")]
        tree = self.replay(busy, until=8.7)
        self.expect_rendered(tree, text="The save dialog is unavailable; nothing was written.",
                             within="export-error")
        self.assertFalse(visible(tree, key="export-job"))
        self.assertFalse(list(self.root.rglob("*.csv")))
        # Reenter the normal UI while the picker remains pending. The table
        # is deliberately named "customers" in both genuinely opened stores.
        switched = [*picked, tap(7, "settings-back"), tap(7.55, "rail-connections"), tap(8.35, "nav-conn-export-alt"),
                    tap(10.4, "tree-table-customers")]
        self.expect_rendered(self.replay(switched, until=12), text="wrong-connection-sentinel")
        return_to_export = [*switched, tap(12.2, "rail-settings"),
                            tap(13, "settings-nav-dataBrowsing")]
        tree = self.replay([*return_to_export,
                            {"t": 14, "type": "file-dialog", "path": str(output)},
                            scroll_settings(14.8)], until=16)
        self.expect_rendered(tree, text="The source table changed; nothing was written.",
                             within="export-error")
        self.assertFalse(visible(tree, key="export-job"))
        self.assertFalse(output.exists())
        self.assertFalse(list(self.root.rglob("*.csv")))
        for path in (self.db, other):
            self.assertEqual(path.read_bytes(), sources[path])
            self.assertFalse(any(path.with_name(path.name + suffix).exists()
                                 for suffix in ("-journal", "-wal", "-shm")))

    def test_json_export_preserves_sqlite_types_and_escaped_text(self):
        fixture(self.store, self.db)
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("INSERT INTO customers VALUES (?, ?)", (3, 'line 1\nline 2, "quoted"'))
            db.execute("ALTER TABLE customers ADD COLUMN payload BLOB")
            db.execute("ALTER TABLE customers ADD COLUMN optional TEXT")
            db.execute("UPDATE customers SET payload=X'4143FF', optional='' WHERE id=3")
            expected = [dict(zip(("id", "customer_name", "payload", "optional"), row))
                        for row in db.execute("SELECT id, customer_name, payload, optional FROM customers")]
        destination = self.root / "customers.json"
        self.replay([
            *OPEN, tap(4.4, "rail-settings"), tap(5.2, "settings-nav-dataBrowsing"),
            scroll_settings(5.8), tap(6.4, "export-format"), tap(7.1, "export-start"),
            {"t": 7.8, "type": "file-dialog", "path": str(destination)},
        ], until=10.5)
        actual = json.loads(destination.read_text(encoding="utf-8"))
        for row in actual:
            if row["payload"] is not None:
                payload = row["payload"]
                self.assertEqual(payload, {"$datazenType": "bytes", "encoding": "hex", "value": "4143ff"})
                row["payload"] = bytes.fromhex(payload["value"])
        self.assertCountEqual(actual, expected)

    def test_settings_export_of_empty_sqlite_table_preserves_zero_rows(self):
        fixture(self.store, self.db)
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("DELETE FROM customers")
        for format_name, expected in (("csv", b"id,customer_name\n"), ("json", b"[]")):
            with self.subTest(format=format_name):
                destination = self.root / f"empty.{format_name}"
                switch = [tap(6.4, "export-format")] if format_name == "json" else []
                self.replay([
                    *OPEN, tap(4.4, "rail-settings"), tap(5.2, "settings-nav-dataBrowsing"),
                    scroll_settings(5.8), *switch, tap(7.1, "export-start"),
                    {"t": 7.8, "type": "file-dialog", "path": str(destination)},
                ], until=10.5)
                actual = destination.read_bytes()
                self.assertEqual(actual, expected)
                if format_name == "csv":
                    self.assertEqual(list(csv.reader(actual.decode("utf-8").splitlines())),
                                     [["id", "customer_name"]])
        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
            self.assertEqual(db.execute("SELECT count(*) FROM customers").fetchone(), (0,))

    def test_sqlite_backup_restores_in_an_independent_database(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en"}}), encoding="utf-8")
        driver_menu = IN_WINDOW_TOOLS_MENU
        settings = [SETTINGS, DATA_SETTINGS, scroll_settings(2.2)]
        if driver_menu:
            settings.append(tap(2.5, "menu-bar-tools-trigger"))
        idle = self.replay(settings, until=3.8)
        self.assertFalse(visible(idle, key="backup-section"), "no duplicate in live Settings")
        self.expect_rendered(idle, key="export-start")
        self.expect_rendered(idle, key="import-browse")
        self.expect_rendered(idle, key="settings-workflow-step-order-trigger")

        menu_key = None
        if driver_menu:
            self.expect_rendered(idle, key="menu-bar-tools-menu")
            entries = {e["key"] for e in idle["elements"]
                       if (e.get("key") or "").startswith("menu-bar-tools-item")
                       and visible(idle, text="Backup Database", within=e["key"])}
            self.assertEqual(len(entries), 1, "Tools has a real Backup Database item")
            menu_key = entries.pop()
            self.assertFalse(visible(idle, text="Restore Database", within="menu-bar-tools-menu"))

        # The real writable SQLite connection enables WAL while opening its
        # pool; that can change the fixture's file header before Backup exists.
        # Establish the source baseline after a successful connection-only
        # replay, before opening or submitting any Backup action.
        connected = self.replay(OPEN, until=4.25)
        self.expect_rendered(connected, text="fixture-ada")
        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as source:
            expected = source.execute("SELECT id, customer_name FROM customers ORDER BY id").fetchall()
        self.assertEqual(len(expected), 2)
        original = self.db.read_bytes()
        destination = self.root / "customers.sql"
        # The Transfer window mounts before its source catalog arrives; select
        # the profile only after the table list has loaded, or the choice is
        # dropped with no table selected.
        entry = [*OPEN, *open_tool_steps(4.4, 4.8, "data-transfer"),
                 tap(6.0, "native-transfer-source-profile-e2e-sqlite"),
                 tap(6.6, "native-tool-backup")]
        transfer = self.replay([*entry, tap(7.4, "native-tool-transfer")], until=8.6)
        self.expect_rendered(transfer, key="native-transfer-selected-table", text="customers",
                             within="native-transfer-source")
        self.assertFalse(visible(transfer, key="backup-section"))
        self.assertFalse(list(self.root.rglob("*.sql")))
        self.assertEqual(self.db.read_bytes(), original, "opening/switching Tools did not write the source")

        tools = [*entry, tap(7.4, "backup-start")]
        cancelled = self.replay([
            *tools, {"t": 8.2, "type": "file-dialog-cancel"},
        ], until=9.4)
        self.expect_rendered(cancelled, key="backup-section")
        self.expect_rendered(cancelled, text="the backup was cancelled; nothing was written",
                             within="backup-error")
        self.assertFalse(visible(cancelled, key="backup-status"), "cancel did not start a backup job")
        self.assertFalse(list(self.root.rglob("*.sql")))
        self.assertEqual(self.db.read_bytes(), original, "picker cancellation did not write the source")

        actions = [*tools, {"t": 8.2, "type": "file-dialog", "path": str(destination)},
                   tap(11.5, "backup-refresh"), tap(12.1, "rail-connections")]
        # Reopen from the platform's public Tools menu in the same process.
        if menu_key:
            actions += [tap(12.8, "menu-bar-tools-trigger"), tap(13.6, menu_key)]
        else:
            actions.append(native_menu(13.6, "backup"))
        actions.append(tap(14.4, "backup-refresh"))
        finished = self.replay(actions, until=15.8)
        self.expect_rendered(finished, key="backup-section")
        self.expect_rendered(finished, text="completed · 100%", within="backup-status")
        self.assertEqual(self.db.read_bytes(), original, "backup to a separate file did not write the source")
        with closing(sqlite3.connect(self.root / "restored-customers.sqlite")) as restored:
            restored.executescript(destination.read_text(encoding="utf-8"))
            self.assertEqual(restored.execute(
                "SELECT id, customer_name FROM customers ORDER BY id").fetchall(), expected)
        self.assertEqual(self.db.read_bytes(), original, "the independent restore did not touch the source")

    def test_native_backup_requires_an_unchanged_source_and_explicit_picker_destination(self):
        fixture(self.store, self.db)
        other = self.root / "backup-source-b.sqlite"
        typed_sql = """
            CREATE TABLE backup_values (id INTEGER PRIMARY KEY, note TEXT, count INTEGER,
                                        measurement REAL, payload BLOB, missing TEXT);
        """
        typed_rows = [(1, "O'Brien / 客户", -24, 1.25, b"\x00\xffA", None),
                      (2, "quote ' and\nnewline", 0, -2.5, b"", ""),
                      (3, "a very large integer", 9007199254740993, 0.5, b"x", None)]
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute(typed_sql)
            db.executemany("INSERT INTO backup_values VALUES (?, ?, ?, ?, ?, ?)", typed_rows)
        with closing(sqlite3.connect(other)) as db, db:
            db.executescript("""
                CREATE TABLE customers (id INTEGER PRIMARY KEY, customer_name TEXT NOT NULL);
                INSERT INTO customers VALUES (99, 'second-readonly-source');
            """)
        original = {path: path.read_bytes() for path in (self.db, other)}
        profiles = json.loads(self.store.read_text(encoding="utf-8"))
        profiles["connections"][0]["readOnly"] = True
        profiles["connections"].append({
            "id": "backup-alt", "name": "Backup second source", "databaseType": "sqlite",
            "database": str(other), "readOnly": True, "connectionTimeout": 8,
        })
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        (self.root / "settings.json").write_text(json.dumps({
            "ui": {"language": "en", "themeMode": "light"},
        }), encoding="utf-8")
        destination = self.root / "explicitly-selected.sql"

        def unchanged_sources():
            for path, data in original.items():
                self.assertEqual(path.read_bytes(), data, path.name)
                for suffix in ("-wal", "-shm", "-journal"):
                    self.assertFalse(path.with_name(path.name + suffix).exists())

        def no_backup(tree):
            self.assertFalse(visible(tree, key="backup-status"), "no host or demo job")
            self.assertFalse(destination.exists())
            self.assertFalse((self.root / "backups").exists(), "no implicit output directory")
            self.assertFalse(list(self.root.rglob("*.sql")), "no file was written")
            unchanged_sources()

        if IN_WINDOW_TOOLS_MENU:
            menu = self.replay([tap(.5, "menu-bar-tools-trigger")], until=1.4)
            self.expect_rendered(menu, key="menu-bar-tools-menu")
            entries = {e["key"] for e in menu["elements"]
                       if (e.get("key") or "").startswith("menu-bar-tools-item")
                       and visible(menu, text="Backup Database", within=e["key"])}
            self.assertEqual(len(entries), 1)
            backup_key, = entries

        def open_backup(t):
            if IN_WINDOW_TOOLS_MENU:
                return [tap(t, "menu-bar-tools-trigger"), tap(t + .7, backup_key)]
            return [native_menu(t + .7, "backup")]

        disconnected = self.replay(open_backup(.5), until=2.2)
        self.expect_rendered(disconnected, key="backup-source-unavailable")
        self.assertFalse(visible(disconnected, key="backup-start"))
        no_backup(disconnected)

        picker = [*OPEN, *open_backup(4.5), tap(6.1, "backup-start")]
        cancelled = self.replay([*picker, {"t": 7.0, "type": "file-dialog-cancel"}], until=8.1)
        self.expect_rendered(cancelled, text="the backup was cancelled; nothing was written",
                             within="backup-error")
        no_backup(cancelled)

        # Rune's actual picker allows one dialog. Hold Settings' real export
        # picker unanswered; then opening Backup receives the genuine busy
        # error instead of inventing an error-injection script event.
        busy = [*OPEN, tap(4.5, "rail-settings"), tap(5.3, "settings-nav-dataBrowsing"),
                scroll_settings(5.9), tap(6.5, "export-start")]
        busy.extend([*open_backup(7.8), tap(9.4, "backup-start")])
        busy_tree = self.replay([*busy, {"t": 10.4, "type": "file-dialog-cancel"}], until=11.5)
        self.expect_rendered(busy_tree, text="The save dialog is unavailable; nothing was written.",
                             within="backup-error")
        no_backup(busy_tree)

        # The replay's real Runtime file-dialog callback remains pending
        # across navigation. Open a different SQLite connection through the
        # normal UI and verify it really returned its own row before answering.
        switched = [*picker, tap(7.0, "rail-connections"), tap(8.0, "nav-conn-backup-alt"),
                    tap(10.4, "tree-table-customers")]
        other_tree = self.replay(switched, until=12.0)
        self.expect_rendered(other_tree, text="second-readonly-source")
        stale = self.replay([
            *switched, *open_backup(12.2),
            {"t": 13.8, "type": "file-dialog", "path": str(destination)},
        ], until=15.0)
        self.expect_rendered(stale, text="The source connection changed. Choose the backup output again.",
                             within="backup-error")
        no_backup(stale)

        finished = self.replay([
            *picker, {"t": 7.0, "type": "file-dialog", "path": str(destination)},
            tap(9.6, "backup-refresh"), tap(11.5, "backup-refresh"),
        ], until=12.5)
        self.expect_rendered(finished, text="completed · 100%", within="backup-status")
        self.assertEqual(list(self.root.rglob("*.sql")), [destination])
        self.assertFalse((self.root / "backups").exists())
        unchanged_sources()

        # Independent typed oracle in a brand-new in-memory database. Deny
        # ATTACH, database mutations other than creating/filling the two
        # fixture tables, and all disk writes. This is not the app's Restore.
        with closing(sqlite3.connect(":memory:")) as check:
            tables = {"customers", "backup_values"}

            def fixture_only(operation, arg1, arg2, database, trigger):
                if trigger is not None or database not in (None, "main"):
                    return sqlite3.SQLITE_DENY
                if operation in (sqlite3.SQLITE_INSERT, sqlite3.SQLITE_READ):
                    allowed = arg1 in tables | {"sqlite_master"}
                elif operation == sqlite3.SQLITE_UPDATE:
                    allowed = arg1 == "sqlite_master"
                elif operation == sqlite3.SQLITE_CREATE_TABLE:
                    allowed = arg1 in tables
                elif operation == sqlite3.SQLITE_PRAGMA:
                    allowed = arg1 == "foreign_keys" and arg2 in ("ON", "OFF", "on", "off", "0", "1")
                else:
                    allowed = operation in (sqlite3.SQLITE_SELECT, sqlite3.SQLITE_TRANSACTION)
                return sqlite3.SQLITE_OK if allowed else sqlite3.SQLITE_DENY

            check.set_authorizer(fixture_only)
            check.executescript(destination.read_text(encoding="utf-8"))
            self.assertEqual(check.execute("SELECT * FROM backup_values ORDER BY id").fetchall(), typed_rows)
            self.assertEqual(check.execute("SELECT * FROM customers ORDER BY id").fetchall(),
                             [(1, "fixture-ada"), (2, "fixture-lin")])
        unchanged_sources()

    def test_query_result_find_filters_loaded_rows(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        sql = "SELECT customer_name FROM customers ORDER BY id;"
        search = [*query_steps(sql), tap(10.25, "result-find-toggle"),
                  *fill(10.7, "result-find-needle", "ada")]
        tree = self.replay(search, until=13)
        self.expect_rendered(tree, key="result-find-count", text="1 of 2 rows")
        self.expect_rendered(tree, text="fixture-ada", within="result-cell-0-0")
        self.assertFalse(visible(tree, text="fixture-lin", within="result-table-view"))

    def test_native_result_find_is_active_tab_local_and_closes_to_sql_focus(self):
        fixture(self.store, self.db)
        saved = json.loads(self.store.read_text(encoding="utf-8"))
        saved["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(saved), encoding="utf-8")
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en"}}), encoding="utf-8")
        first_sql = ("SELECT 'Needle ' || customer_name AS left_hit, "
                     "CASE WHEN id=1 THEN 'NEEDLE twice needle' ELSE 'no hit' END AS right_hit "
                     "FROM customers ORDER BY id")
        second_sql = "SELECT 'different-' || customer_name AS disjoint FROM customers ORDER BY id"
        with sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True) as db:
            first = db.execute(first_sql).fetchall()
            second = db.execute(second_sql).fetchall()
        self.assertEqual(sum("needle" in cell.lower() for row in first for cell in row), 3)
        self.assertFalse(any("needle" in cell.lower() for row in second for cell in row))
        before_db = self.db.read_bytes()
        script = first_sql + ";\n" + second_sql + ";"
        actions = query_steps(script)[:-1]
        actions[-1] = {"t": 5.0, "type": "paste", "text": script}
        actions.append(tap(7.0, "sql-run-script"))

        idle = self.replay(actions, until=9.5)
        self.expect_rendered(idle, key="result-find-toggle", within="result-status-bar")
        self.assertFalse(visible(idle, key="result-find-toggle", within="result-workspace-toolbar"))
        self.assertFalse(visible(idle, key="result-find-bar"))

        entered = [*actions, tap(9.8, "result-find-toggle"),
                   {"t": 10.4, "type": "paste", "text": "nEeDlE"}]
        search = self.replay(entered, until=11.15)
        self.expect_rendered(search, key="result-find-count", text="2 of 2 rows")
        self.expect_rendered(search, text=first[0][0], within="result-cell-0-0")
        self.expect_rendered(search, key="result-find-needle")
        wrappers = [n for n in search["elements"]
                    if n.get("key") == "result-find-needle" and not n.get("exiting")]
        self.assertEqual(len(wrappers), 1)
        input_path = wrappers[0]["path"] + "/value/input"
        editors = [n for n in search["elements"]
                   if n["path"] == input_path and n.get("key") == "input"
                   and not n.get("exiting")]
        self.assertEqual(len(editors), 1)
        self.assertTrue(editors[0]["focusable"] and editors[0]["focused"],
                        "opening Find owns the real TextEdit inside its wrapper")
        self.expect_rendered(search, key="input", text="nEeDlE", within="result-find-needle")
        self.assertFalse(any(n.get("key") == "sql-editor-scroll" and n.get("focused")
                             for n in search["elements"]))
        for control in ("result-find-column", "result-find-operator", "result-find-match-case"):
            self.expect_rendered(search, key=control)
        self.assertFalse(visible(search, key="result-find-replace-all"))

        narrowed = [*entered, tap(11.35, "result-find-column"),
                    tap(11.95, "result-find-column-option-right_hit"),
                    tap(12.5, "result-find-operator"),
                    tap(13.1, "result-find-operator-option-prefix")]
        one = self.replay(narrowed, until=13.7)
        self.expect_rendered(one, key="result-find-count", text="1 of 2 rows")
        self.assertFalse(visible(one, text=first[1][0], within="result-table-view"))

        closed = self.replay([*narrowed, tap(14.4, "result-find-close")], until=15.5)
        self.assertFalse(visible(closed, key="result-find-bar"))
        canvas = [n for n in closed["elements"] if n.get("key") == "sql-editor-scroll" and not n.get("exiting")]
        self.assertEqual(len(canvas), 1)
        path = canvas[0]["path"]
        editors = [n for n in closed["elements"]
                   if n["path"].startswith(path + "/") and n.get("role") == "textbox"
                   and n.get("label") == "SQL" and not n.get("exiting")]
        self.assertTrue(
            any(n.get("focused") for n in editors) if editors else canvas[0].get("focused"),
            "closing Result Find restores focus to the active SQL editor",
        )

        other = [*entered, tap(11.35, "query-result-label-2")]
        second_tab = self.replay(other, until=12.0)
        self.assertFalse(visible(second_tab, key="result-find-bar"))
        self.expect_rendered(second_tab, text=second[0][0], within="result-cell-0-0")
        other_search = [*other, tap(12.25, "result-find-toggle"),
                        {"t": 12.8, "type": "paste", "text": "needle"}]
        no_matches = self.replay(other_search, until=13.6)
        self.expect_rendered(no_matches, key="result-find-count", text="0 of 2 rows")
        self.expect_rendered(no_matches, key="result-find-no-matches")
        self.assertFalse(visible(no_matches, text=second[0][0], within="result-cell-0-0"))
        returned = self.replay([*other_search, tap(14.0, "query-result-label-1")], until=14.8)
        self.assertFalse(visible(returned, key="result-find-bar"))
        self.expect_rendered(returned, text=first[0][0], within="result-cell-0-0")
        self.assertFalse(visible(returned, key="query-result-tab-3"))
        self.assertEqual(self.db.read_bytes(), before_db)

    def test_dark_editor_syntax_menu_return_opens_without_saving(self):
        path = self.root / "settings.json"
        initial = b'{"sqlSyntaxTheme":"default","ui":{"language":"en","themeMode":"dark"},"keep":"sentinel"}'
        path.write_bytes(initial)
        trigger = "settings-sql-syntax-theme-trigger"
        menu = "settings-sql-syntax-theme-content"
        editor = [SETTINGS, tap(1.4, "settings-nav-editor")]
        focus = [*editor, tap(2.4, trigger), key(3.25, "Escape")]
        closed = self.replay(focus, until=3.95)
        self.assertFalse(visible(closed, key=menu))
        self.assertTrue(any(node.get("key") == trigger and node.get("focused")
                            for node in closed["elements"]))
        self.assertEqual(path.read_bytes(), initial)

        keyboard = [*focus, key(4.1, "Enter")]
        opened = self.replay(keyboard, until=4.8)
        self.expect_rendered(opened, key=menu)
        self.expect_rendered(opened, text="Dracula", within="option5")
        self.assertEqual(path.read_bytes(), initial)

        chosen = self.replay([*keyboard, tap(5.0, "option5")], until=5.85)
        self.assertFalse(visible(chosen, key=menu))
        self.expect_rendered(chosen, text="Dracula", within=trigger)
        expected = json.loads(initial)
        expected["sqlSyntaxTheme"] = "dracula"
        self.assertEqual(json.loads(path.read_bytes()), expected)
        self.expect_rendered(self.replay(editor, until=2.3), text="Dracula", within=trigger)
        self.assertEqual(json.loads(path.read_bytes()), expected)
        self.assertFalse(self.db.exists())

    def test_settings_sql_syntax_theme_select_colors_query_and_survives_restart(self):
        fixture(self.store, self.db)
        path = self.root / "settings.json"
        original = {"sqlSyntaxTheme": "future-unknown", "keep": True,
                    "ui": {"language": "en", "themeMode": "dark"}}
        path.write_text(json.dumps(original), encoding="utf-8")
        before = path.read_bytes()
        trigger = "settings-sql-syntax-theme-trigger"
        start = [SETTINGS, tap(1.4, "settings-nav-editor")]
        opened = [*start, tap(2.3, trigger)]
        choices = self.replay(opened, until=3.1)
        self.expect_rendered(choices, text="Default (DataZen)", within=trigger)
        self.expect_rendered(choices, text="Dracula", within="option5")
        self.assertEqual(path.read_bytes(), before)
        canceled = self.replay([*opened, key(3.4, "Escape")], until=4.4)
        self.expect_rendered(canceled, text="Default (DataZen)", within=trigger)
        self.assertEqual(path.read_bytes(), before)

        def fill_at(tree, key):
            self.expect_rendered(tree, key=key)
            [fill_value] = [node.get("fill") for node in tree["elements"]
                            if node.get("key") == key]
            return fill_value

        def expect_stacked_preview(tree):
            select = lambda key: next(node for node in tree["elements"] if node.get("key") == key)
            viewport = select("settings-sql-syntax-preview-scroll")
            vx, vy, vw, vh = viewport["rect"]
            self.assertGreater(vh, 100)
            first_x, previous_bottom = None, vy
            for index, text in enumerate((
                "-- Sample query preview",
                "SELECT u.name, COUNT(o.id) AS total",
                "FROM users u",
                "WHERE u.status = 'active' AND u.age > 18",
                "ORDER BY total DESC;",
            )):
                line_key = f"settings-sql-syntax-preview-line-{index}"
                self.expect_rendered(tree, key=line_key, text=text)
                line = select(line_key)
                self.assertTrue(line["path"].startswith(viewport["path"] + "/"))
                x, y, width, height = line["rect"]
                self.assertGreater(width, 0)
                self.assertGreater(height, 0)
                if first_x is None:
                    first_x = x
                self.assertAlmostEqual(x, first_x, delta=0.1)
                self.assertGreaterEqual(x, vx)
                self.assertLessEqual(x + width, vx + vw + 0.1)
                self.assertGreaterEqual(y, previous_bottom - 0.1)
                self.assertLessEqual(y + height, vy + vh + 0.1)
                previous_bottom = y + height

        expect_stacked_preview(canceled)
        applied = self.replay([*opened, tap(3.4, "option5")], until=4.4)
        expect_stacked_preview(applied)
        self.expect_rendered(applied, text="Dracula", within=trigger)
        self.assertEqual(fill_at(applied, "settings-sql-syntax-preview"), "#282a36ff")
        self.assertEqual(json.loads(path.read_text()), {**original, "sqlSyntaxTheme": "dracula"})

        sql = "SELECT customer_name FROM customers WHERE id = 1;"
        query = self.replay(query_steps(sql), until=11)
        self.assertEqual(fill_at(query, "sql-editor"), "#282a36ff")
        self.expect_rendered(query, text="fixture-ada", within="result-workspace")

        restored = self.replay([*opened, tap(3.4, "option0")], until=4.4)
        expect_stacked_preview(restored)
        self.expect_rendered(restored, text="Default (DataZen)", within=trigger)
        self.assertNotEqual(fill_at(restored, "settings-sql-syntax-preview"), "#282a36ff")
        self.assertEqual(json.loads(path.read_text()), {**original, "sqlSyntaxTheme": "default"})

        query = self.replay(query_steps(sql), until=11)
        self.assertNotEqual(fill_at(query, "sql-editor"), "#282a36ff")
        self.expect_rendered(query, text="fixture-ada", within="result-workspace")

    def test_settings_prompt_reset_warning_uses_english_in_light_and_only_removes_the_approved_scope(self):
        settings = self.root / "settings.json"
        settings.write_text(json.dumps({"ui": {"themeMode": "light", "language": "en"}}),
                            encoding="utf-8")
        settings_before = settings.read_bytes()
        path = self.root / "prompt_overrides.json"
        card = "prompt-card-nl2sql"
        preview = card + "-preview"
        reset = card + "-reset"
        route = [SETTINGS, tap(1.45, "settings-nav-prompts")]

        original = self.replay(route, until=3.2)
        [default] = [item["text"] for item in original["elements"]
                     if item.get("key") == preview and not item.get("exiting")]
        self.assertTrue(default)
        self.assertFalse(path.exists())
        global_override = {"driverType": "*", "scenario": "nl2sql",
                           "system": "Global fixture to reset."}
        driver_override = {"driverType": "sqlite", "scenario": "nl2sql",
                           "system": "Local driver-specific fixture to keep."}
        path.write_text(json.dumps({"overrides": [global_override, driver_override]}, indent=2),
                        encoding="utf-8")
        before = path.read_bytes()

        ask = [*route, tap(3.1, reset)]
        opened = self.replay(ask, until=4.0)
        self.expect_rendered(opened, key="confirm-dialog-title", text="Reset to Default")
        self.expect_rendered(opened, key="confirm-dialog-message-text",
                             text="Are you sure you want to reset this prompt to the default?")
        self.expect_rendered(opened, text="Cancel", within="confirm-dialog-cancel")
        self.expect_rendered(opened, text="Confirm", within="confirm-dialog-ok")
        self.assertEqual(path.read_bytes(), before)

        for reason, action in (("Cancel", tap(4.15, "confirm-dialog-cancel")),
                               ("Escape", key(4.15, "Escape"))):
            with self.subTest(dismiss=reason):
                dismissed = self.replay([*ask, action], until=4.9)
                self.assertFalse(visible(dismissed, key="confirm-dialog"))
                self.expect_rendered(dismissed, key=preview, text=global_override["system"])
                self.assertEqual(path.read_bytes(), before)

        confirmed = self.replay([*ask, tap(4.15, "confirm-dialog-ok")], until=5.45)
        self.assertFalse(visible(confirmed, key="confirm-dialog"))
        self.assertFalse(visible(confirmed, key=reset))
        self.expect_rendered(confirmed, key=preview, text=default)
        self.assertEqual(json.loads(path.read_bytes()), {"overrides": [driver_override]})
        self.assertEqual(settings.read_bytes(), settings_before)

    def test_settings_light_saved_snippets_edit_from_their_own_responsive_row(self):
        settings = self.root / "settings.json"
        settings.write_text(json.dumps({"ui": {"language": "en", "themeMode": "light"}}),
                            encoding="utf-8")
        settings_before = settings.read_bytes()
        store = self.root / "snippets.json"
        route = [SETTINGS, tap(1.4, "settings-nav-editor")]
        empty = self.replay(
            [*route, {"t": 2.3, "type": "wheel", "key": "settings-content", "dy": -1200}],
            until=2.9,
        )
        self.expect_rendered(empty, key="settings-snippets-custom-heading", text="CUSTOM (0)")
        self.expect_rendered(empty, key="settings-snippets-empty")
        self.assertFalse(store.exists())

        first = {"name": "Unaffected snippet", "sql": "SELECT 'first';"}
        second = {"name": "Light saved snippet", "sql": "SELECT 'second';\n-- keeps line breaks"}
        changed_sql = "SELECT 'updated';\n-- editable multi-line SQL"
        store.write_text(json.dumps([first, second], indent=2), encoding="utf-8")
        before = store.read_bytes()

        def assert_row_layout(tree):
            self.expect_rendered(tree, key="settings-snippets-custom-heading", text="CUSTOM (2)")
            self.assertFalse(visible(tree, key="snippet-form"))
            self.assertFalse(visible(tree, key="settings-snippets-empty"))
            row = self._settled_rect(tree, "snippet-row-1")
            edit = self._settled_rect(tree, "snippet-edit-1")
            delete = self._settled_rect(tree, "snippet-delete-1")
            self.assertGreaterEqual(edit[0], row[0])
            self.assertLessEqual(edit[0] + edit[2], delete[0])
            self.assertLessEqual(delete[0] + delete[2], row[0] + row[2] + .1)
            self.assertAlmostEqual(edit[1] + edit[3] / 2, delete[1] + delete[3] / 2, delta=.1)

        wide = self.replay(
            [*route, {"t": 2.3, "type": "wheel", "key": "settings-content", "dy": -1200}],
            until=3.0,
        )
        assert_row_layout(wide)
        sx, sy, sw, sh = self._settled_rect(wide, "settings-keymap-customize")
        ax, ay, aw, ah = self._settled_rect(wide, "settings-snippets-header")
        _, group_y, _, _ = self._settled_rect(wide, "settings-snippets-custom")
        self.assertLessEqual(sy + sh, ay)
        self.assertLessEqual(ay + ah, group_y)
        narrow = [*route, {"t": 2.3, "type": "wheel", "key": "settings-content", "dy": -1200}]
        assert_row_layout(self.replay(narrow, until=3.3, size="960x640"))
        self.assertEqual(store.read_bytes(), before)

        edit = [*narrow, tap(3.55, "snippet-edit-1")]
        opened = self.replay(edit, until=4.5, size="960x640")
        self.expect_rendered(opened, text="Edit Snippet", within="snippet-edit-dialog")
        prefix_key = "snippet-name-input" if sys.platform in ("linux", "darwin") else "snippet-edit-identity"
        self.expect_rendered(opened, text=second["name"], within=prefix_key)
        self.expect_rendered(opened, key="snippet-sql-input", text=second["sql"])
        self.assertEqual(store.read_bytes(), before)
        unchanged = self.replay([*edit, tap(4.6, "snippet-save")], until=5.4, size="960x640")
        self.assertFalse(visible(unchanged, key="snippet-edit-dialog"))
        self.assertEqual(store.read_bytes(), before, "an unchanged edit is not a write")

        draft = [*edit, tap(4.65, "snippet-sql-input"), key(4.9, "a", cmd=True),
                 {"t": 5.15, "type": "paste", "text": changed_sql}]
        cancelled = self.replay([*draft, tap(5.65, "snippet-cancel")], until=6.45, size="960x640")
        self.assertFalse(visible(cancelled, key="snippet-edit-dialog"))
        self.assertEqual(store.read_bytes(), before)
        save = [*draft, tap(5.65, "snippet-save")]
        obstruction = store.with_suffix(".json.lock" if sys.platform in ("linux", "darwin") else ".json.tmp")
        obstruction.mkdir()
        failed = self.replay(save, until=6.45, size="960x640")
        self.expect_rendered(failed, key="snippet-add-error", within="snippet-edit-dialog")
        self.expect_rendered(failed, key="snippet-sql-input", text=changed_sql)
        self.assertEqual(store.read_bytes(), before)
        obstruction.rmdir()

        saved = self.replay(save, until=6.45, size="960x640")
        self.assertFalse(visible(saved, key="snippet-edit-dialog"))
        retained, updated = json.loads(store.read_bytes())
        self.assertEqual(retained, first)
        self.assertEqual(updated["name"], second["name"])
        self.assertEqual(updated["sql"], changed_sql)
        restarted = self.replay(edit, until=4.5, size="960x640")
        self.expect_rendered(restarted, text=second["name"], within=prefix_key)
        self.expect_rendered(restarted, key="snippet-sql-input", text=changed_sql)
        self.assertEqual(settings.read_bytes(), settings_before)
        self.assertFalse(self.db.exists())

    def test_settings_snippet_failed_disk_write_keeps_draft_and_no_phantom_row(self):
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        target = self.root / "snippets.json"
        sentinel = b'[ { "name": "Existing snippet", "sql": "SELECT 1;" } ]\n'
        target.write_bytes(sentinel)
        blocked = target.with_suffix(".json.lock" if sys.platform in ("linux", "darwin") else ".json.tmp")
        blocked.mkdir()
        name, sql = "disk_retry_snippet", "SELECT 314;"
        actions = [SETTINGS, tap(1.4, "settings-nav-editor"),
                   {"t": 2.05, "type": "wheel", "key": "settings-content", "dy": -1200},
                   tap(2.3, "snippet-add"),
                   *fill(3.2, "snippet-name-input", name),
                   *fill(4.6, "snippet-sql-input", sql), tap(5.85, "snippet-save")]
        failed = self.replay(actions, until=6.6)
        self.expect_rendered(failed, key="snippet-edit-dialog")
        self.expect_rendered(failed, key="snippet-add-error", within="snippet-edit-dialog")
        self.expect_rendered(failed, text=name, within="snippet-name-input")
        self.expect_rendered(failed, key="snippet-sql-input", text=sql)
        self.assertFalse(visible(failed, key="snippet-row-1"))
        self.assertEqual(target.read_bytes(), sentinel)

        # Native replay starts a fresh process. Replay the same visible Save
        # actions after restoring disk access; the mounted Rust test exercises
        # the actual same-modal retry without re-entering either field.
        blocked.rmdir()
        saved = self.replay(
            [*actions, {"t": 6.3, "type": "wheel", "key": "settings-content", "dy": -120}],
            until=7.0,
        )
        self.assertFalse(visible(saved, key="snippet-edit-dialog"))
        self.expect_rendered(saved, text=name, within="snippet-row-1")
        retained, written = json.loads(target.read_text(encoding="utf-8"))
        self.assertEqual(retained, {"name": "Existing snippet", "sql": "SELECT 1;"})
        self.assertEqual((written["name"], written["sql"]), (name, sql))

    def test_settings_snippet_survives_restart_then_can_be_deleted(self):
        settings = self.root / "settings.json"
        settings.write_text(json.dumps({"ui": {"language": "en"}}), encoding="utf-8")
        original_settings = (settings.read_bytes(), settings.stat().st_mtime_ns)
        editor = tap(1.4, "settings-nav-editor")
        target = self.root / "snippets.json"
        add = [SETTINGS, editor,
               {"t": 2.05, "type": "wheel", "key": "settings-content", "dy": -1200},
               tap(2.3, "snippet-add")]
        pending_add = self.replay(add, until=3)
        self.expect_rendered(pending_add, key="snippet-edit-dialog")
        self.expect_rendered(pending_add, text="Add Snippet", within="snippet-edit-dialog")
        draft = [*add, *fill(3.2, "snippet-name-input", "rune_local_snippet"),
                 *fill(4.6, "snippet-sql-input", "SELECT 42;")]
        canceled_add = self.replay([*draft, key(5.85, "Escape")], until=6.6)
        self.assertFalse(visible(canceled_add, key="snippet-edit-dialog"))
        self.assertFalse(target.exists(), "opening, entering draft and Escape must not create the store")
        added = self.replay([*draft, tap(5.85, "snippet-save")], until=6.6)
        self.assertFalse(visible(added, key="snippet-edit-dialog"))
        self.assertIn("SELECT 42;", target.read_text(encoding="utf-8"))
        browse = [SETTINGS, editor,
                  {"t": 2.2, "type": "wheel", "key": "settings-content", "dy": -1200}]
        tree = self.replay(browse, until=3)
        self.expect_rendered(tree, text="rune_local_snippet", within="settings-snippets")
        untouched = (target.read_bytes(), target.stat().st_mtime_ns)
        opened = [*browse, tap(2.5, "snippet-delete-0")]
        pending = self.replay(opened, until=3.55)
        self.expect_rendered(pending, key="confirm-dialog")
        self.expect_rendered(pending, text="Delete Snippet", within="confirm-dialog")
        self.expect_rendered(pending, text='Are you sure you want to delete snippet "rune_local_snippet"?',
                             within="confirm-dialog")
        self.expect_rendered(pending, key="confirm-dialog-ok")
        self.expect_rendered(pending, key="confirm-dialog-cancel")
        self.assertEqual((target.read_bytes(), target.stat().st_mtime_ns), untouched)
        for dismiss in (tap(3.8, "confirm-dialog-cancel"), key(3.8, "Escape")):
            canceled = self.replay([*opened, dismiss], until=4.75)
            self.assertFalse(visible(canceled, key="confirm-dialog"))
            self.expect_rendered(canceled, text="rune_local_snippet", within="settings-snippets")
            self.assertEqual((target.read_bytes(), target.stat().st_mtime_ns), untouched)
        tree = self.replay([*opened, tap(3.8, "confirm-dialog-ok")], until=4.75)
        self.assertFalse(visible(tree, key="confirm-dialog"))
        self.assertFalse(visible(tree, text="rune_local_snippet", within="settings-snippets"))
        self.assertNotIn("SELECT 42;", target.read_text(encoding="utf-8"))
        self.assertEqual(json.loads(target.read_text(encoding="utf-8")), [])
        restarted = self.replay(browse, until=3)
        self.assertFalse(visible(restarted, text="rune_local_snippet", within="settings-snippets"))
        self.assertFalse(visible(restarted, key="confirm-dialog"))
        self.assertEqual((settings.read_bytes(), settings.stat().st_mtime_ns), original_settings)

    def test_settings_import_validates_missing_source_without_writing(self):
        tree = self.replay([SETTINGS, DATA_SETTINGS, scroll_settings(2.2),
                            tap(3.0, "import-next")], until=4.4)
        self.expect_rendered(tree, text="a source is required", within="import-error")
        self.expect_rendered(tree, key="import-step-1")
        self.assertFalse(visible(tree, key="import-step-2"))
        self.assertFalse(self.db.exists())

    def test_connection_search_filters_by_name_case_insensitively(self):
        fixture(self.store, self.db)
        store = json.loads(self.store.read_text())
        store["connections"].append({**store["connections"][0], "id": "sandbox-local",
                                     "name": "Sandbox Local"})
        self.store.write_text(json.dumps(store), encoding="utf-8")
        search = fill(.5, "navigator-filter-input", "sAnDbOx")
        tree = self.replay(search, until=2)
        self.expect_rendered(tree, key="nav-conn-sandbox-local")
        self.assertFalse(visible(tree, key="nav-conn-e2e-sqlite"))
        tree = self.replay([*search, *fill(2.2, "navigator-filter-input", "no-match")], until=4)
        self.assertFalse(visible(tree, key="nav-group-all"))
        self.assertFalse(visible(tree, key="nav-conn-sandbox-local"))
        self.assertEqual(json.loads(self.store.read_text()), store)

    def test_legacy_connection_search_matches_saved_host_without_connecting(self):
        """Migrate the host-address case from connection-search-group.ts."""
        before = {"connections": [
            {"id": "primary", "name": "Reporting", "databaseType": "postgres",
             "host": "warehouse-a.invalid", "port": 5432},
            {"id": "secondary", "name": "Billing", "databaseType": "postgres",
             "host": "warehouse-b.invalid", "port": 5432},
            {"id": "local-file", "name": "Snapshot", "databaseType": "sqlite",
             "database": str(self.db)},
        ]}
        self.store.write_text(json.dumps(before), encoding="utf-8")
        keys = ("nav-conn-primary", "nav-conn-secondary", "nav-conn-local-file")
        initial = self.replay([], until=1)
        for row in keys:
            self.expect_rendered(initial, key=row)

        target = "navigator-filter-input"
        filtered = fill(.5, target, "HOUSE-a.INVALID")
        tree = self.replay(filtered, until=2)
        self.expect_rendered(tree, key=keys[0])
        for row in keys[1:]:
            self.assertFalse(visible(tree, key=row))
        self.assertFalse(visible(tree, key="nav-group-all-empty"))

        cleared = [*filtered, tap(2.15, target), key(2.4, "a", cmd=True), key(2.65, "Backspace")]
        tree = self.replay(cleared, until=3.5)
        for row in keys:
            self.expect_rendered(tree, key=row)
        self.assertEqual(json.loads(self.store.read_text(encoding="utf-8")), before)
        self.assertFalse(self.db.exists())

    def test_legacy_connection_probe_rejects_missing_host_and_invalid_port(self):
        """Migrate TC-CONN-005: validation is visible before any connection attempt."""
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        create = tap(.5, "connections-create-first")
        host = "connection-address-input"
        port = "connection-port-input"
        # The required host can be empty while the independent port still
        # holds its driver default. The probe must report a missing host.
        blank = [create, tap(1.3, host), key(1.6, "a", cmd=True), key(1.85, "Backspace"),
                 tap(2.4, "connection-test")]
        tree = self.replay(blank, until=3.3)
        self.expect_rendered(tree, text="Host or address is required.",
                             within="connection-probe-status")
        self.expect_rendered(tree, key="connection-dialog")
        self.expect_rendered(tree, key="connection-test")
        invalid = [*blank, *fill(3.6, host, "127.0.0.1"), *fill(4.4, port, "no-port")]
        tree = self.replay(invalid, until=5.2)
        self.assertFalse(visible(tree, key="connection-probe-status"))
        tree = self.replay([*invalid, tap(5.5, "connection-test")], until=6.5)
        self.expect_rendered(tree, text="Use host or host:port with a numeric port.",
                             within="connection-probe-status")
        self.assertFalse(self.store.exists())

    def test_legacy_connection_probe_fails_for_unreachable_loopback_endpoint(self):
        """Migrate TC-CONN-006 without DNS or an external network dependency."""
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        # Keep this assigned port reserved but never listen: no other test
        # can accidentally occupy it and make the negative case succeed.
        with socket.socket() as unused_endpoint:
            unused_endpoint.bind(("127.0.0.1", 0))
            port = unused_endpoint.getsockname()[1]
            actions = [tap(.5, "connections-create-first"),
                       *fill(1.4, "connection-address-input", "127.0.0.1"),
                       *fill(2.2, "connection-port-input", str(port)),
                       tap(3, "connection-test")]
            tree = self.replay(actions, until=10.5)
        # The closed loopback port reaches the host's connection timeout; the
        # React baseline (TC-CONN-006) only requires a visible failure result.
        self.expect_rendered(tree, text="The connection test timed out.",
                             within="connection-probe-status")
        self.expect_rendered(tree, key="connection-dialog")
        self.expect_rendered(tree, key="connection-test")
        self.assertFalse(self.store.exists())

    def test_new_connection_driver_search_filters_registry_without_changing_form(self):
        create = tap(.5, "connections-create-first")
        search = "new-conn-driver-search"
        opened = [create, tap(1.4, "connection-engine-option-sqlite")]
        filtered = [*opened, *fill(2.4, search, "  sQLi  ")]
        tree = self.replay(filtered, until=3.8)
        self.expect_rendered(tree, key="connection-engine-option-sqlite")
        for other in ("postgresql", "mysql", "redis"):
            self.assertFalse(visible(tree, key=f"connection-engine-option-{other}"))
        self.expect_rendered(tree, key="connection-database-input", within="connection-section-file")

        unmatched = [*filtered, *fill(4, search, "no-such-engine")]
        tree = self.replay(unmatched, until=5.4)
        self.expect_rendered(tree, key="new-conn-no-drivers")
        self.assertFalse(visible(tree, key="connection-engine-option-sqlite"))
        self.expect_rendered(tree, key="connection-database-input", within="connection-section-file")

        closed = [*unmatched, tap(5.8, "dialog-cancel")]
        tree = self.replay([*closed, tap(7, "connections-create-first")], until=8.3)
        self.expect_rendered(tree, key="connection-engine-option-sqlite")
        self.expect_rendered(tree, key="connection-engine-option-postgresql")
        self.assertFalse(visible(tree, key="new-conn-no-drivers"))
        self.assertFalse(self.store.exists())
        self.assertFalse(self.db.exists())

    def test_connection_dialog_cancel_does_not_save_draft(self):
        actions = [tap(.5, "connections-create-first"),
                   *fill(1.4, "connection-name-input", "Unsaved draft")]
        tree = self.replay(actions, until=2.7)
        self.expect_rendered(tree, key="connection-dialog")
        tree = self.replay([*actions, tap(2.9, "dialog-cancel")], until=4)
        self.expect_rendered(tree, key="connections-empty")
        self.assertFalse(visible(tree, key="connection-dialog"))
        self.assertFalse(self.store.exists())

    def test_legacy_sqlite_connection_form_requires_only_a_database_file_path(self):
        """Migrate the SQLite-specific path field from new-connection.ts."""
        opened = [tap(.5, "connections-create-first"),
                  tap(1.5, "connection-engine-option-sqlite")]
        tree = self.replay(opened, until=2.5)
        self.expect_rendered(tree, key="connection-name-input", within="connection-section-basic")
        self.expect_rendered(tree, key="connection-database-input", within="connection-section-file")
        self.assertFalse(visible(tree, key="connection-engine-input"))
        for network_field in ("address", "port", "username", "password"):
            self.assertFalse(visible(tree, key=f"connection-{network_field}-input"))

        tree = self.replay([*opened, tap(2.6, "connection-save")], until=4)
        self.expect_rendered(tree, text="a database file path is required",
                             within="connection-form-error")
        self.expect_rendered(tree, key="connection-dialog")
        self.assertFalse(self.store.exists())
        self.assertFalse(self.db.exists())

    def test_sqlite_chart_view_uses_numeric_results_and_returns_to_grid(self):
        fixture(self.store, self.db)
        sql = "SELECT 'Ada' AS label, id AS metric FROM customers ORDER BY id;"
        chart = [*query_steps(sql), tap(11, "result-workspace-view-chart")]
        settings = self.root / "settings.json"
        for theme in ("light", "dark"):
            with self.subTest(theme=theme):
                settings.write_text(
                    json.dumps({"ui": {"language": "en", "themeMode": theme}}),
                    encoding="utf-8",
                )
                tree = self.replay(chart, until=12.4, size="1440x640")
                self.expect_rendered(tree, key="pie-chart", within="result-chart")
                self.expect_rendered(tree, key="chart-axis-configurator")
                self.assertFalse(visible(tree, key="result-grid"))
                self.assertFalse(visible(tree, key="result-find-toggle"))
                self.assertFalse(visible(tree, key="result-find-bar"))

                tree = self.replay([*chart, tap(12.8, "result-workspace-view-table")], until=14.2,
                                   size="1440x640")
                self.expect_rendered(tree, text="Ada", within="result-cell-0-0")
                self.expect_rendered(tree, text="2", within="result-cell-1-1")
                self.expect_rendered(tree, key="result-find-toggle", within="result-status-bar")
                self.assertFalse(visible(tree, key="result-find-toggle", within="result-workspace-toolbar"))
                status = self._settled_rect(tree, "result-status-bar")
                trigger = self._settled_rect(tree, "result-find-toggle")
                switch = self._settled_rect(tree, "result-workspace-toolbar")
                self.assertGreaterEqual(trigger[1] + .25, switch[1] + switch[3])
                # The React status bar uses px-3 (12px), not px-2.
                self.assertAlmostEqual(trigger[0] + trigger[2], status[0] + status[2] - 12,
                                       delta=.5)
                self.assertGreater(trigger[2], 24)

    def test_legacy_query_chart_table_exports_selected_retained_sqlite_result(self):
        """Migrate query-result-chart-journey.ts with real CSV and independent SQLite oracles."""
        fixture(self.store, self.db)
        statement = ("SELECT category, amount, missing, empty FROM export_probe "
                     "WHERE amount != 99 ORDER BY id;")
        mutation = "UPDATE export_probe SET category='changed after SELECT' WHERE id=1;"
        with sqlite3.connect(self.db) as db:
            db.execute("CREATE TABLE export_probe (id INTEGER PRIMARY KEY, category TEXT NOT NULL, "
                       "amount INTEGER NOT NULL, missing TEXT, empty TEXT NOT NULL)")
            db.executemany("INSERT INTO export_probe VALUES (?, ?, ?, ?, ?)", [
                (1, '雪, "quoted"\r\nsecond line', 12, None, ""),
                (2, "negative", -7, "set", ""),
                (3, "excluded", 99, None, "control"),
            ])
            headers = [column[0] for column in db.execute(statement).description]
            before = db.execute(statement).fetchall()
        destination = self.root / "retained.csv"
        overwrite = self.root / "protected.csv"

        initial = [*query_steps(statement)[:-2],
                   {"t": 4.9, "type": "paste", "text": statement},
                   tap(8, "sql-run")]
        chart_steps = [*initial, tap(10.8, "result-workspace-view-chart")]
        chart = self.replay(chart_steps, until=12.2)
        self.expect_rendered(chart, key="pie-chart", within="result-chart")
        self.assertFalse(visible(chart, key="result-grid"))
        self.assertFalse(visible(chart, key="data-table-export"))
        to_table = [*chart_steps, tap(12.4, "result-workspace-view-table")]
        review = [*to_table, tap(14.2, "data-table-export")]
        dialog = self.replay(review, until=15.7)
        self.expect_rendered(dialog, key="data-export-dialog")
        self.expect_rendered(dialog, key="data-export-dialog-summary", within="data-export-dialog")
        self.expect_rendered(dialog, text="NULL", within="result-cell-0-2")
        self.assertFalse(visible(dialog, text="NULL", within="result-cell-0-3"))
        self.expect_rendered(dialog, text="12", within="result-cell-0-1")
        self.assertFalse(list(self.root.rglob("*.csv")))
        cancelled = self.replay([
            *review, tap(16, "data-export-dialog-footer-export"),
            {"t": 17.2, "type": "file-dialog-cancel"},
        ], until=19)
        self.expect_rendered(cancelled, key="query-csv-cancelled", within="result-workspace")
        self.assertFalse(visible(cancelled, key="query-csv-saved"))
        self.assertFalse(list(self.root.rglob("*.csv")))

        restore = [*to_table, *fill(14.6, "sql-editor-scroll", mutation), tap(18, "sql-run"),
                   tap(21.2, "query-result-tab-1"), tap(22.8, "data-table-export")]
        # Distinct new and old tab contents: the save is of the first retained
        # result, not the editor's current SQL, a fresh DB read, or the later tab.
        saved = self.replay([
            *restore, tap(24.6, "data-export-dialog-footer-export"),
            {"t": 25.7, "type": "file-dialog", "path": str(destination)},
        ], until=29, timeout=95)
        self.expect_rendered(saved, key="query-csv-saved", within="result-workspace")
        self.expect_rendered(saved, text="12", within="result-cell-0-1")
        self.assertFalse(visible(saved, key="query-csv-error"))
        with destination.open(newline="", encoding="utf-8") as stream:
            records = list(csv.reader(stream))
        self.assertEqual(records, [headers, *[
            ["" if value is None else str(value) for value in row] for row in before
        ]])
        self.assertIn(b'12,,""\n', destination.read_bytes())  # SQL NULL vs literal ""
        with sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True) as db:
            after = db.execute(statement).fetchall()
        self.assertEqual(after, [("changed after SELECT", *before[0][1:]), before[1]])
        recorded = json.loads((self.root / "query-history.json").read_text(encoding="utf-8"))
        self.assertEqual([row["sql"].rstrip(";") for row in recorded[-2:]],
                         [statement.rstrip(";"), mutation.rstrip(";")])

        overwrite.write_bytes(b"existing value")
        refused = self.replay([
            *review, tap(16, "data-export-dialog-footer-export"),
            {"t": 17.2, "type": "file-dialog", "path": str(overwrite)},
        ], until=20, timeout=80)
        self.expect_rendered(refused, key="query-csv-error", within="result-workspace")
        self.assertEqual(overwrite.read_bytes(), b"existing value")

    def test_sqlite_read_only_profile_rejects_query_writes(self):
        fixture(self.store, self.db)
        profile = json.loads(self.store.read_text())
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        self.replay(query_steps("UPDATE customers SET customer_name='must-not-write' WHERE id=1;"),
                    until=11)
        with sqlite3.connect(self.db) as db:
            self.assertEqual(db.execute(
                "SELECT customer_name FROM customers WHERE id=1").fetchone(), ("fixture-ada",))

    def test_settings_page_size_and_default_sort_do_not_share_popup_or_draft(self):
        config = self.root / "settings.json"
        config.write_text(json.dumps({
            "ui": {"language": "en", "tablePageSize": 17, "queryMaxRows": 23},
            "defaultTableSort": "primaryKeyDesc", "unrelated": ["keep"],
        }), encoding="utf-8")
        initial = config.read_bytes()
        sort = "settings-default-table-sort-trigger"
        sort_menu = "settings-default-table-sort-content"
        page_menu = "settings-page-size-preset-content"
        page_edit = [SETTINGS, DATA_SETTINGS, *open_custom_page_size(2.1),
                     *fill(3.35, "settings-page-size-input", "31")]
        page_open = self.replay(page_edit, until=4.5)
        self.expect_rendered(page_open, key=CUSTOM_PAGE_SIZE)
        self.assertFalse(visible(page_open, key=page_menu))
        self.assertFalse(visible(page_open, key=sort_menu))
        self.assertEqual(config.read_bytes(), initial)

        after_page = [*page_edit, key(4.75, "Escape"), tap(5.65, sort)]
        sort_open = self.replay(after_page, until=6.55)
        self.assertFalse(visible(sort_open, key=CUSTOM_PAGE_SIZE))
        self.assertFalse(visible(sort_open, key=page_menu))
        for label in ("Primary key, ascending", "Primary key, descending", "Do not sort"):
            self.expect_rendered(sort_open, text=label, within=sort_menu)
        self.expect_rendered(sort_open, text="17 rows", within=PAGE_SIZE)
        self.assertEqual(config.read_bytes(), initial)

        page_again = self.replay(
            [*after_page, key(6.8, "Escape"), tap(7.75, PAGE_SIZE)], until=8.65)
        self.assertFalse(visible(page_again, key=CUSTOM_PAGE_SIZE))
        self.assertFalse(visible(page_again, key=sort_menu))
        self.expect_rendered(page_again, text="50 rows", within=page_menu)
        self.expect_rendered(page_again, text="Primary key, descending", within=sort)
        self.assertEqual(config.read_bytes(), initial)

    def test_settings_row_count_mode_persists_and_controls_real_sqlite_pages(self):
        config = self.root / "settings.json"
        initial = {"rowCountMode": "future-mode", "rowCountEstimateThreshold": 7,
                   "defaultTableSort": "primaryKeyAsc", "unrelated": ["keep"],
                   "ui": {"language": "en", "tablePageSize": 2, "queryMaxRows": 23}}
        config.write_text(json.dumps(initial), encoding="utf-8")
        before_config = config.read_bytes()
        with sqlite3.connect(self.db) as db:
            db.executescript("""
                CREATE TABLE customers(id INTEGER PRIMARY KEY, name TEXT NOT NULL);
                INSERT INTO customers VALUES
                    (1,'row-a'), (2,'row-b'), (3,'row-c'), (4,'row-d'), (5,'row-e');
            """)
        self.store.write_text(json.dumps({"connections": [{
            "id": "e2e-sqlite", "name": "Rune SQLite row count", "databaseType": "sqlite",
            "database": str(self.db), "readOnly": True,
            "connectionTimeout": 30, "maxPoolSize": 2,
        }]}), encoding="utf-8")
        before_db = self.db.read_bytes()
        with sqlite3.connect(self.db.as_uri() + "?mode=ro", uri=True) as db:
            count = db.execute("SELECT count(*) FROM customers").fetchone()[0]
            ordered = db.execute("SELECT name FROM customers ORDER BY id").fetchall()
        self.assertEqual(count, 5)

        trigger = "settings-row-count-mode-trigger"
        menu = "settings-row-count-mode-content"
        menu_path = [SETTINGS, DATA_SETTINGS, tap(2.1, trigger)]
        opened = self.replay(menu_path, until=3.0)
        options = ("Automatic", "Always exact", "Estimate when possible", "Do not count")
        for label in options:
            self.expect_rendered(opened, text=label, within=menu)
        self.assertFalse(visible(opened, key="settings-default-table-sort-content"))
        self.assertFalse(visible(opened, key="settings-page-size-preset-content"))
        canceled = self.replay([*menu_path, key(3.3, "Escape")], until=4.4)
        self.expect_rendered(canceled, text="Automatic", within=trigger)
        self.assertFalse(visible(canceled, key=menu))
        self.assertEqual(config.read_bytes(), before_config)

        def choose(index, wire):
            picked = self.replay([*menu_path, tap(3.3, f"option{index}")], until=4.4)
            self.expect_rendered(picked, text=options[index], within=trigger)
            self.assertFalse(visible(picked, key=menu))
            self.assertFalse(visible(picked, key="settings-error"))
            self.assertEqual(json.loads(config.read_text(encoding="utf-8")),
                             {**initial, "rowCountMode": wire})

        def page(tree, number, rows, exact=False):
            label = f"Page {number} / 3" if exact else f"Page {number}"
            self.expect_rendered(tree, key="grid-page-label", text=label)
            self.expect_rendered(tree, key="grid-readonly", within="data-grid")
            start = (number - 1) * 2 + 1
            end = start + len(rows) - 1
            total = str(count) if exact else "Row count unavailable"
            self.expect_rendered(
                tree, key="grid-page-range", text=f"{start}–{end} / {total}", within="grid-footer"
            )
            self.expect_rendered(tree, key="status-context")
            context = [node["text"] for node in tree["elements"]
                       if node.get("key") == "status-context" and not node.get("exiting")]
            self.assertEqual(len(context), 1)
            self.assertIn(f"{count} rows" if exact else "Row count unavailable", context[0])
            for i, (name,) in enumerate(rows):
                self.expect_rendered(tree, text=name, within=f"cell-{i}-1")
            self.assertFalse(visible(tree, key="table-loading", within="grid-footer"))

        choose(3, "none")
        reopened = self.replay([SETTINGS, DATA_SETTINGS], until=2.6)
        self.expect_rendered(reopened, text="Do not count", within=trigger)
        page(self.replay(OPEN, until=4.9), 1, ordered[:2])
        second = [*OPEN, tap(5.0, "page-next")]
        page(self.replay(second, until=6.7), 2, ordered[2:4])
        third = [*second, tap(7.0, "page-next"), tap(8.7, "page-next")]
        page(self.replay(third, until=9.8), 3, ordered[4:])
        page(self.replay([*third, tap(10.4, "page-prev")], until=11.9),
             2, ordered[2:4])

        choose(1, "exact")
        reopened = self.replay([SETTINGS, DATA_SETTINGS], until=2.6)
        self.expect_rendered(reopened, text="Always exact", within=trigger)
        page(self.replay(OPEN, until=4.9), 1, ordered[:2], exact=True)
        choose(2, "estimated")
        # SQLite genuinely cannot estimate: report the actual exact fallback.
        page(self.replay(OPEN, until=4.9), 1, ordered[:2], exact=True)
        self.assertEqual(self.db.read_bytes(), before_db)

    def _open_real_row_count_boundary_page(self, total, *, mode="exact"):
        config = self.root / "settings.json"
        initial = {
            "ui": {"language": "en", "tablePageSize": 25, "queryMaxRows": 23},
            "rowCountMode": mode, "defaultTableSort": "primaryKeyAsc",
            "rowCountEstimateThreshold": 200000, "unrelated": ["keep"],
        }
        config.write_text(json.dumps(initial), encoding="utf-8")
        with sqlite3.connect(self.db) as db:
            db.execute("CREATE TABLE customers(id INTEGER PRIMARY KEY, name TEXT NOT NULL)")
            db.executemany("INSERT INTO customers VALUES (?,?)",
                           ((i, f"boundary-{i:03}") for i in range(1, total + 1)))
        self.store.write_text(json.dumps({"connections": [{
            "id": "e2e-sqlite", "name": "Rune SQLite page boundary", "databaseType": "sqlite",
            "database": str(self.db), "readOnly": True,
            "connectionTimeout": 30, "maxPoolSize": 2,
        }]}), encoding="utf-8")
        with sqlite3.connect(self.db.as_uri() + "?mode=ro", uri=True) as db:
            self.assertEqual(db.execute("SELECT count(*) FROM customers").fetchone(), (total,))
            self.assertEqual(
                db.execute("SELECT name FROM customers ORDER BY id LIMIT 50 OFFSET 50").fetchall(),
                [] if total == 50 else [("boundary-051",)],
            )
        db_before = self.db.read_bytes()
        picked = self.replay([SETTINGS, DATA_SETTINGS, tap(2.1, PAGE_SIZE),
                              tap(3.2, "option1")], until=4.3)
        self.expect_rendered(picked, text="50 rows", within=PAGE_SIZE)
        self.expect_rendered(picked, text=("Always exact" if mode == "exact" else "Do not count"),
                             within="settings-row-count-mode-trigger")
        self.assertFalse(visible(picked, key="settings-error"))
        self.assertEqual(json.loads(config.read_text(encoding="utf-8")),
                         {**initial, "ui": {**initial["ui"], "tablePageSize": 50}})
        return config.read_bytes(), db_before

    def _row_count_next_at(self, tree, t):
        (x, y, width, height) = self._settled_rect(tree, "page-next")
        return {"t": t, "type": "tap", "x": x + width / 2, "y": y + height / 2}

    def _expect_row_count_next_action(self, tree, enabled):
        def visit(node):
            if node.get("key") == "page-next":
                yield node
            for child in node.get("children", []):
                yield from visit(child)
        matching = list(visit(tree["accessibility"]))
        self.assertEqual(len(matching), 1)
        target = matching[0]
        self.assertEqual(target.get("role"), "button")
        self.assertEqual("disabled" in target.get("states", []), not enabled)
        self.assertEqual("click" in target.get("actions", []), enabled)

    def test_settings_exact_50_rows_disables_next_on_full_final_page(self):
        settings, database = self._open_real_row_count_boundary_page(50)
        first = self.replay(OPEN, until=4.9)
        self.expect_rendered(first, key="grid-page-label", text="Page 1 / 1")
        self.expect_rendered(first, key="grid-page-range", text="1–50 / 50", within="grid-footer")
        self.expect_rendered(first, text="50", within="grid-page-size-readout")
        self.expect_rendered(first, text="boundary-001", within="cell-0-1")
        self.expect_rendered(first, key="grid-readonly", within="data-grid")
        attempted = self.replay([*OPEN, self._row_count_next_at(first, 5.2)], until=6.9)
        self.expect_rendered(attempted, key="grid-page-label", text="Page 1 / 1")
        self.expect_rendered(attempted, text="boundary-001", within="cell-0-1")
        self.assertFalse(visible(attempted, key="table-loading"))
        self.assertEqual((self.root / "settings.json").read_bytes(), settings)
        self.assertEqual(self.db.read_bytes(), database)
        # Checked after the physical attempt, so a red result on old source
        # distinguishes a misleading click affordance from wrong rows/paging.
        self._expect_row_count_next_action(first, False)
        self._expect_row_count_next_action(attempted, False)

    def test_settings_exact_51_rows_enables_next_and_renders_row_51(self):
        settings, database = self._open_real_row_count_boundary_page(51)
        first = self.replay(OPEN, until=4.9)
        self.expect_rendered(first, key="grid-page-label", text="Page 1 / 2")
        self.expect_rendered(first, key="grid-page-range", text="1–50 / 51", within="grid-footer")
        self.expect_rendered(first, text="50", within="grid-page-size-readout")
        self.expect_rendered(first, text="boundary-001", within="cell-0-1")
        self._expect_row_count_next_action(first, True)
        second = self.replay([*OPEN, self._row_count_next_at(first, 5.2)], until=6.9)
        self.expect_rendered(second, key="grid-page-label", text="Page 2 / 2")
        self.expect_rendered(second, text="boundary-051", within="cell-0-1")
        self.expect_rendered(second, key="grid-readonly", within="data-grid")
        self.assertFalse(visible(second, text="boundary-001", within="data-grid"))
        self._expect_row_count_next_action(second, False)
        self.assertEqual((self.root / "settings.json").read_bytes(), settings)
        self.assertEqual(self.db.read_bytes(), database)

    def test_settings_no_count_full_page_probe_preserves_data_and_resets_on_filter(self):
        settings, database = self._open_real_row_count_boundary_page(50, mode="none")
        first = self.replay(OPEN, until=4.9)
        self.expect_rendered(first, key="grid-page-label", text="Page 1")
        self.expect_rendered(
            first, key="grid-page-range", text="1–50 / Row count unavailable", within="grid-footer"
        )
        self.expect_rendered(first, text="boundary-001", within="cell-0-1")
        self._expect_row_count_next_action(first, True)
        probe = [*OPEN, self._row_count_next_at(first, 5.2)]
        retained = self.replay(probe, until=6.9)
        self.expect_rendered(retained, key="grid-page-label", text="Page 1")
        self.expect_rendered(retained, text="boundary-001", within="cell-0-1")
        self.expect_rendered(
            retained, key="grid-page-range", text="1–50 / Row count unavailable", within="grid-footer"
        )
        self.assertFalse(visible(retained, text="50 rows", within="grid-footer"))
        self._expect_row_count_next_action(retained, False)

        # A genuine empty result from a normal filter must still replace the
        # old rows. Clearing that filter resets the exhausted probe state.
        filtered = [*probe, *fill(7.35, "table-quick-filter", "name = 'missing-boundary'"),
                    key(8.55, "Enter")]
        empty = self.replay(filtered, until=10.4)
        self.expect_rendered(empty, key="grid-page-label", text="Page 1")
        self.expect_rendered(empty, text="name = 'missing-boundary'", within="table-quick-filter")
        self.expect_rendered(
            empty, key="grid-page-range", text="0–0 / Row count unavailable", within="grid-footer"
        )
        self.assertFalse(visible(empty, text="boundary-001", within="data-grid"))
        self._expect_row_count_next_action(empty, False)

        clear = [*filtered, tap(10.8, "table-quick-filter"), key(11.05, "a", cmd=True),
                 key(11.3, "Backspace"), key(11.55, "Enter")]
        again = self.replay(clear, until=13.1)
        self.expect_rendered(again, text="boundary-001", within="cell-0-1")
        self.expect_rendered(
            again, key="grid-page-range", text="1–50 / Row count unavailable", within="grid-footer"
        )
        self._expect_row_count_next_action(again, True)
        self.assertEqual((self.root / "settings.json").read_bytes(), settings)
        self.assertEqual(self.db.read_bytes(), database)

    def test_settings_default_table_sort_persists_and_controls_native_sqlite_reads(self):
        settings = self.root / "settings.json"
        initial = {"ui": {"language": "en", "tablePageSize": 2, "queryMaxRows": 23},
                   "future-prefs": ["keep"], "defaultTableSort": "future-mode"}
        settings.write_text(json.dumps(initial), encoding="utf-8")
        original = settings.read_bytes()
        with sqlite3.connect(self.db) as db:
            db.executescript("""
                CREATE TABLE customers(id INTEGER PRIMARY KEY, name TEXT NOT NULL);
                CREATE TABLE orders(name TEXT NOT NULL, payload TEXT NOT NULL);
                INSERT INTO customers VALUES (1,'zulu'),(2,'alpha'),(3,'mike'),(4,'bravo');
                INSERT INTO orders VALUES ('zulu','first'),('alpha','second'),
                    ('mike','third'),('bravo','fourth');
            """)
        self.store.write_text(json.dumps({"connections": [{
            "id": "e2e-sqlite", "name": "Rune SQLite default sort", "databaseType": "sqlite",
            "database": str(self.db), "readOnly": True, "connectionTimeout": 30, "maxPoolSize": 2,
        }]}), encoding="utf-8")
        with sqlite3.connect(self.db.as_uri() + "?mode=ro", uri=True) as db:
            desc = db.execute("SELECT name FROM customers ORDER BY id DESC LIMIT 2").fetchall()
            desc_next = db.execute("SELECT name FROM customers ORDER BY id DESC LIMIT 2 OFFSET 2").fetchall()
            asc = db.execute("SELECT name FROM customers ORDER BY id ASC LIMIT 2").fetchall()
            manual = db.execute("SELECT name FROM customers ORDER BY name ASC LIMIT 2").fetchall()
            driver_orders = db.execute("SELECT name FROM orders ORDER BY name ASC LIMIT 2").fetchall()
            none = db.execute("SELECT name FROM orders LIMIT 2").fetchall()
        self.assertNotEqual(desc, manual)
        self.assertNotEqual(driver_orders, none, "the SQLite fixture distinguishes local query plans")
        before = self.db.read_bytes()

        trigger = "settings-default-table-sort-trigger"
        menu = "settings-default-table-sort-content"
        menu_path = [SETTINGS, DATA_SETTINGS, tap(2.1, trigger)]
        opened = self.replay(menu_path, until=3.0)
        for label in ("Primary key, ascending", "Primary key, descending", "Do not sort"):
            self.expect_rendered(opened, text=label, within=menu)
        self.assertEqual(settings.read_bytes(), original)
        canceled = self.replay([*menu_path, key(3.3, "Escape")], until=4.3)
        self.assertFalse(visible(canceled, key=menu))
        self.expect_rendered(canceled, text="Primary key, ascending", within=trigger)
        self.assertEqual(settings.read_bytes(), original)

        def choose(index, label, wire):
            picked = self.replay([*menu_path, tap(3.3, f"option{index}")], until=4.4)
            self.assertFalse(visible(picked, key="settings-error"))
            self.assertFalse(visible(picked, key=menu))
            self.expect_rendered(picked, text=label, within=trigger)
            self.assertEqual(json.loads(settings.read_text(encoding="utf-8")),
                             {**initial, "defaultTableSort": wire})

        def expect_page(tree, rows, col=1, direction=None):
            self.expect_rendered(tree, key="grid-readonly", within="data-grid")
            self._expect_table_header_sort(tree, col, "name", direction)
            for i, (name,) in enumerate(rows):
                self.expect_rendered(tree, text=name, within=f"cell-{i}-{col}")

        choose(1, "Primary key, descending", "primaryKeyDesc")
        # All reads take place in a fresh real app, not a mutation of the
        # test state; the normal page control exercises the same worker.
        expect_page(self.replay(OPEN, until=4.9), desc)
        paged = self.replay([*OPEN, tap(5.0, "page-next")], until=6.8)
        self.expect_rendered(paged, key="grid-page-label", text="Page 2 / 2")
        expect_page(paged, desc_next)

        sort_a = [*OPEN, tap(5.2, "head-1")]
        expect_page(self.replay(sort_a, until=6.8), manual, direction="ascending")
        b = [*sort_a, tap(7.0, "tree-table-orders")]
        expect_page(self.replay(b, until=8.8), driver_orders, col=0)
        a_again = self.replay([*b, tap(9.1, "tab-1")], until=10.9)
        expect_page(a_again, manual, direction="ascending")
        # Clear through the two remaining real header cycle presses.
        expect_page(self.replay([*sort_a, tap(7.0, "head-1"), tap(8.5, "head-1")],
                                until=10.2), desc)

        choose(2, "Do not sort", "none")
        expect_page(self.replay([OPEN[0], tap(3, "tree-table-orders")], until=4.9),
                    none, col=0)
        choose(0, "Primary key, ascending", "primaryKeyAsc")
        expect_page(self.replay(OPEN, until=4.9), asc)
        self.assertEqual(self.db.read_bytes(), before)

    def test_sqlite_manual_table_sort_follows_only_its_own_tab(self):
        """An identical sortable column on two real SQLite tables must not leak order."""
        with sqlite3.connect(self.db) as db:
            db.executescript("""
                CREATE TABLE customers(id INTEGER PRIMARY KEY, name TEXT NOT NULL);
                CREATE TABLE orders(id INTEGER PRIMARY KEY, name TEXT NOT NULL);
                INSERT INTO customers VALUES (1,'zora'),(2,'amber'),(3,'mica');
                INSERT INTO orders VALUES (1,'tango'),(2,'bravo'),(3,'delta');
            """)
        self.store.write_text(json.dumps({"connections":[{
            "id":"e2e-sqlite", "name":"Rune SQLite sort ownership", "databaseType":"sqlite",
            "database":str(self.db), "readOnly":True, "connectionTimeout":30, "maxPoolSize":2,
        }]}), encoding="utf-8")
        before = self.db.read_bytes()
        with sqlite3.connect(self.db.as_uri()+"?mode=ro", uri=True) as db:
            customers_default = db.execute("SELECT name FROM customers").fetchall()
            customers_asc = db.execute("SELECT name FROM customers ORDER BY name ASC").fetchall()
            orders_default = db.execute("SELECT name FROM orders").fetchall()
            orders_desc = db.execute("SELECT name FROM orders ORDER BY name DESC").fetchall()
        self.assertNotEqual(customers_default, customers_asc)
        self.assertNotEqual(orders_default, orders_desc)

        def expect_order(tree, rows, direction=None):
            self.expect_rendered(tree, key="grid-readonly", within="data-grid")
            self._expect_table_header_sort(tree, 1, "name", direction)
            for i, (name,) in enumerate(rows):
                self.expect_rendered(tree, text=name, within=f"cell-{i}-1")

        a = [*OPEN, tap(5.2, "head-1")]
        expect_order(self.replay(a, until=6.8), customers_asc, "ascending")
        b = [*a, tap(7.0, "tree-table-orders")]
        unsorted_b = self.replay(b, until=8.8)
        self.expect_rendered(unsorted_b, text="customers", within="tab-1")
        self.expect_rendered(unsorted_b, text="orders", within="tab-2")
        expect_order(unsorted_b, orders_default)
        ordered_b = [*b, tap(9.1, "head-1"), tap(10.6, "head-1")]
        expect_order(self.replay(ordered_b, until=12), orders_desc, "descending")

        back_a = [*ordered_b, tap(12.3, "tab-1")]
        expect_order(self.replay(back_a, until=13.9), customers_asc, "ascending")
        back_b = [*back_a, tap(14.1, "tab-2")]
        expect_order(self.replay(back_b, until=15.6), orders_desc, "descending")

        reopened_a = self.replay([
            *back_b, tap(16, "tab-close-1"), tap(17, "tree-table-customers"),
        ], until=18.7, timeout=75)
        self.assertFalse(visible(reopened_a, key="tab-1"))
        self.expect_rendered(reopened_a, text="customers", within="tab-3")
        expect_order(reopened_a, customers_default)
        self.assertEqual(self.db.read_bytes(), before)

    def test_sqlite_query_retains_rows_across_result_batches(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        sql = ("WITH RECURSIVE n(i) AS(SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<600) "
               "SELECT i, 'batch-'||i AS marker FROM n;")
        with sqlite3.connect(self.db) as connection:
            expected = connection.execute(sql).fetchall()
        self.assertEqual((len(expected), expected[-1]), (600, (600, "batch-600")))
        tree = self.replay([
            *query_steps(sql), tap(10.45, "result-find-toggle"),
            *fill(11.0, "result-find-needle", expected[-1][1]),
        ], until=14.0)
        self.expect_result_grid_shape(tree, 600, 2)
        self.expect_rendered(tree, key="result-find-count", text="1 of 600 rows")
        self.expect_rendered(tree, text=expected[-1][1], within="result-cell-0-1")
        self.assertFalse(visible(tree, key="result-cell-1-1"))

    def test_sqlite_dirty_count_reverts_one_cell_and_commits_only_remaining_edits(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        with closing(sqlite3.connect(self.db)) as connection, connection:
            connection.executescript("""
                ALTER TABLE customers ADD COLUMN score INTEGER NOT NULL DEFAULT 0;
                UPDATE customers SET score = id * 10;
                CREATE TABLE edit_audit (id INTEGER);
                CREATE TRIGGER audit_customer_edit AFTER UPDATE ON customers
                BEGIN INSERT INTO edit_audit VALUES (NEW.id); END;
            """)

        def rows():
            with sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True) as connection:
                return connection.execute(
                    "SELECT id, customer_name, score FROM customers ORDER BY id").fetchall()

        def edit(t, cell, value):
            return [tap(t, cell), key(t + .35, "Enter"), tap(t + .6, "grid-editor"),
                    key(t + .95, "a", cmd=True), type_text(t + 1.3, value),
                    key(t + 2.15, "Enter")]

        before = [(1, "fixture-ada", 10), (2, "fixture-lin", 20)]
        self.assertEqual(rows(), before)
        staged_steps = [
            *OPEN, *edit(4.8, "cell-0-1", "Ada, staged"),
            *edit(7.4, "cell-0-2", "17"), *edit(10.0, "cell-1-1", "temporary"),
        ]
        staged = self.replay(staged_steps, until=12.8)
        self.expect_rendered(staged, text="3 pending changes — use Commit/Rollback",
                             within="pending-changes-bar")
        self.expect_rendered(staged, text="temporary", within="cell-1-1")
        self.assertEqual(rows(), before)

        reverted_steps = [*staged_steps, *edit(13.1, "cell-1-1", "fixture-lin")]
        reverted = self.replay(reverted_steps, until=15.8)
        self.expect_rendered(reverted, text="2 pending changes — use Commit/Rollback",
                             within="pending-changes-bar")
        self.expect_rendered(reverted, text="fixture-lin", within="cell-1-1")
        self.assertEqual(rows(), before)

        commit = [*reverted_steps, tap(16.2, "commit-staged")]
        review = self.replay(commit, until=16.8)
        self.expect_rendered(review, text="Commit 1 updates and 0 deletes?", within="table-commit-confirm")
        committed = self.replay([*commit, tap(16.9, "confirm-dialog-ok")], until=19.0)
        self.assertFalse(visible(committed, text="2 pending changes — use Commit/Rollback"))
        self.expect_rendered(committed, text="Ada, staged", within="cell-0-1")
        self.expect_rendered(committed, text="17", within="cell-0-2")
        self.assertEqual(rows(), [(1, "Ada, staged", 17), before[1]])
        with closing(sqlite3.connect(self.db)) as connection:
            self.assertEqual(connection.execute("SELECT id FROM edit_audit").fetchall(), [(1,)])

    def test_live_pending_dirty_count_reverts_and_groups_exact_remaining_row(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text('{"safeMode":false,"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8")
        with closing(sqlite3.connect(self.db)) as connection, connection:
            connection.executescript("""
                ALTER TABLE customers ADD COLUMN score INTEGER NOT NULL DEFAULT 0;
                UPDATE customers SET score = id * 10;
                CREATE TABLE edit_audit (id INTEGER);
                CREATE TRIGGER audit_customer_edit AFTER UPDATE ON customers
                BEGIN INSERT INTO edit_audit VALUES (NEW.id); END;
            """)

        def rows():
            with sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True) as connection:
                return connection.execute(
                    "SELECT id, customer_name, score FROM customers ORDER BY id").fetchall()

        def edit(t, cell, value):
            return [tap(t, cell), key(t + .35, "Enter"), tap(t + .6, "grid-editor"),
                    key(t + .95, "a", cmd=True), type_text(t + 1.3, value),
                    key(t + 2.15, "Enter")]

        before = [(1, "fixture-ada", 10), (2, "fixture-lin", 20)]
        self.assertEqual(rows(), before)
        staged_steps = [
            *OPEN, *edit(4.8, "cell-0-1", "Ada, staged"),
            *edit(7.4, "cell-0-2", "17"), *edit(10.0, "cell-1-1", "temporary"),
        ]
        staged = self.replay(staged_steps, until=12.8,
                             snap=self.artifacts / "live-dirty-three.png" if self.artifacts else None)
        self.expect_rendered(staged, key="pending-cells-count", text="3 cells changed")
        self.expect_rendered(staged, key="pending-changes-updates", text="2 updates")
        self.expect_rendered(staged, text="temporary", within="cell-1-1")
        self.assertEqual(rows(), before)

        reverted_steps = [*staged_steps, *edit(13.1, "cell-1-1", "fixture-lin")]
        reverted = self.replay(reverted_steps, until=15.8,
                               snap=self.artifacts / "live-dirty-two.png" if self.artifacts else None)
        self.expect_rendered(reverted, key="pending-cells-count", text="2 cells changed")
        self.expect_rendered(reverted, key="pending-changes-updates", text="1 updates")
        self.expect_rendered(reverted, text="fixture-lin", within="cell-1-1")
        self.assertEqual(rows(), before)

        # The current live pending bar owns Preview and explicit Commit.
        # The historical footer-confirmation test above remains unchanged.
        review_steps = [*reverted_steps, tap(16.2, "pending-preview")]
        reviewed = self.replay(review_steps, until=18.2,
                               snap=self.artifacts / "live-dirty-one-row-plan.png" if self.artifacts else None)
        self.expect_rendered(reviewed, key="pending-plan-dialog")
        self.expect_rendered(reviewed, key="pending-plan-statement-sql-0")
        self.assertFalse(visible(reviewed, key="pending-plan-statement-sql-1"))
        sql = next(n["text"] for n in reviewed["elements"]
                   if n.get("key") == "pending-plan-statement-sql-0")
        self.assertIn("UPDATE", sql.upper())
        self.assertIn("?", sql)
        self.assertNotIn("Ada, staged", sql)
        self.assertLess(sql.index("customer_name"), sql.index("score"))
        params = next(n["text"] for n in reviewed["elements"]
                      if n.get("key") == "pending-plan-statement-params-0")
        self.assertIn("Ada, staged", params)
        self.assertIn("17", params)
        self.assertNotIn("temporary", params)
        self.assertEqual(rows(), before)
        ready_steps = [*review_steps, tap(18.4, "pending-plan-close")]
        ready = self.replay(ready_steps, until=19.4)
        self.assertFalse(visible(ready, key="pending-plan-dialog"))
        self.expect_rendered(ready, key="pending-cells-count", text="2 cells changed")
        self.assertEqual(rows(), before)
        committed = self.replay([*ready_steps, tap(19.7, "pending-commit")], until=22.2)
        self.assertFalse(visible(committed, key="table-commit-confirm"))
        self.assertFalse(visible(committed, key="pending-changes-bar"))
        self.expect_rendered(committed, text="Ada, staged", within="cell-0-1")
        self.expect_rendered(committed, text="17", within="cell-0-2")
        self.assertEqual(rows(), [(1, "Ada, staged", 17), before[1]])
        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as connection:
            self.assertEqual(connection.execute("SELECT id FROM edit_audit").fetchall(), [(1,)])

    def test_sqlite_grid_rejects_atomic_batch_then_commits_corrected_values(self):
        fixture(self.store, self.db)
        with sqlite3.connect(self.db) as connection:
            connection.executescript("""
                CREATE TABLE edit_audit (id INTEGER, name TEXT);
                CREATE TRIGGER reject_second_edit BEFORE UPDATE ON customers
                WHEN OLD.id=2 AND NEW.customer_name='reject-this'
                BEGIN SELECT RAISE(ABORT, 'fixture rejected row two'); END;
                CREATE TRIGGER log_edits AFTER UPDATE ON customers
                BEGIN INSERT INTO edit_audit VALUES (NEW.id, NEW.customer_name); END;
            """)

        def stored():
            with sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True) as connection:
                return (
                    connection.execute("SELECT * FROM customers ORDER BY id").fetchall(),
                    connection.execute("SELECT * FROM edit_audit ORDER BY rowid").fetchall(),
                )

        def edit(t, cell, value):
            return [tap(t, cell), key(t + .35, "Enter"), tap(t + .6, "grid-editor"),
                    key(t + .95, "a", cmd=True), type_text(t + 1.3, value),
                    key(t + 2.15, "Enter")]

        before = ([(1, "fixture-ada"), (2, "fixture-lin")], [])
        invalid = [*OPEN, *edit(4.8, "cell-0-1", "first-valid"),
                   *edit(7.4, "cell-1-1", "reject-this"), tap(10.2, "commit-staged"),
                   tap(10.9, "confirm-dialog-ok")]
        rejected = self.replay(invalid, until=12.6)
        self.assertFalse(visible(rejected, key="commit-loading-banner"))
        self.expect_rendered(rejected, text="2 pending changes — use Commit/Rollback",
                             within="pending-changes-bar")
        self.expect_rendered(rejected, text="first-valid", within="cell-0-1")
        self.expect_rendered(rejected, text="reject-this", within="cell-1-1")
        self.assertEqual(stored(), before, "failed row must roll back the valid edit and its audit entry")

        discarded = self.replay([*invalid, tap(13.0, "rollback-staged")], until=14.8)
        self.assertFalse(visible(discarded, key="pending-changes-bar"))
        self.expect_rendered(discarded, text="fixture-ada", within="cell-0-1")
        self.expect_rendered(discarded, text="fixture-lin", within="cell-1-1")
        self.assertEqual(stored(), before)

        committed = self.replay([*invalid, *edit(13.2, "cell-1-1", "second-valid"),
                                 tap(16.0, "commit-staged"), tap(16.7, "confirm-dialog-ok")], until=18.6)
        self.assertFalse(visible(committed, key="commit-loading-banner"))
        self.assertFalse(visible(committed, key="pending-changes-bar"))
        self.expect_rendered(committed, text="first-valid", within="cell-0-1")
        self.expect_rendered(committed, text="second-valid", within="cell-1-1")
        expected = [(1, "first-valid"), (2, "second-valid")]
        self.assertEqual(stored(), (expected, expected))

    def test_sqlite_grid_without_primary_key_refuses_to_persist_staged_edit(self):
        fixture(self.store, self.db)
        with sqlite3.connect(self.db) as connection:
            connection.executescript("""
                CREATE TABLE keyless (label TEXT);
                INSERT INTO keyless VALUES ('first'), ('first');
            """)
        actions = [OPEN[0], tap(3, "tree-table-keyless"), tap(5, "cell-0-0"),
                   key(5.4, "Enter"), *fill(5.75, "grid-editor", "not-persisted"),
                   key(6.9, "Enter"), tap(7.6, "commit-staged"), tap(8.3, "confirm-dialog-ok")]
        tree = self.replay(actions, until=9.5)
        self.expect_rendered(tree, text="not-persisted", within="cell-0-0")
        self.expect_rendered(tree, text="first", within="cell-1-0")
        self.expect_rendered(tree, text="1 pending change — use Commit/Rollback",
                             within="pending-changes-bar")
        self.assertFalse(visible(tree, key="commit-loading-banner"))
        with sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True) as connection:
            self.assertEqual(connection.execute("SELECT label FROM keyless ORDER BY rowid").fetchall(),
                             [("first",), ("first",)])

    def test_legacy_connection_group_expansion_and_search_clear_restore_connections(self):
        """Migrate the expand/collapse and clear cases in connection-search-group.ts."""
        fixture(self.store, self.db)
        saved = json.loads(self.store.read_text(encoding="utf-8"))
        saved["connections"].append({
            **saved["connections"][0], "id": "other-local", "name": "Other local SQLite",
        })
        self.store.write_text(json.dumps(saved), encoding="utf-8")
        group = "nav-group-all"
        search = "navigator-filter-input"
        first, second = "nav-conn-e2e-sqlite", "nav-conn-other-local"
        collapsed = self.replay([tap(.6, group)], until=1.9)
        self.expect_rendered(collapsed, key=group)
        self.assertFalse(visible(collapsed, key=first))
        self.assertFalse(visible(collapsed, key=second))

        filtered = [tap(.6, group), *fill(1.8, search, "Other local")]
        visible_match = self.replay(filtered, until=3.2)
        self.expect_rendered(visible_match, key=second)
        self.assertFalse(visible(visible_match, key=first))

        cleared = [*filtered, tap(3.4, search), key(3.6, "a", cmd=True), key(3.9, "Backspace")]
        closed_again = self.replay(cleared, until=4.9)
        self.assertFalse(visible(closed_again, key=first))
        self.assertFalse(visible(closed_again, key=second))

        reopened = self.replay([*cleared, tap(5.0, group)], until=6.1)
        self.expect_rendered(reopened, key=first)
        self.expect_rendered(reopened, key=second)
        self.assertEqual(json.loads(self.store.read_text(encoding="utf-8")), saved)

    def test_legacy_settings_navigation_switches_all_six_sections(self):
        """Migrate settings.ts SS-NAV-001 (navigation, not feature availability)."""
        sections = ("behavior", "logging", "ai", "mcpServer", "mcpClient", "extensions")
        section_roots = {
            "behavior": ("settings-section-behavior",),
            "logging": ("settings-section-logging",),
            "ai": ("settings-native-ai", "settings-section-ai"),
            "mcpServer": ("mcp-settings-section", "settings-section-mcpServer"),
            "mcpClient": ("mcp-client-section", "settings-section-mcpClient"),
            "extensions": ("settings-section-extensions",),
        }
        for section in sections:
            with self.subTest(section=section):
                tree = self.replay([SETTINGS, tap(1.4, f"settings-nav-{section}")], until=2.3)
                self.assertTrue(
                    any(visible(tree, key=root) for root in section_roots[section]),
                    f"No rendered Native section for {section!r}",
                )
                for other in sections:
                    if other != section:
                        for root in section_roots[other]:
                            self.assertFalse(visible(tree, key=root))
        self.assertFalse((self.root / "settings.json").exists(), "navigation must not save settings")

    def test_native_ai_long_context_directory_keeps_save_visible_and_persists_full_path(self):
        settings = self.root / "settings.json"
        initial = {"ui": {"language": "zh-CN", "themeMode": "light"},
                   "keep": {"sentinel": 17}}
        before_bytes = json.dumps(initial, ensure_ascii=False).encode("utf-8")
        settings.write_bytes(before_bytes)
        chosen = self.root / ("目录" * 30) / ("long-path" * 14)
        chosen.mkdir(parents=True)
        raw = str(chosen)
        route = [SETTINGS, tap(1.4, "settings-nav-ai")]
        draft = [*route, tap(2.2, "settings-native-ai-dir-input"),
                 key(2.4, "a", cmd=True),
                 {"t": 2.6, "type": "paste", "text": raw}]

        def geometry(tree):
            def node_rect(key):
                matches = [e["rect"] for e in tree["elements"]
                           if e.get("key") == key and not e.get("exiting")]
                self.assertEqual(len(matches), 1, f"actual mounted {key}")
                return matches[0]
            row = node_rect("settings-native-ai-dir")
            viewport = node_rect("settings-content")
            prior_right = row[0]
            for key in ("settings-native-ai-dir-input", "settings-native-ai-dir-browse",
                        "settings-native-ai-dir-save", "settings-native-ai-dir-open"):
                self.assertTrue(visible(tree, key=key), f"{key} must be visible")
                x, y, w, h = node_rect(key)
                self.assertGreater(w, 0)
                self.assertGreater(h, 0)
                self.assertGreaterEqual(x, prior_right - .5)
                self.assertLessEqual(x + w, row[0] + row[2] + .5,
                                     f"{key} escapes the context-directory row")
                self.assertLessEqual(x + w, viewport[0] + viewport[2] + .5,
                                     f"{key} escapes the actual settings viewport")
                self.assertGreaterEqual(y, row[1] - .5)
                self.assertLessEqual(y + h, row[1] + row[3] + .5)
                prior_right = x + w

        def full_input(tree):
            def walk(node):
                yield node
                for child in node.get("children", []):
                    yield from walk(child)
            groups = [n for n in walk(tree["accessibility"])
                      if n.get("key") == "settings-native-ai-dir-input"]
            self.assertEqual(len(groups), 1)
            fields = [n for n in walk(groups[0]) if n.get("role") == "text-input"]
            self.assertEqual(len(fields), 1)
            self.assertEqual(fields[0].get("value"), raw,
                             "the editable value must retain the entire raw path")

        pending = self.replay(
            draft, until=3.2, size="960x640", theme="light",
            snap=(self.artifacts / "native-ai-context-long-draft.png")
            if self.artifacts else None,
        )
        self.assertEqual(settings.read_bytes(), before_bytes, "typing is not a save")
        full_input(pending)
        geometry(pending)

        saved = self.replay(
            [*draft, tap(3.5, "settings-native-ai-dir-save")],
            until=4.2, size="960x640", theme="light",
            snap=(self.artifacts / "native-ai-context-long-saved.png")
            if self.artifacts else None,
        )
        self.assertEqual(json.loads(settings.read_text(encoding="utf-8"))["contextDir"], raw)
        doc = json.loads(settings.read_text(encoding="utf-8"))
        self.assertEqual(doc["keep"], initial["keep"])
        self.assertEqual(doc["ui"], initial["ui"])
        geometry(saved)
        full_input(saved)
        saved_bytes = settings.read_bytes()

        restarted = self.replay(route, until=2.5, size="960x640", theme="light")
        full_input(restarted)
        geometry(restarted)
        self.assertEqual(settings.read_bytes(), saved_bytes, "restart must not write settings")

    def test_settings_navigation_never_exposes_a_monitor_section(self):
        """Migrate data-dashboard-entry.ts UJ-11 (no Monitor section in Settings)."""
        path = self.root / "settings.json"
        initial = b'{"ui":{"language":"en","themeMode":"light"},"keep":"sentinel"}'
        path.write_bytes(initial)
        tree = self.replay([SETTINGS], until=2.3)
        self.expect_rendered(tree, key="settings-page")
        self.expect_rendered(tree, key="settings-nav-general")
        self.assertFalse(visible(tree, key="settings-nav-monitor"))
        rendered = [e.get("text") or "" for e in tree["elements"] if not e.get("exiting")]
        self.assertFalse([text for text in rendered
                          if "monitor" in text.lower() or "监控" in text],
                         "Settings must not claim a Monitor section")
        self.assertEqual(path.read_bytes(), initial, "opening Settings is read-only")

    def test_data_cleanup_without_a_scope_reports_and_keeps_both_histories(self):
        """Migrate settings-data-cleanup-dark.ts (run with no scope selected)."""
        path = self.root / "settings.json"
        initial = b'{"ui":{"language":"en","themeMode":"light"},"keep":"sentinel"}'
        path.write_bytes(initial)
        query = self.root / "query-history.json"
        workflows = self.root / "workflow-run-history.json"
        query_bytes = b' [{"id":"cleanup-query-kept","sql":"SELECT 1;"}]\n'
        workflow_bytes = b' [{"id":"cleanup-workflow-kept"}]\n'
        query.write_bytes(query_bytes)
        workflows.write_bytes(workflow_bytes)
        route = [SETTINGS, tap(1.4, "settings-nav-behavior")]
        run = "data-cleanup-workflow-run"

        opening = self.replay(route, until=2.2)
        self.expect_rendered(opening, key="data-cleanup-section")
        self.expect_rendered(opening, key="data-cleanup-scope-workflow")
        self.expect_rendered(opening, key=run)
        self.assertEqual(query.read_bytes(), query_bytes)
        self.assertEqual(workflows.read_bytes(), workflow_bytes)

        unscoped = self.replay([*route, tap(2.25, "data-cleanup-scope-workflow"), tap(2.8, run)],
                               until=3.6)
        self.expect_rendered(unscoped, key="data-cleanup-workflow-error")
        self.assertEqual(
            next(e["text"] for e in unscoped["elements"]
                 if e.get("key") == "data-cleanup-workflow-error"),
            "Select at least one scope",
        )
        self.assertFalse(visible(unscoped, key="data-cleanup-workflow-confirm"))
        self.assertFalse(visible(unscoped, key="data-cleanup-workflow-success"))
        self.assertEqual(query.read_bytes(), query_bytes, "no-scope run keeps query history")
        self.assertEqual(workflows.read_bytes(), workflow_bytes,
                         "no-scope run keeps workflow history")
        self.assertEqual(path.read_bytes(), initial, "no-scope run is not a settings write")

        confirmed = self.replay([*route, tap(2.25, run)], until=3.4)
        self.expect_rendered(confirmed, key="data-cleanup-workflow-confirm")
        self.assertEqual(workflows.read_bytes(), workflow_bytes,
                         "opening the warning confirm is read-only")
        closed = self.replay([*route, tap(2.25, run), key(3.4, "Escape")], until=4.4)
        self.assertFalse(visible(closed, key="data-cleanup-workflow-confirm"))
        self.assertIn(run, [e.get("key") for e in closed["elements"] if e.get("focused")],
                      "closing the cleanup confirm returns focus to its trigger")
        self.assertEqual(query.read_bytes(), query_bytes)
        self.assertEqual(workflows.read_bytes(), workflow_bytes)

    def test_logging_section_echoes_the_saved_level_and_log_path(self):
        """Migrate settings-logging-dark.ts (level, path echo and row order)."""
        path = self.root / "settings.json"
        logs = self.root / "custom-logs"
        logs.mkdir(mode=0o700)
        initial = json.dumps({
            "logLevel": "warn",
            "logPath": str(logs),
            "ui": {"language": "en", "themeMode": "dark"},
        }).encode()
        path.write_bytes(initial)
        route = [SETTINGS, tap(1.4, "settings-nav-logging")]
        for attempt in (1, 2):
            with self.subTest(attempt=attempt):
                tree = self.replay(route, until=2.4, theme="dark")
                self.expect_rendered(tree, key="settings-section-logging")
                self.expect_rendered(tree, text="Warn", within="settings-log-level-trigger")
                self.expect_rendered(tree, text=str(logs), within="settings-log-path")
                self.expect_rendered(tree, key="settings-log-path-browse")
                level = self._settled_rect(tree, "settings-log-level-row")
                log_path = self._settled_rect(tree, "settings-log-path-row")
                self.assertLess(level[1], log_path[1],
                                "the log level row precedes the log path row")
                self.assertAlmostEqual(level[0], log_path[0], delta=.5)
                self.assertEqual(path.read_bytes(), initial,
                                 "reading Logging never rewrites the saved path")

        # The native host's default (a missing logLevel) is Info, not the
        # React mock's Warn; assert the value this host really renders.
        path.write_bytes(b'{"ui":{"language":"en","themeMode":"dark"}}')
        default = self.replay(route, until=2.4, theme="dark")
        self.expect_rendered(default, text="Info", within="settings-log-level-trigger")
        self.assertEqual(path.read_bytes(), b'{"ui":{"language":"en","themeMode":"dark"}}')

    def test_legacy_sqlite_published_view_opens_and_shows_only_its_result(self):
        """Migrate the display-view-data journey from sqlite.ts."""
        fixture(self.store, self.db)
        with sqlite3.connect(self.db) as db:
            db.executescript("""
                CREATE TABLE posts(id INTEGER PRIMARY KEY, author TEXT, published INTEGER);
                INSERT INTO posts VALUES (1, 'published-author', 1), (2, 'draft-author', 0);
                CREATE VIEW published_posts AS
                    SELECT author FROM posts WHERE published = 1;
            """)
            expected = db.execute("SELECT author FROM published_posts").fetchall()
        self.assertEqual(expected, [("published-author",)])
        with sqlite3.connect(self.db) as db:
            original = tuple(db.iterdump())
        opened = self.replay([OPEN[0], tap(3, "tree-table-published_posts")], until=5.8)
        self.expect_rendered(opened, key="tree-table-published_posts", within="datazen-navigator")
        self.expect_rendered(opened, text=expected[0][0], within="cell-0-0")
        self.assertFalse(visible(opened, text="draft-author", within="table-workspace"))
        # The live SQLite driver may initialize WAL on read. Compare all
        # logical contents and schema rather than the physical journal bytes.
        with sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True) as db:
            self.assertEqual(tuple(db.iterdump()), original)

    def test_legacy_sqlite_sidebar_lists_views_under_separate_category(self):
        """Migrate the show-views-in-sidebar case from sqlite.ts."""
        fixture(self.store, self.db)
        with sqlite3.connect(self.db) as db:
            db.executescript("""
                CREATE TABLE posts(id INTEGER PRIMARY KEY, author TEXT, published INTEGER);
                CREATE VIEW published_posts AS SELECT author FROM posts WHERE published = 1;
                CREATE VIEW draft_posts AS SELECT author FROM posts WHERE published = 0;
            """)
            expected = [name for (name,) in db.execute(
                "SELECT name FROM sqlite_schema WHERE type = 'view' ORDER BY name"
            )]
        category = "tree-category-e2e-sqlite::main::views"
        collapsed = [OPEN[0], tap(3, category)]
        initial = self.replay(collapsed, until=4.2)
        self.expect_rendered(initial, text="视图", within=category)
        self.expect_rendered(initial, key="tree-table-posts")
        for name in expected:
            self.assertFalse(visible(initial, key=f"tree-table-{name}"))

        reopened = self.replay([*collapsed, tap(4.5, category)], until=5.8)
        for name in expected:
            self.expect_rendered(reopened, key=f"tree-table-{name}", within="datazen-navigator")
        self.expect_rendered(reopened, key="tree-table-posts")

        filtered = [*collapsed, *fill(4.5, "navigator-filter-input", "published")]
        narrowed = self.replay(filtered, until=6.1)
        self.expect_rendered(narrowed, text="视图", within=category)
        self.expect_rendered(narrowed, key="tree-table-published_posts")
        self.assertFalse(visible(narrowed, key="tree-table-draft_posts"))
        self.assertFalse(visible(narrowed, key="tree-table-posts"))

    def test_legacy_workspace_switches_and_closes_tabs_then_returns_to_empty(self):
        """Migrate unified-tab-bar.ts UTB-001 through UTB-006."""
        fixture(self.store, self.db)
        sql = "SELECT customer_name FROM customers WHERE id = 2;"
        with sqlite3.connect(self.db) as db:
            expected = db.execute(sql).fetchone()[0]
            original = db.execute("SELECT * FROM customers ORDER BY id").fetchall()
        query = [*OPEN, tap(4.4, "conn-toolbar-new-query"), tap(5.5, "sql-editor-scroll"),
                 key(5.8, "a", cmd=True), type_text(6.0, sql), tap(8.9, "sql-run")]
        before = self.replay(query, until=10.5)
        self.expect_rendered(before, key="conn-toolbar-new-query")
        self.expect_rendered(before, text="customers", within="tab-1")
        # Default unnamed tabs use a whitelisted SQL verb and stable id, not
        # literal SQL (views/hub/activity.rs::resource_name).
        self.expect_rendered(before, text="SELECT #2", within="tab-2")
        self.expect_rendered(before, text=expected, within="result-workspace")

        table = [*query, tap(10.7, "tab-1")]
        active_table = self.replay(table, until=12.0)
        self.expect_rendered(active_table, text="fixture-ada", within="table-workspace")
        self.assertFalse(visible(active_table, key="result-workspace"))
        self.expect_rendered(active_table, key="tab-2")

        switch_back = [*table, tap(12.2, "tab-2")]
        active_query = self.replay(switch_back, until=13.3)
        self.expect_rendered(active_query, text=expected, within="result-workspace")
        self.assertFalse(visible(active_query, key="table-workspace"))

        # The query contains unsaved SQL. Closing its tab must obtain the
        # real user's discard decision rather than bypass the draft guard.
        ask = [*switch_back, tap(13.5, "tab-close-2")]
        pending = self.replay(ask, until=14.9)
        for key_name in ("unsaved-query-dialog", "unsaved-query-cancel",
                         "unsaved-query-discard", "unsaved-query-save", "tab-2"):
            self.expect_rendered(pending, key=key_name)

        cancel = [*ask, tap(15.1, "unsaved-query-cancel")]
        cancelled = self.replay(cancel, until=16.3)
        self.assertFalse(visible(cancelled, key="unsaved-query-dialog"))
        self.expect_rendered(cancelled, key="tab-2")
        self.expect_rendered(cancelled, text=expected, within="result-workspace")
        with sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True) as db:
            self.assertEqual(db.execute("SELECT * FROM customers ORDER BY id").fetchall(), original)

        close_query = [*cancel, tap(16.5, "tab-close-2"), tap(17.5, "unsaved-query-discard")]
        closed = self.replay(close_query, until=19.0)
        self.assertFalse(visible(closed, key="unsaved-query-dialog"))
        self.assertFalse(visible(closed, key="tab-2"))
        self.expect_rendered(closed, key="tab-1")
        self.expect_rendered(closed, text="fixture-ada", within="table-workspace")

        empty = self.replay([*close_query, tap(19.2, "tab-close-1")], until=20.4)
        # Closing the last tab returns to the per-connection home (React
        # UTB-005); its quick action is the query entry on that page.
        self.expect_rendered(empty, key="connection-workspace-home")
        self.expect_rendered(empty, key="home-quick-new-query")
        self.assertFalse(visible(empty, key="tab-1"))
        self.assertFalse(visible(empty, key="tab-2"))
        self.assertFalse(visible(empty, key="table-workspace"))
        with sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True) as db:
            self.assertEqual(db.execute("SELECT * FROM customers ORDER BY id").fetchall(), original)

    def test_legacy_sqlite_empty_table_remains_a_table_as_rows_come_and_go(self):
        """Migrate table-data.ts TC-TABLE-009 with an exact empty-grid oracle."""
        fixture(self.store, self.db)
        with sqlite3.connect(self.db) as db:
            db.execute("CREATE TABLE empty_probe (id INTEGER PRIMARY KEY, marker TEXT NOT NULL)")
            original_customers = db.execute("SELECT * FROM customers ORDER BY id").fetchall()

        table = "tree-table-empty_probe"
        open_table = [tap(.5, "conn-open-e2e-sqlite"), tap(3.8, table)]

        def readback():
            with sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True) as db:
                self.assertEqual(db.execute("SELECT * FROM customers ORDER BY id").fetchall(),
                                 original_customers)
                self.assertEqual([row[1] for row in db.execute("PRAGMA table_info(empty_probe)")],
                                 ["id", "marker"])
                return db.execute("SELECT id, marker FROM empty_probe ORDER BY id").fetchall()

        def check_grid(tree, expected, tab):
            self.expect_rendered(tree, key="data-grid", within="table-workspace")
            self.expect_rendered(tree, text="empty_probe", within=tab)
            self.expect_rendered(tree, text="id", within="head-0")
            self.expect_rendered(tree, text="marker", within="head-1")
            # The delivered row range carries the exact count (0–0 / 0, 1–1 / 1).
            range_text = "0–0 / 0" if not expected else f"1–{len(expected)} / {len(expected)}"
            self.expect_rendered(tree, key="grid-page-range", text=range_text)
            for key in ("workspace-empty", "table-read-error", "table-loading-banner"):
                self.assertFalse(visible(tree, key=key), key)
            if expected:
                self.expect_rendered(tree, text=str(expected[0][0]), within="cell-0-0")
                self.expect_rendered(tree, text=expected[0][1], within="cell-0-1")
            else:
                self.assertFalse(visible(tree, key="cell-0-0"))
                self.assertFalse(visible(tree, key="cell-0-1"))
            self.assertFalse(visible(tree, key="cell-1-0"))

        initial = self.replay(open_table, until=5.7)
        self.assertEqual(readback(), [])
        check_grid(initial, [], "tab-1")

        def execute_then_open(sql):
            # Open the table from the real navigator after the execution.
            # A retained query result cannot satisfy the table-grid assertions.
            return self.replay([*query_steps(sql), tap(10.6, table)], until=12.6)

        inserted = execute_then_open("INSERT INTO empty_probe VALUES (47, 'only real row');")
        expected = [(47, "only real row")]
        self.assertEqual(readback(), expected)
        check_grid(inserted, expected, "tab-2")

        emptied = execute_then_open("DELETE FROM empty_probe WHERE id = 47;")
        self.assertEqual(readback(), [])
        check_grid(emptied, [], "tab-2")

    def test_legacy_table_double_click_edits_current_value_and_escape_discards_draft(self):
        """Migrate table-edit.ts DE-002 and DE-005 on the real SQLite grid."""
        fixture(self.store, self.db)
        with sqlite3.connect(self.db) as db:
            initial = db.execute("SELECT * FROM customers ORDER BY id").fetchall()
        open_editor = [*OPEN, {**tap(5, "cell-0-1"), "type": "double-click"}]
        shown = self.replay(open_editor, until=6.3)
        self.expect_rendered(shown, key="grid-editor", within="cell-0-1")

        def find_editor(node, within_editor=False):
            within_editor = within_editor or node.get("key") == "grid-editor"
            if within_editor and node.get("role") == "text-input":
                return node
            for child in node.get("children", ()):
                editor = find_editor(child, within_editor)
                if editor is not None:
                    return editor
            return None

        editor = find_editor(shown["accessibility"])
        self.assertIsNotNone(editor)
        self.assertEqual(editor.get("value"), "fixture-ada")
        draft_actions = [*open_editor, key(6.4, "a", cmd=True),
                         type_text(6.7, "discard-edited-draft")]
        staged_input = find_editor(self.replay(draft_actions, until=7.9)["accessibility"])
        self.assertIsNotNone(staged_input)
        self.assertEqual(staged_input.get("value"), "discard-edited-draft")
        cancelled = self.replay([*draft_actions, key(8.1, "Escape")], until=10.6)
        # Escape discards the only staged draft, so no commit control is mounted.
        self.assertFalse(visible(cancelled, key="pending-changes-bar"))
        self.assertFalse(visible(cancelled, key="grid-editor"))
        self.expect_rendered(cancelled, text="fixture-ada", within="cell-0-1")
        self.assertFalse(visible(cancelled, text="discard-edited-draft"))
        status = next(node["text"] for node in cancelled["elements"]
                      if node.get("key") == "data-grid-status")
        self.assertTrue(status.endswith(" · 0 dirty"), status)
        with sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True) as db:
            self.assertEqual(db.execute("SELECT * FROM customers ORDER BY id").fetchall(), initial)

    def test_legacy_table_numeric_sql_update_survives_reload(self):
        """Migrate the typed update and readback in table-edit.ts DE-003b."""
        fixture(self.store, self.db)
        with sqlite3.connect(self.db) as db:
            db.executescript("""
                ALTER TABLE customers ADD COLUMN score INTEGER DEFAULT 0;
                UPDATE customers SET score = id * 10;
            """)
        changed = "UPDATE customers SET score = 999 WHERE id = 2;"
        read = "SELECT score, typeof(score) FROM customers WHERE id = 2;"
        result = self.replay([
            *query_steps(changed), *fill(10.4, "sql-editor-scroll", read),
            tap(13.0, "sql-run"),
        ], until=15.4)
        self.expect_rendered(result, text="999", within="result-workspace")
        self.expect_rendered(result, text="integer", within="result-workspace")
        with sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True) as db:
            self.assertEqual(
                db.execute("SELECT id, score, typeof(score) FROM customers ORDER BY id").fetchall(),
                [(1, 10, "integer"), (2, 999, "integer")],
            )
        reopened = self.replay(OPEN, until=5.5)
        self.expect_rendered(reopened, text="10", within="cell-0-2")
        self.expect_rendered(reopened, text="999", within="cell-1-2")

    def test_real_er_secondary_opens_read_only_rows_and_structure(self):
        """A real right click opens a scoped SQLite table, not the legacy browse."""
        fixture(self.store, self.db)
        profiles = json.loads(self.store.read_text(encoding="utf-8"))
        profiles["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        # A writable open can switch SQLite's journal mode before any ER action.
        # Close fixture setup before taking the physical no-write baseline.
        with closing(sqlite3.connect(self.db)) as db:
            db.executescript("""
                CREATE TABLE er_target(target_marker TEXT NOT NULL);
                INSERT INTO er_target VALUES ('selected-er-row');
                CREATE TABLE er_decoy(decoy_marker TEXT);
                INSERT INTO er_decoy VALUES ('unrelated-er-row');
            """)
        original = self.db.read_bytes()
        entry = [OPEN[0], tap(3, "home-quick-er-diagram"),
                 dict(tap(6, "er-title-er_target"), button="secondary")]
        popup = self.replay(entry, until=7.2)
        self.expect_rendered(popup, key="er-open-table-item0")
        open_target = [*entry, tap(7.5, "er-open-table-item0")]
        rows = self.replay(open_target, until=10.5)
        self.expect_rendered(rows, text="selected-er-row", within="data-grid")
        self.assertFalse(visible(rows, text="unrelated-er-row"))
        self.assertFalse(visible(rows, key="commit-staged"))
        self.assertFalse(visible(rows, key="view-fks"))
        self.assertFalse(visible(rows, key="content-toolbar"))
        grid_secondary = dict(tap(10.5, "cell-0-0"), button="secondary")
        no_legacy_menu = self.replay([*open_target, grid_secondary], until=11.5)
        self.assertFalse(any("table-column-freeze" in n.get("key", "") for n in no_legacy_menu["elements"] if n.get("key")))
        cols = self.replay([*open_target, tap(10.5, "view-columns")], until=13)
        self.expect_rendered(cols, text="target_marker", within="columns-list")
        self.assertFalse(visible(cols, text="decoy_marker", within="columns-list"))
        self.assertFalse(visible(cols, key="column-drafts"))
        self.assertEqual(self.db.read_bytes(), original)

    def test_legacy_er_opens_real_sqlite_tables_with_nonoverlapping_nodes(self):
        """Migrate ER-002, ER-003 and the node-layout part of ER-010."""
        fixture(self.store, self.db)
        with sqlite3.connect(self.db) as db:
            db.executescript("""
                CREATE TABLE locations (location_id INTEGER PRIMARY KEY, label TEXT);
                CREATE TABLE visits (visit_id INTEGER PRIMARY KEY, locale TEXT,
                    location_id INTEGER REFERENCES locations(location_id));
            """)
            column_names = {
                table: [entry[1] for entry in db.execute(f"PRAGMA table_info({table})")]
                for table in ("customers", "locations", "visits")
            }
        connect = [OPEN[0]]
        connected = self.replay(connect, until=2.5)
        self.expect_rendered(connected, key="home-quick-er-diagram")
        self.assertFalse(visible(connected, key="er-canvas"))

        show = [*connect, tap(3.0, "home-quick-er-diagram")]
        diagram = self.replay(show, until=6.5)
        self.expect_rendered(diagram, key="er-page")
        self.expect_rendered(diagram, key="er-canvas")
        boxes = []
        for table, columns in column_names.items():
            node = f"er-box-{table}"
            self.expect_rendered(diagram, key=node, within="er-canvas")
            self.expect_rendered(diagram, key=f"er-title-{table}", text=table, within=node)
            for index, column in enumerate(columns):
                self.expect_rendered(diagram, key=f"er-col-{table}-{index}", text=column, within=node)
            self.assertFalse(visible(diagram, key=f"er-pending-{table}"))
            boxes.append(next(e["rect"] for e in diagram["elements"] if e.get("key") == node))

        from itertools import combinations
        for (ax, ay, aw, ah), (bx, by, bw, bh) in combinations(boxes, 2):
            self.assertTrue(ax + aw <= bx or bx + bw <= ax or ay + ah <= by or by + bh <= ay,
                            "SQLite ER table nodes overlap")

    def test_legacy_er_export_uses_owned_native_picker_and_no_clobber(self):
        """Open the live SQLite ER toolbar; only the OS answer is scripted."""
        import math
        import struct
        import zlib
        import xml.etree.ElementTree as xml

        fixture(self.store, self.db)
        saved_profile = json.loads(self.store.read_text(encoding="utf-8"))
        saved_profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(saved_profile), encoding="utf-8")
        with sqlite3.connect(self.db) as db:
            db.executescript("""
                CREATE TABLE "仓库" (code TEXT PRIMARY KEY);
                CREATE TABLE inventory(code TEXT REFERENCES "仓库"(code));
            """)
        original_db = self.db.read_bytes()
        opened = [OPEN[0], tap(3.0, "home-quick-er-diagram")]
        def capture(actions, until):
            return self.replay(actions, until=until, size="960x640")
        def rect(scene, key_name):
            return next(item["rect"] for item in scene["elements"]
                        if item.get("key") == key_name and not item.get("exiting"))
        def focused(scene, key_name):
            self.assertTrue(any(item.get("key") == key_name and item.get("focused")
                                and not item.get("exiting") for item in scene["elements"]))
        def disjoint(left, right):
            x, y, w, h = left
            a, b, r, d = right
            return x+w <= a or a+r <= x or y+h <= b or b+d <= y

        svg_path = self.root / "synthetic-owned-er.svg"
        png_path = self.root / "synthetic-owned-er.png"
        stale_path = self.root / "synthetic-stale-er.svg"
        original_path = self.root / "synthetic-existing-er.svg"
        original_path.write_bytes(b"do not replace")
        svg_picker = [*opened, tap(6.7, "er-export-svg")]

        keyboard = [*opened, tap(6.4, "er-diagram-search"), key(6.7, "Tab"), key(7.0, "Tab")]
        focused(capture(keyboard, until=7.2), "er-export-svg")
        cancel = capture([*keyboard, key(7.3, "Enter"),
                          {"t": 7.9, "type": "file-dialog-cancel"}], until=8.8)
        focused(cancel, "er-export-svg")
        for name in ("svg", "png"):
            self.expect_rendered(cancel, key=f"er-export-{name}", within="er-diagram-stats")
        search_rect, stats_rect, canvas_rect = (rect(cancel, item) for item in
            ("er-diagram-search", "er-diagram-stats", "er-canvas"))
        self.assertTrue(disjoint(search_rect, stats_rect), "search cannot cover top-right controls")
        buttons = [rect(cancel, item) for item in ("er-export-png", "er-export-svg", "er-close")]
        for x, y, w, h in buttons:
            self.assertGreater(w, 12)
            self.assertGreater(h, 12)
            for bounds in (stats_rect, canvas_rect):
                a,b,r,d = bounds
                self.assertTrue(a <= x <= x+w <= a+r+.5 and b <= y <= y+h <= b+d+.5)
        self.assertTrue(all(disjoint(a,b) for a,b in zip(buttons,buttons[1:])))
        self.assertFalse(visible(cancel, key="er-export-status"))
        self.assertFalse(svg_path.exists() or png_path.exists())

        closed = capture([*svg_picker, tap(7.2, "er-close"),
                              {"t": 8.0, "type": "file-dialog", "path": str(stale_path)}], until=9.6)
        self.assertFalse(visible(closed, key="er-page"))
        self.assertFalse(stale_path.exists(), "closed diagram must never save through a stale picker")

        occupied = capture([*svg_picker, {"t": 7.5, "type": "file-dialog",
                                "path": str(original_path)}], until=9.4)
        self.expect_rendered(occupied, key="er-export-failed", within="er-export-status")
        self.assertFalse(visible(occupied, key="er-export-status", within="er-diagram-stats"))
        self.assertTrue(disjoint(rect(occupied, "er-export-status"), rect(occupied, "er-diagram-stats")))
        self.assertEqual(original_path.read_bytes(), b"do not replace")

        # A successful write proves keyboard Enter opened the same actual picker.
        saved = capture([*keyboard, key(7.3, "Enter"), {"t": 7.9, "type": "file-dialog",
                             "path": str(svg_path)}], until=9.4)
        self.expect_rendered(saved, key="er-export-saved", within="er-export-status")
        self.assertIn(b'fill="#1a1a2e"', svg_path.read_bytes())
        self.assertIn(b"<path transform=", svg_path.read_bytes())
        self.assertNotIn(b"<text ", svg_path.read_bytes())
        focused(saved, "er-export-svg")

        saved_png = capture([*opened, tap(6.7, "er-export-png"),
                                 {"t": 7.5, "type": "file-dialog", "path": str(png_path)}], until=9.4)
        self.expect_rendered(saved_png, key="er-export-saved", within="er-export-status")
        focused(saved_png, "er-export-png")
        png = png_path.read_bytes()
        self.assertEqual(png[:8], b"\x89PNG\r\n\x1a\n")
        self.assertEqual(png[12:16], b"IHDR")
        width, height, depth, color, compression, filter_method, interlace = struct.unpack(">IIBBBBB", png[16:29])
        self.assertEqual((depth, color, compression, filter_method, interlace), (8, 6, 0, 0, 0))
        self.assertEqual((width, height), tuple(math.ceil(v) for v in rect(saved_png, "er-canvas")[2:]))
        svg = xml.fromstring(svg_path.read_bytes())
        self.assertEqual((width, height), (int(svg.attrib["width"]), int(svg.attrib["height"])))
        compressed = bytearray()
        pos = 8
        while pos + 12 <= len(png):
            length = struct.unpack_from(">I", png, pos)[0]
            typ = png[pos+4:pos+8]
            if typ == b"IDAT":
                compressed.extend(png[pos+8:pos+8+length])
            if typ == b"IEND":
                break
            pos += length + 12
        self.assertEqual(typ, b"IEND")
        raw = zlib.decompress(compressed)
        stride = width * 4 + 1
        self.assertEqual(len(raw), stride * height)
        # The first decoded pixel has no neighbours under any PNG filter.
        self.assertEqual(raw[1:5], bytes((26,26,46,255)))
        # All scan lines of a flat RGBA raster have one of these five
        # filter-specific forms. A differing scan line proves foreground paint.
        bg = bytes((26,26,46,255))
        flat_first = {0:bg*width, 1:bg+bytes((width-1)*4), 2:bg*width,
                      3:bg+bytes(channel - channel//2 for channel in bg)*(width-1),
                      4:bg+bytes((width-1)*4)}
        flat_next = {0:bg*width, 1:bg+bytes((width-1)*4), 2:bytes(width*4),
                     3:bytes(channel - channel//2 for channel in bg)+bytes((width-1)*4),
                     4:bytes(width*4)}
        self.assertTrue(any(raw[y*stride+1:(y+1)*stride] !=
                            (flat_first if y == 0 else flat_next)[raw[y*stride]]
                            for y in range(height)), "PNG has no foreground")
        self.assertEqual(self.db.read_bytes(), original_db)

    def test_mounted_er_layered_loop_routes_between_actual_left_and_right_ports(self):
        """A self-FK reaches both card sides, unlike the prior right-side loop."""
        fixture(self.store, self.db)
        with sqlite3.connect(self.db) as db:
            db.executescript("""
                CREATE TABLE category (category_id INTEGER PRIMARY KEY,
                    parent_id INTEGER REFERENCES category(category_id));
                CREATE TABLE product (product_id INTEGER PRIMARY KEY,
                    category_id INTEGER REFERENCES category(category_id));
            """)
            original = tuple(db.iterdump())

        def rect(snapshot, key):
            self.expect_rendered(snapshot, key=key, within=None if key == "er-canvas" else "er-canvas")
            return next(e["rect"] for e in snapshot["elements"]
                        if e.get("key") == key and not e.get("exiting"))

        opened = [OPEN[0], tap(3, "home-quick-er-diagram")]
        edge = "er-edge-category-0"
        card = "er-box-category"
        for theme in ("light", "dark"):
            (self.root / "settings.json").write_text(
                json.dumps({"ui": {"themeMode": theme, "language": "zh-CN"}}), encoding="utf-8")
            diagram = self.replay(opened, until=6.1, size="960x640")
            a = rect(diagram, card)
            line = rect(diagram, edge)
            border = rect(diagram, "er-canvas")
            self.assertLess(line[0], a[0], "layered route arrives at the real left target port")
            self.assertGreater(line[0] + line[2], a[0] + a[2], "route starts at the right port")
            self.assertGreaterEqual(line[0], border[0] - 2)
            self.assertLessEqual(line[0] + line[2], border[0] + border[2] + 2)
            rect(diagram, "er-edge-product-0")
            rect(diagram, "er-port-category-1-right")
            rect(diagram, "er-port-category-0-left")
            drag = {**tap(6.3, "er-title-category"), "type": "drag",
                    "dx": 36, "dy": 48, "dur": .65}
            moved = self.replay([*opened, drag], until=7.5, size="960x640")
            moved_card, moved_line = rect(moved, card), rect(moved, edge)
            self.assertNotEqual(moved_card[:2], a[:2])
            for axis in (0, 1):
                self.assertAlmostEqual(moved_card[axis] - a[axis],
                                       moved_line[axis] - line[axis], delta=2)
            reset = self.replay([*opened, drag, tap(7.8, "er-diagram-relayout")],
                                until=8.9, size="960x640")
            self.assertEqual(rect(reset, card), a)
            self.assertEqual(rect(reset, edge), line)

        with sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True) as db:
            self.assertEqual(tuple(db.iterdump()), original)

    def test_legacy_er_statistics_count_one_declared_relationship_for_composite_fk(self):
        """Migrate er-diagram.ts ER-006 with real SQLite catalog metadata."""
        fixture(self.store, self.db)
        with sqlite3.connect(self.db) as db:
            db.executescript("""
                CREATE TABLE warehouse (region TEXT, code INTEGER, PRIMARY KEY(region, code));
                CREATE TABLE inventory (
                    row_id INTEGER PRIMARY KEY, region TEXT, code INTEGER,
                    FOREIGN KEY(region, code) REFERENCES warehouse(region, code)
                );
                INSERT INTO warehouse VALUES ('north', 1);
                INSERT INTO inventory VALUES (10, 'north', 1);
            """)
            tables = [name for (name,) in db.execute(
                "SELECT name FROM sqlite_schema WHERE type = 'table' ORDER BY name"
            )]
            parts = db.execute("PRAGMA foreign_key_list(inventory)").fetchall()
            links = len({part[0] for part in parts})
            original = tuple(db.iterdump())
        self.assertEqual((len(tables), len(parts), links), (3, 2, 1))
        self.assertEqual([(part[2], part[3], part[4]) for part in parts],
                         [("warehouse", "region", "region"), ("warehouse", "code", "code")])

        opened = [OPEN[0], tap(3, "home-quick-er-diagram")]
        stats = self.replay(opened, until=6)
        self.expect_rendered(stats, key="er-table-count", text=f"{len(tables)} 张表",
                             within="er-diagram-stats")
        self.expect_rendered(stats, key="er-relationship-count", text=f"{links} 个已声明外键",
                             within="er-diagram-stats")
        edge_key = "er-edge-inventory-0"
        self.expect_rendered(stats, key=edge_key, within="er-canvas")
        self.assertFalse(visible(stats, key="er-edge-inventory-1"), "a composite FK draws one line")
        self.expect_rendered(stats, key="er-relation-caption-inventory-0", text="region, code", within="er-canvas")
        for key in ("er-port-inventory-1-left", "er-port-inventory-1-right",
                    "er-port-warehouse-0-left", "er-port-warehouse-0-right"):
            self.expect_rendered(stats, key=key, within="er-canvas")
        self.assertFalse(visible(stats, key="er-port-customers-0-right"),
                         "unrelated columns do not advertise an FK endpoint")

        def geometry(snapshot, wanted):
            return next(node["rect"] for node in snapshot["elements"]
                        if node.get("key") == wanted and not node.get("exiting"))

        i_rect = geometry(stats, "er-box-inventory")
        w_rect = geometry(stats, "er-box-warehouse")
        self.assertAlmostEqual(i_rect[1] + i_rect[3] / 2, w_rect[1] + w_rect[3] / 2, delta=2)
        self.assertLess(geometry(stats, "er-box-customers")[1], i_rect[1])

        for key, caption in [
            ("er-badge-customers-0-PK", "PK"), ("er-badge-inventory-1-FK", "FK"),
            ("er-badge-inventory-2-FK", "FK"), ("er-badge-warehouse-0-PK", "PK"),
            ("er-badge-warehouse-1-PK", "PK"),
        ]:
            self.expect_rendered(stats, key=key, text=caption, within="er-canvas")
        self.expect_rendered(stats, key="er-legend-declared", within="er-relationship-legend-dock")
        self.expect_rendered(stats, key="er-legend-declared-count", text=str(links),
                             within="er-legend-declared")
        self.assertEqual(geometry(stats, "er-canvas"), geometry(stats, "er-page"))
        self.assertGreater(geometry(stats, "er-canvas")[3], 650)
        self.assertGreater(geometry(stats, "er-viewport-controls")[1],
                           geometry(stats, "er-diagram-search")[1] + 450)

        # True measured caption, not merely an untruncated string in the tree.
        label_w = geometry(stats, "er-relation-caption-inventory-0")[2]
        canvas_scale = geometry(stats, "er-diagram-world")[2] / geometry(stats, "er-canvas")[2]
        self.assertGreater(label_w / canvas_scale, 46)
        collapse = tap(6.2, "er-collapse-inventory")
        collapsed = self.replay([*opened, collapse], until=7.8)
        self.expect_rendered(collapsed, key="er-collapsed-inventory", within="er-box-inventory")
        self.expect_rendered(collapsed, key=edge_key, within="er-canvas")
        self.assertFalse(visible(collapsed, key="er-port-inventory-1-right"))
        self.assertLess(geometry(collapsed, "er-box-inventory")[3], geometry(stats, "er-box-inventory")[3])
        expanded = self.replay([*opened, collapse, tap(7.9, "er-collapse-inventory")], until=9)
        self.expect_rendered(expanded, key="er-port-inventory-1-right", within="er-canvas")
        self.expect_rendered(expanded, key=edge_key, within="er-canvas")

        drag = {**tap(6.2, "er-title-inventory"), "type": "drag", "dx": 45, "dy": 110, "dur": .7}
        moved = self.replay([*opened, drag], until=8.1)
        self.expect_rendered(moved, key=edge_key, within="er-canvas")
        self.assertNotEqual(geometry(moved, edge_key), geometry(stats, edge_key),
                            "edge path bounds move with its actual endpoint")
        self.assertEqual(geometry(moved, "er-box-warehouse"), geometry(stats, "er-box-warehouse"))
        self.assertNotEqual(geometry(moved, "er-box-inventory"), geometry(stats, "er-box-inventory"))

        # The lower-right empty part of the drawn canvas must pan the world,
        # not drag an individual card or scroll the toolbar.
        cx, cy, cw, ch = geometry(stats, "er-canvas")
        pan = {"t": 6.2, "type": "drag", "x": cx + cw - 230, "y": cy + ch - 85,
               "dx": 32, "dy": 22, "dur": .65}
        panned = self.replay([*opened, pan], until=8)
        for key in ("er-box-inventory", "er-box-warehouse", edge_key):
            got, base = geometry(panned, key), geometry(stats, key)
            self.assertAlmostEqual(got[0] - base[0], 32, delta=2)
            self.assertAlmostEqual(got[1] - base[1], 22, delta=2)
            self.assertEqual(got[2:], base[2:])
        self.assertEqual(geometry(panned, "er-toolbar"), geometry(stats, "er-toolbar"))

        self.expect_rendered(stats, key="er-dots", within="er-canvas")
        self.expect_rendered(stats, key="er-minimap", within="er-canvas")
        mx, my, mw, mh = geometry(stats, "er-minimap")
        map_pan = {"t": 6.2, "type": "drag", "x": mx + mw * .45, "y": my + mh * .45,
                   "dx": mw * .23, "dy": mh * .13, "dur": .65}
        mapped = self.replay([*opened, map_pan], until=8)
        self.assertEqual(geometry(mapped, "er-minimap"), geometry(stats, "er-minimap"))
        self.assertNotEqual(geometry(mapped, "er-box-inventory"), geometry(stats, "er-box-inventory"))

        filtered = self.replay([*opened, *fill(6.2, "er-diagram-search", "inventory")], until=8)
        self.expect_rendered(filtered, key="er-box-inventory", within="er-canvas")
        self.expect_rendered(filtered, key="er-box-warehouse", within="er-canvas")
        self.assertEqual(geometry(filtered, "er-box-warehouse"), geometry(stats, "er-box-warehouse"))
        self.assertEqual(geometry(filtered, edge_key), geometry(stats, edge_key),
                         "search keeps the same real declared edge connecting visible tables")
        self.assertFalse(visible(filtered, key="er-edge-inventory-1"), "no fabricated composite edge")
        for theme in ("light", "dark"):
            (self.root / "settings.json").write_text(
                json.dumps({"ui": {"themeMode": theme, "language": "zh-CN"}}), encoding="utf-8")
            fit = self.replay([*opened, tap(6.4, "er-diagram-fit-view")], until=8, size="960x640")
            canvas = geometry(fit, "er-canvas")
            for key in ("er-box-inventory", "er-box-warehouse", edge_key):
                self.expect_rendered(fit, key=key, within="er-canvas")
                x, y, w, h = geometry(fit, key)
                self.assertGreaterEqual(x, canvas[0] - 2)
                self.assertLessEqual(x + w, canvas[0] + canvas[2] + 2)
                self.assertGreaterEqual(y, canvas[1] - 2)
                self.assertLessEqual(y + h, canvas[1] + canvas[3] + 2)


        def states(node, expected_key):
            if node.get("key") == expected_key:
                return node.get("states", [])
            for child in node.get("children", ()):
                hit = states(child, expected_key)
                if hit is not None:
                    return hit
            return None

        self.assertIn("unchecked", states(stats["accessibility"], "er-box-inventory"))
        selected = self.replay([*opened, tap(6.2, "er-title-inventory")], until=7.7)
        self.expect_rendered(selected, key="er-box-inventory", within="er-canvas")
        self.assertIn("checked", states(selected["accessibility"], "er-box-inventory"))
        self.assertIn("unchecked", states(selected["accessibility"], "er-box-warehouse"))
        self.expect_rendered(selected, key="er-relationship-count", text="1 个已声明外键")
        with sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True) as db:
            self.assertEqual(tuple(db.iterdump()), original)

    def test_legacy_er_search_dims_visible_catalog_context_and_can_be_cleared(self):
        """ER-007: search paint is independent of selection, topology and viewport."""
        fixture(self.store, self.db)
        with sqlite3.connect(self.db) as db:
            db.executescript("""
                CREATE TABLE pg_inventory (id INTEGER PRIMARY KEY,
                    customer_id INTEGER REFERENCES customers(id));
                CREATE TABLE pg_receipts (id INTEGER PRIMARY KEY);
            """)
            matches = [name for (name,) in db.execute("""
                SELECT name FROM sqlite_schema
                WHERE type = 'table' AND substr(lower(name), 1, 3) = 'pg_' ORDER BY name
            """)]
            ddl_before = tuple(db.iterdump())
        self.assertEqual(matches, ["pg_inventory", "pg_receipts"])
        search = "er-diagram-search"
        opened = [OPEN[0], tap(3, "home-quick-er-diagram"), tap(4.6,"er-title-customers")]
        baseline = self.replay(opened, until=5.1)
        names = ["customers", *matches]
        keys = [f"er-box-{name}" for name in names] + [
            "er-edge-pg_inventory-0", "er-minimap", "er-diagram-world",
        ]

        def element(view, key):
            self.expect_rendered(view, key=key)
            return next(e for e in view["elements"] if e.get("key")==key and not e.get("exiting"))

        def checked_states(node, name):
            if node.get("key")==name:
                return node.get("states", [])
            for child in node.get("children", []):
                found=checked_states(child,name)
                if found is not None:
                    return found
            return None

        def unchanged_map(view):
            for k in keys:
                self.assertEqual(element(view,k)["rect"],element(baseline,k)["rect"], k)
            self.assertFalse(visible(view,key="er-edge-pg_inventory-1"))
            self.assertIn("checked",checked_states(view["accessibility"],"er-box-customers"))
            for n in matches:
                self.assertIn("unchecked",checked_states(view["accessibility"],f"er-box-{n}"))
            self.assertAlmostEqual(element(view,"er-edge-pg_inventory-0")["opacity"],1,delta=.03)

        scoped = [*opened, *fill(5.4, search, " PG_ ")]
        positives = self.replay(scoped, until=6.8)
        unchanged_map(positives)
        self.assertAlmostEqual(element(positives,"er-box-customers")["opacity"],.3,delta=.04)
        self.assertAlmostEqual(element(positives,"er-port-customers-0-left")["opacity"],.3,delta=.04)
        for name in matches:
            self.assertAlmostEqual(element(positives,f"er-box-{name}")["opacity"],1,delta=.03)
            self.assertNotEqual(element(positives,f"er-title-{name}")["color"],
                                element(baseline,f"er-title-{name}")["color"])

        no_match = [*scoped, *fill(7, search, "missing-table")]
        dim_all = self.replay(no_match, until=9)
        unchanged_map(dim_all)
        for name in names:
            self.assertAlmostEqual(element(dim_all,f"er-box-{name}")["opacity"],.3,delta=.04)
            self.assertEqual(element(dim_all,f"er-title-{name}")["color"],
                             element(baseline,f"er-title-{name}")["color"])
        self.assertFalse(visible(dim_all,key="er-search-no-matches"))

        cleared = self.replay([*no_match, tap(9.2, search), key(9.4, "a", cmd=True),
                               key(9.7, "Backspace")], until=11)
        unchanged_map(cleared)
        for name in names:
            self.assertAlmostEqual(element(cleared,f"er-box-{name}")["opacity"],1,delta=.03)
            self.assertEqual(element(cleared,f"er-title-{name}")["color"],
                             element(baseline,f"er-title-{name}")["color"])
        with sqlite3.connect(f"{self.db.as_uri()}?mode=ro",uri=True) as db:
            self.assertEqual(tuple(db.iterdump()),ddl_before)

    def test_legacy_er_relayout_restores_nonoverlapping_table_locations(self):
        """Migrate er-diagram.ts ER-013 and show that re-layout really moves a node."""
        fixture(self.store, self.db)
        with sqlite3.connect(self.db) as db:
            db.executescript("""
                CREATE TABLE east_nodes (id INTEGER PRIMARY KEY);
                CREATE TABLE west_nodes (id INTEGER PRIMARY KEY);
            """)
            names = [name for (name,) in db.execute(
                "SELECT name FROM sqlite_schema WHERE type = 'table' ORDER BY name"
            )]
        opened = [OPEN[0], tap(3, "home-quick-er-diagram")]

        def bounds(tree):
            result = {}
            for name in names:
                box = f"er-box-{name}"
                self.expect_rendered(tree, key=box, within="er-canvas")
                result[name] = next(n["rect"] for n in tree["elements"] if n.get("key") == box)
            return result

        baseline = bounds(self.replay(opened, until=6))
        left, nearby = names[:2]
        # Disconnected tables can be stacked at the same X by the layered
        # layout. Use a deterministic in-viewport physical movement instead
        # of making the ability to test drag depend on that layout choice.
        drag = {**tap(6.2, f"er-title-{left}"), "type": "drag", "dx": 120, "dy": 0, "dur": .7}
        moved = bounds(self.replay([*opened, drag], until=7.7))
        self.assertGreater(moved[left][0] - baseline[left][0], 30,
                           "drag must actually move a real table node")
        self.assertEqual(moved[nearby], baseline[nearby])

        reset = bounds(self.replay([*opened, drag, tap(8.0, "er-diagram-relayout")], until=9.6))
        self.assertEqual(reset, baseline)
        from itertools import combinations
        for (ax, ay, aw, ah), (bx, by, bw, bh) in combinations(reset.values(), 2):
            self.assertTrue(ax + aw <= bx or bx + bw <= ax or ay + ah <= by or by + bh <= ay,
                            "re-layout left two rendered table nodes overlapping")

    def test_legacy_er_zoom_controls_scale_real_nodes_not_toolbar(self):
        """Migrate er-diagram.ts ER-005, proving the canvas really zooms."""
        fixture(self.store, self.db)
        opened = [OPEN[0], tap(3.0, "home-quick-er-diagram")]

        def geometry(tree, label):
            self.expect_rendered(tree, key=label)
            node = next(node for node in tree["elements"] if node.get("key") == label)
            return node["rect"], node["scale"]

        # Auto-fit may put a sparse graph at its upper cap. Establish room
        # through actual Zoom Out controls, then verify two scale steps.
        lower = [*opened, tap(6, "er-diagram-zoom-out"), tap(7, "er-diagram-zoom-out")]
        initial = self.replay(lower, until=8.5)
        base_node, base_scale = geometry(initial, "er-box-customers")
        base_toolbar, base_toolbar_scale = geometry(initial, "er-diagram-zoom-out")
        twice_in = [*lower, tap(8.7, "er-diagram-zoom-in"), tap(9.7, "er-diagram-zoom-in")]
        zoomed = self.replay(twice_in, until=11)
        node, scale = geometry(zoomed, "er-box-customers")
        self.assertGreater(node[2], base_node[2] * 1.3)
        self.assertAlmostEqual(scale / base_scale, 1.44, delta=.02)
        self.assertEqual(geometry(zoomed, "er-diagram-zoom-out"), (base_toolbar, base_toolbar_scale))

        returned = self.replay([*twice_in, tap(11.2, "er-diagram-zoom-out"),
                               tap(12.2, "er-diagram-zoom-out")], until=13.5)
        returned_node, returned_scale = geometry(returned, "er-box-customers")
        self.assertAlmostEqual(returned_node[2], base_node[2], delta=1)
        self.assertAlmostEqual(returned_scale, base_scale, delta=.02)
        self.expect_rendered(returned, key="er-col-customers-1", text="customer_name")

    def test_er_only_double_click_on_empty_canvas_zooms_around_pointer(self):
        fixture(self.store, self.db)
        opened = [OPEN[0], tap(3, "home-quick-er-diagram")]
        def element(tree, key):
            return next(n for n in tree["elements"] if n.get("key") == key and not n.get("exiting"))
        initial = self.replay(opened, until=6)
        world, card = "er-diagram-world", "er-box-customers"
        cx, cy, cw, ch = element(initial, "er-canvas")["rect"]
        at = [cx + cw * .49, cy + ch * .12]
        self.assertLess(at[1], element(initial, card)["rect"][1])
        gesture = {"t": 6.3, "type": "double-click", "x": at[0], "y": at[1]}
        zoomed = self.replay([*opened, gesture], until=8)
        a, b = element(initial, world), element(zoomed, world)
        self.assertAlmostEqual(b["scale"] / a["scale"], 2, delta=.02)
        for i in range(2):
            self.assertAlmostEqual((at[i] - a["rect"][i]) / a["scale"],
                                   (at[i] - b["rect"][i]) / b["scale"], delta=2)
        on_card = {**tap(6.3, "er-title-customers"), "type": "double-click"}
        selected = self.replay([*opened, on_card], until=8)
        self.assertAlmostEqual(element(selected, world)["scale"], a["scale"], delta=.005)
        drag = {**gesture, "type": "drag", "dx": 45, "dy": 40, "dur": .45}
        panned = self.replay([*opened, drag], until=8)
        self.assertAlmostEqual(element(panned, world)["scale"], a["scale"], delta=.005)
        self.assertNotEqual(element(panned, world)["rect"][:2], a["rect"][:2])

    def test_er_narrow_canvas_minimap_pan_and_wheel_use_react_camera_extrema(self):
        fixture(self.store, self.db)
        profile = json.loads(self.store.read_bytes())
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        before = self.db.read_bytes()
        opened = [OPEN[0], tap(3, "home-quick-er-diagram")]
        size = "704x640"

        def element(tree, key):
            return next(n for n in tree["elements"] if n.get("key") == key and not n.get("exiting"))

        def rect(tree, key):
            return element(tree, key)["rect"]

        initial = self.replay(opened, until=6, size=size)
        cx, cy, cw, ch = rect(initial, "er-canvas")
        self.assertLess(cw, 390, "measure the actual canvas, not the outer window")
        ctl = rect(initial, "er-viewport-controls")
        mx, my, mw, mh = rect(initial, "er-minimap")
        self.assertGreater(mx, ctl[0] + ctl[2])
        self.assertLessEqual(mx + mw, cx + cw)
        self.assertLessEqual(my + mh, cy + ch)
        search = rect(initial, "er-toolbar")
        stats = rect(initial, "er-diagram-stats")
        legend = rect(initial, "er-relationship-legend-dock")
        self.assertLessEqual(search[1] + search[3], stats[1])
        self.assertLessEqual(legend[1] + legend[3], my)

        at = {"x": mx + mw * .43, "y": my + mh * .56}
        drag = {"t": 6.2, "type": "drag", **at, "dx": mw * .24, "dy": -mh * .13, "dur": .6}
        panned = self.replay([*opened, drag], until=8, size=size)
        world = "er-diagram-world"
        self.assertNotEqual(rect(initial, world)[:2], rect(panned, world)[:2])
        self.assertEqual(element(initial, world)["scale"], element(panned, world)["scale"])
        self.assertEqual(rect(panned, "er-minimap"), rect(initial, "er-minimap"))

        zoom_out = {"t": 6.4, "type": "wheel", **at, "dy": 2000}
        lo = self.replay([*opened, zoom_out], until=8, size=size)
        self.assertAlmostEqual(element(lo, world)["scale"], .1, delta=.005)
        clear_top = stats[1] + stats[3]
        clear_bottom = min(legend[1], my)
        self.assertLess(clear_top, clear_bottom, "overlays leave a clear canvas section")
        canvas_at = {"x": cx + cw * .5, "y": (clear_top + clear_bottom) / 2}
        zoom_in = {"t": 8.3, "type": "wheel", **canvas_at, "dy": -2000}
        hi = self.replay([*opened, zoom_out, zoom_in], until=10, size=size)
        self.assertAlmostEqual(element(hi, world)["scale"], 10, delta=.02)
        self.assertEqual(rect(hi, "er-viewport-controls"), ctl)
        reset = self.replay([*opened, zoom_out, zoom_in, tap(10.3, "er-diagram-fit-view")],
                            until=12, size=size)
        self.assertAlmostEqual(element(reset, world)["scale"], element(initial, world)["scale"], delta=.005)
        self.assertEqual(self.db.read_bytes(), before)

    def test_legacy_staged_grid_update_previews_bound_sql_rolls_back_and_confirms(self):
        """Preserve the legacy table-edit.ts DE-006–008 confirmation expectation."""
        from table_plan_preview import check_sqlite_staged_grid_plan
        check_sqlite_staged_grid_plan(self, live_pending=False)

    def test_legacy_connection_dialog_uses_driver_defaults_and_restores_per_engine_drafts(self):
        """Migrate default ports and driver-specific drafts from new-connection.ts."""
        create = tap(.5, "connections-create-first")

        def control_node(tree, key_name, role):
            def find(node, inside=False):
                inside = inside or node.get("key") == key_name
                if inside and node.get("role") == role:
                    return node
                for child in node.get("children", ()):
                    match = find(child, inside)
                    if match is not None:
                        return match
                return None
            self.expect_rendered(tree, key=key_name, within="connection-dialog")
            result = find(tree["accessibility"])
            self.assertIsNotNone(result, key_name)
            return result

        def field_value(tree, name):
            return control_node(tree, name, "text-input").get("value", "")

        def endpoint(tree):
            self.assertFalse(visible(tree, key="connection-engine-input"))
            return field_value(tree, host), field_value(tree, port)

        host, port, name = ("connection-address-input", "connection-port-input",
                            "connection-name-input")
        default = self.replay([create], until=1.85)
        for engine in ("postgresql", "mysql", "mariadb"):
            control_node(default, f"connection-engine-option-{engine}", "button")
        self.assertEqual(endpoint(default), ("127.0.0.1", "5432"))
        for control in ("connection-database-input", "connection-username-input",
                        "connection-test", "dialog-cancel", "connection-save"):
            self.expect_rendered(default, key=control, within="connection-dialog")

        # Allow all typed host characters to land before focusing Port.
        mysql = [create, *fill(1.9, name, "PG draft"),
                 *fill(3.1, host, "pg.example.test"), *fill(4.05, port, "5440"),
                 tap(4.7, "connection-engine-option-mysql")]
        mysql_tree = self.replay(mysql, until=5.9)
        self.assertEqual(endpoint(mysql_tree), ("127.0.0.1", "3306"))

        back_to_pg = [*mysql, *fill(6.0, name, "MySQL draft"),
                      *fill(7.3, host, "my.example.test"), *fill(8.26, port, "3307"),
                      tap(9.0, "connection-engine-option-postgresql")]
        pg = self.replay(back_to_pg, until=10.0)
        self.assertEqual(field_value(pg, name), "PG draft")
        self.assertEqual(endpoint(pg), ("pg.example.test", "5440"))

        back_to_mysql = [*back_to_pg, tap(10.2, "connection-engine-option-mysql")]
        restored = self.replay(back_to_mysql, until=11.4)
        self.assertEqual(field_value(restored, name), "MySQL draft")
        self.assertEqual(endpoint(restored), ("my.example.test", "3307"))

        maria = [*back_to_mysql, tap(11.6, "connection-engine-option-mariadb")]
        mariadb = self.replay(maria, until=12.9)
        self.assertEqual(endpoint(mariadb), ("127.0.0.1", "3306"))

        reopened = self.replay([
            *maria, tap(13.1, "dialog-cancel"), tap(14, "connections-create-first"),
        ], until=15.4)
        self.assertEqual(field_value(reopened, name), "")
        self.assertEqual(endpoint(reopened), ("127.0.0.1", "5432"))
        self.assertFalse(self.store.exists(), "switching and cancelling a draft must never save it")

    def test_navigator_secondary_opens_exact_readonly_table_structure(self):
        """Actual Navigator secondary action, not ER or a primary table open."""
        fixture(self.store, self.db)
        with closing(sqlite3.connect(self.db)) as db:
            db.executescript("""
                CREATE TABLE nav_structure_target(target_marker TEXT NOT NULL);
                CREATE TABLE nav_structure_decoy(decoy_marker TEXT);
            """)
        profiles = json.loads(self.store.read_text(encoding="utf-8"))
        profiles["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        immutable = {path: path.read_bytes() for path in (self.db, self.store)}
        entry = [tap(.5, "conn-open-e2e-sqlite")]
        target = "tree-table-nav_structure_target"
        secondary = dict(tap(4.0, target), button="secondary")
        menu = "navigator-table-structure-item1"

        popup = self.replay([*entry, secondary], until=5.8)
        self.expect_rendered(popup, key=target)
        self.expect_rendered(popup, key=menu)
        self.assertFalse(visible(popup, key="columns-list"), "secondary press only opens the menu")
        columns = self.replay([*entry, secondary, tap(6.1, menu)], until=9.3)
        self.expect_rendered(columns, text="target_marker", within="columns-list")
        self.assertFalse(visible(columns, text="decoy_marker", within="columns-list"))
        self.assertFalse(visible(columns, key="column-drafts"))
        self.assertFalse(visible(columns, key=menu))
        for path, original in immutable.items():
            self.assertEqual(path.read_bytes(), original, path.name)
        for suffix in ("-wal", "-shm", "-journal"):
            self.assertFalse(self.db.with_name(self.db.name + suffix).exists())

    def test_navigator_secondary_open_table_reads_only_exact_sqlite_rows(self):
        """Tauri's explicit Open Table action, on the mounted Native table menu."""
        fixture(self.store, self.db)
        with closing(sqlite3.connect(self.db)) as db:
            db.executescript("""
                CREATE TABLE nav_open_target(value TEXT);
                INSERT INTO nav_open_target VALUES ('exact-open-row');
                CREATE TABLE nav_open_decoy(value TEXT);
                INSERT INTO nav_open_decoy VALUES ('not-the-open-row');
            """)
        profiles = json.loads(self.store.read_text(encoding="utf-8"))
        profiles["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        immutable = {path: path.read_bytes() for path in (self.db, self.store)}

        entry = [tap(.5, "conn-open-e2e-sqlite"),
                 dict(tap(4.0, "tree-table-nav_open_target"), button="secondary")]
        item = "navigator-table-structure-item0"
        popup = self.replay(entry, until=5.8)
        self.expect_rendered(popup, key=item)
        self.assertFalse(visible(popup, text="exact-open-row", within="data-grid"))
        opened = self.replay([*entry, tap(6.1, item)], until=9.3)
        self.expect_rendered(opened, text="exact-open-row", within="data-grid")
        self.assertFalse(visible(opened, text="not-the-open-row", within="data-grid"))
        self.assertFalse(visible(opened, key=item))
        self.expect_rendered(opened, key="view-fks")
        self.expect_rendered(opened, key="conn-toolbar-export")
        self.assertFalse(visible(opened, key="commit-staged"))
        self.assertFalse(visible(opened, key="rollback-staged"))
        self.assertFalse(visible(opened, key="column-drafts"))
        for path, original in immutable.items():
            self.assertEqual(path.read_bytes(), original, path.name)
        for suffix in ("-wal", "-shm", "-journal"):
            self.assertFalse(self.db.with_name(self.db.name + suffix).exists())

    def test_navigator_sqlite_disconnect_then_reopen_runs_same_saved_profile(self):
        """Stock Native route: close only the live attachment, then reopen the saved card."""
        fixture(self.store, self.db)
        profile_document = json.loads(self.store.read_text(encoding="utf-8"))
        profile_document["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile_document), encoding="utf-8")
        unchanged = {path: path.read_bytes() for path in (self.store, self.db)}

        opening = [tap(.5, "conn-open-e2e-sqlite"), tap(3, "tree-table-customers")]
        opened = self.replay(opening, until=5.0)
        self.assertFalse(visible(opened, key="navigator-actions"))
        self.expect_rendered(opened, key="tree-table-customers")
        self.expect_rendered(opened, text="fixture-ada", within="cell-0-1")

        close_route = [
            *opening,
            dict(tap(5.5, "nav-conn-recent-e2e-sqlite"), button="secondary"),
            tap(6.0, "navigator-disconnect"),
        ]
        closed = self.replay(close_route, until=7.3)
        self.assertFalse(visible(closed, key="navigator-disconnect"))
        self.assertFalse(visible(closed, key="sql-disconnect-pending"))
        self.assertFalse(visible(closed, key="tree-table-customers"))
        self.expect_rendered(closed, key="nav-conn-recent-e2e-sqlite")

        # The third tape performs both transitions in one Native process.
        # Observable views/results, not elapsed time, are the assertions.
        opened_again = self.replay([
            *close_route, tap(7.8, "nav-conn-recent-e2e-sqlite"),
            # Reconnecting lands on the per-connection home, whose quick action
            # starts the query; the workspace toolbar is not mounted there.
            tap(10.1, "home-quick-new-query"), tap(11.0, "sql-editor-scroll"),
            key(11.3, "a", cmd=True),
            type_text(11.7, "SELECT customer_name FROM customers WHERE id = 2"),
            tap(14.5, "sql-run"),
        ], until=17.0)
        self.expect_rendered(opened_again, key="tree-table-customers")
        self.assertFalse(visible(opened_again, key="navigator-actions"))
        self.expect_rendered(opened_again, text="fixture-lin", within="result-cell-0-0")
        self.assertFalse(visible(opened_again, key="sql-disconnect-pending"))
        for path, contents in unchanged.items():
            self.assertEqual(path.read_bytes(), contents, path.name)
        for suffix in ("-wal", "-shm", "-journal"):
            self.assertFalse(self.db.with_name(self.db.name + suffix).exists())

    def test_navigator_search_objects_opens_only_the_current_session_relation(self):
        """Use the workspace object-search button and open a real SQLite view."""
        fixture(self.store, self.db)
        with sqlite3.connect(self.db) as db:
            db.execute("CREATE VIEW recent_customers AS SELECT customer_name FROM customers WHERE id=2")
        second = self.root / "other.sqlite"
        with sqlite3.connect(second) as db:
            db.executescript("CREATE TABLE other_only(value TEXT); INSERT INTO other_only VALUES ('private fixture');")
        profiles = json.loads(self.store.read_text(encoding="utf-8"))
        profiles["connections"][0]["readOnly"] = True
        profiles["connections"].append({
            "id": "e2e-other", "name": "Other connection", "databaseType": "sqlite",
            "database": str(second), "connectionTimeout": 30, "maxPoolSize": 4,
            "readOnly": True,
        })
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        settings = self.root / "settings.json"
        settings.write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        unchanged = {path: path.read_bytes() for path in (self.db, second, self.store, settings)}
        opener = "navigator-native-object-search"
        field = "global-object-search-input"
        modal = "global-object-search"
        row = "native-object-search-open-" + "recent_customers".encode().hex()
        hidden = "native-object-search-open-" + "other_only".encode().hex()

        idle = self.replay([], until=2)
        self.assertFalse(visible(idle, key=opener), "no mock search before an actual session")
        # The opener lives in the workspace toolbar, which mounts with a tab.
        first = [tap(.5, "conn-open-e2e-sqlite"), tap(3, "tree-table-customers"),
                 tap(5, opener)]
        opened = self.replay(first, until=6.2)
        self.expect_rendered(opened, key=modal)
        self.expect_rendered(opened, text="Search objects in this connection", within=modal)
        self.expect_rendered(opened, key=row)
        self.assertFalse(visible(opened, key=hidden))
        for action in ("openData", "select", "insert", "update", "ddl"):
            self.assertFalse(visible(opened, key=f"object-search-action-{action}"))

        narrowed = [*first, tap(6.2, field), type_text(6.55, "recent_customers")]
        matched = self.replay(narrowed, until=7.6)
        self.expect_rendered(matched, key=row)
        self.assertFalse(visible(matched, key="native-object-search-open-" + "customers".encode().hex()))
        opened_view = self.replay([*narrowed, tap(7.55, row)], until=10.2)
        self.assertFalse(visible(opened_view, key=modal))
        self.expect_rendered(opened_view, text="fixture-lin", within="cell-0-0")

        escaped = self.replay([
            *first, tap(6.2, field), key(6.7, "Escape"),
            dict(tap(7.6, "nav-conn-recent-e2e-sqlite"), button="secondary"),
            tap(8.1, "navigator-disconnect"),
        ], until=9.6)
        self.assertFalse(visible(escaped, key=modal))
        self.assertFalse(visible(escaped, key=opener))
        other = self.replay([tap(.5, "conn-open-e2e-other"), tap(3, "tree-table-other_only"),
                             tap(5, opener)], until=6.4)
        self.expect_rendered(other, key=hidden)
        self.assertFalse(visible(other, key=row), "previous session names cannot leak")
        history = self.root / "query-history.json"
        self.assertFalse(history.exists() and json.loads(history.read_text(encoding="utf-8")))
        for path, contents in unchanged.items():
            self.assertEqual(path.read_bytes(), contents, path.name)
        for path in (self.db, second):
            for suffix in ("-wal", "-shm", "-journal"):
                self.assertFalse(path.with_name(path.name+suffix).exists())

    def test_navigator_real_large_catalog_search_caps_after_filter_and_opens_exact_row(self):
        """Native search over 200 actual temporary SQLite table names."""
        fixture(self.store, self.db)
        with closing(sqlite3.connect(self.db)) as db, db:
            # Deliberately reverse creation order; the mounted list must sort,
            # and applying the display cap cannot hide a later search match.
            for index in reversed(range(200)):
                db.execute(f'CREATE TABLE "search_object_{index:03}" (marker TEXT)')
            db.execute("INSERT INTO search_object_199 VALUES ('exact-large-search-row')")
            db.execute("CREATE VIEW search_object_view AS SELECT marker FROM search_object_199")
        profiles = json.loads(self.store.read_text(encoding="utf-8"))
        profiles["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        settings = self.root / "settings.json"
        settings.write_text('{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8")
        protected = (self.db, self.store, settings)
        before = tuple(path.read_bytes() for path in protected)
        opener = "navigator-native-object-search"
        field = "global-object-search-input"
        modal = "global-object-search"
        row_prefix = "native-object-search-open-"
        row_key = lambda name: row_prefix + name.encode().hex()
        late = row_key("search_object_199")
        route = [tap(.5, "conn-open-e2e-sqlite"), tap(3.4, "tree-table-customers"),
                 tap(5.5, opener), tap(6.5, field),
                 {"t": 6.8, "type": "paste", "text": "search_object_"},
                 tap(8.4, field), key(8.7, "a", cmd=True),
                 {"t": 9.0, "type": "paste", "text": "SEARCH_OBJECT_199"},
                 tap(10.4, late)]
        selected = self.replay(route, until=13.2, size="1440x900", theme="light",
                               timeout=120, checkpoints=(7.9, 9.9))
        broad, narrow = (json.loads((self.root / f"tree.{i}.json").read_bytes())
                         for i in range(2))
        if self.artifacts:
            for i, label in enumerate(("cap", "narrow")):
                (self.artifacts / f"{self._testMethodName}-{label}.tree.json").write_bytes(
                    (self.root / f"tree.{i}.json").read_bytes())
        def mounted_relations(tree):
            rows = [node for node in tree["elements"] if not node.get("exiting")
                    and (node.get("key") or "").startswith(row_prefix)]
            # Not just visible labels: every actual child in the clipped
            # scrolling result list, in physical vertical order.
            return [node["key"] for node in sorted(rows, key=lambda node: node["rect"][1])]
        self.expect_rendered(broad, key=modal)
        self.assertEqual(mounted_relations(broad), [row_key(f"search_object_{i:03}") for i in range(100)])
        self.expect_rendered(broad, key=row_key("search_object_000"))
        self.assertFalse(visible(broad, key=late))
        self.assertEqual(mounted_relations(narrow), [late])
        self.expect_rendered(narrow, key=late)
        self.assertFalse(visible(selected, key=modal))
        self.expect_rendered(selected, text="exact-large-search-row", within="cell-0-0")
        for tree in (broad, narrow):
            for action in ("openData", "select", "insert", "update", "ddl"):
                self.assertFalse(visible(tree, key=f"object-search-action-{action}"))
            self.assertFalse(visible(tree, key="sql-editor-scroll"))
        history = self.root / "query-history.json"
        self.assertFalse(history.exists() and json.loads(history.read_text(encoding="utf-8")))
        self.assertEqual(tuple(path.read_bytes() for path in protected), before)
        for suffix in ("-wal", "-shm", "-journal"):
            self.assertFalse(self.db.with_name(self.db.name + suffix).exists())

    def test_native_navigator_generates_exact_owned_sql_drafts_without_running(self):
        import re
        from query_editor_assertions import sql_document, sql_textbox_focused

        fixture(self.store, self.db)
        with closing(sqlite3.connect(self.db)) as db:
            db.executescript("""
                CREATE TABLE nav_draft_target (
                    id TEXT PRIMARY KEY,
                    "label""part" TEXT NOT NULL DEFAULT 'seed',
                    qty INTEGER DEFAULT 7
                );
                INSERT INTO nav_draft_target VALUES ('owner-id', 'actual row', 12);
                CREATE TABLE nav_draft_decoy (wrong_key TEXT PRIMARY KEY, wrong_column TEXT);
                INSERT INTO nav_draft_decoy VALUES ('decoy-id', 'never draft');
            """)
        profiles = json.loads(self.store.read_text(encoding="utf-8"))
        profiles["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": "light"}}),
            encoding="utf-8")
        history = self.root / "query-history.json"
        before = self.db.read_bytes()
        profile_before = self.store.read_bytes()
        history_before = history.read_bytes() if history.exists() else None
        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
            rows_before = tuple(db.iterdump())

        prefix = [tap(.5, "conn-open-e2e-sqlite"),
                  {"t": 4.0, "type": "secondary-click", "key": "tree-table-nav_draft_target"}]
        opts = {"size": "1440x900", "theme": "light", "timeout": 90}
        pattern = re.compile(r"/(navigator-table-structure-item\d+(?:-sub-item\d+)?)(?:/|$)")

        def item(tree, label):
            matches = set()
            for node in tree["elements"]:
                if node.get("text") != label or node.get("exiting") or node["opacity"] <= 0:
                    continue
                result = pattern.search(node.get("path", ""))
                if result:
                    matches.add(result.group(1))
            self.assertEqual(len(matches), 1, f"actual menu item {label}: {matches}")
            return matches.pop()

        def unchanged():
            self.assertEqual(self.db.read_bytes(), before)
            self.assertEqual(self.store.read_bytes(), profile_before)
            self.assertEqual(history.read_bytes() if history.exists() else None, history_before)
            with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
                self.assertEqual(tuple(db.iterdump()), rows_before)
            for suffix in ("-wal", "-shm", "-journal"):
                self.assertFalse(self.db.with_name(self.db.name + suffix).exists())

        popup = self.replay(prefix, until=5.5, **opts)
        self.assertFalse(visible(popup, key="sql-editor-scroll"))
        generate = item(popup, "Generate SQL")
        new_query = item(popup, "New Query")
        unchanged()
        opened = [*prefix, {"t": 5.7, "type": "move", "key": generate}]
        submenu = self.replay(opened, until=6.8, **opts)
        self.assertFalse(visible(submenu, key="sql-editor-scroll"))
        unchanged()

        target = '"main"."nav_draft_target"'
        expectations = {
            "SELECT": f'SELECT "id", "label""part", "qty"\nFROM {target};',
            "INSERT": (f'INSERT INTO {target} (\n  "id",\n  "label""part",\n  "qty"\n'
                       ") VALUES (\n  '',\n  'seed',\n  7\n);"),
            "UPDATE": (f'UPDATE {target}\nSET\n  "label""part" = \'\',\n  "qty" = \'\'\n'
                       'WHERE "id" = ;'),
            "DELETE": f'DELETE FROM {target}\nWHERE "id" = ;',
            "New Query": f"SELECT * FROM {target};",
        }
        for label, expected in expectations.items():
            with self.subTest(draft=label):
                if label == "New Query":
                    actions = [*prefix, tap(5.8, new_query)]
                else:
                    actions = [*opened, tap(7.0, item(submenu, label))]
                tree = self.replay(actions, until=10.5, **opts)
                self.assertEqual(sql_document(tree), expected)
                self.assertTrue(sql_textbox_focused(tree), "draft editor owns focus")
                self.expect_rendered(tree, key="query-idle-hint")
                self.assertFalse(visible(tree, key="result-workspace"))
                self.assertFalse(visible(tree, text="wrong_column"))
                unchanged()

    def test_diagnostic_keyless_live_pending_commit_refuses_without_confirmation(self):
        fixture(self.store, self.db)
        with closing(sqlite3.connect(self.db)) as connection:
            connection.executescript("""
                CREATE TABLE keyless (label TEXT);
                INSERT INTO keyless VALUES ('first'), ('first');
            """)
            connection.commit()
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": "light"}}),
            encoding="utf-8")

        def rows():
            with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
                return db.execute("SELECT label FROM keyless ORDER BY rowid").fetchall()

        expected = [("first",), ("first",)]
        self.assertEqual(rows(), expected)
        prefix = [OPEN[0], tap(3, "tree-table-keyless"), tap(5, "cell-0-0"),
                  key(5.4, "Enter"), *fill(5.75, "grid-editor", "not-persisted"),
                  key(6.9, "Enter")]

        def staged(tree):
            self.expect_rendered(tree, text="not-persisted", within="cell-0-0")
            self.expect_rendered(tree, text="first", within="cell-1-0")
            self.expect_rendered(tree, key="pending-changes-title", text="1 rows with unsaved changes")
            self.expect_rendered(tree, key="pending-changes-updates", text="1 updates")
            self.expect_rendered(tree, key="pending-cells-count", text="1 cells changed")
            self.expect_rendered(tree, key="pending-commit")
            self.assertFalse(visible(tree, key="commit-staged"))
            self.assertEqual(rows(), expected)

        prefix_tree = self.replay(prefix, until=7.5)
        staged(prefix_tree)
        prior_bytes = self.db.read_bytes()
        tree = self.replay([*prefix, tap(7.8, "pending-commit")], until=11)
        staged(tree)
        self.assertFalse(visible(tree, key="table-commit-confirm"),
                         "diagnostic of current direct update path, not confirmation parity")
        self.assertFalse(visible(tree, key="commit-loading-banner"))
        self.expect_rendered(tree, key="table-status-error")
        self.expect_rendered(tree, key="table-status-pending-hint")
        self.expect_rendered(tree, key="table-status-retry")
        messages = [el.get("text", "") for el in tree["elements"]
                    if "/table-status-error/" in el.get("path", "") and el.get("text")]
        print("actual keyless refusal", messages)
        self.assertTrue(any("primary key" in msg.lower() or "norowidentity" in msg.lower()
                            for msg in messages), messages)
        self.assertEqual(self.db.read_bytes(), prior_bytes,
                         "no persisted bytes changed during the rejected commit")
        self.assertEqual(rows(), expected)
