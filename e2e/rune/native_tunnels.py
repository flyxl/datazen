"""Real stock Settings -> saved definitions. No tunnel or remote service runs."""
import base64
import json
import os
import socketserver
import stat
import threading

from offline import key
from scenarios import tap, visible


class _LocalProxyHandler(socketserver.BaseRequestHandler):
    def handle(self):
        self.request.settimeout(3)
        self.request.recv(4096)
        status = self.server.status_code
        reason = "Connection Established" if status == 200 else "Bad Gateway"
        response = (
            f"HTTP/1.1 {status} {reason}\r\n"
            "Content-Length: 0\r\n"
            "Connection: close\r\n\r\n"
        )
        self.request.sendall(response.encode())


class _LocalProxyServer(socketserver.ThreadingTCPServer):
    allow_reuse_address = True
    daemon_threads = True

    def __init__(self, address):
        super().__init__(address, _LocalProxyHandler)
        self.status_code = 502


class SavedTunnelJourneys:
    def test_saved_http_proxy_settings_survive_restart_without_exposing_the_password(self):
        settings = self.root / "settings.json"
        theme = os.environ.get("DATAZEN_NATIVE_THEME", "light")
        settings.write_text(
            json.dumps({"ui": {"language": "en", "themeMode": theme}}), encoding="utf-8"
        )
        settings.chmod(0o600)
        saved_settings = settings.read_bytes()
        path = self.root / "tunnels.json"
        secret = "native-tunnel-test-fixture-927"
        entry = [tap(.5, "rail-settings"), tap(1.4, "settings-nav-tunnels")]

        def put(t, key, value):
            return [
                tap(t, key),
                {"t": t + .12, "type": "key", "name": "a", "cmd": True},
                {"t": t + .25, "type": "paste", "text": value},
            ]

        prefix = [
            *entry, tap(2.3, "tunnel-create"),
            *put(3.3, "tunnel-edit-name", "Local proxy fixture"),
            *put(4.1, "new-conn-http-proxy-host", "127.0.0.1"),
        ]
        empty = self.replay(entry, until=2.5)
        self.expect_rendered(empty, key="tunnel-list-empty")
        self.expect_rendered(empty, key="tunnel-create")
        section = self._settled_rect(empty, "settings-section-tunnels")
        create_button = self._settled_rect(empty, "tunnel-create")
        notice = self._settled_rect(empty, "tunnel-list-empty")
        self.expect_rendered(empty, key="tunnel-supported-scope", within="tunnel-list-empty")
        self.assertAlmostEqual(create_button[1], section[1], delta=1.0)
        self.assertAlmostEqual(create_button[3], 28, delta=1.0)
        self.assertAlmostEqual(notice[1] - (create_button[1] + create_button[3]), 16, delta=1.0)
        self.assertGreaterEqual(create_button[0], section[0])
        rightmost_button = create_button
        for action in ("tunnel-ssh-create", "tunnel-websocket-create"):
            if visible(empty, key=action):
                position = self._settled_rect(empty, action)
                self.assertAlmostEqual(position[1], section[1], delta=1.0)
                self.assertGreaterEqual(position[0], rightmost_button[0])
                rightmost_button = position
        self.assertAlmostEqual(rightmost_button[1], create_button[1], delta=1.0)
        self.assertAlmostEqual(rightmost_button[0] + rightmost_button[2],
                               section[0] + section[2], delta=1.0)
        self.assertFalse(path.exists(), "opening the list is read-only")
        invalid = self.replay([
            *prefix, *put(5.0, "new-conn-http-proxy-port", "0"),
            tap(6.0, "tunnel-edit-save"),
        ], until=7.0)
        dialog = self._settled_rect(invalid, "tunnel-edit-dialog")
        body = self._settled_rect(invalid, "tunnel-edit-dialog-body")
        port = self._settled_rect(invalid, "new-conn-http-proxy-port")
        self.assertGreaterEqual(port[1], body[1])
        self.assertLessEqual(port[1] + port[3], min(dialog[1] + dialog[3], body[1] + body[3]))
        self.expect_rendered(invalid, key="tunnel-edit-validation",
                             text="Enter a valid proxy port (1–65535).")
        self.assertFalse(path.exists(), "invalid definition was not written")

        create = self.replay([
            *prefix, *put(5.0, "new-conn-http-proxy-port", "18080"),
            tap(6.0, "new-conn-http-proxy-scheme-trigger"),
            tap(6.6, "new-conn-http-proxy-scheme-content/new-conn-http-proxy-scheme-scroll-area/scroll/rows/option1"),
            *put(7.4, "new-conn-http-proxy-username", "fixture-only"),
            *put(8.2, "new-conn-http-proxy-password", secret),
            tap(9.2, "tunnel-edit-save"),
        ], until=10.2)
        self.assertFalse(visible(create, key="tunnel-edit-dialog"))
        content = path.read_bytes()
        self.assertNotIn(secret.encode(), content)
        if os.name == "posix":
            self.assertEqual(stat.S_IMODE(path.stat().st_mode), 0o600)
        [record] = json.loads(content)
        tunnel_id = record["id"]
        self.assertEqual((record["name"], record["kind"]), ("Local proxy fixture", "httpProxy"))
        proxy = record["httpProxy"]
        self.assertEqual((proxy["host"], proxy["port"], proxy["scheme"], proxy["username"]),
                         ("127.0.0.1", 18080, "https", "fixture-only"))
        cipher = proxy["password"]
        self.assertGreaterEqual(len(base64.b64decode(cipher, validate=True)), 29)
        self.expect_rendered(create, key=f"tunnel-row-{tunnel_id}-name", text="Local proxy fixture")
        self.expect_rendered(create, key=f"tunnel-http-proxy-test-{tunnel_id}")
        self.expect_rendered(create, key=f"tunnel-delete-{tunnel_id}")
        self.expect_rendered(create, key=f"tunnel-copy-{tunnel_id}")

        reference = {"id": "copy-fixture", "name": "Original reference", "databaseType": "sqlite",
                     "database": "unused.sqlite", "tunnelId": tunnel_id}
        self.store.write_text(json.dumps({"connections": [reference]}), encoding="utf-8")
        unchanged_connections = self.store.read_bytes()
        copy_key = f"tunnel-copy-{tunnel_id}"
        copied = self.replay([
            *entry, {"t": 2.4, "focus_key": copy_key}, key(2.7, "Enter"),
        ], until=3.7, size="960x640")
        self.assert_shell_focused(copied, copy_key)
        row_x, _, row_width, _ = self._settled_rect(copied, f"tunnel-row-{tunnel_id}")
        for action in (copy_key, f"tunnel-edit-{tunnel_id}", f"tunnel-http-proxy-test-{tunnel_id}",
                       f"tunnel-delete-{tunnel_id}"):
            x, _, width, _ = self._settled_rect(copied, action)
            self.assertGreaterEqual(x, row_x)
            self.assertLessEqual(x + width, row_x + row_width + 1)
        [source, duplicate] = json.loads(path.read_bytes())
        self.assertEqual(source, record)
        self.assertNotEqual(duplicate["id"], tunnel_id)
        self.assertEqual(duplicate["name"], "Local proxy fixture (copy)")
        self.assertEqual(duplicate["httpProxy"], proxy)
        self.assertEqual(self.store.read_bytes(), unchanged_connections)
        self.expect_rendered(copied, key=f'tunnel-row-{duplicate["id"]}-name')

        changed = json.dumps([{**source, "name": "Changed after display"}, duplicate]).encode()
        rejected = self.replay([
            *entry, {"t": 2.2, "type": "mark", "name": "replace"}, tap(2.8, copy_key),
        ], until=3.9, size="960x640", marker_callbacks={"replace": lambda: path.write_bytes(changed)})
        self.expect_rendered(rejected, key="tunnel-copy-error")
        self.assertEqual(path.read_bytes(), changed)
        self.assertEqual(self.store.read_bytes(), unchanged_connections)

        # The other real record type is listed but cannot be edited through
        # this route. Its public and unrecognized values survive HTTP edits.
        other = {"id": "legacy-other", "name": "Saved legacy SSH", "kind": "ssh",
                 "ssh": {"enabled": True, "host": "127.0.0.1"}, "future": {"preserve": [1, 2]}}
        path.write_text(json.dumps([record, other]), encoding="utf-8")
        edit_key = f"tunnel-edit-{tunnel_id}"
        reopened = self.replay([*entry, tap(2.4, edit_key)], until=3.6)
        self.expect_rendered(reopened, key="tunnel-password-state",
                             text="Leave the password blank to keep the saved password.")
        self.expect_rendered(reopened, text="HTTPS", within="new-conn-http-proxy-scheme-trigger")
        self.assertNotIn(secret, json.dumps(reopened, ensure_ascii=False))
        self.assertNotIn(cipher, json.dumps(reopened, ensure_ascii=False))

        edited = self.replay([
            *entry, tap(2.4, edit_key),
            *put(3.3, "tunnel-edit-name", "Renamed local proxy"),
            *put(4.3, "new-conn-http-proxy-port", "18443"),
            tap(5.4, "tunnel-edit-save"),
        ], until=6.3)
        current, untouched = json.loads(path.read_bytes())
        self.assertEqual(untouched, other)
        self.assertEqual((current["id"], current["name"]), (tunnel_id, "Renamed local proxy"))
        self.assertEqual((current["httpProxy"]["port"], current["httpProxy"]["password"]), (18443, cipher))
        self.expect_rendered(edited, key=f"tunnel-row-{tunnel_id}-name", text="Renamed local proxy")
        self.expect_rendered(edited, key="tunnel-row-legacy-other-name", text="Saved legacy SSH")
        self.assertFalse(visible(edited, key="tunnel-edit-legacy-other"))

        # Remove is below the body fold in this fixed-height modal.
        # Scroll it into view, then prove the removal is explicit and
        # still unsaved before saving the same user gesture sequence.
        clear_steps = [
            *entry, tap(2.4, edit_key),
            {"t": 3.25, "type": "wheel", "key": "tunnel-edit-dialog-body", "dy": -150},
            tap(3.9, "tunnel-clear-password"),
        ]
        armed = self.replay(clear_steps, until=4.55)
        self.expect_rendered(armed, key="tunnel-password-state",
                             text="Saving will remove the saved password unless you enter a new one.")
        self.assertEqual(json.loads(path.read_bytes())[0]["httpProxy"]["password"], cipher)
        cleared = self.replay([*clear_steps, tap(4.8, "tunnel-edit-save")], until=5.8)
        self.assertFalse(visible(cleared, key="tunnel-edit-dialog"))
        self.assertNotIn("password", json.loads(path.read_bytes())[0]["httpProxy"])
        self.assertEqual(settings.read_bytes(), saved_settings)
        self.assertFalse(self.db.exists(), "definition editing is not connection binding")

    def test_light_proxy_probe_failure_success_and_referenced_delete(self):
        theme = os.environ.get("DATAZEN_NATIVE_THEME", "light")
        settings = self.root / "settings.json"
        settings.write_text(
            json.dumps({"ui": {"language": "en", "themeMode": theme}}), encoding="utf-8"
        )
        settings.chmod(0o600)
        tunnels = self.root / "tunnels.json"
        connections = self.store
        tunnel_id = "native-proxy-probe-delete"
        connection_id = "native-proxy-reference"

        server = _LocalProxyServer(("127.0.0.1", 0))
        server_thread = threading.Thread(target=server.serve_forever, daemon=True)
        server_thread.start()
        try:
            tunnel = {
                "id": tunnel_id,
                "name": "Referenced proxy fixture",
                "kind": "httpProxy",
                "httpProxy": {
                    "enabled": True,
                    "host": "127.0.0.1",
                    "port": server.server_address[1],
                    "scheme": "http",
                    "connectTimeoutSecs": 3,
                },
            }
            tunnels.write_text(json.dumps([tunnel]), encoding="utf-8")
            tunnels.chmod(0o600)
            profile = {
                "connections": [{
                    "id": connection_id,
                    "name": "Referenced SQLite fixture",
                    "databaseType": "sqlite",
                    "database": "unused.sqlite",
                    "tunnelId": tunnel_id,
                }],
            }
            connections.write_text(json.dumps(profile), encoding="utf-8")
            connections.chmod(0o600)
            lock = connections.with_name(connections.name + ".lock")
            lock.touch(mode=0o600)
            lock.chmod(0o600)
            original_tunnels = tunnels.read_bytes()
            original_connections = connections.read_bytes()
            entry = [tap(.5, "rail-settings"), tap(1.4, "settings-nav-tunnels")]

            def put(t, field, value):
                return [
                    tap(t, field),
                    {"t": t + .12, "type": "key", "name": "a", "cmd": True},
                    {"t": t + .25, "type": "paste", "text": value},
                ]

            test_key = f"tunnel-http-proxy-test-{tunnel_id}"
            failed = self.replay([
                *entry, tap(2.4, test_key), *put(3.2, "tunnel-test-port", "5432"),
                tap(4.2, "tunnel-test-run"),
            ], until=7.0)
            self.expect_rendered(
                failed,
                key="tunnel-test-error-text",
                text="Probe failed: The HTTP proxy rejected CONNECT or could not be reached.",
            )
            self.assertEqual(tunnels.read_bytes(), original_tunnels)
            self.assertEqual(connections.read_bytes(), original_connections)

            server.status_code = 200
            succeeded = self.replay([
                *entry, tap(2.4, test_key), *put(3.2, "tunnel-test-port", "5432"),
                tap(4.2, "tunnel-test-run"),
            ], until=7.0)
            self.expect_rendered(succeeded, key="tunnel-test-success")
            self.assertEqual(tunnels.read_bytes(), original_tunnels)
            self.assertEqual(connections.read_bytes(), original_connections)

            delete_key = f"tunnel-delete-{tunnel_id}"
            reviewed = self.replay([*entry, tap(2.4, delete_key)], until=3.5)
            self.expect_rendered(reviewed, key="tunnel-delete-dialog")
            self.expect_rendered(
                reviewed,
                key="tunnel-delete-affected-0",
                text="Referenced SQLite fixture",
            )
            self.expect_rendered(reviewed, key="tunnel-delete-unbind-hint")

            cancelled = self.replay([
                *entry, tap(2.4, delete_key), tap(3.4, "tunnel-delete-cancel"),
            ], until=4.2)
            self.assertFalse(visible(cancelled, key="tunnel-delete-dialog"))
            self.assertEqual(tunnels.read_bytes(), original_tunnels)
            self.assertEqual(connections.read_bytes(), original_connections)

            deleted = self.replay([
                *entry, tap(2.4, delete_key), tap(3.4, "tunnel-delete-confirm"),
            ], until=4.5)
            self.assertFalse(visible(deleted, key="tunnel-delete-dialog"))
            self.assertEqual(json.loads(tunnels.read_text(encoding="utf-8")), [])
            self.assertEqual(stat.S_IMODE(tunnels.stat().st_mode), 0o600)
            remaining = json.loads(connections.read_text(encoding="utf-8"))["connections"]
            self.assertEqual(len(remaining), 1)
            self.assertEqual(remaining[0]["id"], connection_id)
            self.assertEqual(remaining[0]["name"], "Referenced SQLite fixture")
            self.assertNotIn("tunnelId", remaining[0])
        finally:
            server.shutdown()
            server.server_close()
            server_thread.join(timeout=2)

    def test_copy_uses_exact_row_for_same_named_ssh_and_websocket(self):
        (self.root / "settings.json").write_text('{"ui":{"language":"zh-CN"}}', encoding="utf-8")
        catalog = self.root / "tunnels.json"
        originals = [
            {"id": "same-ssh", "name": "Synthetic preset", "kind": "ssh",
             "ssh": {"host": "127.0.0.1", "port": 22, "username": "fixture", "authMethod": "agent"}},
            {"id": "same-relay", "name": "Synthetic preset", "kind": "websocket",
             "websocket": {"url": "ws://127.0.0.1:18090/relay", "mode": "raw_binary"}},
        ]
        catalog.write_text(json.dumps(originals), encoding="utf-8")
        links = {"connections": [
            {"id": row["id"], "name": row["name"], "databaseType": "sqlite",
             "database": "unused.sqlite", "tunnelId": row["id"]}
            for row in originals
        ]}
        self.store.write_text(json.dumps(links), encoding="utf-8")
        before = self.store.read_bytes()
        copied = self.replay([
            tap(.5, "rail-settings"), tap(1.4, "settings-nav-tunnels"),
            tap(2.4, "tunnel-copy-same-ssh"), tap(3.4, "tunnel-copy-same-relay"),
        ], until=4.5, size="960x640", theme="dark")
        rows = json.loads(catalog.read_bytes())
        self.assertEqual(rows[:2], originals)
        self.assertEqual(len({row["id"] for row in rows}), 4)
        for origin, copy in zip(originals, rows[2:], strict=True):
            self.assertEqual(copy, {**origin, "id": copy["id"], "name": "Synthetic preset（副本）"})
            self.expect_rendered(copied, key=f'tunnel-row-{copy["id"]}-name')
        self.assertEqual(self.store.read_bytes(), before)

    def test_light_tunnel_edit_keeps_http_type_read_only_and_stacks_below_desktop_breakpoint(self):
        settings = self.root / "settings.json"
        theme = os.environ.get("DATAZEN_NATIVE_THEME", "light")
        initial = json.dumps({"ui": {"language": "en", "themeMode": theme}}).encode()
        settings.write_bytes(initial)
        store = self.root / "tunnels.json"
        opened = [tap(.5, "rail-settings"), tap(1.4, "settings-nav-tunnels"),
                  tap(2.3, "tunnel-create")]

        for size, wide in (("1440x900", True), ("767x800", False)):
            tree = self.replay(opened, until=3.4, size=size)
            name = self._settled_rect(tree, "tunnel-edit-name-block")
            kind = self._settled_rect(tree, "tunnel-edit-kind-block")
            grid = self._settled_rect(tree, "tunnel-edit-identity")
            self.expect_rendered(tree, text="Type", within="tunnel-edit-kind-block")
            self.expect_rendered(tree, key="tunnel-edit-kind-readable", text="HTTP proxy")
            [fixed] = [e for e in tree["elements"] if e.get("key") == "tunnel-edit-kind-readable"]
            self.assertFalse(fixed["focusable"])
            self.assertEqual(fixed["role"], "text")
            self.assertFalse(visible(tree, key="tunnel-edit-kind-trigger"))
            if wide:
                self.assertAlmostEqual(kind[1], name[1], delta=.5)
                self.assertAlmostEqual(kind[0] - name[0] - name[2], 12, delta=.5)
                self.assertAlmostEqual(kind[2], name[2], delta=.5)
            else:
                self.assertAlmostEqual(kind[0], name[0], delta=.5)
                self.assertAlmostEqual(kind[1] - name[1] - name[3], 12, delta=.5)
                self.assertAlmostEqual(kind[2], grid[2], delta=.5)
            self.assertAlmostEqual(kind[0] + kind[2], grid[0] + grid[2], delta=.5)

        edited = [*opened, tap(3.5, "tunnel-edit-name"),
                  {"t": 3.8, "type": "paste", "text": "Unsaved Light fixture"}]
        cancelled = self.replay([*edited, tap(4.6, "tunnel-edit-cancel")], until=5.5)
        self.assertFalse(visible(cancelled, key="tunnel-edit-dialog"))
        self.expect_rendered(cancelled, key="tunnel-list-empty")
        self.assertFalse(store.exists(), "opening, editing and cancelling makes no registry")
        self.assertEqual(settings.read_bytes(), initial)

    def test_malformed_saved_tunnel_file_shows_real_error_and_cannot_be_overwritten(self):
        path = self.root / "tunnels.json"
        malformed = b'{"unexpected":'
        path.write_bytes(malformed)
        settings = self.root / "settings.json"
        settings.write_text('{"ui":{"language":"en","themeMode":"dark"}}', encoding="utf-8")
        view = self.replay([
            tap(.5, "rail-settings"), tap(1.4, "settings-nav-tunnels"),
            tap(2.5, "tunnel-retry"),
        ], until=3.5)
        self.expect_rendered(view, key="tunnel-load-error")
        self.assertFalse(visible(view, key="tunnel-list-empty"))
        self.assertFalse(visible(view, key="tunnel-create"))
        self.assertEqual(path.read_bytes(), malformed)
