"""Replay a real file drop and re-run a reviewed failed statement."""
import json
import sqlite3
from contextlib import closing

from offline import key
from scenarios import fixture, tap, visible

RETRY = "query-dropped-sql-retry-open"
REVIEW = "query-dropped-sql-retry"


class DroppedSqlRetryJourney:
    def test_dropped_sql_retries_after_cancel_without_changing_the_draft(self):
        self.run_retry("light", script=False)

    def test_dropped_sql_select_script_retries_after_confirm(self):
        self.run_retry("dark", script=True)

    def run_retry(self, theme, *, script):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(json.dumps({"ui": {"language": "en", "themeMode": theme}}))
        size = "1440x900" if script else "960x640"
        sql = self.root / "retry.sql"
        statement = ("SELECT 25;\n" if script else "") + "SELECT value FROM retry_fixture;"
        sql.write_text(statement)
        def provision():
            with closing(sqlite3.connect(self.db)) as database, database:
                database.execute("CREATE TABLE retry_fixture(value TEXT)")
                database.execute("INSERT INTO retry_fixture VALUES ('drop-retry-value')")

        actions = [
            tap(.5, "conn-open-e2e-sqlite"),
            tap(3, "home-quick-new-query"),
            {"t": 4.2, "drop_files": {"paths": [str(sql)], "key": "sql-editor-scroll"}},
            tap(5.6, "sql-run-script" if script else "sql-run"),
            tap(8, RETRY),
            key(9.2, "Escape"),
            {"t": 10.3, "type": "mark", "name": "fixture-ready"},
            tap(11, RETRY),
            tap(12.1, "confirm-dialog-ok"),
        ]
        if self.artifacts and not script:
            self.replay(actions[:5], until=8.8, size=size, theme=theme,
                        snap=self.artifacts / "retry-light-960.png")
        final = self.replay(actions, until=15, size=size, theme=theme,
                            checkpoints=(5.3, 8.8, 9.9),
                            marker_callbacks={"fixture-ready": provision})
        draft, review, cancelled = [
            json.loads((self.root / f"tree.{i}.json").read_bytes()) for i in range(3)
        ]
        self.expect_rendered(draft, text=statement, within="sql-editor-scroll")
        self.assertFalse(visible(draft, key=RETRY))
        self.expect_rendered(review, key=REVIEW)
        self.assertFalse(visible(cancelled, key=REVIEW))
        self.assertTrue(any(node.get("focused") and node.get("key") == RETRY
                            for node in cancelled["elements"]))
        self.assertFalse(visible(cancelled, text="drop-retry-value"))
        if script:
            self.expect_rendered(final, text="25", within="result-cell-0-0")
        else:
            self.expect_rendered(final, text="drop-retry-value")

    def test_dropped_sql_error_retry_expires_when_the_editor_changes(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text('{"ui":{"language":"en","themeMode":"dark"}}')
        sql = self.root / "review.SQL"
        sql.write_text("SELECT 25;\nSELECT value FROM retry_dark;")
        wrong = self.root / "untrusted.txt"
        wrong.write_text("SELECT 'must not enter the query';")

        actions = [
            tap(.5, "conn-open-e2e-sqlite"),
            tap(3, "home-quick-new-query"),
            {"t": 4.2, "drop_files": {"paths": [str(sql)], "key": "sql-editor-scroll"}},
            tap(5.6, "sql-run-script"),
            tap(8, RETRY),
            key(9.2, "Escape"),
            {"t": 10.1, "drop_files": {"paths": [str(wrong)], "key": "sql-editor-scroll"}},
            tap(11, "sql-editor-scroll"),
            key(11.25, "a", cmd=True),
            {"t": 11.5, "type": "paste", "text": "SELECT 25 AS changed_draft;"},
        ]
        if self.artifacts:
            self.replay(actions[:5], until=8.8, size="1440x900", theme="dark",
                        snap=self.artifacts / "retry-dark-1440.png")
        tree = self.replay(actions, until=12.7, size="1440x900", theme="dark", checkpoints=(8.8, 10.8))
        review, rejected = [
            json.loads((self.root / f"tree.{i}.json").read_bytes()) for i in range(2)
        ]
        self.expect_rendered(review, key=REVIEW)
        self.expect_rendered(rejected, text="SELECT 25;\nSELECT value FROM retry_dark;", within="sql-editor-scroll")
        self.expect_rendered(tree, text="SELECT 25 AS changed_draft;", within="sql-editor-scroll")
        self.assertFalse(visible(tree, key=REVIEW))
        self.assertFalse(visible(tree, key=RETRY))
