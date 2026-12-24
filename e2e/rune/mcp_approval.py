#!/usr/bin/env python3
"""Exercise stock Rune MCP over loopback with an isolated SQLite store."""

import argparse
import concurrent.futures
from contextlib import closing
from hashlib import sha256
import http.client
import json
import os
from pathlib import Path
import re
import selectors
import sqlite3
import subprocess
import tempfile
import time
import unittest

from offline import key
from scenarios import fixture, tap, visible


DIALOG = "mcp-approval-host-approval"
SQL = "UPDATE customers SET customer_name='fixture-approved' WHERE id=1"
TOKEN_FILE = "mcp-http-token.json"


def rpc(port, method, params, token=None, origin=None):
    headers = {
        "Accept": "application/json, text/event-stream",
        "Content-Type": "application/json",
        "MCP-Protocol-Version": "2025-06-18",
    }
    if token:
        headers["Authorization"] = f"Bearer {token}"
    if origin:
        headers["Origin"] = origin
    body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params})
    with closing(http.client.HTTPConnection("127.0.0.1", port, timeout=9)) as conn:
        conn.request("POST", "/mcp", headers=headers, body=body)
        reply = conn.getresponse()
        response = reply.read()
        return reply.status, json.loads(response) if response else {}


class NativeMcpApproval(unittest.TestCase):
    def setUp(self):
        profile = tempfile.TemporaryDirectory(prefix="datazen-rune-mcp-")
        self.addCleanup(profile.cleanup)
        self.root = Path(profile.name)
        self.store = self.root / "connections.json"
        self.db = self.root / "customers.sqlite"
        fixture(self.store, self.db)
        self.env = {
            **os.environ,
            "DATAZEN_NATIVE_KEYRING": "file",
            "DATAZEN_NATIVE_CONNECTIONS": str(self.store),
            "RUST_LOG": "info",
            "XDG_CONFIG_HOME": str(self.root / "config"),
            "XDG_DATA_HOME": str(self.root / "data"),
        }
        self.env.pop("DATAZEN_NATIVE_KEYRING_PATH", None)
        token_cli = subprocess.run(
            [str(BINARY), "--generate-mcp-token"],
            cwd=self.root, env=self.env, capture_output=True, text=True, timeout=15,
        )
        self.assertEqual(token_cli.returncode, 0, token_cli.stderr)
        self.token = token_cli.stdout.strip()
        token_path = self.root / TOKEN_FILE
        self.assertEqual(token_path.stat().st_mode & 0o077, 0)
        self.assertEqual(
            json.loads(token_path.read_bytes()),
            {
                "hash": sha256(self.token.encode()).hexdigest(),
                "last4": self.token[-4:],
            },
        )

    def customer(self):
        with closing(sqlite3.connect(self.db)) as db:
            return db.execute("SELECT customer_name FROM customers WHERE id=1").fetchone()[0]

    def call(self, port, sql=SQL, connection="e2e-sqlite"):
        status, body = rpc(
            port, "tools/call",
            {"name": "query", "arguments": {"connection_id": connection, "sql": sql}},
            self.token,
        )
        self.assertEqual(status, 200)
        return body["result"]

    def verify_transport(self, port):
        self.assertEqual(rpc(port, "tools/list", {})[0], 401)
        self.assertEqual(rpc(port, "tools/list", {}, "A" * 43)[0], 401)
        self.assertEqual(rpc(port, "tools/list", {}, self.token, "http://127.0.0.1")[0], 403)
        status, initialized = rpc(port, "initialize", {
            "protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": {"name": "rune-mcp-local-fixture", "version": "1"},
        }, self.token)
        self.assertEqual(status, 200)
        self.assertEqual(initialized["result"]["serverInfo"]["name"], "datazen-native")
        status, tools = rpc(port, "tools/list", {}, self.token)
        self.assertEqual(status, 200)
        self.assertEqual([tool["name"] for tool in tools["result"]["tools"]], ["query"])
        denied = self.call(port, connection="other-local-profile")
        self.assertTrue(denied["isError"])
        self.assertIn("outside the allowed scope", denied["content"][0]["text"])
        unsafe = self.call(port, "UPDATE customers SET customer_name='blocked-by-safe-mode'")
        self.assertTrue(unsafe["isError"])
        self.assertIn("Safe Mode", unsafe["content"][0]["text"])

    def replay(self, theme, action=None, *, sql=SQL):
        (self.root / "settings.json").write_text(json.dumps({
            "ui": {"language": "en", "themeMode": THEME or theme},
            "safeMode": True,
            "mcpHttpEnabled": True,
            "mcpAllowedConnectionIds": ["e2e-sqlite"],
            "mcpAllowedDatabases": ["main"],
        }), encoding="utf-8")
        source, tree, errors = [self.root / path for path in ("input.json", "tree.json", "errors.log")]
        actions = [tap(.5, "conn-open-e2e-sqlite"), tap(3, "home-quick-new-query"),
                   tap(4, "sql-editor-scroll"), {"t": 4.4, "type": "mark", "name": "begin"},
                   key(5.9, "n", cmd=True), {"t": 6.2, "type": "mark", "name": "pending"}]
        if action:
            actions.append(action)
        source.write_text(json.dumps(actions), encoding="utf-8")
        argv = [str(BINARY), "--script", str(source), "--tree", str(tree),
                "--size", SIZE, "--scale", "1", "--realtime", "--at", "8"]
        if ARTIFACTS and action is None:
            argv.extend(("--snap", str(ARTIFACTS / f"{self._testMethodName}.png")))
        marks = []
        call = None
        with (errors.open("wb") as stderr, selectors.DefaultSelector() as poll,
              concurrent.futures.ThreadPoolExecutor(max_workers=1) as requests):
            child = subprocess.Popen(argv, cwd=self.root, env=self.env,
                                     stdout=subprocess.PIPE, stderr=stderr)
            try:
                with child.stdout as output:
                    poll.register(output, selectors.EVENT_READ)
                    deadline = time.monotonic() + 25
                    while True:
                        timeout = deadline - time.monotonic()
                        self.assertTrue(timeout > 0 and poll.select(timeout), "Rune marker stream stalled")
                        line = output.readline()
                        if not line:
                            break
                        if not line.startswith(b"rune-mark "):
                            continue
                        name = line.split()[1]
                        marks.append(name)
                        if name == b"begin":
                            match = re.search(r"Native MCP HTTP listening on 127.0.0.1 port=(\d+)",
                                              errors.read_text(encoding="utf-8"))
                            self.assertIsNotNone(match, errors.read_text(encoding="utf-8"))
                            port = int(match.group(1))
                            self.verify_transport(port)
                            call = requests.submit(self.call, port, sql)
                        elif name == b"pending":
                            self.assertIsNotNone(call)
                            self.assertFalse(call.done(), "the server must wait for the native decision")
                            self.assertEqual(self.customer(), "fixture-ada")
                self.assertEqual(child.wait(timeout=5), 0, errors.read_text(encoding="utf-8"))
            finally:
                if child.poll() is None:
                    child.kill()
                    child.wait(timeout=5)
        self.assertEqual(marks, [b"begin", b"pending"])
        self.assertIsNotNone(call)
        result = None
        if action:
            result = call.result()
        else:
            try:
                result = call.result()
            except (ConnectionError, http.client.HTTPException):
                pass
        rendered = json.loads(tree.read_bytes())
        if ARTIFACTS:
            (ARTIFACTS / f"{self._testMethodName}.tree.json").write_bytes(tree.read_bytes())
            if action:
                (ARTIFACTS / f"{self._testMethodName}.audit.jsonl").write_bytes(
                    (self.root / "mcp-audit.jsonl").read_bytes()
                )
        return rendered, result

    def assert_finished(self, tree):
        self.assertFalse(visible(tree, key=DIALOG))
        self.assertFalse(visible(tree, key="tab-2"))
        [editor_path] = [node["path"] for node in tree["elements"]
                         if node.get("key") == "sql-editor-scroll" and not node.get("exiting")]
        self.assertTrue(any(
            node.get("role") == "textbox" and node.get("focused")
            and node["path"].startswith(editor_path + "/")
            for node in tree["elements"]
        ), "focus returns to the worksheet editor after the local decision")

    def audit(self, expected):
        raw = (self.root / "mcp-audit.jsonl").read_text(encoding="utf-8")
        for private in (SQL, self.token, str(self.db), "fixture-approved"):
            self.assertNotIn(private, raw)
        rows = [json.loads(line) for line in raw.splitlines()]
        self.assertEqual([row["decision"] for row in rows[-2:]], list(expected))
        self.assertEqual(rows[-2]["requestId"], rows[-1]["requestId"])
        return rows[-1]

    def test_light_narrow_preview_remains_pending_until_shutdown(self):
        tree, _ = self.replay("light")
        for element in (DIALOG, "mcp-approval-host-details", "mcp-approval-host-sql",
                        "mcp-approval-host-stop", "mcp-approval-host-deny",
                        "mcp-approval-host-allow-once"):
            self.assertTrue(visible(tree, key=element), element)
        self.assertTrue(visible(tree, text=SQL))
        elements = {node["key"]: node for node in tree["elements"] if node.get("key")}
        self.assertEqual(elements["mcp-approval-host-detail-value-2"]["text"], "main")
        arguments = elements["mcp-approval-host-arguments-text"]["text"]
        self.assertEqual(json.loads(arguments), {"connection_id": "e2e-sqlite", "sql": SQL})
        self.assertNotIn(str(self.db), arguments)
        self.assertEqual(len({elements[f"mcp-approval-host-detail-value-{i}"]["rect"][0]
                              for i in range(4)}), 1)
        buttons = [next(node for node in tree["elements"]
                        if node.get("key") == f"mcp-approval-host-{action}")
                   for action in ("stop", "deny", "allow-once")]
        self.assertEqual([node["rect"][0] for node in buttons],
                         sorted(node["rect"][0] for node in buttons))
        self.assertTrue(buttons[1]["focused"])
        self.assertFalse(visible(tree, key="tab-2"))
        self.assertEqual(self.customer(), "fixture-ada")

    def test_keyboard_deny_and_restore_focus(self):
        tree, result = self.replay("light", key(6.85, "Enter"))
        self.assertTrue(result["isError"])
        self.assertIn("denied", result["content"][0]["text"])
        self.assert_finished(tree)
        self.assertEqual(self.customer(), "fixture-ada")
        self.audit(("deny", "rejected"))

    def test_sql_and_arguments_redact_credentials_before_display(self):
        private = "fixture-user:fixture-password"
        sql = f"UPDATE customers SET customer_name='postgresql://{private}@localhost/example' WHERE id=1"
        tree, _ = self.replay("light", sql=sql)
        elements = {node["key"]: node for node in tree["elements"] if node.get("key")}
        for key in ("mcp-approval-host-sql-text", "mcp-approval-host-arguments-text"):
            preview = elements[key]["text"]
            self.assertIn("[REDACTED]", preview)
            self.assertNotIn(private, preview)
        self.assertEqual(self.customer(), "fixture-ada")

    def test_escape_cancel_and_restore_focus(self):
        tree, result = self.replay("dark", key(6.85, "Escape"))
        self.assertTrue(result["isError"])
        self.assertIn("cancelled", result["content"][0]["text"])
        self.assert_finished(tree)
        self.assertEqual(self.customer(), "fixture-ada")
        self.audit(("cancel", "rejected"))

    def test_stop_cancels_without_writing_and_restores_focus(self):
        tree, result = self.replay("light", tap(6.85, "mcp-approval-host-stop"))
        self.assertTrue(result["isError"])
        self.assertIn("cancelled", result["content"][0]["text"])
        self.assert_finished(tree)
        self.assertEqual(self.customer(), "fixture-ada")
        self.audit(("cancel", "rejected"))

    def test_allow_once_changes_only_the_reviewed_row(self):
        tree, result = self.replay("dark", tap(6.85, "mcp-approval-host-allow-once"))
        self.assertFalse(result.get("isError", False))
        self.assert_finished(tree)
        self.assertEqual(self.customer(), "fixture-approved")
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute("SELECT customer_name FROM customers WHERE id=2").fetchone(),
                             ("fixture-lin",))
        receipt = self.audit(("allow", "completed"))
        self.assertEqual(result["structuredContent"]["rowCount"], 1)
        self.assertEqual(result["structuredContent"]["requestId"], receipt["requestId"])

    def test_approved_database_error_does_not_write_and_restores_focus(self):
        tree, result = self.replay(
            "light", tap(6.85, "mcp-approval-host-allow-once"),
            sql="UPDATE missing_customers SET customer_name='fixture-approved' WHERE id=1",
        )
        self.assertTrue(result["isError"])
        self.assertIn("approved MCP statement failed", result["content"][0]["text"])
        self.assert_finished(tree)
        self.assertEqual(self.customer(), "fixture-ada")
        self.audit(("allow", "rejected"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin", required=True, type=lambda path: Path(path).resolve())
    parser.add_argument("--artifacts", type=lambda path: Path(path).resolve())
    parser.add_argument("--size", default="700x560")
    parser.add_argument("--theme", choices=("light", "dark"))
    args, tests = parser.parse_known_args()
    BINARY, ARTIFACTS = args.bin, args.artifacts
    SIZE, THEME = args.size, args.theme
    if ARTIFACTS:
        ARTIFACTS.mkdir(exist_ok=True, parents=True)
    unittest.main(argv=[__file__, *tests], verbosity=2)
