"""Edit a saved profile through the Native Navigator using an isolated store."""
import argparse
import json
from pathlib import Path
import unittest

import run as native
from offline import fill, key
from scenarios import fixture, tap, visible
from tcp_sql import DisposableSql


class ConnectionEditor(native.NativeJourneys):
    def test_saved_connection_editor_light(self):
        self.edit_journey("light", "960x640")

    def test_saved_connection_editor_dark(self):
        self.edit_journey("dark", "1440x900")

    def test_saved_editor_dark_zh_parity_fixture(self):
        profile = {
            "id": "r05-dark-editor-parity", "name": "R05 dark edited profile",
            "databaseType": "postgresql", "host": "127.0.0.1", "port": 5432,
            "database": "r05_isolated", "username": "fixture_user", "sslMode": "require",
            "readOnly": True, "group": "R05 Dark Fixture", "colorTag": "#3b82f6",
            "options": {"retainedFixtureOption": True},
        }
        settings = {"ui": {"language": "zh-CN", "themeMode": "dark"}}
        (self.root / "settings.json").write_text(json.dumps(settings), encoding="utf-8")
        self.store.write_text(json.dumps({"connections": [profile], "groups": ["R05 Dark Fixture"]}),
                              encoding="utf-8")
        original = self.store.read_bytes()
        screenshot = self.artifacts / "saved-editor-dark-zh-1440x900.png" if self.artifacts else None
        shown = self.replay(
            self.open_editor("nav-conn-r05-dark-editor-parity"), until=3.1,
            size="1440x900", theme="dark", snap=screenshot,
        )
        self.expect_rendered(shown, text="编辑连接", within="connection-dialog")
        self.expect_rendered(shown, key="connection-ssl-mode-field-trigger", within="connection-dialog")
        self.expect_rendered(shown, key="connection-read-only", within="connection-dialog")
        self.assertEqual(self.store.read_bytes(), original)

    def test_tcp_edit_keeps_the_saved_password(self):
        self.write_tcp_profiles([{
            "id": "isolated-tcp", "name": "Isolated PostgreSQL",
            "databaseType": "postgresql", "host": "127.0.0.1", "port": 5432,
            "username": "isolated_user", "database": "postgres",
            "password": "synthetic-connection-editor-fixture",
        }])
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        original = self.store.read_bytes()
        before = json.loads(original)["connections"][0]
        row = "nav-conn-isolated-tcp"
        opened = self.open_editor(row)
        new_address = [*opened, *fill(2.8, "connection-port-input", "5544")]

        refused = self.replay([*new_address, tap(4.3, "connection-save")],
                              until=5.1, size="960x640")
        self.expect_rendered(
            refused,
            text="The connection target or access scope changed. Re-enter credentials for the new target; saved credentials were not reused.",
            within="connection-form-error",
        )
        self.assertTrue(self.store.read_bytes() == original)

        saved = self.replay([
            *opened, *fill(2.8, "connection-name-input", "Renamed PostgreSQL fixture"),
            tap(4.3, "connection-save"),
        ], until=5.1, size="960x640")
        self.assertFalse(visible(saved, key="connection-dialog"))
        self.assert_shell_focused(saved, row)
        after = json.loads(self.store.read_bytes())["connections"]
        self.assertTrue(after == [{**before, "name": "Renamed PostgreSQL fixture"}],
                        "A same-target name edit must preserve the rest of the profile")

        updated = self.replay([
            *new_address, tap(4.3, "connection-password-input"),
            {"t": 4.6, "type": "paste", "text": "synthetic-replacement-password"},
            tap(5.1, "connection-save"),
        ], until=5.9, size="960x640")
        self.assertFalse(visible(updated, key="connection-dialog"))
        saved_config = json.loads(self.store.read_bytes())["connections"][0]
        self.assertEqual(saved_config["port"], 5544)
        self.assertTrue(saved_config["password"] != before["password"]
                        and saved_config["password"] != "synthetic-replacement-password")

    def test_clear_saved_credentials_requires_saving_the_edit(self):
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        secret = "fixture-password-to-clear"
        self.write_tcp_profiles([{
            "id": "clear-credentials", "name": "Clear password fixture",
            "databaseType": "postgresql", "host": "::1", "port": 5432,
            "username": "isolated_user", "database": "postgres", "password": secret,
            "options": {"retainedFixture": True},
        }])
        original = self.store.read_bytes()
        opened = self.open_editor("nav-conn-clear-credentials")
        control = "connection-clear-stored-credentials"
        size = "1440x900"

        shown = self.replay(opened, until=2.7, size=size, theme="light")
        self.expect_rendered(shown, key="connection-port-input", within="connection-dialog")
        self.expect_rendered(shown, key=control, within="connection-dialog")
        self.assertFalse(secret in json.dumps(shown))

        action = [*opened, tap(2.9, control)]
        dismissed = self.replay([*action, tap(3.7, "dialog-cancel")],
                                until=4.5, size=size, theme="light")
        self.assertFalse(visible(dismissed, key="connection-dialog"))
        self.assertTrue(self.store.read_bytes() == original)

        invalid = self.replay([
            *opened, *fill(2.9, "connection-port-input", "65536"), tap(4.3, "connection-save"),
        ], until=5.1, size=size, theme="light")
        self.expect_rendered(invalid, text="the port must be between 1 and 65535",
                             within="connection-form-error")
        self.assertTrue(self.store.read_bytes() == original)

        saved = self.replay([*action, tap(3.7, "connection-save")], until=4.5,
                            size=size, theme="dark")
        self.assertFalse(visible(saved, key="connection-dialog"))
        before = json.loads(original)["connections"][0]
        after = json.loads(self.store.read_bytes())["connections"][0]
        self.assertIsNone(after.pop("password", None))
        self.assertNotIn("passwordFormat", after)
        before.pop("password")
        before.pop("passwordFormat")
        self.assertEqual(after, before)

    def test_saved_driver_switch_resets_fields_and_guards_credentials(self):
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        self.write_tcp_profiles([{
            "id": "switch-driver", "name": "Switch driver fixture", "databaseType": "postgresql",
            "host": "127.0.0.2", "port": 5544, "database": "old_database", "username": "old_user",
            "schema": "old_schema", "options": {"fixtureDriverSetting": True},
            "password": "isolated-synthetic-driver-switch-password",
        }])
        original = self.store.read_bytes()
        row = "nav-conn-switch-driver"
        opened = self.open_editor(row)
        to_mysql = [*opened, tap(2.8, "connection-engine-option-mysql")]
        size = "1440x900"
        switched = self.replay(to_mysql, until=3.5, size=size, theme="light")
        for text, field in (
            ("Switch driver fixture", "connection-name-input"),
            ("127.0.0.1", "connection-address-input"),
            ("3306", "connection-port-input"),
            ("root", "connection-username-input"),
        ):
            self.expect_rendered(switched, text=text, within=field)
        self.assertFalse(visible(switched, text="old_user"))
        self.assertTrue(self.store.read_bytes() == original)

        cancelled = self.replay([*to_mysql, tap(4.0, "dialog-cancel")],
                                until=4.8, size=size, theme="light")
        self.assertFalse(visible(cancelled, key="connection-dialog"))
        self.assert_shell_focused(cancelled, row)
        self.assertTrue(self.store.read_bytes() == original)

        to_sqlite = [*opened, tap(2.8, "connection-engine-option-sqlite")]
        switch_draft = [
            *to_sqlite, tap(3.5, "connection-database-input"),
            {"t": 3.8, "type": "paste", "text": str(self.db)},
        ]
        refused = self.replay([*switch_draft, tap(4.8, "connection-save")],
                              until=5.6, size=size, theme="dark")
        self.expect_rendered(
            refused,
            text="The connection target or access scope changed. Re-enter credentials for the new target; saved credentials were not reused.",
            within="connection-form-error",
        )
        self.assertTrue(self.store.read_bytes() == original)

        saved = self.replay([
            *switch_draft, tap(4.8, "connection-clear-stored-credentials"), tap(5.4, "connection-save"),
        ], until=6.2, size=size, theme="dark")
        self.assertFalse(visible(saved, key="connection-dialog"))
        self.assert_shell_focused(saved, row)
        rows = json.loads(self.store.read_bytes())["connections"]
        self.assertEqual(len(rows), 1)
        result = rows[0]
        self.assertEqual((result["id"], result["name"], result["databaseType"], result["database"]),
                         ("switch-driver", "Switch driver fixture", "sqlite", str(self.db)))
        self.assertTrue(all(result.get(field) is None for field in
                            ("host", "port", "username", "password", "schema", "options")))
        self.assertNotIn("passwordFormat", result)
        self.assertFalse(self.db.exists(), "saving the editor must not create the database")

    def test_saved_advanced_options_cancel_save_and_reopen(self):
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        profile = {
            "id": "advanced-pg", "name": "Advanced PostgreSQL fixture", "databaseType": "postgresql",
            "host": "127.0.0.1", "port": 5432, "database": "postgres", "username": "fixture",
            "sslMode": "disable", "readOnly": False, "colorTag": "#3b82f6",
            "options": {"opaqueFixtureValue": "preserve"},
        }
        self.store.write_text(json.dumps({"connections": [profile], "groups": ["Sandbox"]}),
                              encoding="utf-8")
        original = self.store.read_bytes()
        row = "nav-conn-advanced-pg"
        opened = self.open_editor(row)
        size = "1440x900"
        draft = [
            *opened, tap(3.0, "connection-ssl-mode-field-trigger"), tap(3.65, "option2"),
            tap(4.2, "connection-read-only"),
            {"t": 4.5, "type": "wheel", "key": "connection-dialog-body", "dy": -226},
            tap(4.8, "connection-color-0"),
            tap(5.4, "connection-group-field-trigger"), tap(6.0, "option1"),
        ]
        cancelled = self.replay([*draft, tap(6.7, "dialog-cancel")], until=7.5,
                                size=size, theme="light")
        self.assertFalse(visible(cancelled, key="connection-dialog"))
        self.assert_shell_focused(cancelled, row)
        self.assertEqual(self.store.read_bytes(), original)

        committed = self.replay([*draft, tap(6.7, "connection-save")], until=7.5,
                                size=size, theme="dark")
        self.assertFalse(visible(committed, key="connection-dialog"))
        expected = {**profile, "sslMode": "require", "readOnly": True,
                    "colorTag": "#ef4444", "group": "Sandbox"}
        self.assertEqual(json.loads(self.store.read_bytes())["connections"], [expected])

        screenshot = self.artifacts / "saved-advanced-reopened.png" if self.artifacts else None
        reopened = self.replay([
            *opened, {"t": 2.6, "type": "wheel", "key": "connection-dialog-body", "dy": -226},
        ], until=3.4, size=size, theme="dark", snap=screenshot)
        self.expect_rendered(reopened, text="Sandbox", within="connection-group-field-trigger")
        self.assertTrue(any(node.get("text", "").startswith("Require —")
                            for node in reopened["elements"] if node.get("text")))

    def test_saved_postgres_probe_preserves_profile(self):
        self.assertIsNotNone(self.postgres)
        postgres = DisposableSql("postgresql", self.postgres)
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        self.write_tcp_profiles([{
            "id": "saved-pg-probe", "name": "Saved PostgreSQL probe",
            "databaseType": "postgresql", "host": "127.0.0.1", "port": postgres.port,
            "username": postgres.user, "database": postgres.database,
            "password": postgres.password,
        }])
        original = self.store.read_bytes()
        opened = self.open_editor("nav-conn-saved-pg-probe")
        wrong_password = "deliberately-wrong-fixture-password"

        for theme, size in (("light", "960x640"), ("dark", "1440x900")):
            with self.subTest(theme=theme):
                authenticated = self.replay(
                    [*opened, tap(3.1, "connection-test")], until=6.4, size=size, theme=theme,
                )
                self.expect_rendered(authenticated, text="Connection test succeeded.",
                                     within="connection-probe-status")
                self.assertFalse(postgres.password in json.dumps(authenticated))
                self.assertTrue(self.store.read_bytes() == original)

                changed = self.replay([
                    *opened, *fill(2.8, "connection-username-input", "different_fixture_principal"),
                    tap(4.1, "connection-test"),
                ], until=5.4, size=size, theme=theme)
                self.expect_rendered(changed,
                                     text="The connection target or access scope changed. Re-enter credentials for the new target.",
                                     within="connection-probe-status")
                self.assertTrue(self.store.read_bytes() == original)

                denied = self.replay([
                    *opened, tap(2.8, "connection-password-input"),
                    {"t": 3.3, "type": "paste", "text": wrong_password},
                    tap(4.1, "connection-test"),
                ], until=7.3, size=size, theme=theme)
                self.expect_rendered(denied, text="Authentication failed. Check the username and password.",
                                     within="connection-probe-status")
                self.assertFalse(wrong_password in json.dumps(denied))
                self.assertTrue(self.store.read_bytes() == original)

    def test_saving_live_postgres_edit_retires_physical_session(self):
        self.assertIsNotNone(self.postgres)
        postgres = DisposableSql("postgresql", self.postgres)
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        self.write_tcp_profiles([{
            "id": "retire-edit", "name": "Retire PostgreSQL fixture", "databaseType": "postgresql",
            "host": "127.0.0.1", "port": postgres.port, "username": postgres.user,
            "database": postgres.database, "password": postgres.password, "readOnly": False,
        }])
        connection_count = """
            SELECT count(*) FROM pg_stat_activity
            WHERE datname = current_database() AND pid <> pg_backend_pid()
        """

        def before():
            self.assertGreater(int(postgres.query(connection_count)), 0)

        def after():
            self.assertEqual(int(postgres.query(connection_count)), 0)
            records = json.loads(self.store.read_bytes())["connections"]
            self.assertTrue(records[0]["readOnly"])

        menu = self.open_editor("nav-conn-retire-edit", delay=4.0)
        closed = self.replay([
            tap(.5, "conn-open-retire-edit"),
            {"t": 4.25, "type": "mark", "name": "before"},
            *menu, tap(6.7, "connection-read-only"), tap(7.3, "connection-password-input"),
            {"t": 7.8, "type": "paste", "text": postgres.password},
            tap(8.5, "connection-save"),
            {"t": 10.4, "type": "mark", "name": "after"},
        ], until=11.1, theme="dark", size="1440x900", marker_callbacks={"before": before, "after": after})
        self.assertFalse(visible(closed, key="connection-dialog"))
        self.assertFalse(postgres.password in json.dumps(closed))

    @staticmethod
    def open_editor(row, delay=0):
        return [
            {"t": delay + .7, "type": "secondary-click", "key": row},
            tap(delay + 1.2, "navigator-connection-submenu"),
            tap(delay + 1.9, "navigator-edit-connection"),
        ]

    def edit_journey(self, theme, size):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": theme}}), encoding="utf-8",
        )
        profiles = json.loads(self.store.read_bytes())["connections"]
        profile = profiles[0]
        profiles.append({**profile, "id": "same-name-decoy"})
        self.store.write_text(json.dumps({"connections": profiles}), encoding="utf-8")
        original = self.store.read_bytes()
        row = "nav-conn-e2e-sqlite"
        dialog = "connection-dialog"
        opened = self.open_editor(row)
        screenshot = self.artifacts / f"saved-connection-edit-{theme}.png" if self.artifacts else None
        shown = self.replay(opened, until=2.7, size=size, theme=theme, snap=screenshot)
        self.expect_rendered(shown, text="Edit Connection", within=dialog)
        self.expect_rendered(shown, key="connection-database-input", within=dialog)
        elements = {element.get("key"): element for element in shown["elements"]
                    if not element.get("exiting")}
        x, y, width, height = elements[dialog]["rect"]
        viewport_w, viewport_h = shown["viewport"]
        self.assertAlmostEqual(x + width / 2, viewport_w / 2, delta=2)
        self.assertAlmostEqual(y + height / 2, viewport_h / 2, delta=2)
        self.assertAlmostEqual(height, min(680, viewport_h * 0.85), delta=2)
        self.assertLess(elements["dialog-cancel"]["rect"][0], elements["connection-save"]["rect"][0])
        self.assertEqual(self.store.read_bytes(), original)

        draft = [*opened, *fill(2.8, "connection-name-input", "Updated fixture")]
        closed = self.replay([*draft, key(4.3, "Escape")], until=5.0, size=size, theme=theme)
        self.assertFalse(visible(closed, key=dialog))
        self.assert_shell_focused(closed, row)
        self.assertEqual(self.store.read_bytes(), original)

        invalid = self.replay([
            *opened, *fill(2.8, "connection-name-input", " "), tap(4.3, "connection-save"),
        ], until=5.0, size=size, theme=theme)
        self.expect_rendered(invalid, text="Enter a valid connection name.", within="connection-form-error")
        self.assertEqual(self.store.read_bytes(), original)

        saved = self.replay([*draft, tap(4.3, "connection-save")], until=5.0, size=size, theme=theme)
        self.assertFalse(visible(saved, key=dialog))
        self.assert_shell_focused(saved, row)
        persisted = json.loads(self.store.read_bytes())["connections"]
        self.assertEqual(persisted, [{**profile, "name": "Updated fixture"}, profiles[1]])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--postgres-config", type=Path)
    parser.add_argument("--artifacts", type=lambda path: Path(path).resolve())
    args, tests = parser.parse_known_args()
    native.BINARY = args.binary.resolve(strict=True)
    native.ARTIFACTS = args.artifacts
    if native.ARTIFACTS:
        native.ARTIFACTS.mkdir(parents=True, exist_ok=True)
    ConnectionEditor.postgres = args.postgres_config
    defaults = [
        "ConnectionEditor.test_saved_connection_editor_light",
        "ConnectionEditor.test_saved_connection_editor_dark",
        "ConnectionEditor.test_tcp_edit_keeps_the_saved_password",
        "ConnectionEditor.test_clear_saved_credentials_requires_saving_the_edit",
        "ConnectionEditor.test_saved_driver_switch_resets_fields_and_guards_credentials",
        "ConnectionEditor.test_saved_advanced_options_cancel_save_and_reopen",
    ]
    if args.postgres_config:
        defaults.extend([
            "ConnectionEditor.test_saved_postgres_probe_preserves_profile",
            "ConnectionEditor.test_saving_live_postgres_edit_retires_physical_session",
        ])
    unittest.main(argv=[__file__, *(tests or defaults)], verbosity=2)
