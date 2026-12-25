"""Fullscreen transcript code backed by a loopback-only model fixture."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from threading import Thread

from offline import key
from scenarios import fixture, tap, visible

SQL = "SELECT customer_name FROM customers ORDER BY id;"
JSON = '{"status": "fixture"}'
PROMPT = "Show the offline examples."
DRAFT_SQL = "SELECT 'password=fixture-secret' FROM missing_tbl;"


class CodeTranscriptProvider(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        if (self.path != "/v1/chat/completions"
                or self.headers.get("Authorization") != "Bearer offline-chat-fixture"):
            self.send_error(403)
            return
        request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if not any(m.get("role") == "user" and PROMPT in m.get("content", "")
                   for m in request["messages"]):
            self.send_error(400)
            return
        content = f"Two examples.\n\n```sql\n{SQL}\n```\n\n```json\n{JSON}\n```\n"
        events = ({"choices": [{"delta": {"content": content}}]},
                  {"choices": [{"finish_reason": "stop"}]})
        payload = "".join(f"data: {json.dumps(event)}\n\n" for event in events).encode()
        payload += b"data: [DONE]\n\n"
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)


def paste(at, field, value):
    return [tap(at, field), key(at + .1, "a", cmd=True),
            {"t": at + .2, "type": "paste", "text": value}]


def profile_steps(endpoint):
    """Add one loopback-capable profile through the real Settings → AI form."""
    return [
        tap(.5, "rail-settings"), tap(1.3, "settings-nav-ai"),
        {"t": 1.8, "type": "wheel", "key": "settings-content", "dy": -1200},
        tap(2.5, "add-ai-model-button"),
        *paste(3.3, "ai-profile-form-name", "Offline transcript fixture"),
        *paste(4.1, "ai-profile-form-api-key", "offline-chat-fixture"),
        *paste(4.9, "ai-profile-form-endpoint", endpoint),
        *paste(5.7, "ai-profile-form-model", "fixture"),
        tap(6.5, "ai-profile-form-tab-safety"),
        tap(7.2, "ai-profile-form-preset-enterprise_balanced"),
        tap(7.9, "ai-profile-form-tab-basic"), tap(8.6, "ai-profile-save"),
    ]


class AiCodeFullscreenJourney:
    def test_ai_code_block_insert_replaces_editor_without_running(self):
        fixture(self.store, self.db)
        profiles = json.loads(self.store.read_text(encoding="utf-8"))
        profiles["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        before = self.db.read_bytes()
        server = ThreadingHTTPServer(("127.0.0.1", 0), CodeTranscriptProvider)
        self.addCleanup(server.server_close)
        worker = Thread(target=server.serve_forever, daemon=True)
        worker.start()
        self.addCleanup(server.shutdown)
        endpoint = f"http://127.0.0.1:{server.server_port}/v1"
        settings = self.root / "settings.json"
        settings.write_text('{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8")
        self.expect_rendered(
            self.replay(profile_steps(endpoint), until=9.5), key="ai-models-list"
        )
        transcript = [
            tap(.5, "conn-open-e2e-sqlite"), tap(2.6, "home-quick-new-query"),
            tap(3.4, "conn-toolbar-ai"), *paste(4.6, "ai-input-text", PROMPT), key(5.4, "Enter"),
            {"t": 6.4, "type": "wheel", "key": "ai-chat-message-list-viewport", "dy": 120},
        ]
        shown = self.replay(
            [*transcript, tap(7.2, "chat-bubble-content-ai-code-0-insert")],
            until=8.6, size="960x640", theme="light",
        )
        # E2E-CB-01/04/05: the inline SQL block carries Insert, the JSON
        # block does not, and Insert fills the editor without executing.
        self.expect_rendered(shown, key="chat-bubble-content-ai-code-0-insert")
        self.expect_rendered(shown, key="chat-bubble-content-ai-code-0-code", text=SQL)
        self.assertFalse(any(
            node.get("key") == "chat-bubble-content-ai-code-1-insert"
            and not node.get("exiting") for node in shown["elements"]
        ), "a JSON code block must not offer Insert to Editor")
        editors = [
            node for node in shown["elements"]
            if node.get("role") == "textbox" and node.get("text") == SQL
            and not node.get("exiting")
            and any(ancestor.get("key") == "sql-editor-scroll" and not ancestor.get("exiting")
                    and node["path"].startswith(ancestor["path"] + "/")
                    for ancestor in shown["elements"])
        ]
        self.assertEqual(len(editors), 1, "Insert to Editor must replace the query editor SQL")
        # Insert never runs the statement: the editor stays idle and no
        # result surface (rows/status) is mounted.
        self.expect_rendered(shown, key="query-idle-hint")
        self.assertFalse(any(node.get("key") in ("result-workspace", "result-status-text")
                             and not node.get("exiting") for node in shown["elements"]))
        self.assertEqual(self.db.read_bytes(), before)

    def test_ai_without_profile_shows_empty_state_and_writes_nothing(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8"
        )
        encrypted = self.root / "ai" / "profiles.enc"
        self.assertFalse(encrypted.exists(), "a fresh install must not persist AI profiles")
        settings = self.replay(
            [tap(.5, "rail-settings"), tap(1.3, "settings-nav-ai"),
             {"t": 1.8, "type": "wheel", "key": "settings-content", "dy": -1500}],
            until=3.1, size="960x640", theme="light",
        )
        # TC-AI-009: Settings → AI shows the empty state and its add entry.
        self.expect_rendered(settings, key="ai-models-empty")
        self.expect_rendered(settings, key="add-ai-model-button")
        self.expect_rendered(settings, text="Add Model", within="ai-models-empty")
        self.assertFalse(visible(settings, key="ai-models-list"))
        self.assertFalse(encrypted.exists(), "rendering the AI settings must not write profiles")
        chat = self.replay(
            [tap(.5, "conn-open-e2e-sqlite"), tap(2.6, "home-quick-new-query"),
             tap(3.4, "conn-toolbar-ai")],
            until=4.5, size="960x640", theme="light",
        )
        # TC-AI-007/008: the unconfigured panel still opens with guidance text.
        self.expect_rendered(chat, key="ai-not-configured")
        self.expect_rendered(chat, key="ai-not-configured-settings")
        self.assertTrue(any(
            node.get("key") == "ai-not-configured-text" and not node.get("exiting")
            and (node.get("text") or "").strip() for node in chat["elements"]
        ), "the unconfigured AI panel must explain how to configure a provider")
        self.assertFalse(encrypted.exists(), "opening the unconfigured AI panel must not write profiles")

    def test_failed_query_ask_in_chat_prefills_redacted_draft(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8"
        )
        self.expect_rendered(
            self.replay(profile_steps("https://example.invalid/v1"), until=9.5),
            key="ai-models-list",
        )
        tree = self.replay([
            tap(.5, "conn-open-e2e-sqlite"), tap(3, "home-quick-new-query"),
            tap(4, "sql-editor-scroll"), key(4.4, "a", cmd=True),
            {"t": 4.8, "type": "paste", "text": DRAFT_SQL},
            tap(5.6, "sql-run"),
            tap(8.2, "query-ask-in-chat"),
        ], until=10.5, size="960x640", theme="light")
        self.expect_rendered(tree, key="query-error-message")
        self.expect_rendered(tree, key="ai-chat-aside")
        self.expect_rendered(tree, key="ai-chat-panel")
        draft = "\n".join(
            node.get("text") or "" for node in tree["elements"]
            if node.get("text") and not node.get("exiting")
            and any(ancestor.get("key") == "ai-input-text" and not ancestor.get("exiting")
                    and node["path"].startswith(ancestor["path"] + "/")
                    for ancestor in tree["elements"])
        )
        # SE-AI-ERR-020/021/022/023: the draft names the engine, echoes the
        # failed SQL and the real error.
        self.assertIn("Database type: sqlite", draft)
        self.assertIn("Database: main", draft)
        self.assertIn("SELECT [REDACTED] FROM missing_tbl", draft)
        self.assertIn("no such table: missing_tbl", draft)
        self.assertIn("Error:", draft)
        # SE-AI-ERR-030/031/032: sensitive literals never reach the draft.
        self.assertIn("[REDACTED]", draft)
        self.assertNotIn("fixture-secret", draft)

    def test_ai_transcript_code_fullscreen_uses_window_and_returns_focus(self):
        fixture(self.store, self.db)
        profiles = json.loads(self.store.read_text(encoding="utf-8"))
        profiles["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        before = self.db.read_bytes()
        server = ThreadingHTTPServer(("127.0.0.1", 0), CodeTranscriptProvider)
        self.addCleanup(server.server_close)
        worker = Thread(target=server.serve_forever, daemon=True)
        worker.start()
        self.addCleanup(server.shutdown)
        endpoint = f"http://127.0.0.1:{server.server_port}/v1"
        settings = self.root / "settings.json"
        settings.write_text('{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8")
        profile = [
            tap(.5, "rail-settings"), tap(1.3, "settings-nav-ai"),
            {"t": 1.8, "type": "wheel", "key": "settings-content", "dy": -1200},
            tap(2.5, "add-ai-model-button"),
            *paste(3.3, "ai-profile-form-name", "Offline transcript fixture"),
            *paste(4.1, "ai-profile-form-api-key", "offline-chat-fixture"),
            *paste(4.9, "ai-profile-form-endpoint", endpoint),
            *paste(5.7, "ai-profile-form-model", "fixture"),
            tap(6.5, "ai-profile-form-tab-safety"),
            tap(7.2, "ai-profile-form-preset-enterprise_balanced"),
            tap(7.9, "ai-profile-form-tab-basic"), tap(8.6, "ai-profile-save"),
        ]
        self.expect_rendered(self.replay(profile, until=9.5), key="ai-models-list")
        transcript = [
            tap(.5, "conn-open-e2e-sqlite"), tap(2.6, "home-quick-new-query"),
            tap(3.4, "conn-toolbar-ai"), *paste(4.6, "ai-input-text", PROMPT), key(5.4, "Enter"),
        ]
        theme_cases = (
            ("light", 960, 640, 0, SQL), ("dark", 1440, 900, 1, JSON),
        )
        theme_mode = os.environ.get("DATAZEN_RUNE_THEME_MODE", "all")
        if theme_mode not in ("all", "light", "dark"):
            self.fail("DATAZEN_RUNE_THEME_MODE must be all, light, or dark")
        for theme, width, height, index, content in (
            case for case in theme_cases if theme_mode == "all" or case[0] == theme_mode
        ):
            with self.subTest(theme=theme, width=width):
                settings.write_text(json.dumps({"ui": {"language": "en", "themeMode": theme}}),
                                    encoding="utf-8")
                base = f"chat-bubble-content-ai-code-{index}"
                opener = f"{base}-fullscreen-toggle"
                overlay = f"{base}-fullscreen"
                expanded = [
                    *transcript,
                    {"t": 7.9, "type": "wheel", "key": "ai-chat-message-list-viewport", "dy": 120},
                    tap(8.4, opener),
                ]
                size = f"{width}x{height}"
                snap = self.artifacts / f"ai-code-fullscreen-{theme}-{size}.png" if self.artifacts else None
                shown = self.replay(expanded, until=9.6, size=size, theme=theme, snap=snap)
                self.assertEqual(self._settled_rect(shown, overlay), [0, 0, width, height])
                if index == 0:
                    self.expect_rendered(shown, text="SQLite", within=f"{base}-overlay-dialect-field-trigger")
                    self.expect_rendered(shown, key="sql-code-block-gutter-0", text="1", within=overlay)
                    self.expect_rendered(shown, text=content, within="sql-line-0")
                else:
                    self.expect_rendered(shown, key=f"{base}-overlay-code", text=content, within=overlay)
                self.expect_rendered(shown, key=f"{base}-overlay-copy", within=overlay)
                for action in (key(9.7, "Escape"), tap(9.7, f"{base}-overlay-fullscreen-toggle")):
                    dismissed = self.replay([*expanded, action], until=10.7, size=size, theme=theme)
                    self.assertFalse(visible(dismissed, key=overlay))
                    self.assertTrue(any(n.get("key") == opener and n.get("focused")
                                        for n in dismissed["elements"]))
        self.assertEqual(self.db.read_bytes(), before)
