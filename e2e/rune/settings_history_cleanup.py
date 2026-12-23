"""Real Settings cleanup confirmation in light and dark with synthetic history."""
import json
from datetime import datetime, timedelta, timezone
import sys

from offline import key
from scenarios import tap, visible
from sql_formatter import node


class HistoryCleanupJourney:
    def test_unix_query_retention_review_cancel_and_clear_only_query_history(self):
        if sys.platform not in ("linux", "darwin"):
            self.skipTest("secure query-history retention is supported on Unix")
        settings = self.root / "settings.json"
        query = self.root / "query-history.json"
        workflows = self.root / "workflow-run-history.json"
        workflow_bytes = b" []\n"
        workflows.write_bytes(workflow_bytes)
        now = datetime.now(timezone.utc)
        seed = {
            "connectionId": "cleanup-fixture",
            "database": "main",
            "schema": None,
            "executionTimeMs": 5,
            "rowsAffected": 1,
            "success": True,
            "errorMessage": None,
        }
        original = json.dumps([
            {**seed, "id": "query-old", "sql": "SELECT 'old';",
             "executedAt": (now - timedelta(days=45)).isoformat()},
            {**seed, "id": "query-recent", "sql": "SELECT 'recent';",
             "executedAt": (now - timedelta(days=1)).isoformat()},
        ], indent=2).encode()
        route = [tap(.55, "rail-settings"), tap(1.5, "settings-nav-behavior")]

        for theme, size in (("light", "1440x900"), ("dark", "960x640")):
            with self.subTest(theme=theme, viewport=size):
                settings.write_text(
                    json.dumps({"ui": {"language": "en", "themeMode": theme},
                                "owner": {"keep": True}}),
                    encoding="utf-8",
                )
                settings_before = settings.read_bytes()
                query.write_bytes(original)
                width, height = (int(value) for value in size.split("x"))
                viewport = {"theme": theme, "size": size}

                finite_review = [*route, tap(2.2, "data-cleanup-choose-query"),
                                 tap(2.8, "data-cleanup-query-preset-30"),
                                 tap(3.4, "data-cleanup-query-review")]
                snapshot = self.artifacts / f"cleanup-query-review-{theme}.png" \
                    if self.artifacts else None
                pending = self.replay(finite_review, until=4.5, snap=snapshot, **viewport)
                self.expect_rendered(pending, key="data-cleanup-query-section")
                self.expect_rendered(pending, key="data-cleanup-query-confirm")
                message = next(e["text"] for e in pending["elements"]
                               if e.get("key") == "data-cleanup-query-confirm-message")
                self.assertIn("delete 1 local query history entries", message)
                x, y, dialog_width, dialog_height = node(
                    pending, "data-cleanup-query-confirm"
                )["rect"]
                self.assertEqual(dialog_width, 512)
                self.assertAlmostEqual(x + dialog_width / 2, width / 2, delta=1)
                self.assertAlmostEqual(y + dialog_height / 2, height / 2, delta=1)
                self.assertLessEqual(x + dialog_width, width)
                self.assertLessEqual(y + dialog_height, height)
                self.assertEqual(query.read_bytes(), original,
                                 "review must not mutate query history")

                canceled = self.replay(
                    [*finite_review, tap(5.0, "data-cleanup-query-cancel")],
                    until=6.0, **viewport,
                )
                self.assertFalse(visible(canceled, key="data-cleanup-query-confirm"))
                self.assertEqual(query.read_bytes(), original,
                                 "cancel must preserve exact history bytes")

                retained = self.replay(
                    [*finite_review, tap(5.0, "data-cleanup-query-accept")],
                    until=6.0, **viewport,
                )
                self.expect_rendered(retained, key="data-cleanup-query-status")
                self.assertEqual([row["id"] for row in json.loads(query.read_bytes())],
                                 ["query-recent"])
                self.assertEqual(workflows.read_bytes(), workflow_bytes)
                self.assertEqual(settings.read_bytes(), settings_before)

                query.write_bytes(original)
                clear_review = [*route, tap(2.2, "data-cleanup-choose-query"),
                                tap(2.8, "data-cleanup-query-clear-all"),
                                tap(3.4, "data-cleanup-query-review")]
                clear_pending = self.replay(clear_review, until=4.5, **viewport)
                self.expect_rendered(clear_pending, key="data-cleanup-query-confirm")
                clear_message = next(e["text"] for e in clear_pending["elements"]
                                     if e.get("key") == "data-cleanup-query-confirm-message")
                self.assertIn("delete all 2 reviewed local query history entries", clear_message)
                self.assertEqual(query.read_bytes(), original)
                clear_canceled = self.replay(
                    [*clear_review, key(5.0, "Escape")], until=6.0, **viewport
                )
                self.assertFalse(visible(clear_canceled, key="data-cleanup-query-confirm"))
                self.assertEqual(query.read_bytes(), original,
                                 "Escape must preserve exact history bytes")

                cleared = self.replay(
                    [*clear_review, tap(5.0, "data-cleanup-query-accept")],
                    until=6.0, **viewport,
                )
                self.expect_rendered(cleared, key="data-cleanup-query-status")
                self.assertEqual(json.loads(query.read_bytes()), [])
                self.assertEqual(workflows.read_bytes(), workflow_bytes)
                self.assertEqual(settings.read_bytes(), settings_before)

    def test_workflow_cleanup_review_theme_cancel_and_persist(self):
        history = self.root / "workflow-run-history.json"
        query = self.root / "query-history.json"
        settings = self.root / "settings.json"
        settings.write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        settings_before = settings.read_bytes()
        query.write_bytes(b" [ ] \n")
        now = datetime.now(timezone.utc)
        rows = [
            {
                "id": ident,
                "workflowId": "cleanup-fixture",
                "workflowName": "Cleanup fixture",
                "variables": {},
                "result": {"success": True, "finalOutput": "", "steps": [], "totalTimeMs": 5},
                "createdAt": (now - timedelta(days=age)).isoformat(),
            }
            for ident, age in (("old-run", 45), ("recent-run", 1))
        ]
        initial = json.dumps(rows, indent=2).encode()
        route = [tap(.55, "rail-settings"), tap(1.5, "settings-nav-behavior")]
        for theme, width, height in (("light", 1440, 900), ("dark", 960, 640)):
            with self.subTest(theme=theme, viewport=f"{width}x{height}"):
                history.write_bytes(initial)
                viewport = {"theme": theme, "size": f"{width}x{height}"}
                opening = self.replay(route, until=2.4, **viewport)
                scope = [tap(2.55, "data-cleanup-scope-workflow")] if visible(
                    opening, key="data-cleanup-shared-scope"
                ) else []
                review = [*route, *scope, tap(3.25, "data-cleanup-workflow-run")]
                snapshot = self.artifacts / f"cleanup-review-{theme}.png" \
                    if self.artifacts else None
                pending = self.replay(review, until=4.2, snap=snapshot, **viewport)
                self.expect_rendered(pending, key="data-cleanup-workflow-confirm-title")
                x, y, dialog_width, dialog_height = node(
                    pending, "data-cleanup-workflow-confirm"
                )["rect"]
                self.assertEqual(dialog_width, 512, "match the React confirmation panel width")
                self.assertAlmostEqual(x + dialog_width / 2, width / 2, delta=1)
                self.assertAlmostEqual(y + dialog_height / 2, height / 2, delta=1)
                close = node(pending, "data-cleanup-workflow-cancel")
                accept = node(pending, "data-cleanup-workflow-accept")
                self.assertLess(close["rect"][0], accept["rect"][0])
                for control in (close, accept):
                    x, y, w, h = control["rect"]
                    self.assertGreater(w * h, 0)
                    self.assertGreaterEqual(min(x, y), 0)
                    self.assertLessEqual(x + w, width)
                    self.assertLessEqual(y + h, height)
                self.assertIn("UTC", node(pending, "data-cleanup-workflow-confirm-message")["text"])
                self.assertEqual(history.read_bytes(), initial)
                canceled = self.replay(
                    [*review, key(4.45, "Escape")], until=5.4, **viewport
                )
                self.assertFalse(visible(canceled, key="data-cleanup-workflow-accept"))
                self.assertEqual(history.read_bytes(), initial)
                saved = self.replay(
                    [*review, tap(4.45, "data-cleanup-workflow-accept")],
                    until=5.4,
                    **viewport,
                )
                self.expect_rendered(saved, key="data-cleanup-workflow-success")
                retained = history.read_bytes()
                self.assertEqual([row["id"] for row in json.loads(retained)], ["recent-run"])
                reopened = self.replay(
                    [tap(.55, "rail-workflows"), tap(2, "workflow-side-tab-history")],
                    until=3.3,
                    **viewport,
                )
                self.expect_rendered(reopened, key="workflow-history-list-item-recent-run")
                self.assertFalse(visible(reopened, key="workflow-history-list-item-old-run"))
                self.assertEqual(history.read_bytes(), retained)
                self.assertEqual(query.read_bytes(), b" [ ] \n")
                self.assertEqual(settings.read_bytes(), settings_before)

    def test_dark_combined_cleanup_review_cancel_escape_and_commit_both_scopes(self):
        settings = self.root / "settings.json"
        settings.write_text(
            '{"ui":{"language":"en","themeMode":"dark"},"owner":{"keep":true}}',
            encoding="utf-8",
        )
        settings_before = settings.read_bytes()
        query = self.root / "query-history.json"
        workflows = self.root / "workflow-run-history.json"
        definitions = self.root / "workflows.json"
        definitions_before = b" []\n"
        definitions.write_bytes(definitions_before)
        now = datetime.now(timezone.utc)
        query_rows = [
            {
                "id": ident,
                "connectionId": "cleanup-fixture",
                "database": "main",
                "schema": None,
                "executionTimeMs": 5,
                "rowsAffected": 1,
                "success": True,
                "errorMessage": None,
                "sql": f"SELECT '{ident}';",
                "executedAt": (now - timedelta(days=age)).isoformat(),
            }
            for ident, age in (("combined-old-query", 45), ("combined-recent-query", 1))
        ]
        workflow_rows = [
            {
                "id": ident,
                "workflowId": "combined-cleanup-fixture",
                "workflowName": "Combined cleanup fixture",
                "variables": {},
                "result": {
                    "success": True,
                    "finalOutput": "",
                    "steps": [],
                    "totalTimeMs": 5,
                },
                "createdAt": (now - timedelta(days=age)).isoformat(),
            }
            for ident, age in (("combined-old-workflow", 45), ("combined-recent-workflow", 1))
        ]
        initial_query = json.dumps(query_rows, indent=2).encode()
        initial_workflow = json.dumps(workflow_rows, indent=2).encode()
        query.write_bytes(initial_query)
        workflows.write_bytes(initial_workflow)
        route_to_scope = [tap(.55, "rail-settings"), tap(1.5, "settings-nav-behavior")]
        opening = self.replay(route_to_scope, until=2.2, theme="dark", size="960x640")
        if not visible(opening, key="data-cleanup-shared-scope"):
            self.skipTest("this Native target does not expose the combined retention scope")
        route = [
            *route_to_scope,
            tap(2.25, "data-cleanup-scope-query"),
            tap(2.7, "data-cleanup-scope-workflow"),
            tap(3.2, "data-cleanup-both-review"),
        ]
        viewport = {"theme": "dark", "size": "960x640"}
        snapshot = self.artifacts / "cleanup-combined-review-dark.png" \
            if self.artifacts else None
        review = self.replay(route, until=4.3, snap=snapshot, **viewport)
        self.expect_rendered(review, key="data-cleanup-both-confirm")
        message = node(review, "data-cleanup-both-confirm-message")["text"]
        self.assertIn("UTC", message)
        self.assertIn("1", message)
        x, y, width, height = node(review, "data-cleanup-both-confirm")["rect"]
        self.assertEqual(width, 512)
        self.assertAlmostEqual(x + width / 2, 480, delta=1)
        self.assertAlmostEqual(y + height / 2, 320, delta=1)
        self.assertEqual(query.read_bytes(), initial_query)
        self.assertEqual(workflows.read_bytes(), initial_workflow)

        canceled = self.replay(
            [*route, tap(4.8, "data-cleanup-both-cancel")], until=6.2, **viewport
        )
        self.assertFalse(visible(canceled, key="data-cleanup-both-confirm"))
        self.expect_rendered(canceled, key="data-cleanup-both-review")
        self.assertEqual(query.read_bytes(), initial_query)
        self.assertEqual(workflows.read_bytes(), initial_workflow)

        escaped = self.replay([*route, key(4.8, "Escape")], until=6.2, **viewport)
        self.assertFalse(visible(escaped, key="data-cleanup-both-confirm"))
        self.expect_rendered(escaped, key="data-cleanup-both-review")
        self.assertEqual(query.read_bytes(), initial_query)
        self.assertEqual(workflows.read_bytes(), initial_workflow)

        committed = self.replay(
            [*route, tap(4.8, "data-cleanup-both-accept")], until=6.8, **viewport
        )
        self.expect_rendered(committed, key="data-cleanup-both-query-result")
        self.expect_rendered(committed, key="data-cleanup-both-workflow-result")
        self.assertEqual(
            [row["id"] for row in json.loads(query.read_bytes())],
            ["combined-recent-query"],
        )
        self.assertEqual(
            [row["id"] for row in json.loads(workflows.read_bytes())],
            ["combined-recent-workflow"],
        )
        self.assertEqual(definitions.read_bytes(), definitions_before)
        self.assertEqual(settings.read_bytes(), settings_before)
