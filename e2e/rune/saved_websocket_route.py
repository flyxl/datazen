"""Headless WebSocket relay settings, credentials, and tunneled SQL."""
import argparse
import json
import os
from pathlib import Path
import secrets
import subprocess
import time
import unittest

import run as native
from offline import key
from saved_ssh_editor import paste
from scenarios import query_steps, tap, visible
from tcp_sql import DisposableSql


class SavedWebSocketRoute(native.NativeJourneys):
    def start_relay(self, database, token):
        state = self.root / "relay"
        state.mkdir()

        def stop(process):
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait(timeout=5)

        with (state / "relay.log").open("w") as log:
            process = subprocess.Popen([
                "node", str(Path(__file__).with_name("loopback_ws_relay.cjs").resolve()),
                str(self.ws_module), str(database.port), str(state),
            ], env={**os.environ, "RUNE_WS_TEST_TOKEN": token}, stdout=log, stderr=log)
        self.addCleanup(stop, process)
        deadline = time.monotonic() + 5
        while not (state / "port").exists() and process.poll() is None and time.monotonic() < deadline:
            time.sleep(.05)
        self.assertTrue((state / "port").exists(), "The isolated relay did not start")
        relay_url = f'ws://127.0.0.1:{(state / "port").read_text()}/fixture'

        return relay_url, state

    def test_relay_edit_probe_forward_and_delete(self):
        database = DisposableSql("postgresql", self.postgres)
        catalog = self.root / "tunnels.json"
        token = secrets.token_urlsafe(24)
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8"
        )
        self.store.write_text('{"connections":[]}', encoding="utf-8")
        relay_url, state = self.start_relay(database, token)

        settings = [tap(.5, "rail-settings"), tap(1.4, "settings-nav-tunnels")]
        create = [
            *settings, tap(2.3, "tunnel-websocket-create"),
            *paste(3.3, "tunnel-websocket-name", "Isolated WebSocket relay"),
            *paste(4.2, "new-conn-ws-url", relay_url),
            *paste(5.2, "new-conn-ws-token", token),
        ]
        canceled = self.replay([*create, key(6.1, "Escape")], until=6.8, size="960x640")
        self.assertFalse(visible(canceled, key="tunnel-websocket-dialog"))
        self.assert_shell_focused(canceled, "tunnel-websocket-create")
        self.assertFalse(catalog.exists())

        created = self.replay([*create, tap(6.1, "tunnel-websocket-save")], until=7.1)
        self.assertFalse(visible(created, key="tunnel-websocket-dialog"))
        initial = catalog.read_bytes()
        [preset] = json.loads(initial)
        self.assertNotIn(token.encode(), initial)
        cipher = preset["websocket"]["authToken"]
        edit = [*settings, tap(2.4, f'tunnel-websocket-edit-{preset["id"]}')]
        shown = self.replay(edit, until=3.2, theme="light")
        self.expect_rendered(shown, key="tunnel-websocket-clear-token")
        self.assertNotIn(cipher, json.dumps(shown))
        changed_url = self.replay([
            *edit, *paste(3.4, "new-conn-ws-url", relay_url + "?changed=1"),
            tap(4.4, "tunnel-websocket-save"),
        ], until=5.3, theme="light")
        self.expect_rendered(changed_url, key="tunnel-websocket-error")
        self.assertEqual(catalog.read_bytes(), initial)
        self.replay([*edit, *paste(3.4, "tunnel-websocket-name", "Verified WebSocket relay"),
                     tap(4.4, "tunnel-websocket-save")], until=5.5, theme="light")
        saved = catalog.read_bytes()
        self.assertEqual(json.loads(saved)[0]["websocket"]["authToken"], cipher)

        probe = [
            *settings, tap(2.4, f'tunnel-websocket-test-{preset["id"]}'),
            *paste(3.4, "tunnel-test-port", str(database.port)), tap(4.5, "tunnel-test-run"),
        ]
        succeeded = self.replay(probe, until=6.3, size="960x640")
        self.expect_rendered(succeeded, key="tunnel-test-success")
        self.assertEqual((state / "opened").read_text().count("channel"), 1)

        prepare = [
            tap(.5, "connections-create-first"), *paste(1.3, "connection-name-input", "Via relay"),
            *paste(2.2, "connection-address-input", "127.0.0.1"),
            *paste(2.65, "connection-port-input", str(database.port)),
            *paste(3.1, "connection-database-input", database.database),
            *paste(4.0, "connection-username-input", database.user),
            *paste(4.9, "connection-password-input", database.password),
            {"t": 5.8, "type": "wheel", "key": "connection-dialog-body", "dy": -520},
            tap(6.4, "connection-tunnel-preset-trigger"),
            key(7.0, "ArrowDown"), key(7.3, "Enter"),
        ]
        tested = self.replay([*prepare, tap(8, "connection-test")], until=10.3, size="960x640")
        self.expect_rendered(tested, text="Connection test succeeded.", within="connection-probe-status")
        self.assertGreater((state / "opened").read_bytes().count(b"channel"), 1)
        self.assertEqual(json.loads(self.store.read_bytes())["connections"], [])
        self.replay([*prepare, tap(8, "connection-save")], until=9.5, theme="light")
        [profile] = json.loads(self.store.read_bytes())["connections"]
        self.assertEqual((profile["host"], profile["port"]), ("127.0.0.1", database.port))
        self.assertEqual(profile["tunnelId"], preset["id"])
        self.assertEqual(profile["tunnelKind"], "websocket")
        query = "SELECT marker FROM rune_e2e_fixture;"
        actions = query_steps(query, profile["id"])
        actions[-2] = {"t": 5, "type": "paste", "text": query}
        result = self.replay(actions, until=11.5)
        self.expect_rendered(result, key="tree-table-rune_e2e_fixture")
        self.expect_rendered(result, text=database.query(query), within="result-workspace")
        forwarded = (state / "opened").read_bytes()
        self.assertGreaterEqual(forwarded.count(b"channel"), 4)

        self.replay([
            *edit, tap(3.4, "new-conn-ws-mode-trigger"),
            tap(4.0, "new-conn-ws-mode-content/new-conn-ws-mode-scroll-area/scroll/rows/option1"),
            tap(4.7, "tunnel-websocket-save"),
        ], until=5.6, theme="light")
        saved = catalog.read_bytes()
        self.assertEqual(json.loads(saved)[0]["websocket"]["mode"], "raw_binary")
        result = self.replay(actions, until=11.5, theme="light")
        self.expect_rendered(result, text=database.query(query), within="result-workspace")
        forwarded = (state / "opened").read_bytes()
        self.assertGreaterEqual(forwarded.count(b"raw"), 2)

        (state / "reject").touch()
        failed = self.replay(probe, until=6.2, theme="light")
        self.expect_rendered(failed, key="tunnel-test-error")
        blocked = self.replay([tap(.5, "conn-open-via-relay")], until=6, theme="light")
        self.expect_rendered(blocked, text="Connection failed")
        self.assertEqual((state / "opened").read_bytes(), forwarded)
        self.assertEqual(catalog.read_bytes(), saved)

        deleted = self.replay([
            *settings, tap(2.4, f'tunnel-delete-{preset["id"]}'), tap(3.7, "tunnel-delete-confirm"),
        ], until=5.4)
        self.assertFalse(visible(deleted, key="tunnel-delete-dialog"))
        self.assert_shell_focused(deleted, "tunnel-websocket-create")
        self.assertEqual(json.loads(catalog.read_bytes()), [])
        [unbound] = json.loads(self.store.read_bytes())["connections"]
        self.assertEqual(unbound["id"], "via-relay")
        self.assertFalse(unbound.get("tunnelId"))

    def test_inline_websocket_probe_save_and_query(self):
        database = DisposableSql("postgresql", self.postgres)
        token = secrets.token_urlsafe(24)
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8"
        )
        self.store.write_text('{"connections":[]}', encoding="utf-8")
        relay_url, state = self.start_relay(database, token)
        actions = [
            tap(.5, "connections-create-first"), *paste(1.3, "connection-name-input", "Inline relay"),
            *paste(2.2, "connection-address-input", "127.0.0.1"),
            *paste(2.65, "connection-port-input", str(database.port)),
            *paste(3.1, "connection-database-input", database.database),
            *paste(4.0, "connection-username-input", database.user),
            *paste(4.9, "connection-password-input", database.password),
            {"t": 5.8, "type": "wheel", "key": "connection-dialog-body", "dy": -520},
            tap(6.4, "connection-inline-tunnel-kind-trigger"),
            tap(7.0, "connection-inline-tunnel-kind-content/connection-inline-tunnel-kind-scroll-area/scroll/rows/option3"),
            {"t": 7.4, "type": "wheel", "key": "connection-dialog-body", "dy": -520},
            *paste(8.2, "new-conn-ws-url", relay_url),
            *paste(9.2, "new-conn-ws-token", token),
        ]
        tested = self.replay([*actions, tap(10.2, "connection-test")], until=13, size="960x640")
        self.expect_rendered(tested, text="Connection test succeeded.", within="connection-probe-status")
        self.assertGreaterEqual((state / "opened").read_bytes().count(b"channel"), 1)
        self.assertEqual(json.loads(self.store.read_bytes())["connections"], [])
        self.replay([*actions, tap(10.2, "connection-save")], until=11.5, theme="light")
        raw = self.store.read_bytes()
        [saved] = json.loads(raw)["connections"]
        self.assertEqual((saved["host"], saved["port"]), ("127.0.0.1", database.port))
        self.assertFalse(saved.get("tunnelId"))
        self.assertEqual(saved["tunnelKind"], "websocket")
        self.assertEqual(saved["nativeInlineTunnelSecretFormat"], "aes-256-gcm-v1")
        self.assertNotIn(token.encode(), raw)
        self.assertFalse((self.root / "tunnels.json").exists())
        query = "SELECT marker FROM rune_e2e_fixture;"
        actions = query_steps(query, saved["id"])
        actions[-2] = {"t": 5, "type": "paste", "text": query}
        result = self.replay(actions, until=11.5, theme="light")
        self.expect_rendered(result, text=database.query(query), within="result-workspace")
        self.assertGreaterEqual((state / "opened").read_bytes().count(b"channel"), 3)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--postgres-config", required=True, type=Path)
    parser.add_argument("--ws-module", required=True, type=Path)
    parser.add_argument("--inline-only", action="store_true")
    parser.add_argument("--artifacts", type=Path)
    args = parser.parse_args()
    native.BINARY = args.binary.resolve(strict=True)
    native.ARTIFACTS = args.artifacts.resolve() if args.artifacts else None
    if native.ARTIFACTS:
        native.ARTIFACTS.mkdir(parents=True, exist_ok=True)
    SavedWebSocketRoute.postgres = args.postgres_config
    SavedWebSocketRoute.ws_module = args.ws_module.resolve(strict=True)
    case = "test_inline_websocket_probe_save_and_query" if args.inline_only else "test_relay_edit_probe_forward_and_delete"
    unittest.main(argv=[__file__, f"SavedWebSocketRoute.{case}"], verbosity=2)
