"""Native database context drop confirmation on an isolated PostgreSQL server."""
import json
import os
import re
import uuid

from offline import fixture, key
from scenarios import tap, visible
from tcp_sql import DisposableSql


THEME = os.environ.get("DATAZEN_NATIVE_THEME", "light")
if THEME not in {"light", "dark"}:
    raise ValueError("DATAZEN_NATIVE_THEME must be light or dark")


class DropDatabaseJourney:
    def _write_drop_profile(self, pg, database, *, user=None, password=None, read_only=False):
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
    def _entry(database, *, narrow=False):
        actions = [tap(.5, "conn-open-e2e-tcp-sql")]
        if narrow:
            # Read-only and cancel checks intentionally use a short viewport.
            # Scroll the real expanded tree to the database before opening its menu.
            actions.append({"t": 3.3, "type": "wheel", "key": "navigator-connections", "dy": -260})
        return [*actions, {"t": 4.2, "type": "secondary-click", "key": f"tree-db-{database}"}]

    def _drop_action(self, tree):
        action = next((node for node in tree["elements"]
                       if node.get("text") == "Drop Database"
                       and re.search(r"/navigator-sqlite-database-item\d+", node.get("path", ""))), None)
        self.assertIsNotNone(action, "Drop Database must be present on a writable database context")
        return action, re.search(r"/(navigator-sqlite-database-item\d+)/", action["path"]).group(1)

    def test_drop_database_is_hidden_for_unsupported_sqlite(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            json.dumps({"safeMode": False, "ui": {"language": "en", "themeMode": THEME}}),
            encoding="utf-8",
        )
        self.assertIs(
            json.loads((self.root / "settings.json").read_text(encoding="utf-8")).get("safeMode"),
            False,
        )
        menu = self.replay([
            tap(.5, "conn-open-e2e-sqlite"),
            {"t": 3.2, "type": "secondary-click", "key": "tree-db-main"},
        ], until=4.2, size="700x560", theme=THEME)
        self.assertFalse(visible(menu, text="Drop Database"),
                         "the SQLite catalog must not expose a missing drop_database command")

    def run_postgres_drop_database(self, config):
        pg = DisposableSql("postgresql", config)
        (self.root / "settings.json").write_text(
            json.dumps({"safeMode": False, "ui": {"language": "en", "themeMode": THEME}}),
            encoding="utf-8",
        )
        self.assertIs(
            json.loads((self.root / "settings.json").read_text(encoding="utf-8")).get("safeMode"),
            False,
        )
        suffix = os.environ.get("DATAZEN_R20_DROP_SUFFIX") or uuid.uuid4().hex[:10]
        if not re.fullmatch(r"[a-z0-9]{1,24}", suffix):
            raise ValueError("R20 drop database fixture suffix must be 1-24 lowercase letters or digits")
        cancelled = f"rune_r20_{suffix}_cancel"
        denied = f"rune_r20_{suffix}_denied"
        dropped = f"rune_r20_{suffix}_success"
        role = f"rune_drop_reader_{suffix}"
        role_password = "rune-role-" + uuid.uuid4().hex

        # Cleanup runs in reverse registration order: remove databases before
        # dropping the role that has CONNECT on the denied target.
        self.addCleanup(pg.query, f'DROP ROLE IF EXISTS "{role}";')
        for database in (cancelled, denied, dropped):
            self.addCleanup(pg.query, f'DROP DATABASE IF EXISTS "{database}" WITH (FORCE);')
            pg.query(f'CREATE DATABASE "{database}";')
        pg.query(f"CREATE ROLE \"{role}\" LOGIN PASSWORD '{role_password}';")
        pg.query(f'GRANT CONNECT ON DATABASE "{denied}" TO "{role}";')

        # Read-only target: the destructive item stays hidden in the real menu.
        self._write_drop_profile(pg, cancelled, read_only=True)
        read_only = self.replay(self._entry(cancelled, narrow=True), until=5.0, size="700x560", theme=THEME)
        self.assertFalse(visible(read_only, text="Drop Database"))

        # Escape must close the shared confirmation without invoking the driver.
        self._write_drop_profile(pg, cancelled)
        menu_steps = self._entry(cancelled, narrow=True)
        menu_snap = (
            self.artifacts / f"drop-database-menu-{THEME}-700x560.png"
            if self.artifacts else None
        )
        menu = self.replay(menu_steps, until=5.0, size="700x560", theme=THEME, snap=menu_snap)
        self.expect_rendered(menu, key=f"tree-db-{cancelled}")
        expected_menu = [
            "Refresh", "New Query", "Query History", "Execute SQL File",
            "Copy Database Name", "View ER Diagram", "New Table", "Create Schema",
            "Data Transfer", "Compare Schema", "Compare Data", "Backup Database",
            "Restore Database", "Close Database Connection", "Drop Database",
        ]
        menu_labels = sorted(
            (int(match.group(1)), node.get("text", ""))
            for node in menu["elements"]
            if node.get("text")
            and (match := re.search(
                r"/navigator-sqlite-database-item(\d+)/content/label$",
                node.get("path", ""),
            ))
        )
        self.assertEqual([label for _, label in menu_labels], expected_menu)
        close_action = next(
            node for node in menu["elements"]
            if node.get("text") == "Close Database Connection"
            and re.search(r"/navigator-sqlite-database-item\d+", node.get("path", ""))
        )
        close_key = re.search(r"/(navigator-sqlite-database-item\d+)/", close_action["path"]).group(1)
        # The menu itself has a second scroll viewport at this size.
        menu_tail = {"t": 4.85, "type": "wheel", "key": "navigator-sqlite-database-scroll-area", "dy": -150}
        closed_database = self.replay(
            [
                *menu_steps, menu_tail,
                tap(5.15, close_key),
                tap(7.0, "home-quick-new-query"),
                tap(8.0, "sql-editor-scroll"),
                {"t": 8.3, "type": "key", "name": "a", "cmd": True},
                {"t": 8.7, "type": "paste", "text": "SELECT current_database();"},
                tap(10.0, "sql-run"),
            ],
            until=13.0, size="700x560", theme=THEME,
        )
        self.expect_rendered(closed_database, text=cancelled, within="result-workspace")
        self.assertTrue(any(
            node.get("key", "").startswith("operation-failed-notice-")
            and not node.get("exiting") for node in closed_database["elements"]
        ), "the driver's own database must refuse pool close without disconnecting the session")
        action, action_key = self._drop_action(menu)
        path_index = int(re.search(r"navigator-sqlite-database-item(\d+)", action["path"]).group(1))
        item_indices = [int(match.group(1)) for node in menu["elements"]
                        if node.get("text") and (match := re.search(
                            r"navigator-sqlite-database-item(\d+)", node.get("path", "")))]
        self.assertEqual(path_index, max(item_indices),
                         "Drop Database follows the non-destructive database menu items")
        self.assertTrue(all(
            node["rect"][0] >= 0 and node["rect"][1] >= 0
            and node["rect"][0] + node["rect"][2] <= menu["viewport"][0]
            and node["rect"][1] + node["rect"][3] <= menu["viewport"][1]
            for node in menu["elements"]
            if re.search(r"/navigator-sqlite-database-item\d+", node.get("path", ""))
        ), "the database context menu must stay inside the narrow viewport")

        open_dialog = [*menu_steps, menu_tail, tap(5.15, action_key)]
        dialog_snap = (
            self.artifacts / f"drop-database-confirm-{THEME}-700x560.png"
            if self.artifacts else None
        )
        prepared = self.replay(
            open_dialog, until=6.1, size="700x560", theme=THEME, snap=dialog_snap,
        )
        self.expect_rendered(prepared, key="native-drop-database-confirm")
        self.expect_rendered(prepared, key="native-drop-database-confirm-message-text")
        self.assertIn(cancelled, next(node.get("text", "") for node in prepared["elements"]
                                      if node.get("key") == "native-drop-database-confirm-message-text"))
        panel = next(node["rect"] for node in prepared["elements"]
                     if node.get("key") == "native-drop-database-confirm" and not node.get("exiting"))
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
            [*open_dialog, key(6.8, "Escape")], until=7.4, size="700x560", theme=THEME,
        )
        self.assertFalse(visible(cancelled_tree, key="native-drop-database-confirm"))
        self.assertTrue(any(node.get("key") == f"tree-db-{cancelled}"
                            and node.get("focused") and not node.get("exiting")
                            for node in cancelled_tree["elements"]),
                        "Escape must return focus to the selected database row")
        self.assertEqual(pg.query(
            f"SELECT COUNT(*) FROM pg_database WHERE datname='{cancelled}';"), "1")

        # A connected role without ownership can see the action but cannot drop.
        self._write_drop_profile(pg, denied, user=role, password=role_password)
        denied_steps = self._entry(denied)
        denied_menu = self.replay(denied_steps, until=5.0, size="900x900", theme=THEME)
        _, denied_key = self._drop_action(denied_menu)
        failed = self.replay(
            [*denied_steps, tap(5.15, denied_key), tap(7.0, "confirm-dialog-ok")],
            until=10.5, size="900x900", theme=THEME,
        )
        notices = [node for node in failed["elements"]
                   if node.get("key", "").startswith("operation-failed-notice-")
                   and not node.get("exiting")]
        self.assertTrue(notices, "permission denial must show a visible operation failure notice")
        self.assertTrue(notices[0].get("description"), "the operation failure notice needs a message")
        self.assertFalse(visible(failed, key="native-drop-database-confirm"))
        self.assertEqual(pg.query(f"SELECT COUNT(*) FROM pg_database WHERE datname='{denied}';"), "1")

        # Dropping the configured active database must move the host to its
        # PostgreSQL fallback, refresh the catalog, and remove the row.
        self._write_drop_profile(pg, dropped)
        success_steps = self._entry(dropped)
        success_menu = self.replay(success_steps, until=5.0, size="900x900", theme=THEME)
        _, success_key = self._drop_action(success_menu)
        succeeded = self.replay(
            [
                *success_steps,
                tap(5.15, success_key),
                tap(7.0, "confirm-dialog-ok"),
                tap(15.0, "home-quick-new-query"),
                tap(16.0, "sql-editor-scroll"),
                {"t": 16.3, "type": "key", "name": "a", "cmd": True},
                {"t": 16.7, "type": "paste", "text": "SELECT current_database();"},
                tap(19.0, "sql-run"),
            ],
            until=23.0, size="900x900", theme=THEME,
        )
        self.assertEqual(pg.query(f"SELECT COUNT(*) FROM pg_database WHERE datname='{dropped}';"), "0")
        self.assertFalse(visible(succeeded, key=f"tree-db-{dropped}"))
        self.expect_rendered(succeeded, text="postgres", within="result-workspace")
        self.assertFalse(any(
            node.get("key", "").startswith("operation-failed-notice-")
            and not node.get("exiting") for node in succeeded["elements"]
        ))


def with_drop_database_journey(suite, configs):
    if "postgresql" not in configs:
        return

    def journey(self):
        self.run_postgres_drop_database(configs["postgresql"])

    suite.test_postgresql_native_drop_database_confirmation_and_lifecycle = journey
