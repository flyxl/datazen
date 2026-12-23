"""Verify the Native query-error Retry action reuses the same guarded SQL."""

import json
import sqlite3
from contextlib import closing

from scenarios import fixture, tap, visible


class QueryErrorRetryJourney:
    def test_query_error_retry_reexecutes_unchanged_sql_after_target_recovers(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en","themeMode":"light"},"safeMode":false}',
            encoding="utf-8",
        )
        statement = "SELECT value FROM retry_fixture;"

        def provision():
            with closing(sqlite3.connect(self.db)) as database, database:
                database.execute("CREATE TABLE retry_fixture (value TEXT NOT NULL)")
                database.execute("INSERT INTO retry_fixture VALUES ('native-retried-value')")

        actions = [
            tap(0.5, "conn-open-e2e-sqlite"),
            tap(3, "home-quick-new-query"),
            tap(4, "sql-editor-scroll"),
            {"t": 4.5, "type": "key", "name": "a", "cmd": True},
            {"t": 4.8, "type": "paste", "text": statement},
            tap(8, "sql-run"),
            {"t": 10.5, "type": "mark", "name": "target-recovered"},
            tap(11.2, "query-error-retry-open"),
            tap(12.4, "confirm-dialog-ok"),
        ]
        tree = self.replay(
            actions,
            until=16,
            size="960x720",
            theme="light",
            checkpoints=(10.0, 12.0),
            marker_callbacks={"target-recovered": provision},
        )
        failed = json.loads((self.root / "tree.0.json").read_bytes())
        confirmation = json.loads((self.root / "tree.1.json").read_bytes())
        self.expect_rendered(failed, key="query-error-message")
        self.expect_rendered(failed, key="query-error-retry-open")
        self.expect_rendered(confirmation, key="query-error-retry-confirm")
        self.expect_rendered(tree, text="native-retried-value", within="result-cell-0-0")
        self.expect_rendered(tree, text=statement, within="sql-editor-scroll")
        self.assertFalse(visible(tree, key="query-error-message"))
