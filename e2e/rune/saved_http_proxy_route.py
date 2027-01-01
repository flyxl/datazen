"""Headless Settings and saved SQL route checks using an isolated HTTP CONNECT proxy."""
import argparse
import base64
from contextlib import contextmanager
import json
from pathlib import Path
import select
import socket
import socketserver
import threading
import unittest

import run as native
from offline import key
from saved_ssh_editor import paste
from scenarios import query_steps, tap, visible
from tcp_sql import DisposableSql


@contextmanager
def loopback_proxy(port, password):
    target = f"127.0.0.1:{port}".encode()
    expected_auth = b"Basic " + base64.b64encode(f"fixture:{password}".encode())
    attempts = []
    rejecting = threading.Event()

    class Connect(socketserver.StreamRequestHandler):
        def handle(self):
            self.connection.settimeout(4)
            request = self.rfile.readline(4096).split()
            headers = {}
            for _ in range(40):
                line = self.rfile.readline(4096)
                if line == b"\r\n":
                    break
                header, separator, value = line.partition(b":")
                if not separator:
                    return
                headers[header.lower()] = value.strip()
            else:
                return
            if request != [b"CONNECT", target, b"HTTP/1.1"]:
                self.wfile.write(b"HTTP/1.1 403 Forbidden\r\n\r\n")
                return
            if rejecting.is_set() or headers.get(b"proxy-authorization") != expected_auth:
                attempts.append(False)
                self.wfile.write(b"HTTP/1.1 407 Proxy Authentication Required\r\n\r\n")
                return
            with socket.create_connection(("127.0.0.1", port), timeout=4) as upstream:
                attempts.append(True)
                self.wfile.write(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                peers = {self.connection: upstream, upstream: self.connection}
                # Touch only the dedicated PostgreSQL fixture. Terminate long-idle streams.
                while ready := select.select(list(peers), [], [], 15)[0]:
                    for endpoint in ready:
                        data = endpoint.recv(65536)
                        if not data:
                            return
                        peers[endpoint].sendall(data)

    with socketserver.ThreadingTCPServer(("127.0.0.1", 0), Connect) as server:
        server.daemon_threads = True
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            yield server.server_address[1], attempts, rejecting
        finally:
            server.shutdown()
            thread.join(timeout=4)


class SavedHttpProxyRoute(native.NativeJourneys):
    def test_authenticated_proxy_probes_and_forwards_saved_sql(self):
        database = DisposableSql("postgresql", self.postgres)
        catalog = self.root / "tunnels.json"
        settings = self.root / "settings.json"
        settings.write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        self.store.write_text('{"connections":[]}', encoding="utf-8")
        password = "disposable-proxy-only-password"

        with loopback_proxy(database.port, password) as (port, attempts, rejecting):
            settings_entry = [tap(.5, "rail-settings"), tap(1.4, "settings-nav-tunnels")]
            created = self.replay([
                *settings_entry, tap(2.3, "tunnel-create"),
                *paste(3.3, "tunnel-edit-name", "Isolated authenticated proxy"),
                *paste(4.1, "new-conn-http-proxy-host", "127.0.0.1"),
                *paste(5.0, "new-conn-http-proxy-port", str(port)),
                *paste(5.9, "new-conn-http-proxy-username", "fixture"),
                *paste(6.8, "new-conn-http-proxy-password", password),
                tap(7.7, "tunnel-edit-save"),
            ], until=8.7)
            self.assertFalse(visible(created, key="tunnel-edit-dialog"))
            original_catalog = catalog.read_bytes()
            self.assertNotIn(password.encode(), original_catalog)
            [preset] = json.loads(original_catalog)
            test_key = f'tunnel-http-proxy-test-{preset["id"]}'
            opened = [*settings_entry, tap(2.4, test_key), *paste(3.4, "tunnel-test-port", str(database.port))]
            dismissed = self.replay([*opened, key(4.4, "Escape")], until=5.3, size="960x640")
            self.assertFalse(visible(dismissed, key="tunnel-test-dialog"))
            self.assert_shell_focused(dismissed, test_key)
            self.assertEqual(attempts, [])

            probe = [*opened, tap(4.4, "tunnel-test-run")]
            good = self.replay(probe, until=6.3, size="960x640", theme="light")
            self.expect_rendered(good, key="tunnel-test-success")
            self.assertEqual(attempts, [True])
            self.assertFalse((self.root / "ssh_known_hosts.json").exists())

            self.replay([*settings_entry, tap(2.4, f'tunnel-copy-{preset["id"]}')], until=3.4)
            original_catalog = catalog.read_bytes()
            [source, copied] = json.loads(original_catalog)
            self.assertEqual(source, preset)
            self.assertNotEqual(copied["id"], preset["id"])
            self.assertEqual(copied["httpProxy"], preset["httpProxy"])
            duplicate = self.replay([
                *settings_entry, tap(2.4, f'tunnel-http-proxy-test-{copied["id"]}'),
                *paste(3.4, "tunnel-test-port", str(database.port)), tap(4.4, "tunnel-test-run"),
            ], until=6.3, size="960x640", theme="light")
            self.expect_rendered(duplicate, key="tunnel-test-success")
            self.assertEqual(attempts, [True, True])

            prepared = [
                tap(.5, "connections-create-first"),
                *paste(1.3, "connection-name-input", "Disposable SQL through authenticated proxy"),
                *paste(2.2, "connection-address-input", "127.0.0.1"),
                *paste(2.65, "connection-port-input", str(database.port)),
                *paste(3.1, "connection-database-input", database.database),
                *paste(4.0, "connection-username-input", database.user),
                *paste(4.9, "connection-password-input", database.password),
                {"t": 5.8, "type": "wheel", "key": "connection-dialog-body", "dy": -520},
                tap(6.4, "connection-tunnel-preset-trigger"),
                key(7.0, "ArrowDown"), key(7.3, "Enter"),
            ]
            probed = self.replay([
                *prepared, tap(8.0, "connection-test"),
            ], until=10.7, size="960x640", theme="light")
            self.expect_rendered(probed, text="Connection test succeeded.", within="connection-probe-status")
            self.assertEqual(json.loads(self.store.read_bytes())["connections"], [])

            saved = self.replay([*prepared, tap(8.0, "connection-save")], until=9.5, theme="dark")
            self.assertFalse(visible(saved, key="connection-dialog"))
            original_profiles = self.store.read_bytes()
            [profile] = json.loads(original_profiles)["connections"]
            self.assertEqual((profile["host"], profile["port"]), ("127.0.0.1", database.port))
            self.assertEqual(profile["tunnelId"], preset["id"])
            self.assertEqual(profile["tunnelKind"], "httpProxy")
            connection_id = profile["id"]
            query = "SELECT marker FROM rune_e2e_fixture;"
            actions = query_steps(query, connection_id)
            actions[-2] = {"t": 5, "type": "paste", "text": query}
            result = self.replay(actions, until=11.5)
            self.expect_rendered(result, key="tree-table-rune_e2e_fixture")
            self.expect_rendered(result, text=database.query(query), within="result-workspace")
            self.assertGreaterEqual(len(attempts), 5, "Expected separate successful catalog and query tunnels")
            self.assertTrue(all(attempts))

            rejecting.set()
            bad = self.replay(probe, until=6.3, theme="dark")
            self.expect_rendered(bad, key="tunnel-test-error")
            self.assertFalse(attempts[-1])
            blocked = self.replay([tap(.5, f"conn-open-{connection_id}")], until=6, theme="dark")
            self.expect_rendered(blocked, text="The database connection through the tunnel failed.")
            self.assertFalse(visible(blocked, key="tree-table-rune_e2e_fixture"))
            self.assertEqual(self.store.read_bytes(), original_profiles)
            self.assertEqual(catalog.read_bytes(), original_catalog)

            delete_key = f'tunnel-delete-{preset["id"]}'
            deletion = [*settings_entry, tap(2.4, delete_key)]
            cancel = self.replay([*deletion, key(3.6, "Escape")], until=4.4, size="960x640")
            self.assertFalse(visible(cancel, key="tunnel-delete-dialog"))
            self.assert_shell_focused(cancel, delete_key)
            self.assertEqual(self.store.read_bytes(), original_profiles)
            self.assertEqual(catalog.read_bytes(), original_catalog)

            reviewed = self.replay(deletion, until=3.4, theme="dark")
            self.expect_rendered(reviewed, key="tunnel-delete-affected-0", text=profile["name"])
            removed = self.replay([*deletion, tap(3.7, "tunnel-delete-confirm")], until=5, theme="dark")
            self.assertFalse(visible(removed, key=delete_key))
            self.assert_shell_focused(removed, "tunnel-create")
            self.assertEqual(json.loads(catalog.read_bytes()), [copied])
            [unbound] = json.loads(self.store.read_bytes())["connections"]
            self.assertEqual(unbound["id"], connection_id)
            self.assertEqual(unbound["name"], profile["name"])
            self.assertFalse(unbound.get("tunnelId"))
            self.assertFalse(unbound.get("tunnelKind"))

    def test_inline_http_proxy_connects_and_reopens_with_sealed_credentials(self):
        database = DisposableSql("postgresql", self.postgres)
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        self.store.write_text('{"connections":[]}', encoding="utf-8")
        password = "disposable-inline-proxy-credential"
        with loopback_proxy(database.port, password) as (port, attempts, _):
            draft = [
                tap(.5, "connections-create-first"),
                *paste(1.3, "connection-name-input", "Inline proxy"),
                *paste(2.2, "connection-address-input", "127.0.0.1"),
                *paste(2.65, "connection-port-input", str(database.port)),
                *paste(3.1, "connection-database-input", database.database),
                *paste(4.0, "connection-username-input", database.user),
                *paste(4.9, "connection-password-input", database.password),
                {"t": 5.8, "type": "wheel", "key": "connection-dialog-body", "dy": -520},
                tap(6.4, "connection-inline-tunnel-kind-trigger"),
                tap(7.0, "connection-inline-tunnel-kind-content/connection-inline-tunnel-kind-scroll-area/scroll/rows/option2"),
                {"t": 7.4, "type": "wheel", "key": "connection-dialog-body", "dy": -520},
                *paste(8.0, "new-conn-http-proxy-host", "127.0.0.1"),
                *paste(8.8, "new-conn-http-proxy-port", str(port)),
                *paste(9.6, "new-conn-http-proxy-username", "fixture"),
                *paste(10.4, "new-conn-http-proxy-password", password),
            ]
            probed = self.replay([*draft, tap(11.3, "connection-test")], until=13.8, size="960x640")
            self.expect_rendered(probed, text="Connection test succeeded.", within="connection-probe-status")
            self.assertEqual(attempts, [True])
            self.assertEqual(json.loads(self.store.read_bytes())["connections"], [])
            self.assertFalse((self.root / "tunnels.json").exists())

            saved = self.replay([*draft, tap(11.3, "connection-save")], until=12.8, theme="dark")
            self.assertFalse(visible(saved, key="connection-dialog"))
            raw = self.store.read_bytes()
            [profile] = json.loads(raw)["connections"]
            self.assertEqual((profile["host"], profile["port"]), ("127.0.0.1", database.port))
            self.assertFalse(profile.get("tunnelId"))
            self.assertEqual(profile["tunnelKind"], "httpProxy")
            self.assertEqual(profile["nativeInlineTunnelSecretFormat"], "aes-256-gcm-v1")
            self.assertNotIn(password.encode(), raw)
            self.assertFalse((self.root / "tunnels.json").exists())

            query = "SELECT marker FROM rune_e2e_fixture;"
            actions = query_steps(query, profile["id"])
            actions[-2] = {"t": 5, "type": "paste", "text": query}
            reopened = self.replay(actions, until=11.5, theme="dark")
            self.expect_rendered(reopened, text=database.query(query), within="result-workspace")
            self.assertGreaterEqual(len(attempts), 3)
            self.assertTrue(all(attempts))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--postgres-config", required=True, type=Path)
    parser.add_argument("--inline-only", action="store_true")
    parser.add_argument("--artifacts", type=Path)
    args = parser.parse_args()
    native.BINARY = args.binary.resolve(strict=True)
    native.ARTIFACTS = args.artifacts.resolve() if args.artifacts else None
    if native.ARTIFACTS:
        native.ARTIFACTS.mkdir(parents=True, exist_ok=True)
    SavedHttpProxyRoute.postgres = args.postgres_config
    case = ("test_inline_http_proxy_connects_and_reopens_with_sealed_credentials" if args.inline_only
            else "test_authenticated_proxy_probes_and_forwards_saved_sql")
    unittest.main(argv=[__file__, f"SavedHttpProxyRoute.{case}"], verbosity=2)
