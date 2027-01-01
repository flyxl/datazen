"""Real ordinary table preview, rollback and write contracts for SQLite and PostgreSQL.

The legacy footer-confirmation expectation remains a distinct test; the
current live pending-bar UPDATE path must not be used to claim it passed.
"""
import json
import sqlite3
import uuid

from offline import OPEN, key
from scenarios import fixture, tap, visible
from tcp_sql import DisposableSql


def check_sqlite_staged_grid_plan(self, *, live_pending):
    """Same real SQLite preview/rollback oracle, distinct explicit commit routes."""
    fixture(self.store, self.db)
    (self.root / "settings.json").write_text(json.dumps({
        "safeMode": False, "ui": {"language": "en", "themeMode": "light"}
    }), encoding="utf-8")
    baseline = [(1, "fixture-ada"), (2, "fixture-lin")]

    def rows():
        with sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True) as db:
            return db.execute("SELECT * FROM customers ORDER BY id").fetchall()

    def stage(value, at=6):
        return [
            {**tap(at, "cell-0-1"), "type": "double-click"},
            tap(at + .6, "grid-editor"), key(at + .9, "a", cmd=True),
            {"t": at + 1.25, "type": "paste", "text": value}, key(at + 2, "Enter"),
        ]

    draft = "Ada's draft"
    first = [*OPEN, *stage(draft), tap(9.1, "pending-preview")]
    preview = self.replay(first, until=11)
    self.expect_rendered(preview, key="pending-changes-bar")
    self.assertFalse(visible(preview, key="grid-editor"))
    self.expect_rendered(preview, key="pending-plan-dialog")
    self.assertFalse(visible(preview, key="pending-plan-commit"))
    self.expect_rendered(preview, key="pending-plan-close", within="pending-plan-dialog")
    self.expect_rendered(preview, key="pending-plan-fingerprint", within="pending-plan-dialog")
    self.expect_rendered(preview, key="pending-plan-statement-sql-0", within="pending-plan-dialog")
    template = next(n["text"] for n in preview["elements"]
                    if n.get("key") == "pending-plan-statement-sql-0")
    self.assertIn("UPDATE", template.upper())
    self.assertIn("?", template)
    self.assertNotIn(draft, template, "value must not be interpolated into the SQL template")
    self.expect_rendered(preview, key="pending-plan-statement-params-0", within="pending-plan-dialog")
    params = next(n["text"] for n in preview["elements"]
                  if n.get("key") == "pending-plan-statement-params-0")
    self.assertIn(draft, params)
    self.assertEqual(rows(), baseline)

    cancelled = [*first, key(11.2, "Escape")]
    closed = self.replay(cancelled, until=12.4)
    self.assertFalse(visible(closed, key="pending-plan-dialog"))
    self.assertTrue(any(node.get("key") == "pending-preview" and node.get("focused")
                        and not node.get("exiting") for node in closed["elements"]))
    self.assertEqual(rows(), baseline)

    rollback_key = "pending-rollback" if live_pending else "rollback-staged"
    rolled_back = [*cancelled, tap(12.9, rollback_key)]
    rolled = self.replay(rolled_back, until=14.0)
    self.assertFalse(visible(rolled, key="pending-plan-dialog"))
    self.assertFalse(visible(rolled, key="pending-changes-bar"))
    self.expect_rendered(rolled, text="fixture-ada", within="cell-0-1")
    self.assertEqual(rows(), baseline)

    committed = "Ada's committed"
    ready_steps = [*OPEN, *stage(committed), tap(9.1, "pending-preview"),
                   tap(11.2, "pending-plan-close")]
    if live_pending:
        ready = self.replay(ready_steps, until=12.4)
        self.assertFalse(visible(ready, key="pending-plan-dialog"))
        self.expect_rendered(ready, key="pending-changes-bar")
        self.expect_rendered(ready, key="pending-commit")
        self.assertEqual(rows(), baseline, "closing an update Preview never commits")
        second = [*ready_steps, tap(12.9, "pending-commit")]
    else:
        # Preserve the original legacy footer confirmation expectation,
        # including the explicit Confirm step. A live-tab result cannot
        # silently stand in for this separate contract.
        second = [*ready_steps, tap(12.9, "commit-staged"), tap(13.6, "confirm-dialog-ok")]
    result = self.replay(second, until=15.5)
    if live_pending:
        # The current ordinary live UPDATE commits on its explicit
        # pending-bar action; deletion confirmation has a separate journey.
        self.assertFalse(visible(result, key="table-commit-confirm"))
    self.assertFalse(visible(result, key="pending-plan-dialog"))
    self.assertFalse(visible(result, key="pending-changes-bar"))
    self.expect_rendered(result, text=committed, within="cell-0-1")
    self.assertEqual(rows(), [(1, committed), (2, "fixture-lin")])
    reloaded = self.replay(OPEN, until=5.5)
    self.expect_rendered(reloaded, text=committed, within="cell-0-1")
    self.expect_rendered(reloaded, text="fixture-lin", within="cell-1-1")


def run_postgres_ordinary_grid_plan(self, config):
    pg = DisposableSql("postgresql", config)
    schema = "aaa_core_plan_" + uuid.uuid4().hex[:12]
    table = "ordinary_fixture"
    relation = f"{schema}.{table}"
    pg.query(
        f"CREATE SCHEMA {schema}; CREATE TABLE {relation}(id INTEGER PRIMARY KEY,label TEXT);"
        f"INSERT INTO {relation} VALUES(1,'server-before'),(2,'server-control');"
    )
    self.addCleanup(pg.query, f"DROP SCHEMA {schema} CASCADE;")
    pg.write_profile(self)
    (self.root / "settings.json").write_text(
        '{"safeMode":false,"ui":{"language":"en","themeMode":"light"}}',
        encoding="utf-8",
    )

    def actual_rows():
        return json.loads(pg.query(
            f"SELECT json_agg(json_build_array(id,label) ORDER BY id)::text FROM {relation};"
        ))

    def text_of(tree, k):
        nodes = [n for n in tree["elements"] if n.get("key") == k and not n.get("exiting")
                 and min(n["rect"][2:]) > 0]
        self.assertEqual(len(nodes), 1, f"visible {k}")
        return nodes[0]["text"]

    initial = [[1, "server-before"], [2, "server-control"]]
    self.assertEqual(actual_rows(), initial)
    draft = "server O'Brien after"
    options = {"size": "1440x900", "theme": "light", "fps": 15, "timeout": 180}
    steps = [
        tap(.5, "conn-open-e2e-tcp-sql"), tap(4, f"tree-table-{table}"),
        tap(6.5, "cell-0-1"), key(6.85, "Enter"),
        tap(7.15, "grid-editor"), key(7.4, "a", cmd=True),
        {"t": 7.65, "type": "paste", "text": draft}, key(8.35, "Enter"),
        tap(9.5, "pending-preview"),
    ]
    preview = self.replay(steps, until=11.4, **options)
    self.expect_rendered(preview, key="pending-changes-bar")
    self.expect_rendered(preview, key="pending-plan-dialog")
    self.expect_rendered(preview, key="pending-plan-fingerprint", within="pending-plan-dialog")
    sql = text_of(preview, "pending-plan-statement-sql-0")
    params = text_of(preview, "pending-plan-statement-params-0")
    self.assertEqual(sql, f'UPDATE "{table}" SET "label" = $1 WHERE "id" = $2')
    self.assertNotIn(draft, sql)
    self.assertIn(f'SET label="{draft}"', params)
    # Current legacy RowEdit transports the raw PK string; do not infer
    # integer provenance from the UI summary or change the typed policy.
    self.assertIn('PK id="1"', params)
    self.assertEqual(actual_rows(), initial, "actual Preview must not write")
    closed = self.replay([*steps, key(11.6, "Escape")], until=12.5, **options)
    self.assertFalse(visible(closed, key="pending-plan-dialog"))
    self.expect_rendered(closed, key="pending-changes-bar")
    self.assertEqual(actual_rows(), initial, "closing preview must not write")
    committed = self.replay(
        [*steps, key(11.6, "Escape"), tap(12.9, "pending-commit")],
        until=15.0, **options,
    )
    self.assertFalse(visible(committed, key="pending-plan-dialog"))
    self.assertFalse(visible(committed, key="pending-changes-bar"))
    self.expect_rendered(committed, text=draft, within="cell-0-1")
    self.expect_rendered(committed, text="server-control", within="cell-1-1")
    expected = [[1, draft], [2, "server-control"]]
    self.assertEqual(actual_rows(), expected, "independently verify exact stored mutation")


class TablePlanPreviewJourneys:
    def test_actual_live_pending_update_preview_rollback_and_explicit_commit(self):
        check_sqlite_staged_grid_plan(self, live_pending=True)


def with_postgres_table_plan_preview(suite, configs):
    # Like the existing TCP suite, do not discover a fictitious skipped DB
    # journey. DisposableSql validates the actual loopback marker before use.
    config = configs.get("postgresql")
    if config is None:
        return

    def journey(self, config=config):
        return run_postgres_ordinary_grid_plan(self, config)

    setattr(
        suite,
        "test_postgresql_ordinary_grid_preview_and_commit_use_same_bound_plan",
        journey,
    )
