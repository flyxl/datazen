"""Native query transaction confirmation and recovery on disposable PostgreSQL."""
import json
import os
import uuid

from offline import key
from scenarios import tap, visible
from tcp_sql import DisposableSql

THEME = "dark" if os.environ.get("DATAZEN_NATIVE_THEME") == "dark" else "light"


class QueryTransactionJourneys:
    def run_postgresql_native_query_unclosed_transaction_and_abort_recovery(self):
        pg = DisposableSql("postgresql", self.postgres_config)
        suffix = uuid.uuid4().hex[:12]
        table = f"public.rune_query_tx_{suffix}"
        tag = f"rune-query-tx-{suffix}"
        self.addCleanup(pg.query, f"DROP TABLE IF EXISTS {table};")
        pg.query(f"CREATE TABLE {table}(id integer PRIMARY KEY);")
        pg.write_profile(self, default_database=False)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME}, "safeMode": False}),
            encoding="utf-8",
        )

        def run(at, sql):
            return [
                tap(at, "sql-editor-scroll"),
                key(at + .2, "a", cmd=True),
                {"t": at + .4, "type": "paste", "text": sql},
                tap(at + 1, "sql-run"),
            ]

        startup_delay = 2.5
        size = os.environ.get("DATAZEN_RUNE_QUERY_TX_SIZE", "960x640")
        viewport_width, viewport_height = (int(value) for value in size.split("x", 1))
        trace = (
            self.artifacts / f"{self._testMethodName}.trace.json"
            if self.artifacts else None
        )
        checks = {}

        def observe_unclosed_session():
            checks["inside"] = pg.query(
                "SELECT state FROM pg_stat_activity "
                f"WHERE application_name='{tag}' AND datname=current_database();"
            )
            checks["uncommitted"] = pg.query(f"SELECT count(*) FROM {table} WHERE id=2;")

        def observe_aborted_session():
            checks["aborted"] = pg.query(
                "SELECT count(*) FROM pg_stat_activity "
                "WHERE datname=current_database() AND usename=current_user "
                "AND state='idle in transaction (aborted)' AND pid <> pg_backend_pid();"
            )

        def observe_rolled_back_session():
            checks["closed"] = pg.query(
                "SELECT count(*) FROM pg_stat_activity "
                f"WHERE application_name='{tag}' AND datname=current_database();"
            )
            checks["rolled_back"] = pg.query(f"SELECT count(*) FROM {table} WHERE id=2;")

        actions = [
            tap(.5, "conn-open-e2e-tcp-sql"),
            tap(4 + startup_delay, "home-quick-new-query"),
            *run(5 + startup_delay, "BEGIN;"),
            {"t": 6.8 + startup_delay, "type": "mark", "name": "unclosed-open"},
            {"t": 7.0 + startup_delay, "type": "key", "name": "Tab", "shift": True},
            {"t": 7.1 + startup_delay, "type": "mark", "name": "unclosed-tab-wrap"},
            key(7.25 + startup_delay, "Tab"),
            {"t": 7.4 + startup_delay, "type": "mark", "name": "unclosed-tab-forward"},
            key(7.6 + startup_delay, "Escape"),
            {"t": 8.0 + startup_delay, "type": "mark", "name": "unclosed-cancelled"},
            *run(8.5 + startup_delay, f"INSERT INTO {table} VALUES (1);"),
            {"t": 11.0 + startup_delay, "type": "mark", "name": "cancel-left-no-transaction"},
            *run(12 + startup_delay, "BEGIN;"),
            {"t": 13.8 + startup_delay, "type": "mark", "name": "unclosed-confirm-open"},
            tap(14.5 + startup_delay, "query-tx-unclosed-confirm"),
            *run(15.5 + startup_delay, f"SET LOCAL application_name = '{tag}';"),
            *run(18 + startup_delay, f"INSERT INTO {table} VALUES (2);"),
            {"t": 20.6 + startup_delay, "type": "mark", "name": "observe-active"},
            *run(21.5 + startup_delay, "SELECT 1 / 0;"),
            {"t": 23.8 + startup_delay, "type": "mark", "name": "observe-aborted"},
            {"t": 24.3 + startup_delay, "type": "key", "name": "Tab", "shift": True},
            {"t": 24.45 + startup_delay, "type": "mark", "name": "aborted-tab-wrap"},
            key(24.6 + startup_delay, "Tab"),
            {"t": 24.75 + startup_delay, "type": "mark", "name": "aborted-tab-forward"},
            tap(24.95 + startup_delay, "query-tx-aborted-skip"),
            {"t": 25.5 + startup_delay, "type": "mark", "name": "aborted-skipped"},
            *run(26 + startup_delay, "SELECT 1;"),
            {"t": 28.5 + startup_delay, "type": "mark", "name": "abort-prompt-reopened"},
            tap(29.3 + startup_delay, "query-tx-aborted-rollback"),
            {"t": 32.0 + startup_delay, "type": "mark", "name": "observe-rollback"},
            *run(33 + startup_delay, "SELECT 1 AS recovered;"),
        ]
        tree = self.replay(
            actions,
            until=36 + startup_delay,
            timeout=180, # Cloud software renderer only; replay/assertions unchanged.
            size=size,
            theme=THEME,
            trace=trace,
            checkpoints=tuple(at + startup_delay for at in (
                6.9, 7.15, 7.45, 8.2, 14.0, 24.1, 24.5, 24.8, 25.8, 28.8, 32.5,
            )),
            marker_callbacks={
                "cancel-left-no-transaction": lambda: checks.update(
                    cancelled_rows=pg.query(f"SELECT count(*) FROM {table} WHERE id=1;")
                ),
                "observe-active": observe_unclosed_session,
                "observe-aborted": observe_aborted_session,
                "observe-rollback": observe_rolled_back_session,
            },
        )

        if self.artifacts:
            snapshots = {
                "r29-unclosed-open": "tree.0.json",
                "r29-tab-wrap": "tree.1.json",
                "r29-tab-forward": "tree.2.json",
                "r29-cancelled": "tree.3.json",
                "r29-confirm-open": "tree.4.json",
                "r30-aborted-open": "tree.5.json",
                "r30-tab-wrap": "tree.6.json",
                "r30-tab-forward": "tree.7.json",
                "r30-skipped": "tree.8.json",
                "r30-reopened": "tree.9.json",
                "r30-rollback": "tree.10.json",
            }
            for label, filename in snapshots.items():
                source = self.root / filename
                destination = self.artifacts / f"{self._testMethodName}-{label}.tree.json"
                destination.write_bytes(source.read_bytes())

        unclosed = json.loads((self.root / "tree.0.json").read_bytes())
        self.expect_rendered(unclosed, key="query-tx-unclosed-modal")
        unclosed_rect = next(
            node["rect"] for node in unclosed["elements"]
            if node.get("key") == "query-tx-unclosed-modal" and not node.get("exiting")
        )
        x, y, width, height = unclosed_rect
        self.assertGreaterEqual(x, 0)
        self.assertGreaterEqual(y, 0)
        self.assertLessEqual(x + width, viewport_width)
        self.assertLessEqual(y + height, viewport_height)
        self.assertLess(
            next(node["rect"][1] for node in unclosed["elements"]
                 if node.get("key") == "query-tx-unclosed-modal-title"),
            next(node["rect"][1] for node in unclosed["elements"]
                 if node.get("key") == "query-tx-unclosed-modal-footer"),
        )
        cancel = next(node["rect"] for node in unclosed["elements"]
                      if node.get("key") == "query-tx-unclosed-cancel")
        confirm = next(node["rect"] for node in unclosed["elements"]
                       if node.get("key") == "query-tx-unclosed-confirm")
        self.assertLess(cancel[0], confirm[0])
        self.assertAlmostEqual(cancel[1], confirm[1], delta=1)

        unclosed_tab_wrap = json.loads((self.root / "tree.1.json").read_bytes())
        self.assertTrue(any(node.get("key") == "query-tx-unclosed-confirm" and node.get("focused")
                            and not node.get("exiting") for node in unclosed_tab_wrap["elements"]))
        unclosed_tab_forward = json.loads((self.root / "tree.2.json").read_bytes())
        self.assertTrue(any(node.get("key") == "query-tx-unclosed-modal-close" and node.get("focused")
                            and not node.get("exiting") for node in unclosed_tab_forward["elements"]))

        cancelled = json.loads((self.root / "tree.3.json").read_bytes())
        self.assertFalse(visible(cancelled, key="query-tx-unclosed-modal"))
        self.assertTrue(self.sql_editor_has_focus(cancelled))
        self.assertEqual(checks["cancelled_rows"], "1")

        confirmed = json.loads((self.root / "tree.4.json").read_bytes())
        self.expect_rendered(confirmed, key="query-tx-unclosed-modal")
        aborted = json.loads((self.root / "tree.5.json").read_bytes())
        self.expect_rendered(aborted, key="query-tx-aborted-modal")
        aborted_rect = next(
            node["rect"] for node in aborted["elements"]
            if node.get("key") == "query-tx-aborted-modal" and not node.get("exiting")
        )
        ax, ay, aw, ah = aborted_rect
        self.assertEqual(aw, 576.0)
        self.assertGreaterEqual(ax, 0)
        self.assertGreaterEqual(ay, 0)
        self.assertLessEqual(ax + aw, viewport_width)
        self.assertLessEqual(ay + ah, viewport_height)
        detail = next(node.get("text", "") for node in aborted["elements"]
                      if node.get("key") == "query-tx-aborted-detail")
        self.assertIn("failed", detail.lower())
        self.assertIn("division by zero", detail.lower())
        self.assertNotIn("[datazen safe diagnostic]", detail.lower())
        skip = next(node["rect"] for node in aborted["elements"]
                    if node.get("key") == "query-tx-aborted-skip")
        rollback = next(node["rect"] for node in aborted["elements"]
                        if node.get("key") == "query-tx-aborted-rollback")
        self.assertEqual(skip[3], 36.0)
        self.assertEqual(rollback[3], 36.0)
        self.assertLess(skip[0], rollback[0])
        self.assertAlmostEqual(skip[1], rollback[1], delta=1)
        aborted_tab_wrap = json.loads((self.root / "tree.6.json").read_bytes())
        self.assertTrue(any(node.get("key") == "query-tx-aborted-rollback" and node.get("focused")
                            and not node.get("exiting") for node in aborted_tab_wrap["elements"]))
        aborted_tab_forward = json.loads((self.root / "tree.7.json").read_bytes())
        self.assertTrue(any(node.get("key") == "query-tx-aborted-modal-close" and node.get("focused")
                            and not node.get("exiting") for node in aborted_tab_forward["elements"]))
        skipped = json.loads((self.root / "tree.8.json").read_bytes())
        self.assertFalse(visible(skipped, key="query-tx-aborted-modal"))
        self.assertTrue(self.sql_editor_has_focus(skipped))
        reopened = json.loads((self.root / "tree.9.json").read_bytes())
        self.expect_rendered(reopened, key="query-tx-aborted-modal")
        after_rollback = json.loads((self.root / "tree.10.json").read_bytes())
        self.assertFalse(visible(after_rollback, key="query-tx-aborted-modal"))
        self.assertTrue(self.sql_editor_has_focus(after_rollback))
        self.expect_rendered(tree, text="1", within="result-workspace")

        self.assertEqual(checks["inside"], "idle in transaction")
        self.assertEqual(checks["uncommitted"], "0")
        self.assertEqual(checks["aborted"], "1")
        self.assertEqual(checks["closed"], "0")
        self.assertEqual(checks["rolled_back"], "0")
        self.assertEqual(pg.query(f"SELECT id FROM {table} ORDER BY id;"), "1")

    @staticmethod
    def sql_editor_has_focus(tree):
        editor = next(node for node in tree["elements"] if node.get("key") == "sql-editor-scroll")
        editor_path = editor["path"] + "/"
        return editor.get("focused") or any(
            node.get("focused") and node.get("path", "").startswith(editor_path)
            for node in tree["elements"]
        )


def with_query_transaction_journey(suite, configs):
    if "postgresql" not in configs:
        return

    def journey(self):
        self.postgres_config = configs["postgresql"]
        self.run_postgresql_native_query_unclosed_transaction_and_abort_recovery()

    suite.test_postgresql_native_query_unclosed_transaction_and_abort_recovery = journey
