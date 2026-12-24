"""Native schema context drop confirmation on an isolated PostgreSQL server."""
import json
import os
import re
import uuid

from offline import fixture, key
from scenarios import tap, visible
from tcp_sql import DisposableSql


class DropSchemaJourney:
    def _write_profile(self, pg, database, *, user=None, password=None, read_only=False):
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
    def _schema_entry(database, schema):
        return [
            tap(.5, "conn-open-e2e-tcp-sql"),
            {"t": 3.75, "type": "wheel", "x": 180, "y": 400, "dy": -532},
            {"t": 4.2, "type": "secondary-click", "key": f"tree-schema-{database}-{schema}"},
        ]

    def _drop_schema_action(self, tree):
        action = next((node for node in tree["elements"]
                       if node.get("text") == "Drop Schema"
                       and re.search(r"/navigator-sqlite-schema-item\d+", node.get("path", ""))), None)
        self.assertIsNotNone(action, "Drop Schema must appear on a writable schema context")
        item_index = int(re.search(r"navigator-sqlite-schema-item(\d+)", action["path"]).group(1))
        return action, re.search(r"/(navigator-sqlite-schema-item\d+)/", action["path"]).group(1), item_index

    def _query_in(self, pg, database, sql):
        original = pg.database
        pg.database = database
        try:
            return pg.query(sql)
        finally:
            pg.database = original

    def run_postgres_drop_schema(self, config):
        pg = DisposableSql("postgresql", config)
        theme = os.environ.get("DATAZEN_RUNE_DROP_SCHEMA_THEME", "light")
        self.assertIn(theme, ("light", "dark"))
        (self.root / "settings.json").write_text(
            json.dumps({"safeMode": False, "ui": {"language": "en", "themeMode": theme}}),
            encoding="utf-8",
        )
        suffix = os.environ.get("DATAZEN_R21_SCHEMA_SUFFIX") or uuid.uuid4().hex[:10]
        if not re.fullmatch(r"[a-z0-9]{1,16}", suffix):
            raise ValueError("R21 schema fixture suffix must be 1-16 lowercase letters or digits")
        database = f"rune_schema_target_{suffix}"
        cancelled = f"rune_schema_cancel_{suffix}"
        denied = f"rune_schema_denied_{suffix}"
        dropped = f"rune_schema_success_{suffix}"
        role = f"rune_schema_reader_{suffix}"
        role_password = "rune-role-" + uuid.uuid4().hex

        self.addCleanup(pg.query, f'DROP ROLE IF EXISTS "{role}";')
        self.addCleanup(pg.query, f'DROP DATABASE IF EXISTS "{database}" WITH (FORCE);')
        # A previous process may have exited before its unittest cleanup ran.
        # Remove only this exact allowlisted disposable suffix before reuse.
        pg.query(f'DROP DATABASE IF EXISTS "{database}" WITH (FORCE);')
        pg.query(f'DROP ROLE IF EXISTS "{role}";')
        pg.query(f'CREATE DATABASE "{database}";')
        for schema in (cancelled, denied, dropped):
            self.addCleanup(self._query_in, pg, database, f'DROP SCHEMA IF EXISTS "{schema}" CASCADE;')
            self._query_in(pg, database, f'CREATE SCHEMA "{schema}";')
        self._query_in(pg, database, f'CREATE TABLE "{dropped}".items(id integer PRIMARY KEY);')
        pg.query(f'CREATE ROLE "{role}" LOGIN PASSWORD \'{role_password}\';')
        pg.query(f'GRANT CONNECT ON DATABASE "{database}" TO "{role}";')
        self._query_in(pg, database, f'GRANT USAGE ON SCHEMA "{denied}" TO "{role}";')

        # Read-only profiles must not expose the destructive item.
        self._write_profile(pg, pg.database, read_only=True)
        readonly = self.replay(
            self._schema_entry(database, cancelled), until=5.0, size="700x560", theme=theme,
        )
        self.assertIs(
            json.loads((self.root / "settings.json").read_text(encoding="utf-8")).get("safeMode"),
            False,
        )
        self.expect_rendered(readonly, key=f"tree-schema-{database}-{cancelled}")
        self.assertTrue(any(
            "/navigator-sqlite-schema-item" in node.get("path", "")
            for node in readonly["elements"]
        ), "the read-only schema menu should retain its non-destructive items")
        self.assertFalse(visible(readonly, text="Drop Schema"))

        # Escape closes the shared warning dialog, returns focus, and leaves the
        # explicitly targeted schema intact. The active profile remains on the
        # fixture database while the context target is in another database.
        # Capture an apples-to-apples parent-menu state on the target database
        # first; the destructive journeys below still exercise an explicit
        # database distinct from the retained session target.
        self._write_profile(pg, database)
        parity = self.replay(
            self._schema_entry(database, cancelled), until=5.0, size="700x560", theme=theme,
            snap=(self.artifacts / f"drop-schema-menu-{theme}-700x560.png" if self.artifacts else None),
        )
        self.assertIs(
            json.loads((self.root / "settings.json").read_text(encoding="utf-8")).get("safeMode"),
            False,
        )
        self.expect_rendered(parity, key=f"tree-schema-{database}-{cancelled}")
        behavior = self.replay(
            [tap(.5, "rail-settings"), tap(1.4, "settings-nav-behavior")],
            until=3.3, size="700x560", theme=theme,
        )
        def accessibility_nodes(node):
            yield node
            for child in node.get("children", ()):
                yield from accessibility_nodes(child)

        safe_mode = next(
            node for node in accessibility_nodes(behavior["accessibility"])
            if node.get("key") == "settings-safe-mode-switch"
        )
        self.assertIn("unchecked", safe_mode.get("states", ()))
        expected_menu = [
            "Refresh", "New Query", "Query History", "Execute SQL File", "Copy Name",
            "View ER Diagram", "New Table", "Data Transfer", "Compare Schema",
            "Compare Data", "Drop Schema",
        ]
        menu_labels = sorted(
            (int(match.group(1)), node.get("text", ""))
            for node in parity["elements"]
            if node.get("text")
            and (match := re.search(
                r"/navigator-sqlite-schema-item(\d+)/content/label$",
                node.get("path", ""),
            ))
        )
        self.assertEqual([label for _, label in menu_labels], expected_menu)
        menu_rect = next(node["rect"] for node in parity["elements"]
                         if node.get("key") == "navigator-sqlite-schema-menu"
                         and not node.get("exiting"))
        self.assertTrue(
            menu_rect[0] >= 0 and menu_rect[1] >= 0
            and menu_rect[0] + menu_rect[2] <= parity["viewport"][0]
            and menu_rect[1] + menu_rect[3] <= parity["viewport"][1],
            "the full React-parity schema menu must fit the narrow viewport",
        )

        self._write_profile(pg, pg.database)
        cancel_steps = self._schema_entry(database, cancelled)
        menu = self.replay(cancel_steps, until=5.0, size="700x560", theme=theme)
        self.expect_rendered(menu, key=f"tree-schema-{database}-{cancelled}")
        action, action_key, item_index = self._drop_schema_action(menu)
        indices = [int(match.group(1)) for node in menu["elements"]
                   if node.get("text") and (match := re.search(
                       r"navigator-sqlite-schema-item(\d+)", node.get("path", "")))]
        self.assertEqual(item_index, max(indices), "Drop Schema follows the schema's other actions")
        self.assertTrue(all(
            node["rect"][0] >= 0 and node["rect"][1] >= 0
            and node["rect"][0] + node["rect"][2] <= menu["viewport"][0]
            and node["rect"][1] + node["rect"][3] <= menu["viewport"][1]
            for node in menu["elements"]
            if re.search(r"/navigator-sqlite-schema-item\d+", node.get("path", ""))
        ), "the schema menu must fit the narrow viewport")

        opening = [*cancel_steps, tap(5.15, action_key)]
        prepared = self.replay(
            opening, until=6.1, size="700x560", theme=theme,
            snap=(self.artifacts / f"drop-schema-confirm-{theme}-700x560.png" if self.artifacts else None),
        )
        self.expect_rendered(prepared, key="native-drop-schema-confirm")
        self.expect_rendered(prepared, key="native-drop-schema-confirm-message-text")
        self.assertIn(cancelled, next(node.get("text", "") for node in prepared["elements"]
                                      if node.get("key") == "native-drop-schema-confirm-message-text"))
        panel = next(node["rect"] for node in prepared["elements"]
                     if node.get("key") == "native-drop-schema-confirm" and not node.get("exiting"))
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
        self.assertFalse(visible(cancelled_tree, key="native-drop-schema-confirm"))
        self.assertTrue(any(node.get("key") == f"tree-schema-{database}-{cancelled}"
                            and node.get("focused") and not node.get("exiting")
                            for node in cancelled_tree["elements"]),
                        "Escape must return focus to the selected schema row")
        self.assertEqual(self._query_in(
            pg, database,
            f"SELECT COUNT(*) FROM pg_namespace WHERE nspname='{cancelled}';",
        ), "1")

        # A role with schema USAGE but without ownership can see the action;
        # submission must fail visibly and keep the schema.
        self._write_profile(pg, pg.database, user=role, password=role_password)
        denied_steps = self._schema_entry(database, denied)
        denied_menu = self.replay(denied_steps, until=5.0, size="700x560", theme=theme)
        _, denied_key, _ = self._drop_schema_action(denied_menu)
        failed = self.replay(
            [*denied_steps, tap(5.15, denied_key), tap(7.0, "confirm-dialog-ok")],
            until=10.5, size="700x560", theme=theme,
        )
        notices = [node for node in failed["elements"]
                   if node.get("key", "").startswith("operation-failed-notice-")
                   and not node.get("exiting")]
        self.assertTrue(notices, "permission denial must show a visible operation failure notice")
        self.assertTrue(notices[0].get("description"), "the operation failure notice needs a message")
        self.assertFalse(visible(failed, key="native-drop-schema-confirm"))
        self.assertEqual(self._query_in(
            pg, database,
            f"SELECT COUNT(*) FROM pg_namespace WHERE nspname='{denied}';",
        ), "1")

        # Success must route through database even though the retained session
        # is connected to the fixture database. Use keyboard to move from the
        # close button through Cancel to the destructive button and activate it.
        self._write_profile(pg, pg.database)
        success_steps = self._schema_entry(database, dropped)
        success_menu = self.replay(success_steps, until=5.0, size="700x560", theme=theme)
        _, success_key, _ = self._drop_schema_action(success_menu)
        succeeded = self.replay(
            [
                *success_steps,
                tap(5.15, success_key),
                key(6.8, "Tab"),
                key(7.0, "Tab"),
                key(7.2, "Enter"),
            ],
            until=16.0, size="700x560", theme=theme,
        )
        self.assertEqual(self._query_in(
            pg, database,
            f"SELECT COUNT(*) FROM pg_namespace WHERE nspname='{dropped}';",
        ), "0")
        self.assertFalse(visible(succeeded, key=f"tree-schema-{database}-{dropped}"))
        self.assertFalse(any(
            node.get("key", "").startswith("operation-failed-notice-")
            and not node.get("exiting") for node in succeeded["elements"]
        ))


def with_drop_schema_journey(suite, configs):
    if "postgresql" not in configs:
        return

    def journey(self):
        self.run_postgres_drop_schema(configs["postgresql"])

    suite.test_postgresql_native_drop_schema_confirmation_and_lifecycle = journey
