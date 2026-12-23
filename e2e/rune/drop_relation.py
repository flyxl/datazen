"""Native table/view deletion against disposable PostgreSQL fixtures."""
import json
import os
import re
import uuid

from offline import key
from scenarios import tap, visible
from tcp_sql import DisposableSql


class DropRelationJourney:
    def _write_relation_profile(self, pg, database, *, user=None, password=None, read_only=False):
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
    def _relation_entry(table):
        return [
            tap(.5, "conn-open-e2e-tcp-sql"),
            {"t": 3.75, "type": "wheel", "x": 180, "y": 400, "dy": -420},
            {"t": 4.2, "type": "secondary-click", "key": f"tree-table-{table}"},
        ]

    def _drop_relation_action(self, tree, label):
        pattern = r"/navigator-table-structure-item(\d+)"
        action = next((node for node in tree["elements"]
                       if node.get("text") == label
                       and re.search(pattern, node.get("path", ""))), None)
        self.assertIsNotNone(action, f"{label} must appear on a writable relation context")
        item_index = int(re.search(pattern, action["path"]).group(1))
        return action, re.search(r"/(navigator-table-structure-item\d+)/", action["path"]).group(1), item_index

    @staticmethod
    def _relation_count(pg, database, schema, name):
        original = pg.database
        pg.database = database
        try:
            return pg.query(
                "SELECT count(*) FROM pg_catalog.pg_class c "
                "JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace "
                f"WHERE n.nspname='{schema}' AND c.relname='{name}';"
            )
        finally:
            pg.database = original

    def run_postgres_drop_relations(self, config):
        pg = DisposableSql("postgresql", config)
        theme = os.environ.get("DATAZEN_RUNE_DROP_RELATION_THEME", "light")
        self.assertIn(theme, ("light", "dark"))
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": theme}, "safeMode": False}),
            encoding="utf-8",
        )
        suffix = os.environ.get("DATAZEN_R22_RELATION_SUFFIX") or uuid.uuid4().hex[:10]
        if not re.fullmatch(r"[a-z0-9]{1,16}", suffix):
            raise ValueError("R22 relation fixture suffix must be 1-16 lowercase letters or digits")
        database = f"rune_relation_target_{suffix}"
        schema = f"rune_relation_{suffix}"
        cancelled = f"cancel_table_{suffix}"
        denied = f"denied_table_{suffix}"
        dropped_table = f"dropped_table_{suffix}"
        cancelled_view = f"cancel_view_{suffix}"
        dropped_view = f"dropped_view_{suffix}"
        dropped_materialized = f"dropped_mv_{suffix}"
        role = f"rune_relation_reader_{suffix}"
        role_password = "rune-role-" + uuid.uuid4().hex

        self.addCleanup(pg.query, f'DROP ROLE IF EXISTS "{role}";')
        self.addCleanup(pg.query, f'DROP DATABASE IF EXISTS "{database}" WITH (FORCE);')
        pg.query(f'CREATE DATABASE "{database}";')
        original = pg.database
        pg.database = database
        try:
            pg.query(f'CREATE SCHEMA "{schema}";')
            pg.query(f'CREATE TABLE "{schema}"."{cancelled}"(id integer);')
            pg.query(f'CREATE TABLE "{schema}"."{denied}"(id integer);')
            pg.query(f'CREATE TABLE "{schema}"."{dropped_table}"(id integer);')
            pg.query(f'CREATE VIEW "{schema}"."{cancelled_view}" AS SELECT 1 AS id;')
            pg.query(f'CREATE VIEW "{schema}"."{dropped_view}" AS SELECT 2 AS id;')
            pg.query(f'CREATE MATERIALIZED VIEW "{schema}"."{dropped_materialized}" AS SELECT 3 AS id;')
            pg.query(f'CREATE ROLE "{role}" LOGIN PASSWORD \'{role_password}\';')
            pg.query(f'GRANT CONNECT ON DATABASE "{database}" TO "{role}";')
            pg.query(f'GRANT USAGE ON SCHEMA "{schema}" TO "{role}";')
            pg.query(f'GRANT SELECT ON "{schema}"."{denied}" TO "{role}";')
        finally:
            pg.database = original
        # The destructive menu is absent on read-only profiles while the same
        # parent entry and its non-destructive table action remain available.
        self._write_relation_profile(pg, database, read_only=True)
        readonly = self.replay(
            self._relation_entry(cancelled), until=5.0, size="700x560", theme=theme,
        )
        self.expect_rendered(readonly, key=f"tree-table-{cancelled}")
        self.assertFalse(visible(readonly, text="Drop"))
        self.assertTrue(visible(readonly, text="Open Table"))

        # Cancel through Escape: no SQL runs, the dialog closes, and focus
        # returns to the exact clicked relation row.
        self._write_relation_profile(pg, database)
        cancel_steps = self._relation_entry(cancelled)
        menu = self.replay(cancel_steps, until=5.0, size="700x560", theme=theme)
        self.expect_rendered(menu, key=f"tree-table-{cancelled}")
        action, action_key, item_index = self._drop_relation_action(menu, "Drop")
        indices = [int(match.group(1)) for node in menu["elements"]
                   if node.get("text") and (match := re.search(
                       r"navigator-table-structure-item(\d+)", node.get("path", "")))]
        self.assertEqual(item_index, max(indices), "Drop follows the non-destructive relation actions")
        self.assertTrue(all(
            node["rect"][0] >= 0 and node["rect"][1] >= 0
            and node["rect"][0] + node["rect"][2] <= menu["viewport"][0]
            and node["rect"][1] + node["rect"][3] <= menu["viewport"][1]
            for node in menu["elements"]
            if re.search(r"/navigator-table-structure-item\d+", node.get("path", ""))
        ), "the narrow table menu must remain inside the viewport")

        opening = [*cancel_steps, tap(5.15, action_key)]
        prepared = self.replay(opening, until=6.1, size="700x560", theme=theme)
        self.expect_rendered(prepared, key="native-drop-relation-confirm")
        message = next(node.get("text", "") for node in prepared["elements"]
                       if node.get("key") == "native-drop-relation-confirm-message-text")
        self.assertIn(cancelled, message)
        panel = next(node["rect"] for node in prepared["elements"]
                     if node.get("key") == "native-drop-relation-confirm" and not node.get("exiting"))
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
            [*opening, key(6.8, "Escape")], until=7.4, size="700x560", theme=theme,
        )
        self.assertFalse(visible(cancelled_tree, key="native-drop-relation-confirm"))
        self.assertTrue(any(node.get("key") == f"tree-table-{cancelled}"
                            and node.get("focused") and not node.get("exiting")
                            for node in cancelled_tree["elements"]),
                        "Escape must return focus to the exact relation row")
        self.assertEqual(self._relation_count(pg, database, schema, cancelled), "1")

        # A role can read the exact relation but does not own it. The request
        # reaches PostgreSQL, reports a generic permission failure, and leaves it.
        self._write_relation_profile(pg, database, user=role, password=role_password)
        denied_steps = self._relation_entry(denied)
        denied_menu = self.replay(denied_steps, until=5.0, size="700x560", theme=theme)
        _, denied_key, _ = self._drop_relation_action(denied_menu, "Drop")
        failed = self.replay(
            [*denied_steps, tap(5.15, denied_key), tap(7.0, "confirm-dialog-ok")],
            until=10.5, size="700x560", theme=theme,
        )
        notices = [node for node in failed["elements"]
                   if node.get("key", "").startswith("operation-failed-notice-")
                   and not node.get("exiting")]
        self.assertTrue(notices, "permission denial must show a visible operation failure notice")
        self.assertTrue(notices[0].get("description"), "the failure notice needs an explanation")
        self.assertEqual(self._relation_count(pg, database, schema, denied), "1")

        # Reuse the same production job for normal and materialized views;
        # success refreshes the catalog and removes the exact tree entry.
        self._write_relation_profile(pg, database)
        for name, label, ddl in (
            (dropped_table, "Drop", "DROP TABLE"),
            (dropped_view, "Drop View", "DROP VIEW"),
            (dropped_materialized, "Drop View", "DROP MATERIALIZED VIEW"),
        ):
            steps = self._relation_entry(name)
            tree = self.replay(steps, until=5.0, size="700x560", theme=theme)
            _, item, _ = self._drop_relation_action(tree, label)
            succeeded = self.replay(
                [*steps, tap(5.15, item),
                 key(6.8, "Tab"), key(7.0, "Tab"), key(7.2, "Enter")],
                until=13.0, size="700x560", theme=theme,
            )
            self.assertEqual(self._relation_count(pg, database, schema, name), "0")
            self.assertFalse(visible(succeeded, key=f"tree-table-{name}"))
            self.assertFalse(any(node.get("key", "").startswith("operation-failed-notice-")
                                 and not node.get("exiting") for node in succeeded["elements"]))


def with_drop_relation_journey(suite, configs):
    if "postgresql" not in configs:
        return

    def journey(self):
        self.run_postgres_drop_relations(configs["postgresql"])

    suite.test_postgresql_native_drop_relation_confirmation_and_lifecycle = journey
