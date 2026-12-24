"""Native Create Database, driven headlessly against the disposable PG fixture."""
import json
import re
import uuid

from offline import fill, key
from scenarios import tap, visible
from tcp_sql import DisposableSql


class CreateDatabaseJourney:
    def run_postgres_create_database(self, config, *, theme="light", default_database=True):
        pg = DisposableSql("postgresql", config)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en"}}), encoding="utf-8",
        )
        pg.write_profile(self, default_database=default_database)
        tag = uuid.uuid4().hex[:12]
        created = f"rune_created_{tag}"
        cancelled = f"rune_cancelled_{tag}"
        self.addCleanup(pg.query, f"DROP DATABASE IF EXISTS {created};")
        self.addCleanup(pg.query, f"DROP DATABASE IF EXISTS {cancelled};")

        def entry(at=3.4):
            return [
                tap(.5, "conn-open-e2e-tcp-sql"),
                {"t": at, "type": "secondary-click", "key": "nav-conn-recent-e2e-tcp-sql"},
            ]

        pg.write_profile(self, read_only=True, default_database=default_database)
        read_only_menu = self.replay(entry(), until=4.2, size="700x560", theme=theme)
        self.assertFalse(visible(read_only_menu, text="Create Database"),
                         "read-only connections must not offer database creation")
        pg.write_profile(self)

        menu_steps = entry()
        menu = self.replay(menu_steps, until=4.2, size="700x560", theme=theme)
        action = next((node for node in menu["elements"]
                       if node.get("text") == "Create Database"
                       and re.search(r"/navigator-connection-context-item\d+", node["path"])), None)
        self.assertIsNotNone(action, "Create Database must be available from the live connection root")
        action_key = re.search(r"/(navigator-connection-context-item\d+)/", action["path"]).group(1)

        open_dialog = [*menu_steps, tap(4.35, action_key)]
        prepared = self.replay(
            open_dialog, until=5.5, size="700x560", theme=theme,
            snap=self.artifacts / f"create-database-{theme}-700x560.png" if self.artifacts else None,
        )
        self.expect_rendered(prepared, key="admin-create-dialog")
        self.expect_rendered(prepared, key="admin-create-name-input")
        self.expect_rendered(prepared, key="admin-create-field-encoding")
        self.expect_rendered(prepared, key="admin-create-field-owner")
        name_field = next(node for node in prepared["elements"]
                          if node.get("key") == "admin-create-name-input" and not node.get("exiting"))
        name_prefix = f"{name_field['path']}/"
        self.assertTrue(any(node.get("key") == "input" and node.get("path", "").startswith(name_prefix)
                            and node.get("path", "").endswith("/value/input")
                            and node.get("focusable") and node.get("focused") and not node.get("exiting")
                            for node in prepared["elements"]),
                        "the bound name input, not its styled wrapper, must own focus")
        panel = next(node["rect"] for node in prepared["elements"]
                     if node.get("key") == "admin-create-dialog" and not node.get("exiting"))
        self.assertGreaterEqual(panel[0], 0)
        self.assertGreaterEqual(panel[1], 0)
        self.assertLessEqual(panel[0] + panel[2], prepared["viewport"][0])
        self.assertLessEqual(panel[1] + panel[3], prepared["viewport"][1])
        cancel_rect = next(node["rect"] for node in prepared["elements"]
                           if node.get("key") == "admin-create-cancel" and not node.get("exiting"))
        submit_rect = next(node["rect"] for node in prepared["elements"]
                           if node.get("key") == "admin-create-submit" and not node.get("exiting"))
        self.assertAlmostEqual(cancel_rect[1], submit_rect[1], delta=1)
        self.assertLess(cancel_rect[0], submit_rect[0])

        cancel_tree = self.replay([*open_dialog, *fill(4.8, "admin-create-name-input", cancelled),
                                   key(6.2, "Escape")], until=7.0, size="700x560", theme=theme)
        self.assertFalse(visible(cancel_tree, key="admin-create-dialog"))
        self.assertTrue(any(node.get("key") == "nav-conn-recent-e2e-tcp-sql"
                            and node.get("focused") and not node.get("exiting")
                            for node in cancel_tree["elements"]), "Escape must restore focus to the root row")
        self.assertEqual(pg.query(f"SELECT COUNT(*) FROM pg_database WHERE datname='{cancelled}';"), "0")

        success_actions = [*open_dialog, *fill(4.8, "admin-create-name-input", created), key(6.2, "Enter")]
        success = self.replay(success_actions, until=13.5, size="700x560", theme=theme)
        self.assertFalse(visible(success, key="admin-create-dialog"))
        self.assertEqual(pg.query(f"SELECT COUNT(*) FROM pg_database WHERE datname='{created}';"), "1")
        self.assertTrue(any(node.get("key") == f"tree-db-{created}" and not node.get("exiting")
                            for node in success["elements"]),
                        "the refreshed Navigator catalog must contain the created database row")
        self.assertFalse(visible(success, key="admin-create-error"))

        duplicate_actions = [*open_dialog, *fill(4.8, "admin-create-name-input", pg.database),
                             key(5.8, "Enter")]
        failed = self.replay(duplicate_actions, until=9.0, size="700x560", theme=theme)
        self.expect_rendered(failed, key="admin-create-dialog")
        self.expect_rendered(failed, key="admin-create-error")
        self.assertEqual(pg.query(f"SELECT COUNT(*) FROM pg_database WHERE datname='{created}';"), "1")
        cancel_after_error = self.replay([*duplicate_actions, tap(9.2, "admin-create-cancel")],
                                         until=10.1, size="700x560", theme=theme)
        self.assertFalse(visible(cancel_after_error, key="admin-create-dialog"))
        self.assertEqual(pg.query(f"SELECT COUNT(*) FROM pg_database WHERE datname='{created}';"), "1")


def with_create_database_journey(suite, configs):
    if "postgresql" not in configs:
        return

    def light_journey(self):
        self.run_postgres_create_database(configs["postgresql"], theme="light")

    def dark_journey(self):
        self.run_postgres_create_database(
            configs["postgresql"], theme="dark", default_database=False,
        )

    suite.test_postgresql_native_create_database_root_dialog_lifecycle = light_journey
    suite.test_postgresql_native_create_database_root_dialog_dark_lifecycle = dark_journey
