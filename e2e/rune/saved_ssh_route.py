"""Open and query a disposable PostgreSQL instance through an isolated SSH bastion."""
import argparse
import getpass
import json
import secrets
import subprocess
from pathlib import Path
import unittest

import run as native
from offline import key
from saved_ssh_editor import paste
from saved_ssh_probe import loopback_bastion
from scenarios import query_steps, tap, visible
from tcp_sql import DisposableSql


class SavedSshRoute(native.NativeJourneys):
    def test_forwarded_saved_sql_catalog_query_and_rejection(self):
        database = DisposableSql("postgresql", self.postgres)
        fixture = self.root / "ssh-route"
        fixture.mkdir()
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        query = "SELECT marker FROM rune_e2e_fixture;"
        with loopback_bastion(fixture, forward_port=database.port) as port:
            ssh = {"enabled": True, "host": "127.0.0.1", "port": port,
                   "username": getpass.getuser(), "authMethod": "private_key"}
            catalog = self.root / "tunnels.json"
            catalog.write_text(json.dumps([
                {"id": id, "name": id, "kind": "ssh",
                 "ssh": dict(ssh, privateKeyPath=str(fixture / identity))}
                for id, identity in [("allowed", "authorized-client"), ("denied", "rejected-client")]
            ]))
            self.write_tcp_profiles([
                {"id": id, "name": f"SSH fixture {id}", "databaseType": "postgresql",
                 "host": "127.0.0.1", "port": database.port, "database": database.database,
                 "username": database.user, "password": database.password, "tunnelId": id}
                for id in ["allowed", "denied"]
            ])
            original = self.store.read_bytes()
            actions = query_steps(query, "allowed")
            actions[-2] = {"t": 5, "type": "paste", "text": query}
            result = self.replay(actions, until=11.5, theme="light")
            self.expect_rendered(result, key="tree-table-rune_e2e_fixture")
            self.expect_rendered(result, text=database.query(query), within="result-workspace")
            ssh_log = fixture / "sshd.log"
            initial_forwarded = ssh_log.read_text().count("target 127.0.0.1 port")
            self.assertGreaterEqual(initial_forwarded, 2, "Expected separate catalog and query channels")

            denied = self.replay([tap(.5, "conn-open-denied")], until=5, theme="dark")
            self.assertFalse(visible(denied, key="tree-table-rune_e2e_fixture"))
            self.expect_rendered(denied, text="The SSH tunnel could not be opened.")
            self.assertEqual(ssh_log.read_text().count("target 127.0.0.1 port"), initial_forwarded)
            self.assertEqual(self.store.read_bytes(), original)

    def test_save_preset_from_new_connection_with_cancel_and_failed_write(self):
        catalog = self.root / "tunnels.json"
        (self.root / "settings.json").write_text('{"ui":{"language":"zh-CN"}}', encoding="utf-8")
        self.store.write_text('{"connections":[]}', encoding="utf-8")
        original = self.store.read_bytes()
        actions = [
            tap(.5, "connections-create-first"),
            *paste(1.3, "connection-name-input", "Native SSH preset profile"),
            {"t": 2.2, "type": "wheel", "key": "connection-dialog-body", "dy": -620},
            tap(2.8, "new-conn-ssh-tunnel-checkbox"),
            *paste(3.5, "new-conn-ssh-host", "127.0.0.1"),
            {"t": 4.15, "type": "wheel", "key": "connection-dialog-body", "dy": -350},
            *paste(4.65, "new-conn-ssh-username", "ssh-fixture"),
            {"t": 5.3, "type": "wheel", "key": "connection-dialog-body", "dy": -570},
            tap(5.9, "new-conn-ssh-auth-agent"),
            {"t": 6.6, "type": "wheel", "key": "connection-dialog-body", "dy": -570},
            tap(7.2, "connection-tunnel-save-as"),
        ]
        def shot(name):
            return self.artifacts / f"native-ssh-preset-{name}.png" if self.artifacts else None

        reviewed = self.replay(actions, until=8, size="960x640", theme="light",
                               snap=shot("light-960"))
        self.expect_rendered(reviewed, key="save-tunnel-dialog")
        x, y, width, height = self._settled_rect(reviewed, "save-tunnel-dialog")
        vw, vh = reviewed["viewport"]
        self.assertAlmostEqual(x + width / 2, vw / 2, delta=2)
        self.assertAlmostEqual(y + height / 2, vh / 2, delta=2)
        self.assertLess(self._settled_rect(reviewed, "save-tunnel-name")[1],
                        self._settled_rect(reviewed, "save-tunnel-cancel")[1])
        self.assertLess(self._settled_rect(reviewed, "save-tunnel-cancel")[0],
                        self._settled_rect(reviewed, "save-tunnel-confirm")[0])
        self.assertFalse(catalog.exists())
        self.assertEqual(self._settled_rect(reviewed, "save-tunnel-name")[3], 40)
        self.assertEqual(self._settled_rect(reviewed, "save-tunnel-confirm")[3], 36)
        if self.artifacts:
            self.replay(actions, until=8, theme="dark", snap=shot("dark-1440"))

        named = [*actions, *paste(8.3, "save-tunnel-name", "Isolated SSH preset")]
        cancelled = self.replay([*named, key(9.2, "Escape")], until=10,
                                size="960x640", theme="light")
        self.assertFalse(visible(cancelled, key="save-tunnel-dialog"))
        self.expect_rendered(cancelled, key="connection-dialog")
        self.assert_shell_focused(cancelled, "connection-tunnel-save-as")
        self.assertFalse(catalog.exists())
        self.assertEqual(self.store.read_bytes(), original)

        catalog.write_bytes(b"invalid catalog")
        failed = self.replay([*named, tap(9.3, "save-tunnel-confirm")], until=10.2, theme="dark",
                             snap=shot("dark-1440-error"))
        self.expect_rendered(failed, key="save-tunnel-error", within="save-tunnel-dialog")
        self.assertEqual(catalog.read_bytes(), b"invalid catalog")
        self.assertEqual(self.store.read_bytes(), original)
        catalog.unlink()

        saved = self.replay([*named, key(9.4, "Enter"), tap(10.8, "connection-save")],
                            until=12, theme="dark")
        self.assertFalse(visible(saved, key="save-tunnel-dialog"))
        self.assertFalse(visible(saved, key="connection-dialog"))
        [preset] = json.loads(catalog.read_bytes())
        [profile] = json.loads(self.store.read_bytes())["connections"]
        self.assertEqual(preset["name"], "Isolated SSH preset")
        self.assertEqual(preset["ssh"]["authMethod"], "agent")
        self.assertEqual(profile["tunnelId"], preset["id"])
        self.assertEqual(profile["tunnelKind"], "ssh")

    def test_inline_ssh_probe_save_and_query_with_encrypted_identity(self):
        database = DisposableSql("postgresql", self.postgres)
        fixture = self.root / "inline-ssh"
        fixture.mkdir()
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        self.store.write_text('{"connections":[]}', encoding="utf-8")
        passphrase = secrets.token_urlsafe(20)
        with loopback_bastion(fixture, forward_port=database.port) as port:
            identity = fixture / "authorized-client"
            changed = subprocess.run(
                ["ssh-keygen", "-q", "-p", "-P", "", "-N", passphrase, "-f", str(identity)],
                capture_output=True, timeout=8,
            )
            self.assertEqual(changed.returncode, 0, "Could not seal the disposable SSH key")
            actions = [
                tap(.5, "connections-create-first"), *paste(1.3, "connection-name-input", "Inline SSH"),
                *paste(2.2, "connection-address-input", "127.0.0.1"),
                *paste(2.65, "connection-port-input", str(database.port)),
                *paste(3.1, "connection-database-input", database.database),
                *paste(4.0, "connection-username-input", database.user),
                *paste(4.9, "connection-password-input", database.password),
                {"t": 5.8, "type": "wheel", "key": "connection-dialog-body", "dy": -520},
                tap(6.4, "new-conn-ssh-tunnel-checkbox"),
                {"t": 6.8, "type": "wheel", "key": "connection-dialog-body", "dy": -530},
                *paste(7.4, "new-conn-ssh-host", "127.0.0.1"),
                *paste(8.2, "new-conn-ssh-port", str(port)),
                *paste(9.0, "new-conn-ssh-username", getpass.getuser()),
                tap(9.9, "new-conn-ssh-auth-private_key"),
                {"t": 10.4, "type": "wheel", "key": "connection-dialog-body", "dy": -520},
                *paste(11.0, "new-conn-ssh-key-path-input", str(identity)),
                *paste(11.9, "new-conn-ssh-passphrase", passphrase),
            ]
            tested = self.replay([*actions, tap(12.9, "connection-test")], until=16.3, size="960x640")
            self.expect_rendered(tested, text="Connection test succeeded.", within="connection-probe-status")
            panel = self._settled_rect(tested, "new-conn-ssh-fields-panel")
            host = self._settled_rect(tested, "new-conn-ssh-host")
            key_path = self._settled_rect(tested, "new-conn-ssh-key-path")
            key_input = self._settled_rect(tested, "new-conn-ssh-key-path-input")
            browse = self._settled_rect(tested, "new-conn-ssh-key-path-browse")
            self.assertAlmostEqual(key_path[0], panel[0] + 12, delta=0.5)
            self.assertAlmostEqual(key_path[0], host[0], delta=0.5)
            self.assertAlmostEqual(key_path[0] + key_path[2], panel[0] + panel[2] - 12, delta=0.5)
            self.assertEqual(key_input[3], 40)
            self.assertEqual(tuple(browse[2:]), (36, 36))
            self.assertAlmostEqual(browse[0] - key_input[0] - key_input[2], 4, delta=0.5)
            self.assertEqual(json.loads(self.store.read_bytes())["connections"], [])

            self.replay([*actions, tap(12.9, "connection-save")], until=14.2, theme="dark")
            raw = self.store.read_bytes()
            [profile] = json.loads(raw)["connections"]
            self.assertEqual((profile["host"], profile["port"]), ("127.0.0.1", database.port))
            self.assertFalse(profile.get("tunnelId"))
            self.assertEqual(profile["tunnelKind"], "ssh")
            self.assertEqual(profile["nativeInlineTunnelSecretFormat"], "aes-256-gcm-v1")
            self.assertNotIn(passphrase.encode(), raw)
            self.assertFalse((self.root / "tunnels.json").exists())
            query = "SELECT marker FROM rune_e2e_fixture;"
            actions = query_steps(query, profile["id"])
            actions[-2] = {"t": 5, "type": "paste", "text": query}
            result = self.replay(actions, until=11.5, theme="dark")
            self.expect_rendered(result, text=database.query(query), within="result-workspace")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--postgres-config", required=True, type=Path)
    parser.add_argument("--artifacts", type=lambda path: Path(path).resolve())
    parser.add_argument("--inline-only", action="store_true")
    args = parser.parse_args()
    native.BINARY = args.binary.resolve(strict=True)
    native.ARTIFACTS = args.artifacts
    if args.artifacts:
        args.artifacts.mkdir(parents=True, exist_ok=True)
    SavedSshRoute.postgres = args.postgres_config
    cases = ["test_inline_ssh_probe_save_and_query_with_encrypted_identity"] if args.inline_only else [
        "test_forwarded_saved_sql_catalog_query_and_rejection",
        "test_save_preset_from_new_connection_with_cancel_and_failed_write",
    ]
    unittest.main(argv=[__file__, *(f"SavedSshRoute.{case}" for case in cases)], verbosity=2)
