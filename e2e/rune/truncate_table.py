"""Native table truncation against a disposable PostgreSQL fixture."""
import json
import os
import re
import uuid

from offline import key
from scenarios import tap, visible
from tcp_sql import DisposableSql


class TruncateTableJourney:
    def _write_truncate_profile(self, pg, database, *, user=None, password=None, read_only=False):
        self.write_tcp_profiles([{
            "id": "e2e-tcp-sql",
            "name": "Rune disposable SQL E2E",
            "databaseType": "postgresql",
            "host": "127.0.0.1",
            "database": database,
            "port": pg.port,
            "username": user or pg.user,
            "password": password or pg.password,
            "readOnly": read_only,
            "connectionTimeout": 8,
            "maxPoolSize": 4,
        }])

    @staticmethod
    def _truncate_entry(table):
        return [
            tap(.5, "conn-open-e2e-tcp-sql"),
            {"t": 4.2, "type": "secondary-click", "key": f"tree-table-{table}"},
        ]

    @staticmethod
    def _query_in(pg, database, sql):
        original = pg.database
        pg.database = database
        try:
            return pg.query(sql)
        finally:
            pg.database = original

    def _truncate_item(self, tree):
        pattern = r"/navigator-table-structure-item(\d+)"
        action = next((node for node in tree["elements"]
                       if node.get("text") == "Truncate"
                       and re.search(pattern, node.get("path", ""))), None)
        self.assertIsNotNone(action, "Truncate must appear on a writable table context")
        return re.search(r"/(navigator-table-structure-item\d+)/", action["path"]).group(1)

    def run_postgresql_native_truncate_table_confirmation_and_lifecycle(self):
        pg = DisposableSql("postgresql", self.postgres_config)
        suffix = uuid.uuid4().hex[:10]
        database = f"rune_truncate_target_{suffix}"
        cancelled = f"rune_truncate_cancel_{suffix}"
        denied = f"rune_truncate_denied_{suffix}"
        truncated = f"rune_truncate_success_{suffix}"
        role = f"rune_truncate_reader_{suffix}"
        role_password = "rune-role-" + uuid.uuid4().hex
        original_database = pg.database
        self.addCleanup(pg.query, f'DROP ROLE IF EXISTS "{role}";')
        self.addCleanup(pg.query, f'DROP DATABASE IF EXISTS "{database}" WITH (FORCE);')
        pg.query(f'CREATE DATABASE "{database}";')
        pg.database = database
        try:
            for name in (cancelled, denied, truncated):
                pg.query(f'CREATE TABLE public."{name}"(id integer);')
                pg.query(f'INSERT INTO public."{name}" VALUES (1), (2);')
            pg.query(f'CREATE ROLE "{role}" LOGIN PASSWORD \'{role_password}\';')
            pg.query(f'GRANT CONNECT ON DATABASE "{database}" TO "{role}";')
            pg.query(f'GRANT USAGE ON SCHEMA public TO "{role}";')
            pg.query(f'GRANT SELECT ON public."{denied}" TO "{role}";')
        finally:
            pg.database = original_database

        theme = os.environ.get("DATAZEN_RUNE_TRUNCATE_TABLE_THEME", "light")
        self.assertIn(theme, ("light", "dark"))
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": theme}, "safeMode": False}),
            encoding="utf-8",
        )

        # Read-only profiles retain ordinary row actions and hide truncation.
        self._write_truncate_profile(pg, database, read_only=True)
        readonly = self.replay(self._truncate_entry(cancelled), until=5.0, size="700x900", theme=theme)
        self.expect_rendered(readonly, key=f"tree-table-{cancelled}")
        self.assertFalse(visible(readonly, text="Truncate"))
        self.assertEqual(self._query_in(pg, database, f'SELECT count(*) FROM public."{cancelled}";'), "2")

        # Escape cancels without submitting SQL and restores focus to the row.
        self._write_truncate_profile(pg, database)
        steps = self._truncate_entry(cancelled)
        menu = self.replay(steps, until=5.0, size="700x900", theme=theme)
        action = self._truncate_item(menu)
        opening = [*steps, tap(5.15, action)]
        prepared = self.replay(opening, until=6.1, size="700x900", theme=theme)
        self.expect_rendered(prepared, key="native-truncate-table-confirm")
        message = next(node.get("text", "") for node in prepared["elements"]
                       if node.get("key") == "native-truncate-table-confirm-message-text")
        self.assertIn(cancelled, message)
        panel = next(node["rect"] for node in prepared["elements"]
                     if node.get("key") == "native-truncate-table-confirm" and not node.get("exiting"))
        self.assertGreaterEqual(panel[0], 0)
        self.assertGreaterEqual(panel[1], 0)
        self.assertLessEqual(panel[0] + panel[2], prepared["viewport"][0])
        self.assertLessEqual(panel[1] + panel[3], prepared["viewport"][1])
        cancel_rect = next(node["rect"] for node in prepared["elements"]
                           if node.get("key") == "confirm-dialog-cancel" and not node.get("exiting"))
        confirm_rect = next(node["rect"] for node in prepared["elements"]
                            if node.get("key") == "confirm-dialog-ok" and not node.get("exiting"))
        self.assertAlmostEqual(cancel_rect[1], confirm_rect[1], delta=1)
        self.assertLess(cancel_rect[0], confirm_rect[0])
        cancelled_tree = self.replay(
            [*opening, key(6.8, "Escape")], until=7.4, size="700x900", theme=theme,
        )
        self.assertFalse(visible(cancelled_tree, key="native-truncate-table-confirm"))
        self.assertTrue(any(node.get("key") == f"tree-table-{cancelled}"
                            and node.get("focused") and not node.get("exiting")
                            for node in cancelled_tree["elements"]))
        self.assertEqual(self._query_in(pg, database, f'SELECT count(*) FROM public."{cancelled}";'), "2")

        # A SELECT-only role reaches PostgreSQL, receives a safe failure, and
        # leaves the exact table rows in place.
        self._write_truncate_profile(pg, database, user=role, password=role_password)
        denied_steps = self._truncate_entry(denied)
        denied_menu = self.replay(denied_steps, until=5.0, size="700x900", theme=theme)
        denied_item = self._truncate_item(denied_menu)
        failed = self.replay(
            [*denied_steps, tap(5.15, denied_item), key(6.8, "Tab"),
             key(7.0, "Tab"), key(7.2, "Enter")],
            until=10.5, size="700x900", theme=theme,
        )
        notices = [node for node in failed["elements"]
                   if node.get("key", "").startswith("operation-failed-notice-")
                   and not node.get("exiting")]
        self.assertTrue(notices, "permission denial must show a visible operation failure notice")
        self.assertTrue(notices[0].get("description"))
        self.assertEqual(self._query_in(pg, database, f'SELECT count(*) FROM public."{denied}";'), "2")

        # Confirming truncation empties rows while preserving the relation.
        self._write_truncate_profile(pg, database)
        success_steps = self._truncate_entry(truncated)
        success_menu = self.replay(success_steps, until=5.0, size="700x900", theme=theme)
        success_item = self._truncate_item(success_menu)
        succeeded = self.replay(
            [*success_steps, tap(5.15, success_item), key(6.8, "Tab"),
             key(7.0, "Tab"), key(7.2, "Enter")],
            until=10.5, size="700x900", theme=theme,
        )
        self.assertFalse(visible(succeeded, key="native-truncate-table-confirm"))
        self.assertEqual(self._query_in(pg, database, f'SELECT count(*) FROM public."{truncated}";'), "0")
        self.assertEqual(self._query_in(pg, database,
            "SELECT count(*) FROM pg_catalog.pg_class c "
            "JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace "
            f"WHERE n.nspname='public' AND c.relname='{truncated}' AND c.relkind='r';"
        ), "1")


def with_truncate_table_journey(suite, configs):
    if "postgresql" not in configs:
        return

    def journey(self):
        self.postgres_config = configs["postgresql"]
        self.run_postgresql_native_truncate_table_confirmation_and_lifecycle()

    suite.test_postgresql_native_truncate_table_confirmation_and_lifecycle = journey
