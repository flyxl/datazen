"""Run history opened from the stock migration tool headers."""
import json

from offline import key
from scenarios import open_tool_steps, tap, visible


RUN_HISTORY = "migration-history-open"
HISTORY_DIALOG = "migration-run-history-dialog"
SOURCE = "fixture-private-source"
TARGET = "fixture-private-target"
PROFILE = "b6369f95-f7fc-43e5-8c66-826b5807e0aa"


def _stored_run(identifier, operation, *, committed, outcome, status="completed",
                rollback="notRequired", summary=None, profile=False):
    return {
        "id": identifier,
        "operation": operation,
        "status": status,
        "outcome": outcome,
        "phase": "finished",
        "profileId": PROFILE if profile else None,
        "profileRevision": "2026-11-29T09:00:00Z" if profile else None,
        "sourceConnectionId": SOURCE,
        "targetConnectionId": TARGET,
        "startedAt": "2026-11-29T10:00:00Z",
        "finishedAt": "2026-11-29T10:01:00Z",
        "selectedCount": 3,
        "committedCount": committed,
        "failedCount": 0,
        "conflictCount": 0,
        "cancelled": False,
        "rollbackOutcome": rollback,
        "errorSummary": summary,
    }


class MigrationHistoryJourneys:
    def test_migration_history_scopes_saved_runs_to_each_narrow_tool_header(self):
        sync_summary = "Commit or rollback could not be confirmed. Compare current data before continuing."
        cases = [
            ("data-transfer", _stored_run("6dcd618c-d3b0-4ee3-ac25-3ddfd2581646", "dataTransfer",
                                          committed=1, outcome="success")),
            ("schema-diff", _stored_run("738924f6-065b-4007-b95a-50c7f0da13da", "schemaDiff",
                                        committed=2, outcome="success", summary=SOURCE)),
            ("data-sync", _stored_run("d186c27d-4e8b-4691-a245-f94dcb96b076", "dataSync",
                                      committed=0, outcome="unknown", status="failed",
                                      rollback="unknown", summary=sync_summary, profile=True)),
        ]
        history = self.root / "migration-runs.json"
        original = json.dumps([run for _, run in cases]).encode("utf-8")
        history.write_bytes(original)
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        for tool, run in cases:
            with self.subTest(tool=tool):
                identifier = run["id"]
                opener = [*open_tool_steps(.5, 1.2, tool), tap(2.3, RUN_HISTORY)]
                selected = [*opener, key(3.6, "Tab"), key(3.85, "Enter")]
                tree = self.replay(selected, until=4.7, size="960x640")
                self.expect_rendered(tree, key=f"migration-run-status-{identifier}",
                                     text=f"{run['status']} · finished")
                self.expect_rendered(tree, key=f"migration-run-count-{identifier}",
                                     text=f"{run['committedCount']}/3")
                self.expect_rendered(tree, key="migration-run-detail-outcome",
                                     text=f"Outcome: {run['outcome']}")
                for other, other_run in cases:
                    if other != tool:
                        self.assertFalse(visible(tree, key=f"migration-run-{other_run['id']}"))
                for text in (SOURCE, TARGET):
                    self.assertFalse(any(text in str(node.get("text", "")) for node in tree["elements"]))
                if tool == "data-sync":
                    self.expect_rendered(tree, key="migration-run-detail-profile")
                    self.expect_rendered(tree, text=sync_summary, within="migration-run-detail")

                closed = self.replay([*selected, key(4.9, "Escape")], until=5.6, size="960x640")
                self.assertFalse(visible(closed, key=HISTORY_DIALOG))
                self.assertTrue(any(node.get("key") == RUN_HISTORY and node.get("focused")
                                    and not node.get("exiting") for node in closed["elements"]))
                self.assertEqual(history.read_bytes(), original)
                self.assertFalse((self.root / "migration-runs.json.lock").exists())

    def test_migration_history_shows_read_error_for_corrupt_store_and_reopens_empty(self):
        history = self.root / "migration-runs.json"
        corrupt = b'{"fixture-private-path": broken'
        history.write_bytes(corrupt)
        opener = [*open_tool_steps(.5, 1.2, "schema-diff"), tap(2.3, RUN_HISTORY)]

        error = self.replay(opener, until=3.8, size="960x640")
        self.expect_rendered(error, key="migration-run-error")
        self.assertFalse(visible(error, key="migration-run-empty"))
        self.assertFalse(visible(error, key="migration-run-loading"))
        self.assertFalse(any("fixture-private-path" in str(node.get("text", ""))
                             for node in error["elements"]))
        self.assertEqual(history.read_bytes(), corrupt)
        self.assertFalse((self.root / "migration-runs.json.lock").exists())

        history.write_bytes(b"[]")
        empty = self.replay(opener, until=3.8, size="960x640")
        self.expect_rendered(empty, key="migration-run-empty")
        self.assertFalse(visible(empty, key="migration-run-error"))
        self.assertEqual(history.read_bytes(), b"[]")
