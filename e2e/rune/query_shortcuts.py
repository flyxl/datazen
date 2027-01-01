#!/usr/bin/env python3
"""Scoped physical Native keyboard replays for DB.status-footer commands."""

import argparse
import json
import os
from pathlib import Path
import sqlite3
import sys
import unittest

import run as native
from offline import key
from scenarios import fixture, tap, visible
from query_editor_assertions import sql_textbox_focused
from sql_formatter import draft, node, selection
from tcp_sql import DisposableSql


NEW = "test_new_query_shortcut_owns_only_the_connected_sql_context"
CUSTOM_NEW = "test_settings_new_query_shortcut_persists_and_owns_live_worksheet"
POSTGRES = "test_new_query_shortcut_keeps_the_active_postgres_database"
SAVE = "test_focused_save_query_opens_favorite_without_writing_until_confirmation"
CUSTOM_SAVE_CLOSE = "test_custom_save_and_close_bindings_route_to_their_query_actions"
CUSTOM_EXECUTE_ALL = "test_custom_execute_all_binding_routes_to_react_execute_action"
KEYMAP_FIELDS = "test_all_six_keymap_inputs_save_cancel_refresh_and_reset"
KEYMAP_LAYOUT = "test_keymap_action_rows_match_react_light_layout_at_both_viewports"
RESET = "test_reset_restores_current_preset_and_preserves_settings"
SAVE_BUTTON = "test_editor_save_button_opens_favorite_and_escape_cancels"
FORMAT = "test_existing_format_shortcut_still_formats_focused_draft"
ERROR = "test_favorite_write_error_keeps_the_form_retryable"
SCROLL = "test_favorite_long_sql_preview_scrolls_independently_and_cancel_does_not_write"
STAR_SAVE = "test_explicit_favorite_star_confirms_captured_sql_without_running"
STAR_ESCAPE = "test_explicit_favorite_star_opens_and_escape_cancels"
STAR_SCROLL = "test_explicit_favorite_star_long_preview_scrolls_independently"
STAR_ERROR = "test_explicit_favorite_star_write_error_retries"
CASES = (NEW, CUSTOM_NEW, POSTGRES, SAVE, CUSTOM_SAVE_CLOSE, CUSTOM_EXECUTE_ALL,
         KEYMAP_FIELDS, KEYMAP_LAYOUT, RESET, SAVE_BUTTON, FORMAT, ERROR, SCROLL,
         STAR_SAVE, STAR_ESCAPE, STAR_SCROLL, STAR_ERROR)
FAVORITE = "query-favorite-dialog"
FAVORITE_TITLE = "query-favorite-title-input"


def chord(at, letter, **options):
    return {**key(at, letter, cmd=True), "code": f"Key{letter.upper()}", "base": letter, **options}


def alt_chord(at, letter):
    return {**key(at, letter), "alt": True, "code": f"Key{letter.upper()}", "base": letter}


def paste(at, text):
    return {"t": at, "type": "paste", "text": text}


def write_english_settings(root, **extra):
    path = root / "settings.json"
    theme = os.environ.get("DATAZEN_NATIVE_THEME", "light")
    path.write_text(json.dumps({"ui": {"language": "en", "themeMode": theme}, **extra}), encoding="utf-8")
    return path


class QueryShortcutJourneys(native.NativeJourneys):
    postgres = None

    def readonly_sqlite(self, **settings):
        fixture(self.store, self.db)
        profiles = json.loads(self.store.read_bytes())
        profiles["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        self.store.chmod(0o600)
        self.db.chmod(0o400)
        return write_english_settings(self.root, **settings)

    def assert_tabs(self, tree, expected):
        self.assertEqual(
            sorted(element["key"] for element in tree["elements"]
                   if (element.get("key") or "").removeprefix("tab-").isdigit()
                   and (element.get("key") or "").startswith("tab-") and not element.get("exiting")),
            expected,
        )

    def test_new_query_shortcut_owns_only_the_connected_sql_context(self):
        settings = self.readonly_sqlite()
        files_before = (self.store.read_bytes(), self.db.read_bytes(), settings.read_bytes())
        landing = self.replay([chord(1.1, "n")], until=2.4)
        self.assert_tabs(landing, [])
        self.assertEqual(visible(landing, key="connection-dialog"), sys.platform in ("linux", "win32"))

        opened = [tap(.5, "conn-open-e2e-sqlite")]
        sql = "SELECT customer_name AS bound_db_row FROM customers WHERE id=2;"
        with sqlite3.connect(self.db.as_uri() + "?mode=ro", uri=True) as database:
            expected = database.execute(sql).fetchone()[0]
        routed = [*opened, chord(3.5, "n"), paste(4.4, sql)]
        first = self.replay(routed, until=5.7)
        self.assert_tabs(first, ["tab-1"])
        self.assertEqual(draft(first), sql)
        self.assertTrue(sql_textbox_focused(first))
        self.assertFalse(visible(first, key="connection-dialog"))
        self.assertFalse((self.root / "query-history.json").exists())

        followup = [*routed, chord(5.8, "n")]
        fresh = self.replay(followup, until=7.1)
        self.assert_tabs(fresh, ["tab-1", "tab-2"])
        self.assertEqual(draft(fresh), "")
        self.assertTrue(sql_textbox_focused(fresh))
        result = self.replay([*followup, tap(7.3, "tab-1"), tap(8.2, "sql-run")], until=11.2)
        self.expect_rendered(result, text=expected, within="result-workspace")
        self.assertFalse(visible(result, key="connection-dialog"))

        if sys.platform in ("linux", "win32"):
            menu = [*followup, tap(7.3, "menu-bar-file-trigger")]
            open_menu = self.replay(menu, until=8.1)
            self.expect_rendered(open_menu, text="New Connection", within="menu-bar-file-item0")
            self.assertFalse(visible(open_menu, text="Ctrl+N", within="menu-bar-file-item0"))
            explicit = [*menu, tap(8.2, "menu-bar-file-item0"), chord(9.7, "n")]
            blocked = self.replay(explicit, until=11.2)
            self.expect_rendered(blocked, key="connection-dialog")
            self.assert_tabs(blocked, ["tab-1", "tab-2"])
        self.assertEqual((self.store.read_bytes(), self.db.read_bytes(), settings.read_bytes()), files_before)
        self.assertFalse(list((self.root / "favorites").glob("*.sql")))

    def test_settings_new_query_shortcut_persists_and_owns_live_worksheet(self):
        settings = self.readonly_sqlite(customKeymap={"unknown": "preserve"})
        safe_files = (self.store.read_bytes(), self.db.read_bytes())
        trigger = "settings-keymap-kbd-newQuery"
        field = "settings-keymap-input-newQuery"
        primary = "Cmd" if sys.platform == "darwin" else "Ctrl"
        default_display = f"{primary}+N"
        custom_display = f"{primary}+Shift+F9"
        route = [tap(.5, "rail-settings"), tap(1.4, "settings-nav-editor")]
        initial = self.replay(route, until=2.4)
        self.expect_rendered(initial, text=default_display, within=trigger)
        preset = "settings-keymap-preset-trigger"
        selected_preset = self.replay([
            *route, tap(2.55, preset), tap(3.35, "option2"),
        ], until=4.45)
        self.expect_rendered(selected_preset, text="Navicat", within=preset)
        preset_mod = "Cmd" if sys.platform == "darwin" else "Ctrl"
        for action, label in [
            ("execute", f"{preset_mod}+R"),
            ("executeAll", f"{preset_mod}+Shift+R"),
            ("newQuery", f"{preset_mod}+Q"),
            ("closeTab", f"{preset_mod}+W"),
            ("saveQuery", f"{preset_mod}+S"),
            ("formatSql", f"{preset_mod}+Shift+F"),
        ]:
            self.expect_rendered(selected_preset, text=label, within=f"settings-keymap-kbd-{action}")
        self.assertEqual(json.loads(settings.read_bytes())["keymapPreset"], "navicat")

        restored_preset = self.replay([
            *route, tap(2.55, preset), tap(3.35, "option0"),
        ], until=4.45)
        self.expect_rendered(restored_preset, text="Default (DataZen)", within=preset)
        self.expect_rendered(restored_preset, text=default_display, within=trigger)
        self.assertEqual(json.loads(settings.read_bytes())["keymapPreset"], "default")
        cancelled = self.replay([
            *route, tap(2.55, field), chord(2.9, "a"), paste(3.2, "Mod-Shift-F8"),
            key(3.8, "Escape"),
        ], until=4.5)
        self.expect_rendered(cancelled, text=default_display, within=trigger)
        self.expect_rendered(cancelled, key="input", text=default_display, within=field)
        self.assertEqual(json.loads(settings.read_bytes())["customKeymap"], {"unknown": "preserve"})

        saved = self.replay([
            *route, tap(2.55, field), chord(2.9, "a"), paste(3.2, "Mod-Shift-F9"),
            key(3.8, "Enter"),
        ], until=4.5)
        self.expect_rendered(saved, text=custom_display, within=trigger)
        expected = {"ui": {"language": "en", "themeMode": "light"},
                    "keymapPreset": "default",
                    "customKeymap": {"unknown": "preserve", "newQuery": "Mod-Shift-F9"}}
        self.assertEqual(json.loads(settings.read_bytes()), expected)
        restarted = self.replay(route, until=2.5)
        self.expect_rendered(restarted, text=custom_display, within=trigger)

        actions = [tap(.5, "conn-open-e2e-sqlite"), tap(3.05, "home-quick-new-query"),
                   tap(3.9, "sql-editor-scroll"), paste(4.4, "SELECT 'do not execute';"),
                   chord(5.2, "n")]
        old_default = self.replay(actions, until=6.05)
        self.assert_tabs(old_default, ["tab-1"])
        self.assertFalse(visible(old_default, key="connection-dialog"))
        custom = {**key(6.2, "F9", cmd=True), "shift": True, "code": "F9"}
        new_query = self.replay([*actions, custom], until=7.25)
        self.assert_tabs(new_query, ["tab-1", "tab-2"])
        self.assertEqual(draft(new_query), "")
        retained = self.replay([*actions, custom, tap(7.45, "tab-1")], until=8.6)
        self.assert_tabs(retained, ["tab-1", "tab-2"])
        self.assertEqual(draft(retained), "SELECT 'do not execute';")
        self.assertFalse((self.root / "query-history.json").exists())
        self.assertEqual((self.store.read_bytes(), self.db.read_bytes()), safe_files)

    def test_new_query_shortcut_keeps_the_active_postgres_database(self):
        if self.postgres is None:
            self.skipTest("explicit disposable loopback --postgres fixture required")
        primary = DisposableSql("postgresql", self.postgres)
        alternate = DisposableSql("postgresql", self.postgres, alternate=True)
        primary.write_profile(self, read_only=True, default_database=False)
        write_english_settings(self.root)
        ordered = primary.query("SELECT datname FROM pg_database WHERE NOT datistemplate ORDER BY datname;").splitlines()
        self.assertEqual(ordered[0], primary.database)
        selector = "query-context-database-trigger"
        sql = "SELECT current_database() AS keyboard_query_database;"
        tree = self.replay([
            tap(.5, "conn-open-e2e-tcp-sql"),
            chord(5.8, "n"),
            tap(7.0, selector),
            tap(8.2, f"option{ordered.index(alternate.database)}"),
            tap(9.2, "sql-editor-scroll"),
            chord(9.8, "n"),
            paste(10.6, sql),
            tap(11.8, "sql-run"),
        ], until=15.5)
        self.assert_tabs(tree, ["tab-1", "tab-2"])
        readback = alternate.query(sql)
        self.expect_rendered(tree, text=readback, within=selector)
        self.expect_rendered(tree, text=readback, within="result-cell-0-0")
        history = json.loads((self.root / "query-history.json").read_bytes())
        self.assertEqual([(entry["database"], entry["success"]) for entry in history], [(readback, True)])


    def test_focused_save_query_opens_favorite_without_writing_until_confirmation(self):
        self.favorite_confirm_journey(chord(5.9, "s"))

    def test_explicit_favorite_star_confirms_captured_sql_without_running(self):
        self.favorite_confirm_journey(tap(5.9, "editor-favorite-button"), distinct_file_save=True)

    def favorite_confirm_journey(self, open_favorite, *, distinct_file_save=False):
        # Explicit Format conflict: a focused CodeMirror-style Save must win
        # once, leave the bytes (and selection) alone, and never run any SQL.
        settings = self.readonly_sqlite(customKeymap={"formatSql": "Mod-s"})
        inputs = (self.store.read_bytes(), self.db.read_bytes(), settings.read_bytes())
        favorites = self.root / "favorites"
        sql = "  select  1;\nSELECT '保存' AS marker;  "
        opening = [tap(.5, "conn-open-e2e-sqlite"), chord(3.5, "n")]
        blank = self.replay([*opening, chord(4.5, "s")], until=5.6)
        self.assertFalse(visible(blank, key=FAVORITE))
        self.assertFalse(list(favorites.glob("*.sql")))
        editor = [*opening, paste(4.4, sql)]
        find = self.replay([*editor, chord(5.3, "f"), tap(5.9, "sql-find-input"),
                            chord(6.4, "s")], until=7.4)
        self.expect_rendered(find, key="sql-find-input")
        field = node(find, "sql-find-input")["path"] + "/"
        self.assertTrue(any(row.get("focused") and row["path"].startswith(field)
                            for row in find["elements"]))
        self.assertFalse(visible(find, key=FAVORITE))
        self.assertEqual(draft(find), sql)
        self.assertFalse(list(favorites.glob("*.sql")))

        # Select only part of the second statement. Save still previews the
        # whole current document with outside whitespace trimmed as in React.
        choose = [*editor, key(5.3, "End"), {**key(5.55, "Home"), "shift": True}]
        before_dialog = self.replay(choose, until=5.8)
        selected = selection(before_dialog)
        self.assertTrue(selected)
        self.assertNotEqual("".join(text for _, text in selected).strip(), sql.strip())
        if distinct_file_save:
            # The current Native toolbar has separate actual SQL-file Save and
            # explicit Favorites capture. Preserve the former as a real picker
            # request rather than making Mod-S masquerade as the new opener.
            file_save = self.replay([*choose, chord(5.9, "s")], until=6.5)
            self.assertEqual(file_save.get("fileDialog", {}).get("kind"), "save")
            self.assertEqual(file_save["fileDialog"]["fileName"], "query-1.sql")
            self.assertFalse(visible(file_save, key=FAVORITE))
            self.assertEqual(draft(file_save), sql)
            self.assertFalse(list(favorites.glob("*.sql")))
            self.assertFalse((self.root / "query-history.json").exists())
        modal = [*choose, open_favorite, key(6.65, "Enter"), chord(7.0, "n"), chord(7.2, "s")]
        waiting = self.replay(modal, until=8)
        self.expect_rendered(waiting, key=FAVORITE)
        preview = node(waiting, "query-favorite-sql")
        # The preview follows React's whitespace layout. Its accessible
        # label and the persisted favorite keep the original SQL spacing.
        self.assertEqual(preview["text"], "select 1; SELECT '保存' AS marker;")
        self.assertEqual(preview["label"], sql.strip())
        title_path = node(waiting, FAVORITE_TITLE)["path"] + "/"
        self.assertTrue(any(row.get("focused") and row["path"].startswith(title_path)
                            for row in waiting["elements"]))
        self.assert_tabs(waiting, ["tab-1"])
        self.assertEqual(draft(waiting), sql)
        self.assertFalse(list(favorites.glob("*.sql")))

        cancelled = self.replay([*modal, paste(8.1, "do not store"), key(8.55, "Escape")], until=9.5)
        self.assertFalse(visible(cancelled, key=FAVORITE))
        self.assertTrue(sql_textbox_focused(cancelled))
        self.assertEqual(draft(cancelled), sql)
        self.assertEqual(selection(cancelled), selected)
        self.assertFalse(list(favorites.glob("*.sql")))

        title = "Keyboard saved SQL"
        confirmed = self.replay([*modal, paste(8.1, title), tap(8.7, "query-favorite-save")], until=9.8)
        self.assertFalse(visible(confirmed, key=FAVORITE))
        self.assertTrue(sql_textbox_focused(confirmed))
        self.assertEqual(draft(confirmed), sql)
        self.assertEqual(selection(confirmed), selected)
        saved = list(favorites.glob("*.sql"))
        self.assertEqual(len(saved), 1)
        content = saved[0].read_text(encoding="utf-8")
        self.assertIn(f"-- title: {title}\n", content)
        self.assertIn("-- connectionId: e2e-sqlite\n", content)
        self.assertTrue(content.endswith(sql.strip() + "\n"))

        # Fresh process through the same connected editor and the actual
        # Favorites read/open action. Do not execute the saved statements.
        restored = self.replay([*opening, tap(5.0, "query-library-favorites-toggle"),
                                tap(6.0, "favorite-row-0")], until=7.4)
        self.expect_rendered(restored, text=title, within="query-favorites-panel")
        self.assertEqual(draft(restored), sql.strip() + "\n")
        self.assertEqual((self.store.read_bytes(), self.db.read_bytes(), settings.read_bytes()), inputs)
        self.assertFalse((self.root / "query-history.json").exists())
        self.assertEqual(list(favorites.glob("*.sql")), saved)

    def test_editor_save_button_opens_favorite_and_escape_cancels(self):
        self.favorite_escape_journey("editor-save-button")

    def test_explicit_favorite_star_opens_and_escape_cancels(self):
        self.favorite_escape_journey("editor-favorite-button")

    def favorite_escape_journey(self, opener):
        settings = self.readonly_sqlite()
        sql = "SELECT 'toolbar-save' AS marker;"
        before = (self.store.read_bytes(), self.db.read_bytes(), settings.read_bytes())
        favorites = self.root / "favorites"
        history = self.root / "query-history.json"
        opened = [
            tap(.5, "conn-open-e2e-sqlite"), chord(3.5, "n"),
            paste(4.4, sql), tap(5.1, opener),
        ]

        dialog = self.replay(opened, until=6.2)
        self.expect_rendered(dialog, key=FAVORITE)
        self.expect_rendered(dialog, key="query-favorite-sql", text=sql)
        self.assertEqual(draft(dialog), sql)
        self.assertFalse(list(favorites.glob("*.sql")))
        self.assertFalse(history.exists())

        cancelled = self.replay([*opened, key(6.5, "Escape")], until=7.4)
        self.assertFalse(visible(cancelled, key=FAVORITE))
        self.assertTrue(sql_textbox_focused(cancelled))
        self.assertEqual(draft(cancelled), sql)
        self.assertFalse(list(favorites.glob("*.sql")))
        self.assertFalse(history.exists())
        self.assertEqual((self.store.read_bytes(), self.db.read_bytes(), settings.read_bytes()), before)

    def test_favorite_long_sql_preview_scrolls_independently_and_cancel_does_not_write(self):
        self.favorite_scroll_journey(chord(5.4, "s"))

    def test_explicit_favorite_star_long_preview_scrolls_independently(self):
        self.favorite_scroll_journey(tap(5.4, "editor-favorite-button"))

    def favorite_scroll_journey(self, open_favorite):
        settings = self.readonly_sqlite()
        inputs = (self.db.read_bytes(), settings.read_bytes())
        sql = "\n".join(f"SELECT {index} AS scroll_witness;" for index in range(60))
        modal = [tap(.5, "conn-open-e2e-sqlite"), chord(3.5, "n"), paste(4.4, sql), open_favorite]
        scroll = "query-favorite-sql-scroll"
        wheel = {"t": 6.8, "type": "wheel", "key": scroll, "dy": -3200}
        for size in ("1440x900", "960x640"):
            with self.subTest(size=size):
                top = self.replay(modal, until=6.5, size=size)
                bottom = self.replay([*modal, wheel], until=8.4, size=size)
                rect = self._settled_rect
                viewport = rect(top, scroll)
                self.assertAlmostEqual(viewport[3], 120, delta=1)
                for key_name in (scroll, FAVORITE_TITLE, "query-favorite-cancel"):
                    self.assertEqual(rect(top, key_name), rect(bottom, key_name))
                first = node(top, "query-favorite-sql")["rect"]
                last = node(bottom, "query-favorite-sql")["rect"]
                self.assertGreater(first[3], viewport[3] + 120)
                self.assertLess(last[1], first[1] - 120)
                # The real shared renderer pads its SQL viewport by nine points.
                # Both scroll endpoints must reveal the complete text *within*
                # that padding, not falsely treat preview text as the viewport.
                self.assertAlmostEqual(first[1], viewport[1] + 9.0, delta=1)
                self.assertAlmostEqual(last[1] + last[3], viewport[1] + viewport[3] - 9.0, delta=2)
                self.assertAlmostEqual(first[1] - last[1],
                                       first[3] - viewport[3] + 18.0, delta=2)
                closed = self.replay([*modal, wheel, key(8.8, "Escape")], until=10, size=size)
                self.assertFalse(visible(closed, key=FAVORITE))
                self.assertTrue(sql_textbox_focused(closed))
                self.assertEqual(draft(closed), sql)
                self.assertFalse(list((self.root / "favorites").glob("*.sql")))
                self.assertFalse((self.root / "query-history.json").exists())
                self.assertEqual((self.db.read_bytes(), settings.read_bytes()), inputs)

    def test_custom_save_and_close_bindings_route_to_their_query_actions(self):
        settings = self.readonly_sqlite(customKeymap={"saveQuery": "Alt-s", "closeTab": "Alt-w"})
        before = (self.store.read_bytes(), self.db.read_bytes(), settings.read_bytes())
        sql = "SELECT 'custom-save-binding';"
        actions = [
            tap(.5, "conn-open-e2e-sqlite"), tap(3.05, "home-quick-new-query"),
            tap(4.0, "sql-editor-scroll"), paste(4.4, sql), alt_chord(5.2, "s"),
        ]
        favorite = self.replay(actions, until=6.3)
        self.expect_rendered(favorite, key=FAVORITE)
        self.expect_rendered(favorite, key=FAVORITE_TITLE)
        self.assertFalse(list((self.root / "favorites").glob("*.sql")))

        cancelled = self.replay([*actions, key(6.5, "Escape")], until=7.4)
        self.assertFalse(visible(cancelled, key=FAVORITE))
        self.assertEqual(draft(cancelled), sql)
        self.assertTrue(sql_textbox_focused(cancelled))

        closed = self.replay([
            tap(.5, "conn-open-e2e-sqlite"), tap(3.05, "home-quick-new-query"),
            tap(3.7, "sql-editor-scroll"), alt_chord(4.0, "w"),
        ], until=5.2)
        self.assert_tabs(closed, [])
        self.assertTrue(visible(closed, key="home-quick-new-query"))
        self.assertFalse(list((self.root / "favorites").glob("*.sql")))
        self.assertFalse((self.root / "query-history.json").exists())
        self.assertEqual((self.store.read_bytes(), self.db.read_bytes(), settings.read_bytes()), before)

    def test_custom_execute_all_binding_routes_to_react_execute_action(self):
        self.readonly_sqlite(customKeymap={"executeAll": "Alt-x"})
        database_before = self.db.read_bytes()
        sql = "SELECT 'custom-execute-all' AS value;"
        tree = self.replay([
            tap(.5, "conn-open-e2e-sqlite"), chord(3.5, "n"),
            paste(4.4, sql), alt_chord(5.3, "x"),
        ], until=8.8)
        self.expect_rendered(tree, text="custom-execute-all", within="result-cell-0-0")
        self.assertEqual(draft(tree), sql)
        self.assertEqual(self.db.read_bytes(), database_before)
        history = json.loads((self.root / "query-history.json").read_bytes())
        self.assertEqual([(item["sql"], item["success"]) for item in history], [(sql.rstrip(";"), True)])

    def test_all_six_keymap_inputs_save_cancel_refresh_and_reset(self):
        settings = self.readonly_sqlite(customKeymap={"unknown": "preserve"})
        primary = "Cmd" if sys.platform == "darwin" else "Ctrl"
        alt = "Option" if sys.platform == "darwin" else "Alt"
        bindings = {
            "execute": ("Mod-Shift-R", f"{primary}+Shift+R"),
            "executeAll": ("Alt-F9", f"{alt}+F9"),
            "newQuery": ("Mod-Shift-F9", f"{primary}+Shift+F9"),
            "closeTab": ("Alt-w", f"{alt}+W"),
            "saveQuery": ("Alt-s", f"{alt}+S"),
            "formatSql": ("Mod-Shift-F8", f"{primary}+Shift+F8"),
        }
        route = [tap(.5, "rail-settings"), tap(1.4, "settings-nav-editor")]
        actions = list(route)
        at = 2.6
        for action, (binding, _) in bindings.items():
            field = f"settings-keymap-input-{action}"
            actions.extend([
                tap(at, field), chord(at + .25, "a"), paste(at + .5, binding),
                key(at + .85, "Enter"),
            ])
            at += 1.15

        cancelled_binding = "Mod-Shift-F7"
        actions.extend([
            tap(at, "settings-keymap-input-execute"),
            chord(at + .25, "a"),
            paste(at + .5, cancelled_binding),
            key(at + .85, "Escape"),
        ])
        edited = self.replay(actions, until=at + 1.5)
        expected_custom = {"unknown": "preserve", **{action: value for action, (value, _) in bindings.items()}}
        self.assertEqual(json.loads(settings.read_bytes())["customKeymap"], expected_custom)
        for action, (_, display) in bindings.items():
            self.expect_rendered(edited, text=display, within=f"settings-keymap-kbd-{action}")
        self.assertFalse(visible(edited, key="settings-error"))
        self.assertFalse(visible(edited, key="settings-keymap-reset"))

        reopened = self.replay(route, until=2.5)
        for action, (_, display) in bindings.items():
            self.expect_rendered(reopened, text=display, within=f"settings-keymap-kbd-{action}")
        self.assertFalse(visible(reopened, key="settings-keymap-reset"))
        self.assertEqual(json.loads(settings.read_bytes())["customKeymap"], expected_custom)

        clean_custom = {action: value for action, (value, _) in bindings.items()}
        document = json.loads(settings.read_bytes())
        document["customKeymap"] = clean_custom
        settings.write_text(json.dumps(document), encoding="utf-8")
        reset = self.replay([*route, tap(2.6, "settings-keymap-reset")], until=3.8)
        self.assertFalse(visible(reset, key="settings-keymap-reset"))
        self.assertEqual(json.loads(settings.read_bytes())["customKeymap"], {})

    def test_keymap_action_rows_match_react_light_layout_at_both_viewports(self):
        settings = self.readonly_sqlite(
            editorFontSize=16,
            editorFontFamily="monospace",
            sqlSyntaxTheme="default",
            editorCompletionQuotePolicy="unquoted",
            editorCompletionIncludeTablePrefix=True,
            enableFkPrediction=False,
            keymapPreset="default",
            customKeymap={},
        )
        localized = json.loads(settings.read_bytes())
        localized["ui"]["language"] = "zh-CN"
        settings.write_text(json.dumps(localized), encoding="utf-8")
        route = [tap(.5, "rail-settings"), tap(1.4, "settings-nav-editor")]
        expected_x = {"960x640": 680.859375, "1440x900": 920.859375}
        expected_preset = {"960x640": (405.5, 541.0), "1440x900": (645.5, 541.0)}
        layouts = []
        for size in ("1440x900", "960x640"):
            preset_tree = self.replay(route, until=2.5, size=size)
            preset_rect = self._settled_rect(preset_tree, "settings-keymap-preset-trigger")
            self.assertAlmostEqual(preset_rect[0], expected_preset[size][0], delta=1.0,
                                   msg=f"preset geometry: {preset_rect}")
            self.assertAlmostEqual(preset_rect[1], expected_preset[size][1], delta=3.0,
                                   msg=f"preset geometry: {preset_rect}")
            self.assertEqual(tuple(preset_rect[2:]), (496.0, 36.0),
                             f"preset geometry: {preset_rect}")
            tree = preset_tree
            if size == "960x640":
                tree = self.replay(
                    [*route, {"t": 2.2, "type": "wheel", "key": "settings-content", "dy": -1200}],
                    until=2.5,
                    size=size,
                )
            self.expect_rendered(tree, key="settings-keymap-preset-trigger")
            rows = []
            for action in ("execute", "executeAll", "newQuery", "closeTab", "saveQuery", "formatSql"):
                row = self._settled_rect(tree, f"settings-keymap-row-{action}")
                field = self._settled_rect(tree, f"settings-keymap-input-{action}")
                chip = self._settled_rect(tree, f"settings-keymap-kbd-{action}")
                self.assertEqual(tuple(field[2:]), (128.0, 28.0))
                self.assertAlmostEqual(field[1], row[1], delta=.5)
                self.assertAlmostEqual(field[0] + field[2] + 8.0, chip[0], delta=.5)
                self.assertAlmostEqual(chip[1] + chip[3] / 2, row[1] + row[3] / 2, delta=.5)
                rows.append({"action": action, "row": row, "input": field, "chip": chip})
            for index in range(len(rows) - 1):
                self.assertAlmostEqual(rows[index]["input"][1] + 36.0,
                                       rows[index + 1]["input"][1], delta=.5)
            self.assertAlmostEqual(rows[0]["input"][0], expected_x[size], delta=5.0)
            if size == "1440x900":
                self.assertAlmostEqual(rows[0]["input"][1], 640.0, delta=3.0)
            layouts.append({
                "size": size,
                "preset": preset_rect,
                "card": self._settled_rect(tree, "settings-keymap-customize"),
                "heading": self._settled_rect(tree, "settings-keymap-customize-header"),
                "rows": rows,
            })
        print(f"SET.EDITOR Native/React keymap row geometry {json.dumps(layouts)}")

    def test_reset_restores_current_preset_and_preserves_settings(self):
        settings = self.readonly_sqlite(
            keymapPreset="navicat",
            customKeymap={"newQuery": "Mod-Shift-F9"},
            untouched={"retain": [1, 2]},
        )
        database_before = self.db.read_bytes()
        primary = "Cmd" if sys.platform == "darwin" else "Ctrl"
        route = [tap(.5, "rail-settings"), tap(1.4, "settings-nav-editor")]
        custom = self.replay(route, until=2.5)
        self.expect_rendered(custom, text="Navicat", within="settings-keymap-preset-trigger")
        self.expect_rendered(custom, text=f"{primary}+Shift+F9", within="settings-keymap-kbd-newQuery")
        self.expect_rendered(custom, key="settings-keymap-reset")
        self.assertEqual(
            json.loads(settings.read_bytes()),
            {"ui": {"language": "en", "themeMode": "light"},
             "keymapPreset": "navicat", "customKeymap": {"newQuery": "Mod-Shift-F9"},
             "untouched": {"retain": [1, 2]}},
        )

        reset = self.replay([*route, tap(2.6, "settings-keymap-reset")], until=3.8)
        self.expect_rendered(reset, text="Navicat", within="settings-keymap-preset-trigger")
        self.expect_rendered(reset, text=f"{primary}+Q", within="settings-keymap-kbd-newQuery")
        self.assertFalse(visible(reset, key="settings-keymap-reset"))
        expected = {
            "ui": {"language": "en", "themeMode": "light"},
            "keymapPreset": "navicat",
            "customKeymap": {},
            "untouched": {"retain": [1, 2]},
        }
        self.assertEqual(json.loads(settings.read_bytes()), expected)
        reopened = self.replay(route, until=2.5)
        self.expect_rendered(reopened, text=f"{primary}+Q", within="settings-keymap-kbd-newQuery")
        self.assertEqual(json.loads(settings.read_bytes()), expected)
        self.assertEqual(self.db.read_bytes(), database_before)
        self.assertFalse((self.root / "query-history.json").exists())

    def test_existing_format_shortcut_still_formats_focused_draft(self):
        self.readonly_sqlite()
        tree = self.replay([
            tap(.5, "conn-open-e2e-sqlite"), chord(3.5, "n"),
            paste(4.4, "select  1;"), chord(5.4, "f", shift=True),
        ], until=7.5)
        self.assertEqual(draft(tree), "SELECT\n  1;")
        self.assertFalse(visible(tree, key=FAVORITE))
        self.assertFalse((self.root / "query-history.json").exists())
        self.assertFalse(list((self.root / "favorites").glob("*.sql")))

    def test_favorite_write_error_keeps_the_form_retryable(self):
        self.favorite_error_journey(chord(5.35, "s"))

    def test_explicit_favorite_star_write_error_retries(self):
        self.favorite_error_journey(tap(5.35, "editor-favorite-button"))

    def favorite_error_journey(self, open_favorite):
        self.readonly_sqlite()
        favorites = self.root / "favorites"
        favorites.mkdir()
        favorites.chmod(0o500)
        self.addCleanup(favorites.chmod, 0o700)
        if os.access(favorites, os.W_OK):
            self.skipTest("runner permissions bypass fixture's denied write")
        sql = "SELECT 'retry';"
        actions = [tap(.5, "conn-open-e2e-sqlite"), chord(3.5, "n"), paste(4.4, sql),
                   open_favorite, paste(6.2, "Retry favorite"), key(6.85, "Enter")]
        rejected = self.replay(actions, until=7.85)
        self.expect_rendered(rejected, key="query-favorite-save-error")
        self.expect_rendered(rejected, key="input", text="Retry favorite", within=FAVORITE_TITLE)
        self.expect_rendered(rejected, key="query-favorite-sql", text=sql)
        self.assertFalse(list(favorites.glob("*.sql")))
        favorites.chmod(0o700)
        accepted = self.replay(actions, until=7.85)
        self.assertFalse(visible(accepted, key=FAVORITE))
        self.assertEqual(len(list(favorites.glob("*.sql"))), 1)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", nargs="?", type=Path)
    parser.add_argument("--artifacts", type=Path)
    parser.add_argument("--postgres", type=Path)
    parser.add_argument("--case", action="append", choices=CASES)
    parser.add_argument("--list-tests", action="store_true")
    args = parser.parse_args()
    if args.list_tests:
        print(*CASES, sep="\n")
        return 0
    if args.binary is None:
        parser.error("a Native executable is required")
    native.BINARY = args.binary.resolve(strict=True)
    native.ARTIFACTS = None
    if args.artifacts:
        native.ARTIFACTS = args.artifacts.resolve()
        native.ARTIFACTS.mkdir(parents=True, exist_ok=True)
    QueryShortcutJourneys.postgres = args.postgres
    cases = args.case or [NEW, SAVE]
    if not args.case and args.postgres:
        cases.append(POSTGRES)
    if POSTGRES in cases and args.postgres is None:
        parser.error("the PostgreSQL case requires --postgres pointing at a disposable fixture")
    suite = unittest.TestSuite(QueryShortcutJourneys(name) for name in cases)
    return 0 if unittest.TextTestRunner(verbosity=2).run(suite).wasSuccessful() else 1


if __name__ == "__main__":
    raise SystemExit(main())
