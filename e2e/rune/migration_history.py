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

    def _prepare_sync_history_recovery(self, *, revision="2026-11-29T09:00:00Z"):
        from contextlib import closing
        import sqlite3

        target = self.root / "sync-recovery-target.sqlite"
        for path, table, rows in ((self.db, "z.source", [(1, "new"), (2, "left")]),
                                  (target, "z.target", [(1, "old"), (3, "right")])):
            with closing(sqlite3.connect(path)) as db:
                db.execute("CREATE TABLE a_unrelated (unsupported TEXT)")
                db.execute(f'CREATE TABLE "{table}" (id INTEGER PRIMARY KEY, note TEXT)')
                db.executemany(f'INSERT INTO "{table}" VALUES (?, ?)', rows)
                db.commit()
        connections = [
            {"id": SOURCE, "name": "Recovered source", "databaseType": "sqlite",
             "database": str(self.db), "connectionTimeout": 8},
            {"id": TARGET, "name": "Recovered target", "databaseType": "sqlite",
             "database": str(target), "connectionTimeout": 8},
        ]
        self.store.write_text(json.dumps({"connections": connections}), encoding="utf-8")
        profile = self.root / "sync_profiles.json"
        profile.write_text(json.dumps([{
            "version": 1, "id": PROFILE, "name": "Reviewed scope",
            "sourceConnectionId": SOURCE, "targetConnectionId": TARGET,
            "sourceDatabase": "main", "targetDatabase": "main",
            "sourceSchema": None, "targetSchema": None,
            "tables": [{"sourceTable": "z.source", "targetTable": "z.target", "enabled": True}],
            "options": {"insert": True, "update": True, "delete": False,
                        "matchingStrategy": "primaryKey", "batchSize": 1000, "largeValueMode": "full"},
            "createdAt": "2026-11-29T08:00:00Z", "updatedAt": revision,
        }]), encoding="utf-8")
        history = self.root / "migration-runs.json"
        run = _stored_run("d186c27d-4e8b-4691-a245-f94dcb96b076", "dataSync", committed=0,
                          outcome="unknown", status="failed", rollback="unknown", profile=True)
        history.write_text(json.dumps([run]), encoding="utf-8")
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        preserve = {path: path.read_bytes() for path in (self.db, target, profile, history)}
        selected = [*open_tool_steps(.5, 1.2, "data-sync"), tap(2.3, RUN_HISTORY),
                    key(3.6, "Tab"), key(3.85, "Enter")]
        return selected, preserve

    def _assert_recovery_unchanged(self, fixtures):
        for path, original in fixtures.items():
            self.assertEqual(path.read_bytes(), original)
            for suffix in ("-wal", "-shm", "-journal"):
                self.assertFalse(path.with_name(path.name + suffix).exists())
        self.assertFalse((self.root / "migration-runs.json.lock").exists())

    def test_migration_history_restores_exact_sync_scope_and_previews_only_after_explicit_press(self):
        selected, preserve = self._prepare_sync_history_recovery()
        detail = self.replay(selected, until=4.4, size="960x640")
        self.expect_rendered(detail, key="migration-run-reconcile")
        self.expect_rendered(detail, key="migration-run-detail-sync-unknown-hint")
        self._assert_recovery_unchanged(preserve)

        recover = [*selected, key(4.6, "Tab"), key(4.85, "Enter")]
        restored = self.replay(recover, until=6.2, size="960x640")
        self.assertFalse(visible(restored, key=HISTORY_DIALOG))
        self.expect_rendered(restored, key="native-sync-history-status",
                             text="Saved profile revision matched. Inspect and compare current data before reviewing a new plan.")
        self.expect_rendered(restored, key="native-transfer-selected-table", text="z.source")
        self.expect_rendered(restored, key="native-transfer-selected-table", text="z.target")
        self.assertFalse(visible(restored, key="native-sync-results"))
        self._assert_recovery_unchanged(preserve)

        compared = self.replay([*recover, tap(6.4, "native-sync-compare")], until=8.1, size="960x640")
        for key_name, label in (("insert", "Would insert: 1"), ("update", "Would update: 1"),
                                ("target-only", "Target-only (kept): 1")):
            self.expect_rendered(compared, key=f"native-sync-{key_name}", text=label)
        self.expect_rendered(compared, key="native-sync-comparison-tables",
                             text="Recovered source / z.source → Recovered target / z.target")
        self.assertFalse(visible(compared, key="native-sync-history-status"))
        self._assert_recovery_unchanged(preserve)

    def test_migration_history_requires_review_for_a_stale_profile_and_keeps_missing_endpoint_error_open(self):
        selected, preserve = self._prepare_sync_history_recovery(revision="2026-11-29T09:02:00Z")
        recover = [*selected, tap(4.7, "migration-run-reconcile")]
        stale = self.replay(recover, until=6.2, size="960x640")
        self.expect_rendered(stale, key="data-sync-recovery-scope-review")
        self.assertFalse(visible(stale, key=HISTORY_DIALOG))
        self.assertFalse(visible(stale, key="native-sync-results"))
        self.assertFalse(visible(stale, key="native-transfer-selected-table", text="a_unrelated"))
        review = [*recover, tap(6.45, "native-compare-source-pick-table-z.source"),
                  tap(7.1, "native-compare-target-pick-table-z.target")]
        unconfirmed = self.replay(review, until=7.9, size="960x640")
        self.expect_rendered(unconfirmed, key="data-sync-recovery-scope-review")
        self.assertTrue(any(node.get("key") == "native-sync-compare" and not node.get("focusable")
                            for node in unconfirmed["elements"]))
        compared = self.replay([*review, tap(8.1, "data-sync-reconfirm-scope"),
                                tap(8.75, "native-sync-compare")], until=10.0, size="960x640")
        self.expect_rendered(compared, key="native-sync-update", text="Would update: 1")
        self._assert_recovery_unchanged(preserve)

        connections = json.loads(self.store.read_text(encoding="utf-8"))
        connections["connections"] = [entry for entry in connections["connections"] if entry["id"] != TARGET]
        self.store.write_text(json.dumps(connections), encoding="utf-8")
        unavailable = self.replay(recover, until=6.2, size="960x640")
        self.expect_rendered(unavailable, key=HISTORY_DIALOG)
        self.expect_rendered(unavailable, key="migration-run-error")
        self.expect_rendered(unavailable, text="A saved endpoint connection no longer exists. Select both endpoints again before comparing.")
        self.assertFalse(visible(unavailable, key="native-sync-results"))
        self._assert_recovery_unchanged(preserve)
