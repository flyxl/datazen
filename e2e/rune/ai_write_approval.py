#!/usr/bin/env python3
"""Drive the stock Rune AI Agent and write review against loopback and disposable SQLite."""

import argparse
from contextlib import closing
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import sqlite3
from threading import Thread
import unittest

from offline import key
import run as native
from scenarios import fixture, tap, visible


SQL = "INSERT INTO customers VALUES (3, 'approval-fixture');"
DIALOG = "ai-write-proposal-dialog"
DENY = "ai-write-proposal-deny"
ALLOW = "ai-write-proposal-allow"
INPUT = "ai-input-text"


class FixtureProvider(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        self.connection.settimeout(10)
        if self.path != "/v1/chat/completions" or self.headers.get("Authorization") != "Bearer fixture-model-key":
            self.send_error(403)
            return
        body = self.rfile.read(int(self.headers["Content-Length"]))
        request = json.loads(body)
        messages = request["messages"]
        if b"fixture-model-key" in body or b"customers.sqlite" in body or b"fixture-ada" in body:
            self.send_error(400)
            return
        if any(message["role"] == "tool" for message in messages):
            tool_result = next(message["content"] for message in messages if message["role"] == "tool")
            if "local review is available" not in tool_result:
                self.send_error(400)
                return
            delta = {"content": "A write review is ready."}
            finish = "stop"
        else:
            tools = request.get("tools", [])
            if [tool["function"]["name"] for tool in tools] != ["propose_write"]:
                self.send_error(400)
                return
            delta = {"tool_calls": [{"index": 0, "id": "fixture-write", "function": {
                "name": "propose_write",
                "arguments": json.dumps({"connection_id": "e2e-sqlite", "database": "main", "sql": SQL}),
            }}]}
            finish = "tool_calls"
        stream = b"".join(f"data: {json.dumps(event)}\n\n".encode() for event in (
            {"choices": [{"delta": delta}]}, {"choices": [{"finish_reason": finish}]},
        )) + b"data: [DONE]\n\n"
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(stream)))
        self.end_headers()
        self.wfile.write(stream)


class AiWriteApprovalJourney(native.NativeJourneys):
    def test_native_agent_production_review_denial_and_apply(self):
        theme_mode = os.environ.get("DATAZEN_RUNE_THEME_MODE", "all")
        if theme_mode not in ("all", "light", "dark"):
            self.fail("DATAZEN_RUNE_THEME_MODE must be all, light, or dark")
        fixture(self.store, self.db)
        self.write_theme("dark" if theme_mode == "dark" else "light")
        server = ThreadingHTTPServer(("127.0.0.1", 0), FixtureProvider)
        worker = Thread(target=server.serve_forever, daemon=True)
        worker.start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        endpoint = f"http://127.0.0.1:{server.server_port}/v1"
        profile = [
            tap(.5, "rail-settings"), tap(1.3, "settings-nav-ai"),
            {"t": 1.8, "type": "wheel", "key": "settings-content", "dy": -1200},
            tap(2.5, "add-ai-model-button"),
            *fill(3.3, "ai-profile-form-name", "Local write approval fixture"),
            *fill(4.1, "ai-profile-form-api-key", "fixture-model-key"),
            *fill(4.9, "ai-profile-form-endpoint", endpoint),
            *fill(5.7, "ai-profile-form-model", "fixture"),
            tap(6.5, "ai-profile-form-tab-safety"),
            tap(7.2, "ai-profile-form-preset-enterprise_balanced"),
            tap(7.9, "ai-profile-form-tab-basic"),
            tap(8.6, "ai-profile-save"),
            {"t": 9.3, "type": "wheel", "key": "settings-content", "dy": -700},
        ]
        saved = self.replay(profile, until=10.0)
        self.expect_rendered(saved, key="ai-models-list")
        self.assertNotIn(b"fixture-model-key", (self.root / "ai/profiles.enc").read_bytes())

        opened = [
            tap(.5, "conn-open-e2e-sqlite"), tap(2.6, "home-quick-new-query"),
            tap(3.4, "conn-toolbar-ai"), tap(4.0, "ai-agent-mode-agent"),
            *fill(4.6, INPUT, "Prepare the customer change for review."),
            key(5.4, "Enter"),
        ]
        initial = self.replay(opened, until=7.3, size="960x640",
                              snap=snapshot(f"ai-write-initial-{theme_mode}"))
        self.assert_review(initial)
        self.assert_layout(initial, (960, 640))
        self.assertEqual(self.customer_ids(), [1, 2])

        denied = self.replay([*opened, key(7.4, "Escape")], until=8.3, size="960x640")
        self.assertFalse(visible(denied, key=DIALOG))
        self.assert_focused(denied, INPUT)
        self.assertEqual(self.customer_ids(), [1, 2])
        if theme_mode == "light":
            narrow_opened = [
                *opened,
                {"t": 5.9, "type": "resize", "dw": -320, "dh": -160, "dur": .4},
            ]
            profile_json = json.loads(self.store.read_text())
            profile_json["connections"][0]["readOnly"] = True
            self.store.write_text(json.dumps(profile_json), encoding="utf-8")
            readonly = self.replay(narrow_opened, until=7.3, size="960x640",
                                   snap=snapshot("ai-write-readonly-light-640x480"))
            self.assert_review(readonly)
            self.assert_layout(readonly, (640, 480))
            self.expect_rendered(readonly, key="ai-write-proposal-readonly-warning", within=DIALOG)
            blocked = self.replay([*narrow_opened, tap(7.4, ALLOW)], until=8.0, size="960x640")
            self.assert_review(blocked)
            self.expect_rendered(blocked, key="ai-write-proposal-readonly-warning", within=DIALOG)
            self.assertEqual(self.customer_ids(), [1, 2])
            cancelled_readonly = self.replay([*narrow_opened, key(7.4, "Escape")], until=8.3,
                                             size="960x640")
            self.assertFalse(visible(cancelled_readonly, key=DIALOG))
            self.assert_focused(cancelled_readonly, INPUT)
            self.assertEqual(self.customer_ids(), [1, 2])

            profile_json["connections"][0]["readOnly"] = False
            self.store.write_text(json.dumps(profile_json), encoding="utf-8")
            applied_light = self.replay([*narrow_opened, key(7.3, "Tab"), key(7.6, "Enter")], until=8.9,
                                        size="960x640",
                                        snap=snapshot("ai-write-applied-light-640x480"))
            self.assertFalse(visible(applied_light, key=DIALOG))
            self.expect_rendered(applied_light, key="ai-write-applied-receipt")
            self.assert_focused(applied_light, INPUT)
            self.assertEqual(self.customer_ids(), [1, 2, 3])
            return

        profile_json = json.loads(self.store.read_text())
        profile_json["connections"][0]["group"] = "preset:production"
        self.store.write_text(json.dumps(profile_json), encoding="utf-8")
        self.write_theme("dark")
        protected = self.replay([*opened, tap(7.4, ALLOW)], until=8.3, size="960x640",
                                snap=snapshot("ai-write-protected-dark"))
        self.assert_review(protected)
        self.expect_rendered(protected, key="ai-write-proposal-production-warning", within=DIALOG)
        self.assertEqual(self.customer_ids(), [1, 2])
        del profile_json["connections"][0]["group"]
        profile_json["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile_json), encoding="utf-8")

        narrow_opened = [
            *opened,
            {"t": 5.9, "type": "resize", "dw": -320, "dh": -160, "dur": .4},
        ]
        readonly = self.replay(narrow_opened, until=7.3, size="960x640",
                               snap=snapshot("ai-write-readonly-dark-640x480"))
        self.assert_review(readonly)
        self.assert_layout(readonly, (640, 480))
        self.expect_rendered(readonly, key="ai-write-proposal-readonly-warning", within=DIALOG)
        self.assertEqual(self.customer_ids(), [1, 2])

        blocked = self.replay([*narrow_opened, tap(7.4, ALLOW)], until=8.0, size="960x640")
        self.assert_review(blocked)
        self.expect_rendered(blocked, key="ai-write-proposal-readonly-warning", within=DIALOG)
        self.assertEqual(self.customer_ids(), [1, 2])

        cancelled_readonly = self.replay([*narrow_opened, key(7.4, "Escape")], until=8.3,
                                         size="960x640")
        self.assertFalse(visible(cancelled_readonly, key=DIALOG))
        self.assert_focused(cancelled_readonly, INPUT)
        self.assertEqual(self.customer_ids(), [1, 2])

        profile_json["connections"][0]["readOnly"] = False
        self.store.write_text(json.dumps(profile_json), encoding="utf-8")
        writable = self.replay(narrow_opened, until=7.3, size="960x640",
                               snap=snapshot("ai-write-writable-dark-640x480"))
        self.assert_review(writable)
        self.assert_layout(writable, (640, 480))
        self.assertFalse(visible(writable, key="ai-write-proposal-readonly-warning"))
        self.assertEqual(self.customer_ids(), [1, 2])

        applied = self.replay([*narrow_opened, key(7.3, "Tab"), key(7.6, "Enter")],
                              until=8.9, size="960x640",
                              snap=snapshot("ai-write-applied-dark-640x480"))
        self.assertFalse(visible(applied, key=DIALOG))
        self.expect_rendered(applied, key="ai-write-applied-receipt")
        self.expect_rendered(applied, text="Write applied: 1 row(s) affected", within="ai-write-applied-receipt")
        self.assert_focused(applied, INPUT)
        self.assertEqual(self.customer_ids(), [1, 2, 3])
        audit = (self.root / "ai/write-audit.jsonl").read_text()
        decisions = [json.loads(line) for line in audit.splitlines()]
        self.assertTrue(any(row["decision"] == "denied" for row in decisions))
        self.assertTrue(any(row["decision"] == "applied" and row["rowCount"] == 1 for row in decisions))
        self.assertNotIn("approval-fixture", audit)
        self.assertNotIn("fixture-model-key", audit)

    def write_theme(self, theme):
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": theme}}), encoding="utf-8",
        )

    def assert_review(self, tree):
        self.expect_rendered(tree, key=DIALOG)
        self.expect_rendered(tree, key="ai-write-proposal-connection", text="e2e-sqlite", within=DIALOG)
        self.expect_rendered(tree, key="ai-write-proposal-database", text="main", within=DIALOG)
        self.expect_rendered(tree, key="ai-write-proposal-sql-text", text=SQL, within=DIALOG)
        self.expect_rendered(tree, key="ai-write-proposal-impact", within=DIALOG)
        self.expect_rendered(tree, key=DENY, within=DIALOG)
        self.expect_rendered(tree, key=ALLOW, within=DIALOG)
        self.assert_focused(tree, DENY)

    def assert_layout(self, tree, viewport):
        self.assertEqual(tuple(tree["viewport"]), viewport)
        nodes = {node.get("key"): node for node in tree["elements"] if not node.get("exiting")}
        dialog = nodes[DIALOG]["rect"]
        deny = nodes[DENY]["rect"]
        allow = nodes[ALLOW]["rect"]
        self.assertGreaterEqual(dialog[0], 0)
        self.assertGreaterEqual(dialog[1], 0)
        self.assertLessEqual(dialog[0] + dialog[2], viewport[0])
        self.assertLessEqual(dialog[1] + dialog[3], viewport[1])
        self.assertAlmostEqual(dialog[0] + dialog[2] / 2, viewport[0] / 2, delta=1)
        self.assertAlmostEqual(dialog[1] + dialog[3] / 2, viewport[1] / 2, delta=1)
        self.assertLess(deny[0], allow[0])
        self.assertAlmostEqual(deny[1], allow[1], delta=1)
        for button in (deny, allow):
            self.assertGreaterEqual(button[0], dialog[0])
            self.assertLessEqual(button[0] + button[2], dialog[0] + dialog[2])
            self.assertLessEqual(button[1] + button[3], dialog[1] + dialog[3])

    def assert_focused(self, tree, target):
        paths = {node["path"] for node in tree["elements"]
                 if node.get("key") == target and not node.get("exiting")}
        self.assertTrue(any(node.get("focused") and not node.get("exiting")
                            and any(node["path"] == path or node["path"].startswith(path + "/") for path in paths)
                            for node in tree["elements"]), target)

    def customer_ids(self):
        with closing(sqlite3.connect(self.db)) as db:
            return [row[0] for row in db.execute("SELECT id FROM customers ORDER BY id")]


def fill(at, field, value):
    return [tap(at, field), key(at + .1, "a", cmd=True), {"t": at + .2, "type": "paste", "text": value}]


def snapshot(name):
    return native.ARTIFACTS / f"{name}.png" if native.ARTIFACTS else None


def main():
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument("binary", type=Path)
    args.add_argument("--artifacts", type=Path)
    selected = args.parse_args()
    native.BINARY = selected.binary.resolve(strict=True)
    native.ARTIFACTS = selected.artifacts.resolve() if selected.artifacts else None
    if native.ARTIFACTS:
        native.ARTIFACTS.mkdir(parents=True, exist_ok=True)
    suite = unittest.TestSuite([AiWriteApprovalJourney("test_native_agent_production_review_denial_and_apply")])
    return 0 if unittest.TextTestRunner(verbosity=2).run(suite).wasSuccessful() else 1


if __name__ == "__main__":
    raise SystemExit(main())
