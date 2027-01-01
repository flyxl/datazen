"""Fullscreen transcript code backed by a loopback-only model fixture."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from contextlib import closing
import json
import os
import sqlite3
from threading import Thread

from offline import key
from query_editor_assertions import sql_document
from scenarios import fixture, tap, visible

SQL = "SELECT customer_name FROM customers ORDER BY id;"
JSON = '{"status": "fixture"}'
PROMPT = "Show the offline examples."
DRAFT_SQL = "SELECT 'password=fixture-secret' FROM missing_tbl;"
NL_PREVIEW_PROMPT = "List customer names in ID order."
NL_PREVIEW_SQL = "SELECT customer_name\nFROM customers\nORDER BY id;"


class CodeTranscriptProvider(BaseHTTPRequestHandler):
    prompt = PROMPT
    content = f"Two examples.\n\n```sql\n{SQL}\n```\n\n```json\n{JSON}\n```\n"

    def valid_request(self, request):
        return any(m.get("role") == "user" and self.prompt in m.get("content", "")
                   for m in request["messages"])

    def log_message(self, *_):
        pass

    def do_POST(self):
        if (self.path != "/v1/chat/completions"
                or self.headers.get("Authorization") != "Bearer offline-chat-fixture"):
            self.send_error(403)
            return
        request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if not self.valid_request(request):
            self.send_error(400)
            return
        events = ({"choices": [{"delta": {"content": self.content}}]},
                  {"choices": [{"finish_reason": "stop"}]})
        payload = "".join(f"data: {json.dumps(event)}\n\n" for event in events).encode()
        payload += b"data: [DONE]\n\n"
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)


class SqlPreviewProvider(CodeTranscriptProvider):
    prompt = NL_PREVIEW_PROMPT
    content = f"```sql\n{NL_PREVIEW_SQL}\n```"

    def valid_request(self, request):
        # SQL generation may read its authorized schema, but the provider
        # must not be offered database execution/write tools.
        if not super().valid_request(request) or request.get("tools"):
            return False
        self.server.preview_requests.append(request)
        return True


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

    def test_nl2sql_real_generated_preview_and_copy_never_run_sql(self):
        """Actual generated preview/paste from a loopback-only SQL provider."""
        fixture(self.store, self.db)
        profiles = json.loads(self.store.read_text(encoding="utf-8"))
        profiles["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        before = self.db.read_bytes()
        server = ThreadingHTTPServer(("127.0.0.1", 0), SqlPreviewProvider)
        server.preview_requests = []
        self.addCleanup(server.server_close)
        worker = Thread(target=server.serve_forever, daemon=True)
        worker.start()
        self.addCleanup(server.shutdown)
        endpoint = f"http://127.0.0.1:{server.server_port}/v1"
        settings = self.root / "settings.json"
        settings.write_text('{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8")
        self.expect_rendered(
            self.replay(profile_steps(endpoint), until=9.5, theme="light", size="1440x900",
                        timeout=120), key="ai-models-list"
        )

        history = self.root / "query-history.json"
        history_before = history.read_bytes() if history.exists() else None
        # Exactly one real Generate. Copy is the actual button, then clear
        # the panel and editor and use the real clipboard keyboard shortcut.
        route = [tap(.5, "conn-open-e2e-sqlite"), tap(3.0, "home-quick-new-query"),
                 tap(4.0, "query-nl2sql-toggle"),
                 *paste(4.6, "ai-input-text", NL_PREVIEW_PROMPT),
                 tap(5.8, "nl2sql-generate"),
                 tap(10.0, "nl2sql-copy"), tap(10.6, "nl2sql-clear"),
                 tap(11.2, "sql-editor-scroll"), key(11.6, "a", cmd=True),
                 key(11.9, "Backspace"), key(12.8, "v", cmd=True)]
        result = self.replay(route, until=14.0, checkpoints=(9.3, 12.3),
                             size="1440x900", theme="light", timeout=120)
        preview, empty_editor = (json.loads((self.root / f"tree.{i}.json").read_bytes())
                                 for i in range(2))
        if self.artifacts:
            for i, label in enumerate(("generated", "cleared-editor")):
                (self.artifacts / f"{self._testMethodName}-{label}.tree.json").write_bytes(
                    (self.root / f"tree.{i}.json").read_bytes())
        self.expect_rendered(preview, key="nl2sql-preview-card")
        for index, line in enumerate(NL_PREVIEW_SQL.splitlines()):
            self.expect_rendered(preview, text=line, within="nl2sql-preview-card")
            self.expect_rendered(preview, key=f"sql-code-block-gutter-{index}",
                                 text=str(index + 1), within="nl2sql-preview-card")
        self.expect_rendered(preview, key="nl2sql-copy")
        self.assertEqual(sql_document(preview), NL_PREVIEW_SQL)
        self.assertFalse(visible(empty_editor, key="nl2sql-preview-card"))
        self.assertEqual(sql_document(empty_editor), "")
        self.assertEqual(sql_document(result), NL_PREVIEW_SQL)
        self.assertFalse(visible(result, key="nl2sql-preview-card"))
        for tree in (preview, empty_editor, result):
            self.expect_rendered(tree, key="query-idle-hint")
            self.assertFalse(visible(tree, key="result-workspace"))
            self.assertFalse(visible(tree, key="result-status-text"))
        self.assertEqual(len(server.preview_requests), 1)
        request = server.preview_requests[0]
        self.assertFalse(request.get("tools"))
        self.assertIn("customers", json.dumps(request["messages"]))
        self.assertNotIn(str(self.db), json.dumps(request["messages"]))
        self.assertEqual(history.read_bytes() if history.exists() else None, history_before)
        self.assertEqual(self.db.read_bytes(), before)
        for suffix in ("-journal", "-wal", "-shm"):
            self.assertFalse(self.db.with_name(self.db.name + suffix).exists())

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

    def test_local_ai_context_chips_follow_the_owned_real_query_without_sending(self):
        fixture(self.store, self.db)
        with closing(sqlite3.connect(self.db)) as db, db:
            db.executemany("INSERT INTO customers VALUES (?, ?)",
                           [(i, f"fixture-{i}") for i in range(3, 8)])
        profiles = json.loads(self.store.read_text(encoding="utf-8"))
        profiles["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        before = self.db.read_bytes()
        requests = []

        class NoSendProvider(BaseHTTPRequestHandler):
            def log_message(self, *_):
                pass

            def do_GET(self):
                requests.append("GET")
                self.send_error(403)

            def do_POST(self):
                requests.append("POST")
                self.send_error(403)

        server = ThreadingHTTPServer(("127.0.0.1", 0), NoSendProvider)
        self.addCleanup(server.server_close)
        worker = Thread(target=server.serve_forever, daemon=True)
        worker.start()
        self.addCleanup(server.shutdown)
        endpoint = f"http://127.0.0.1:{server.server_port}/v1"
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8"
        )
        opts = {"size": "1440x900", "theme": "light", "fps": 15, "timeout": 180}
        self.expect_rendered(self.replay(profile_steps(endpoint), until=9.5, **opts),
                             key="ai-models-list")
        self.assertEqual(requests, [], "saving the disposable profile is not a model request")
        columns = ["id", "NULL AS nil", "'' AS blank", "customer_name",
                   "printf('%0600d', id) AS long_value"]
        columns.extend(f"'fixture-{i}' AS c{i}" for i in range(20))
        sql = "SELECT " + ", ".join(columns) + " FROM customers ORDER BY id"
        steps = [
            tap(.5, "conn-open-e2e-sqlite"), tap(3, "home-quick-new-query"),
            *paste(4.0, "sql-editor-scroll", sql), tap(5.7, "sql-run"),
            tap(8.5, "conn-toolbar-ai"),
            tap(11.3, "ai-auto-context-result-remove"),
            *paste(13.7, "sql-editor-scroll", "SELECT id, customer_name FROM customers WHERE id=7"),
            tap(15.1, "sql-run"),
            tap(18.2, "conn-toolbar-new-query"),
            *paste(20.6, "sql-editor-scroll", "SELECT id FROM missing_fixture_table"),
            tap(22.0, "sql-run"),
        ]
        failed = self.replay(steps, until=25.5, checkpoints=(10.4, 12.7, 17.3, 19.9), **opts,
                             snap=self.artifacts / "local-ai-context-terminal-error.png" if self.artifacts else None)
        first, removed, changed, new_editor = [
            json.loads((self.root / f"tree.{i}.json").read_text(encoding="utf-8")) for i in range(4)
        ]
        self.expect_rendered(first, key="ai-chat-panel")
        self.expect_rendered(first, key="ai-auto-context-sql")
        self.expect_rendered(first, key="ai-auto-context-result")
        self.expect_rendered(first, text="1", within="result-cell-0-0")
        self.assertFalse(visible(first, key="ai-auto-context-error"))
        self.assertFalse(visible(removed, key="ai-auto-context-result"),
                         "an unchanged host result never restores the removed chip")
        self.expect_rendered(removed, key="ai-auto-context-sql")
        self.expect_rendered(changed, key="ai-auto-context-result")
        self.expect_rendered(changed, text="7", within="result-cell-0-0")
        self.assertFalse(visible(new_editor, key="ai-auto-context-result"),
                         "a new editor cannot inherit the parked result chip")
        self.expect_rendered(failed, key="query-error-message")
        self.expect_rendered(failed, key="ai-auto-context-error")
        self.assertFalse(visible(failed, key="ai-auto-context-result"))
        self.assertEqual(requests, [], "rendering local context has sent no provider request")
        self.assertEqual(self.db.read_bytes(), before)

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

    def test_failed_query_explain_after_relaunch_applies_without_running(self):
        for name in ("HOME", "TMPDIR"):
            home = self.root / name
            home.mkdir(mode=0o700)
            self.env[name] = str(home)
        fixture(self.store, self.db)
        # A read-only real SQLite profile removes unrelated WAL header changes
        # from the exact source-file witness (as existing AI E2E fixtures do).
        profile = json.loads(self.store.read_text())
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile))
        before = self.db.read_bytes()
        SUGGESTION = "SELECT customer_name FROM customers;"
        EXPLANATION = "Use the available customers table for the requested names."
        CHANGE = "Replace the missing table with customers."
        received = []
        class Provider(BaseHTTPRequestHandler):
            def log_message(self, *_):
                pass
            def do_POST(self):
                body = self.rfile.read(int(self.headers["Content-Length"]))
                received.append((self.path, self.headers.get("Authorization"), json.loads(body)))
                diagnosis = json.dumps({"explanation": EXPLANATION, "suggestedSql": SUGGESTION,
                                        "changes": [CHANGE]})
                payload = json.dumps({"id": "diagnosis-fixture", "object": "chat.completion",
                                      "model": "fixture", "choices": [{"index": 0,
                                      "message": {"role": "assistant", "content": diagnosis},
                                      "finish_reason": "stop"}]}).encode()
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(payload)))
                self.end_headers()
                self.wfile.write(payload)
            def do_GET(self):
                received.append((self.path, self.headers.get("Authorization"), None))
                self.send_error(403)
        server = ThreadingHTTPServer(("127.0.0.1", 0), Provider)
        self.addCleanup(server.server_close)
        Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.shutdown)
        endpoint = f"http://127.0.0.1:{server.server_port}/v1"
        (self.root / "settings.json").write_text('{"ui":{"language":"en","themeMode":"light"}}')
        saved_profile = self.replay(profile_steps(endpoint), until=9.5)
        self.expect_rendered(saved_profile, key="ai-models-list")
        self.expect_rendered(saved_profile, text="Offline transcript fixture")
        self.assertEqual(received, [], "saving a model does not invoke it")
        history = self.root / "query-history.json"
        recorded = []
        def capture_history():
            recorded.append(history.read_bytes() if history.exists() else None)
        actions = [tap(.5, "conn-open-e2e-sqlite"), tap(3, "home-quick-new-query"),
                   tap(4, "sql-editor-scroll"), key(4.4, "a", cmd=True),
                   {"t": 4.8,"type": "paste", "text": DRAFT_SQL}, tap(5.6, "sql-run"),
                   tap(8.2, "query-explain-error"),
                   {"t": 11.7, "type": "mark", "name": "before-apply"},
                   tap(12.5, "diagnosis-panel-apply")]
        # Every replay restarts the app. Do not revisit Settings or chat:
        # explicit Explain must resolve the saved model in this fresh instance.
        final = self.replay(actions, until=14.5, size="1440x900", theme="light",
                            checkpoints=(7.6, 11.5), marker_callbacks={"before-apply": capture_history})
        if self.artifacts:
            for index in range(2):
                (self.artifacts / f"{self._testMethodName}-checkpoint-{index}.tree.json").write_bytes(
                    (self.root / f"tree.{index}.json").read_bytes(),
                )
        failure = json.loads((self.root / "tree.0.json").read_bytes())
        proposed = json.loads((self.root / "tree.1.json").read_bytes())
        self.expect_rendered(failure, key="query-error-message")
        self.expect_rendered(failure, key="query-explain-error")
        self.expect_rendered(proposed, key="diagnosis-panel-explanation-text", text=EXPLANATION)
        self.expect_rendered(proposed, key="diagnosis-panel-suggested-sql", text=SUGGESTION)
        self.expect_rendered(proposed, key="diagnosis-panel-apply")
        self.expect_rendered(proposed, text=DRAFT_SQL, within="sql-editor-scroll")
        self.expect_rendered(final, text=SUGGESTION, within="sql-editor-scroll")
        self.assertFalse(visible(final, key="diagnosis-panel"), "Apply closes diagnosis")
        self.expect_rendered(final, key="query-error-message")
        self.assertFalse(visible(final, text="fixture-ada", within="result-cell-0-0"),
                         "Apply does not run the SELECT or publish results")
        self.assertEqual(len(recorded), 1)
        self.assertEqual(history.read_bytes() if history.exists() else None, recorded[0],
                         "Apply adds no query-history receipt")
        self.assertEqual(len(received), 1, "only explicit Explain sends one provider request")
        path, authorization, body = received[0]
        self.assertEqual(path, "/v1/chat/completions")
        self.assertEqual(authorization, "Bearer offline-chat-fixture")
        self.assertFalse(body.get("tools"), "diagnosis does not dispatch tools")
        wire = json.dumps(body, ensure_ascii=False)
        self.assertIn("missing_tbl", wire)
        self.assertIn("customers", wire)
        self.assertIn("[REDACTED]", wire)
        self.assertNotIn("fixture-secret", wire)
        self.assertNotIn("offline-chat-fixture", wire)
        self.assertNotIn(str(self.db), wire)
        with closing(sqlite3.connect(f"file:{self.db}?mode=ro", uri=True)) as db:
            self.assertEqual(db.execute("SELECT customer_name FROM customers ORDER BY id").fetchall(),
                             [("fixture-ada",), ("fixture-lin",)])
        self.assertEqual(self.db.read_bytes(), before)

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
