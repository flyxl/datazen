"""Exercise app-data ZIPs from the stock DataZen Native File menu."""
import argparse
from contextlib import closing
import json
import os
from pathlib import Path
import sqlite3
import unittest
from zipfile import ZipFile

import run as native
from offline import key
from scenarios import IN_WINDOW_TOOLS_MENU, fixture, native_menu, tap, visible


NOTICE = "result-message-dialog"
WARNING = "app-data-restore-confirm"


class AppDataArchive(native.NativeJourneys):
    def setUp(self):
        super().setUp()
        self.profile = self.root / "profile"
        self.profile.mkdir()
        self.store = self.profile / "connections.json"
        self.env["DATAZEN_NATIVE_CONNECTIONS"] = str(self.store)
        self.db = self.profile / "customers.sqlite"
        fixture(self.store, self.db)
        self.config = self.profile / "settings.json"
        self.saved = {"ui": {"language": "en", "queryMaxRows": 37, "themeMode": "light"}}
        self.config.write_text(json.dumps(self.saved), encoding="utf-8")
        self.archive = self.root / "app-data.zip"
        self.log = self.profile / "logs" / "fixture.log"
        self.log.parent.mkdir(exist_ok=True)
        self.log.write_text("fixture log\n", encoding="utf-8")

    def menu(self, action):
        if IN_WINDOW_TOOLS_MENU:
            index = {"export-config": 2, "import-config": 3}[action]
            return [tap(.5, "menu-bar-file-trigger"), tap(1.1, f"menu-bar-file-item{index}")]
        return [native_menu(1.1, action)]

    def pick(self, action, path):
        return [*self.menu(action), {"t": 1.8, "type": "file-dialog", "path": str(path)}]

    def add_encrypted_password(self):
        rows = json.loads(self.store.read_text(encoding="utf-8"))["connections"]
        rows[0]["password"] = "archive-fixture-password"
        self.write_tcp_profiles(rows)
        self.key = self.profile / ".key"
        self.assertTrue(self.key.is_file())

    def test_success_cancel_and_deferred_restore(self):
        self.add_encrypted_password()
        key_before = self.key.read_bytes()
        stored_before = json.loads(self.store.read_text(encoding="utf-8"))
        self.assertNotEqual(stored_before["connections"][0]["password"], "archive-fixture-password")

        cancelled_picker = self.replay([
            *self.menu("export-config"), {"t": 1.8, "type": "file-dialog-cancel"},
        ], until=2.7, size="960x640")
        self.assertFalse(visible(cancelled_picker, key=NOTICE))
        self.assertFalse(self.archive.exists())

        exported = self.replay(self.pick("export-config", self.archive), until=3.3, size="960x640")
        self.assertTrue(visible(exported, key=NOTICE))
        self.assertTrue(visible(exported, key="result-message-ok", within=NOTICE))
        self.assertFalse(visible(exported, key="result-message-copy", within=NOTICE))
        with ZipFile(self.archive) as archive:
            self.assertEqual(json.loads(archive.read("settings.json")), self.saved)
            self.assertEqual(json.loads(archive.read("connections.json")), stored_before)
            self.assertNotIn(".key", archive.namelist())
            self.assertNotIn("customers.sqlite", archive.namelist())
            self.assertFalse(any(name.startswith("logs/") for name in archive.namelist()))

        changed = {"ui": {"language": "en", "queryMaxRows": 92}}
        self.config.write_text(json.dumps(changed), encoding="utf-8")
        marker = self.profile / ".rune-app-restore"
        review = self.pick("import-config", self.archive)
        preview = self.replay(review, until=2.7, size="960x640")
        self.assertTrue(visible(preview, key="app-data-restore-confirm"))
        self.assertTrue(visible(preview, key="confirm-dialog-ok", within="app-data-restore-confirm"))
        cancelled = self.replay([
            *review, {"t": 2.55, "type": "key", "name": "Escape"},
        ], until=3.3)
        self.assertFalse(visible(cancelled, key="app-data-restore-confirm"))
        self.assertEqual(json.loads(self.config.read_text(encoding="utf-8")), changed)
        self.assertFalse(marker.exists())

        with closing(sqlite3.connect(self.db)) as database, database:
            database.execute("CREATE TABLE archive_preserve (value TEXT)")
            database.execute("INSERT INTO archive_preserve VALUES ('external')")
        self.store.write_text('{"connections":[]}', encoding="utf-8")
        prepared = self.replay([
            *review, key(2.4, "Tab"), key(2.65, "Tab"), key(2.9, "Enter"),
        ], until=3.8, size="700x560")
        # The virtual desktop finishes a recording instead of exiting/relaunching.
        self.assertTrue(visible(prepared, text="Restarting DataZen…"))
        self.assertTrue(marker.is_dir())
        self.assertEqual(json.loads(self.config.read_text(encoding="utf-8")), changed)

        restored = self.replay([], until=1.8, size="960x640")
        self.assertTrue(visible(restored, key=NOTICE))
        self.assertTrue(visible(restored, text="App data imported successfully.", within=NOTICE))
        self.assertEqual(json.loads(self.config.read_text(encoding="utf-8")), self.saved)
        self.assertEqual(json.loads(self.store.read_text(encoding="utf-8")), stored_before)
        self.assertEqual(self.key.read_bytes(), key_before)
        self.assertEqual(self.log.read_text(encoding="utf-8"), "fixture log\n")
        with closing(sqlite3.connect(self.db)) as database:
            self.assertEqual(database.execute("SELECT value FROM archive_preserve").fetchone(), ("external",))
        self.assertFalse(marker.exists())

    @unittest.skipIf(IN_WINDOW_TOOLS_MENU, "uses the macOS menu's separate native focus scope")
    def test_light_narrow_import_warning_keyboard_and_return_focus(self):
        opener = tap(.45, "rail-connections")
        self.replay(self.pick("export-config", self.archive), until=3.3)
        self.assertTrue(self.archive.is_file())
        changed = {"ui": {"language": "en", "queryMaxRows": 92, "themeMode": "light"}}
        self.config.write_text(json.dumps(changed), encoding="utf-8")
        marker = self.profile / ".rune-app-restore"

        for size in ("700x560", "960x640"):
            with self.subTest(size=size):
                picker_cancelled = self.replay([
                    opener, *self.menu("import-config"), {"t": 1.8, "type": "file-dialog-cancel"},
                ], until=2.8, size=size)
                self.assertFalse(visible(picker_cancelled, key=WARNING))
                self.assert_shell_focused(picker_cancelled, "rail-connections")

                review = [opener, *self.pick("import-config", self.archive)]
                screenshot = native.ARTIFACTS / f"r10-{size}-review.png" if native.ARTIFACTS else None
                preview = self.replay(review, until=2.7, size=size, snap=screenshot)
                self.assertTrue(visible(preview, key="confirm-dialog-cancel", within=WARNING))
                self.assertTrue(visible(preview, text="Confirm", within="confirm-dialog-ok"))
                if screenshot:
                    self.assertTrue(screenshot.is_file())

                for action in (tap(2.7, "confirm-dialog-cancel"),
                               {"t": 2.7, "type": "key", "name": "Escape"}):
                    dismissed = self.replay([*review, action], until=3.3, size=size)
                    self.assertFalse(visible(dismissed, key=WARNING))
                    self.assert_shell_focused(dismissed, "rail-connections")
                    self.assertEqual(json.loads(self.config.read_text(encoding="utf-8")), changed)
                    self.assertFalse(marker.exists())

    @unittest.skipIf(IN_WINDOW_TOOLS_MENU, "uses the macOS menu's separate native focus scope")
    def test_dark_archive_dialogs_return_focus_to_databases(self):
        self.config.write_text('{"ui":{"language":"en","themeMode":"dark"}}', encoding="utf-8")
        opener = tap(.45, "rail-connections")
        exported = self.replay([
            opener, *self.pick("export-config", self.archive),
            {"t": 3.7, "type": "key", "name": "Escape"},
        ], until=4.3, size="960x640")
        self.assertTrue(self.archive.is_file())
        self.assertFalse(visible(exported, key=NOTICE))
        self.assert_shell_focused(exported, "rail-connections")
        dismissed = self.replay([
            opener, *self.pick("import-config", self.archive),
            {"t": 2.7, "type": "key", "name": "Escape"},
        ], until=3.3, size="960x640")
        self.assertFalse(visible(dismissed, key="app-data-restore-confirm"))
        self.assertFalse((self.profile / ".rune-app-restore").exists())
        self.assert_shell_focused(dismissed, "rail-connections")

    def test_invalid_archive_and_key_mismatch_show_copyable_result(self):
        self.add_encrypted_password()
        self.replay(self.pick("export-config", self.archive), until=3.3)
        malformed = self.root / "malformed.zip"
        with ZipFile(malformed, "w") as archive:
            archive.writestr("../outside.json", "{}")

        for selected, message in [
            (malformed, "The ZIP does not contain supported DataZen Native app data or is damaged."),
            (self.archive, "DataZen could not decrypt saved credentials with the current encryption keys."),
        ]:
            self.key.write_bytes(b"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=")
            before = self.store.read_bytes()
            failed = self.replay([
                *self.pick("import-config", selected), tap(2.55, "confirm-dialog-ok"),
            ], until=3.8, size="960x640")
            self.assertTrue(visible(failed, text=message, within=NOTICE))
            self.assertTrue(visible(failed, key="result-message-copy", within=NOTICE))
            self.assertFalse((self.profile / ".rune-app-restore").exists())
            self.assertFalse((self.profile / "outside.json").exists())
            self.assertEqual(self.store.read_bytes(), before)

    def test_app_archive_key_backup_requires_explicit_confirmation(self):
        self.key_backup_journey("light", "960x640")

    def test_app_archive_key_backup_uses_same_key_in_dark(self):
        self.key_backup_journey("dark", "1440x900")

    def key_backup_journey(self, theme, size):
        self.saved["ui"]["themeMode"] = theme
        self.config.write_text(json.dumps(self.saved), encoding="utf-8")
        self.add_encrypted_password()
        initial_key = self.key.read_bytes().strip()
        backup = self.root / "datazen.key"
        blocked = self.root / "existing.key"
        blocked.write_text("fixture sentinel", encoding="utf-8")
        decision = "app-data-backup-key-confirm"
        exported = [tap(.45, "rail-connections"), *self.pick("export-config", self.archive), key(3.8, "Escape")]
        screenshot = self.artifacts / f"app-data-key-offer-{theme}.png" if self.artifacts else None
        prompt = self.replay(exported, until=4.6, size=size, theme=theme, snap=screenshot)
        self.expect_rendered(prompt, key=decision)
        self.expect_rendered(prompt, text="Save", within="confirm-dialog-ok")
        self.assertFalse(initial_key in json.dumps(prompt).encode("utf-8"))
        visible_rects = {node.get("key"): node["rect"] for node in prompt["elements"]
                         if not node.get("exiting")}
        x, y, width, height = visible_rects[decision]
        vp_width, vp_height = prompt["viewport"]
        self.assertAlmostEqual(x + width / 2, vp_width / 2, delta=2)
        self.assertAlmostEqual(y + height / 2, vp_height / 2, delta=2)
        self.assertLess(visible_rects["confirm-dialog-cancel"][0],
                        visible_rects["confirm-dialog-ok"][0])
        self.assertFalse(backup.exists())
        with ZipFile(self.archive) as archive:
            self.assertNotIn(".key", archive.namelist())

        dismissed = self.replay([*exported, key(4.9, "Escape")], until=5.6, size=size, theme=theme)
        self.assertFalse(visible(dismissed, key=decision))
        if not IN_WINDOW_TOOLS_MENU:
            self.assert_shell_focused(dismissed, "rail-connections")
        self.assertFalse(backup.exists())

        accept = ([{"t": 4.7, "focus_key": "confirm-dialog-ok"}, key(4.9, "Enter")]
                  if theme == "dark" else [tap(4.9, "confirm-dialog-ok")])
        pick_key = [*exported, *accept]
        cancelled = self.replay([
            *pick_key, {"t": 5.4, "type": "file-dialog-cancel"},
        ], until=6.2, size=size, theme=theme)
        self.assertFalse(visible(cancelled, key=NOTICE))
        if not IN_WINDOW_TOOLS_MENU:
            self.assert_shell_focused(cancelled, "rail-connections")
        self.assertFalse(backup.exists())

        refused = self.replay([
            *pick_key, {"t": 5.4, "type": "file-dialog", "path": str(blocked)},
        ], until=6.4, size=size, theme=theme)
        self.expect_rendered(refused, text="Failed to save encryption key.", within=NOTICE)
        self.assertEqual(blocked.read_text(encoding="utf-8"), "fixture sentinel")

        saved = self.replay([
            *pick_key, {"t": 5.4, "type": "file-dialog", "path": str(backup)},
        ], until=6.4, size=size, theme=theme)
        self.expect_rendered(saved, text="Encryption key saved.", within=NOTICE)
        self.assertEqual(backup.read_bytes(), initial_key)
        self.assertEqual(self.key.read_bytes().strip(), initial_key)
        if os.name == "posix":
            self.assertEqual(backup.stat().st_mode & 0o777, 0o600)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--artifacts", type=lambda path: Path(path).resolve())
    args, tests = parser.parse_known_args()
    native.BINARY = args.binary.resolve(strict=True)
    native.ARTIFACTS = args.artifacts
    if native.ARTIFACTS:
        native.ARTIFACTS.mkdir(parents=True, exist_ok=True)
    unittest.main(argv=[__file__, *(tests or [
        "AppDataArchive.test_success_cancel_and_deferred_restore",
        "AppDataArchive.test_invalid_archive_and_key_mismatch_show_copyable_result",
        "AppDataArchive.test_light_narrow_import_warning_keyboard_and_return_focus",
        "AppDataArchive.test_dark_archive_dialogs_return_focus_to_databases",
    ])], verbosity=2)
