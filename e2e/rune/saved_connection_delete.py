"""Verify the saved profile deletion flow in an isolated Navigator."""
import argparse
from contextlib import ExitStack
import json
from pathlib import Path
import sys
from types import SimpleNamespace
import unittest

import run as native
from offline import key
from redis_replay import add_redis_arguments, configure_redis
from scenarios import fixture, tap, visible
from tcp_sql import DisposableSql


DIALOG = "navigator-delete-saved-dialog"
CANCEL = "navigator-delete-saved-cancel"
CONFIRM = "navigator-delete-saved-confirm"
TARGET = "nav-conn-delete-target"
DECOY = "nav-conn-delete-decoy"
NAME = "Same saved PostgreSQL profile for focused deletion review and exact identity"


class SavedConnectionDelete(native.NativeJourneys):
    def setUp(self):
        super().setUp()
        self.profiles = [
            {"id": "delete-target", "name": NAME, "databaseType": "postgresql",
             "host": "127.0.0.1", "port": 5432, "group": "Delete Target Group"},
            {"id": "delete-decoy", "name": NAME, "databaseType": "postgresql",
             "host": "127.0.0.1", "port": 5544, "group": "Delete Decoy Group"},
        ]
        self.store.write_text(json.dumps({"connections": self.profiles}),
                              encoding="utf-8")
        self.snapshot = self.store.read_bytes()

    @staticmethod
    def open_delete():
        return [{"t": .7, "type": "secondary-click", "key": TARGET},
                tap(1.35, "navigator-connection-context-item0")]

    def test_light_narrow_cancel_and_delete_exact_profile(self):
        self.journey("light", "960x640")

    def test_dark_keyboard_cancel_and_delete_exact_profile(self):
        self.journey("dark", "1440x900")

    def test_mysql_and_mariadb_cancel_and_delete_exact_profiles(self):
        for database_type, port in (("mysql", 3306), ("mariadb", 3307)):
            name = f"Same saved {database_type} profile for focused deletion review"
            self.profiles = [
                {"id": "delete-target", "name": name, "databaseType": database_type,
                 "host": "127.0.0.1", "port": port, "database": "fixture",
                 "group": "Delete Target Group"},
                {"id": "delete-decoy", "name": name, "databaseType": database_type,
                 "host": "127.0.0.1", "port": port + 1, "database": "fixture",
                 "group": "Delete Decoy Group"},
            ]
            self.store.write_text(json.dumps({"connections": self.profiles}), encoding="utf-8")
            self.snapshot = self.store.read_bytes()
            self.journey("light", "960x640")

    def journey(self, theme, size):
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": theme}}), encoding="utf-8",
        )
        opened = self.open_delete()
        screenshot = self.artifacts / f"saved-delete-{theme}.png" if self.artifacts else None
        shown = self.replay(opened, until=2.7, size=size, theme=theme, snap=screenshot)
        self.expect_rendered(shown, text="Delete Connection", within=DIALOG)
        self.expect_rendered(shown, text="Cancel", within=CANCEL)
        self.expect_rendered(shown, text="Confirm", within=CONFIRM)
        rects = {node.get("key"): node["rect"] for node in shown["elements"] if not node.get("exiting")}
        x, y, width, height = rects[DIALOG]
        viewport_width, viewport_height = shown["viewport"]
        self.assertAlmostEqual(x + width / 2, viewport_width / 2, delta=2)
        self.assertAlmostEqual(y + height / 2, viewport_height / 2, delta=2)
        self.assertEqual(rects[CANCEL][3], 32)
        self.assertEqual(rects[CONFIRM][3], 32)
        self.assertLess(rects[CANCEL][0], rects[CONFIRM][0])
        self.assertEqual(self.store.read_bytes(), self.snapshot)
        if self.artifacts and theme == "dark":
            settings = self.root / "settings.json"
            settings.write_text('{"ui":{"language":"zh-CN","themeMode":"dark"}}', encoding="utf-8")
            paired = self.replay(opened, until=2.7, size=size, theme=theme,
                                 snap=self.artifacts / "saved-delete-dark-zh-CN.png")
            self.expect_rendered(paired, text="删除连接", within=DIALOG)
            settings.write_text('{"ui":{"language":"en","themeMode":"dark"}}', encoding="utf-8")

        dismiss = tap(2.95, CANCEL) if theme == "light" else key(2.95, "Escape")
        cancelled = self.replay([*opened, dismiss], until=3.7, size=size, theme=theme)
        self.assertFalse(visible(cancelled, key=DIALOG))
        self.assert_shell_focused(cancelled, TARGET)
        self.assertEqual(self.store.read_bytes(), self.snapshot)

        confirm = [tap(2.95, CONFIRM)] if theme == "light" else [
            {"t": 2.9, "focus_key": CONFIRM}, key(3.1, "Enter"),
        ]
        removed = self.replay([*opened, *confirm], until=4.3, size=size, theme=theme)
        self.assertFalse(visible(removed, key=DIALOG))
        self.assertFalse(visible(removed, key=TARGET))
        self.expect_rendered(removed, key=DECOY)
        self.assert_shell_focused(removed, "navigator-connections")
        self.assertEqual(json.loads(self.store.read_bytes())["connections"], self.profiles[1:])
        self.assertFalse(self.db.exists())

    def test_stale_review_refuses_to_delete_a_replaced_profile(self):
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        replacement = [{**self.profiles[0], "port": 5599}, self.profiles[1]]
        updated = json.dumps({"connections": replacement}).encode("utf-8")
        tree = self.replay([
            *self.open_delete(),
            {"t": 2.7, "type": "mark", "key": DIALOG, "name": "replace"},
            tap(3.1, CONFIRM),
        ], until=4.4, size="960x640",
            marker_callbacks={"replace": lambda: self.store.write_bytes(updated)})
        self.assertFalse(visible(tree, key=DIALOG))
        self.expect_rendered(tree, text="The saved connection confirmation is no longer current.",
                             within="desktop-adapter-banner")
        self.assert_shell_focused(tree, TARGET)
        self.expect_rendered(tree, key=DECOY)
        self.assertEqual(self.store.read_bytes(), updated)

    def test_connected_sqlite_is_closed_before_profile_removal(self):
        (self.root / "settings.json").write_text('{"ui":{"language":"en","themeMode":"dark"}}', encoding="utf-8")
        fixture(self.store, self.db)
        profile = {**json.loads(self.store.read_bytes())["connections"][0], "readOnly": True}
        self.profiles = [profile, {**profile, "id": "sqlite-delete-decoy"}]
        self.store.write_text(json.dumps({"connections": self.profiles}), encoding="utf-8")
        original = self.store.read_bytes()
        original_db = self.db.read_bytes()
        opened = [
            tap(.5, "conn-open-e2e-sqlite"),
            {"t": 3.8, "type": "secondary-click", "key": "nav-conn-e2e-sqlite"},
            tap(4.4, "navigator-connection-context-item2"),
        ]
        screenshot = self.artifacts / "connected-sqlite-delete.png" if self.artifacts else None
        shown = self.replay(opened, until=5.4, theme="dark", size="960x640", snap=screenshot)
        self.expect_rendered(shown, key=DIALOG)
        self.assertTrue(any("The current SQLite session will be closed first." in node.get("text", "")
                            for node in shown["elements"] if node.get("text")))
        self.assertEqual(self.store.read_bytes(), original)

        cancelled = self.replay([*opened, key(5.7, "Escape")], until=6.6, theme="dark", size="960x640")
        self.assertFalse(visible(cancelled, key=DIALOG))
        self.assert_shell_focused(cancelled, "nav-conn-e2e-sqlite")
        self.assertEqual(self.store.read_bytes(), original)

        confirmed = self.replay([*opened, tap(5.7, CONFIRM)], until=7.6, theme="dark", size="960x640")
        self.assertFalse(visible(confirmed, key=DIALOG))
        self.assertFalse(visible(confirmed, key="nav-conn-e2e-sqlite"))
        self.expect_rendered(confirmed, key="nav-conn-sqlite-delete-decoy")
        self.assertEqual(json.loads(self.store.read_bytes())["connections"], self.profiles[1:])
        self.assertEqual(self.db.read_bytes(), original_db)

    def test_connected_postgres_delete_closes_only_the_target(self):
        postgres = DisposableSql("postgresql", self.postgres)
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        profiles = [
            {**row, "username": postgres.user, "database": postgres.database,
             "port": postgres.port, "password": postgres.password}
            for row in self.profiles
        ]
        self.write_tcp_profiles(profiles)
        original = self.store.read_bytes()
        saved = json.loads(original)["connections"]
        recent_target = "nav-conn-recent-delete-target"
        opened = [
            tap(.5, "conn-open-delete-target"),
            {"t": 3.8, "type": "secondary-click", "key": recent_target},
            tap(4.4, "navigator-connection-context-item2"),
        ]
        query = """
            SELECT count(*) FROM pg_stat_activity
            WHERE datname = current_database() AND pid <> pg_backend_pid()
        """

        def remains_live():
            self.assertGreater(int(postgres.query(query)), 0)

        def retired():
            self.assertEqual(int(postgres.query(query)), 0)

        reviewed = self.replay(opened, until=5.4, size="960x640", theme="light")
        self.expect_rendered(reviewed, key=DIALOG)
        self.assertTrue(any("The current database session will be closed first." in node.get("text", "")
                            for node in reviewed["elements"] if node.get("text")))
        self.assertTrue(self.store.read_bytes() == original)

        cancelled = self.replay([
            *opened, key(5.7, "Escape"), {"t": 6.4, "type": "mark", "name": "live"},
        ], until=7.1, size="960x640", theme="light", marker_callbacks={"live": remains_live})
        self.assertFalse(visible(cancelled, key=DIALOG))
        self.assert_shell_focused(cancelled, recent_target)
        self.assertTrue(self.store.read_bytes() == original)

        removed = self.replay([
            *opened, {"t": 5.5, "type": "mark", "name": "before"},
            tap(5.8, CONFIRM), {"t": 7.5, "type": "mark", "name": "retired"},
        ], until=8.1, size="960x640", theme="light",
            marker_callbacks={"before": remains_live, "retired": retired})
        self.assertFalse(visible(removed, key=DIALOG))
        self.assertFalse(visible(removed, key=TARGET))
        self.expect_rendered(removed, key=DECOY)
        self.assertTrue(json.loads(self.store.read_bytes())["connections"] == saved[1:])

    def test_delete_another_profile_keeps_the_active_postgres_session(self):
        postgres = DisposableSql("postgresql", self.postgres)
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        self.write_tcp_profiles([
            {**row, "username": postgres.user, "database": postgres.database,
             "port": postgres.port, "password": postgres.password}
            for row in self.profiles
        ])
        original = json.loads(self.store.read_bytes())["connections"]
        query = """
            SELECT array_agg(pid ORDER BY pid)::text FROM pg_stat_activity
            WHERE datname = current_database() AND pid <> pg_backend_pid()
        """
        observed = []

        def observe():
            sessions = postgres.query(query)
            self.assertTrue(sessions)
            observed.append(sessions)

        removed = self.replay([
            tap(.5, "conn-open-delete-target"),
            {"t": 3.5, "type": "mark", "name": "before"},
            {"t": 3.8, "type": "wheel", "key": "navigator-connections", "dy": -900},
            {"t": 4.4, "type": "secondary-click", "key": DECOY},
            tap(5.0, "navigator-connection-context-item0"), tap(6.2, CONFIRM),
            {"t": 7.6, "type": "mark", "name": "after"},
        ], until=8.3, size="1440x900", theme="dark",
            marker_callbacks={"before": observe, "after": observe})
        self.assertFalse(visible(removed, key=DIALOG))
        self.assertFalse(visible(removed, key=DECOY))
        self.assertEqual(observed[0], observed[1])
        self.assertTrue(json.loads(self.store.read_bytes())["connections"] == original[:1])

    def test_connected_redis_delete_closes_clients_and_preserves_keys(self):
        sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "crates/drivers/redis/e2e"))
        from rune_tools_common import Lab

        stack = ExitStack()
        self.addCleanup(stack.close)
        server, cli = self.redis
        lab = Lab(SimpleNamespace(server=server, cli=cli), stack, self.root)
        port = lab.port()
        lab.start(port)
        self.assertEqual(lab.cli(port, "SET", "saved-delete-probe", "preserved"), "OK")

        # Exercise default persistent Recent Keys alongside connected delete.
        data = Path(self.env["XDG_DATA_HOME"]).resolve()
        profile_dir = data / "datazen-native"
        profile_dir.mkdir(parents=True, mode=0o700)
        self.env["XDG_DATA_HOME"] = str(data)
        del self.env["DATAZEN_NATIVE_CONNECTIONS"]
        self.store = profile_dir / "connections.json"
        profiles = [
            {**profile, "name": "Same saved Redis profile", "databaseType": "redis",
             "database": "0", "port": port}
            for profile in self.profiles
        ]
        self.store.write_text(json.dumps({"connections": profiles}), encoding="utf-8")
        (profile_dir / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")

        def app_clients():
            return sorted(line.split()[0] for line in lab.cli(port, "CLIENT", "LIST").splitlines()
                          if "cmd=client|list" not in line)

        existing = []
        def before():
            existing[:] = app_clients()
            self.assertTrue(existing)

        def still_connected():
            self.assertEqual(app_clients(), existing)

        def disconnected():
            self.assertEqual(app_clients(), [])

        recent_target = "nav-conn-recent-delete-target"
        opened = [
            tap(.5, "conn-open-delete-target"),
            {"t": 3.3, "type": "secondary-click", "key": recent_target},
            tap(4.0, "navigator-connection-context-item0"),
        ]
        reviewed = self.replay(opened, until=5.1, theme="light")
        self.expect_rendered(reviewed, key=DIALOG)
        original = self.store.read_bytes()
        self.assertIn("_nativeRedisRecentV1", json.loads(original)["connections"][0])
        cancelled = self.replay([
            *opened, {"t": 5.2, "type": "mark", "name": "before"}, key(5.6, "Escape"),
            {"t": 6.4, "type": "mark", "name": "after"},
        ], until=7, theme="dark", marker_callbacks={"before": before, "after": still_connected})
        self.assertFalse(visible(cancelled, key=DIALOG))
        self.assert_shell_focused(cancelled, recent_target)
        self.assertEqual(self.store.read_bytes(), original)

        replacement = json.loads(original)
        replacement["connections"][0]["database"] = "1"
        updated = json.dumps(replacement).encode()
        stale = self.replay([
            *opened, {"t": 5.2, "type": "mark", "name": "before"},
            {"t": 5.4, "type": "mark", "key": DIALOG, "name": "replace"},
            tap(5.8, CONFIRM), {"t": 6.6, "type": "mark", "name": "after"},
        ], until=7.1, theme="light", marker_callbacks={
            "before": before, "replace": lambda: self.store.write_bytes(updated), "after": still_connected,
        })
        self.assertFalse(visible(stale, key=DIALOG))
        self.expect_rendered(stale, key=TARGET)
        self.expect_rendered(stale, key=DECOY)
        self.assertEqual(self.store.read_bytes(), updated)
        self.store.write_bytes(original)

        removed = self.replay([
            *opened, {"t": 5.2, "type": "mark", "name": "before"}, tap(5.6, CONFIRM),
            {"t": 7.2, "type": "mark", "name": "after"},
        ], until=8, theme="light", marker_callbacks={"before": before, "after": disconnected})
        self.assertFalse(visible(removed, key=DIALOG))
        self.assertFalse(visible(removed, key=TARGET))
        self.expect_rendered(removed, key=DECOY)
        self.assertEqual(json.loads(self.store.read_bytes())["connections"], profiles[1:])
        self.assertEqual(lab.cli(port, "GET", "saved-delete-probe"), "preserved")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--postgres-config", type=Path)
    parser.add_argument("--artifacts", type=lambda path: Path(path).resolve())
    add_redis_arguments(parser)
    args, tests = parser.parse_known_args()
    native.BINARY = args.binary.resolve(strict=True)
    native.ARTIFACTS = args.artifacts
    if native.ARTIFACTS:
        native.ARTIFACTS.mkdir(parents=True, exist_ok=True)
    SavedConnectionDelete.postgres = args.postgres_config
    SavedConnectionDelete.redis = configure_redis(parser, args)
    defaults = [
        "SavedConnectionDelete.test_light_narrow_cancel_and_delete_exact_profile",
        "SavedConnectionDelete.test_dark_keyboard_cancel_and_delete_exact_profile",
        "SavedConnectionDelete.test_stale_review_refuses_to_delete_a_replaced_profile",
        "SavedConnectionDelete.test_connected_sqlite_is_closed_before_profile_removal",
    ]
    if args.postgres_config:
        defaults.extend([
            "SavedConnectionDelete.test_connected_postgres_delete_closes_only_the_target",
            "SavedConnectionDelete.test_delete_another_profile_keeps_the_active_postgres_session",
        ])
    if SavedConnectionDelete.redis:
        defaults.append("SavedConnectionDelete.test_connected_redis_delete_closes_clients_and_preserves_keys")
    unittest.main(argv=[__file__, *(tests or defaults)], verbosity=2)
