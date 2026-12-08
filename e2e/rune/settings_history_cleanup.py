"""Real Settings cleanup confirmation in light and dark with synthetic history."""
import json
from datetime import datetime, timedelta, timezone

from offline import key
from scenarios import tap, visible
from sql_formatter import node


class HistoryCleanupJourney:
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
                "id": ident, "workflowId": "cleanup-fixture", "workflowName": "Cleanup fixture",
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
                snapshot = self.artifacts / f"cleanup-review-{theme}.png" if self.artifacts else None
                pending = self.replay(review, until=4.2, snap=snapshot, **viewport)
                self.expect_rendered(pending, key="data-cleanup-workflow-confirm-title")
                x, y, dialog_width, dialog_height = node(pending, "data-cleanup-workflow-confirm")["rect"]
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
                canceled = self.replay([*review, key(4.45, "Escape")], until=5.4, **viewport)
                self.assertFalse(visible(canceled, key="data-cleanup-workflow-accept"))
                self.assertEqual(history.read_bytes(), initial)
                saved = self.replay(
                    [*review, tap(4.45, "data-cleanup-workflow-accept")], until=5.4, **viewport
                )
                self.expect_rendered(saved, key="data-cleanup-workflow-success")
                retained = history.read_bytes()
                self.assertEqual([row["id"] for row in json.loads(retained)], ["recent-run"])
                reopened = self.replay(
                    [tap(.55, "rail-workflows"), tap(2, "workflow-side-tab-history")],
                    until=3.3, **viewport,
                )
                self.expect_rendered(reopened, key="workflow-history-list-item-recent-run")
                self.assertFalse(visible(reopened, key="workflow-history-list-item-old-run"))
                self.assertEqual(history.read_bytes(), retained)
                self.assertEqual(query.read_bytes(), b" [ ] \n")
                self.assertEqual(settings.read_bytes(), settings_before)
