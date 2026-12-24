"""Native Create Schema, driven headlessly against the disposable PG fixture."""
import json
import re
import uuid

from offline import fill, key
from scenarios import fixture, tap, visible
from tcp_sql import DisposableSql


class CreateSchemaJourney:
    def test_create_schema_is_hidden_for_unsupported_sqlite(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8",
        )
        sqlite_menu = self.replay([
            tap(.5, "conn-open-e2e-sqlite"),
            {"t": 3.2, "type": "secondary-click", "key": "tree-db-main"},
        ], until=4.2, size="700x560", theme="light")
        self.assertFalse(
            any(visible(sqlite_menu, text=label) for label in ("Create Schema", "创建 Schema")),
            "drivers without the create_schema capability must not offer schema creation",
        )

    def run_postgres_create_schema(self, config, *, theme="light"):
        pg = DisposableSql("postgresql", config)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en"}}), encoding="utf-8",
        )
        pg.write_profile(self)
        suffix = uuid.uuid4().hex[:8]
        created = f"rune_schema_{suffix}"
        cancelled = f"rune_cancel_{suffix}"
        self.addCleanup(pg.query, f'DROP SCHEMA IF EXISTS "{created}" CASCADE;')
        self.addCleanup(pg.query, f'DROP SCHEMA IF EXISTS "{cancelled}" CASCADE;')

        def entry(at=4.2):
            return [
                tap(.5, "conn-open-e2e-tcp-sql"),
                {"t": at, "type": "secondary-click", "key": f"tree-db-{pg.database}"},
            ]

        pg.write_profile(self, read_only=True)
        read_only = self.replay(entry(), until=5.0, size="700x560", theme=theme)
        self.assertFalse(
            any(visible(read_only, text=label) for label in ("Create Schema", "创建 Schema")),
            "read-only connections must not offer schema creation",
        )
        pg.write_profile(self)

        menu_steps = entry()
        menu = self.replay(menu_steps, until=5.0, size="700x560", theme=theme)
        action = next((node for node in menu["elements"]
                       if node.get("text") in {"Create Schema", "创建 Schema"}
                       and re.search(r"/navigator-sqlite-database-item\d+", node["path"])), None)
        self.assertIsNotNone(action, "Create Schema must be available from the live database context menu")
        action_index = int(re.search(r"navigator-sqlite-database-item(\d+)", action["path"]).group(1))
        new_table = next((node for node in menu["elements"]
                          if node.get("text") in {"New Table", "新建表"}
                          and re.search(r"/navigator-sqlite-database-item\d+", node["path"])), None)
        batch_export = next((node for node in menu["elements"]
                             if node.get("text") in {"Export…", "导出…"}
                             and re.search(r"/navigator-sqlite-database-item\d+", node["path"])), None)
        self.assertIsNotNone(new_table, "New Table should keep its existing position before Create Schema")
        self.assertIsNotNone(batch_export, "Batch Export should keep its existing position after Create Schema")
        new_table_index = int(re.search(r"navigator-sqlite-database-item(\d+)", new_table["path"]).group(1))
        batch_index = int(re.search(r"navigator-sqlite-database-item(\d+)", batch_export["path"]).group(1))
        self.assertLess(batch_index, new_table_index)
        self.assertLess(new_table_index, action_index)
        self.assertTrue(all(
            node["rect"][0] >= 0 and node["rect"][1] >= 0
            and node["rect"][0] + node["rect"][2] <= menu["viewport"][0]
            and node["rect"][1] + node["rect"][3] <= menu["viewport"][1]
            for node in (new_table, action, batch_export)
        ), "database menu actions must remain within the narrow viewport")
        action_key = re.search(r"/(navigator-sqlite-database-item\d+)/", action["path"]).group(1)

        open_dialog = [*menu_steps, tap(5.15, action_key)]
        prepared = self.replay(
            open_dialog, until=6.2, size="700x560", theme=theme,
            snap=self.artifacts / f"create-schema-{theme}-700x560.png" if self.artifacts else None,
        )
        self.expect_rendered(prepared, key="admin-create-dialog")
        self.expect_rendered(prepared, key="admin-create-name-input")
        self.expect_rendered(prepared, key="admin-create-field-owner")
        name_field = next(node for node in prepared["elements"]
                          if node.get("key") == "admin-create-name-input" and not node.get("exiting"))
        name_prefix = f"{name_field['path']}/"
        self.assertTrue(any(
            node.get("key") == "input" and node.get("path", "").startswith(name_prefix)
            and node.get("path", "").endswith("/value/input")
            and node.get("focusable") and node.get("focused") and not node.get("exiting")
            for node in prepared["elements"]
        ), "the bound schema name input must own focus")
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

        cancel_steps = [*open_dialog, *fill(5.5, "admin-create-name-input", cancelled), key(7.1, "Escape")]
        cancelled_tree = self.replay(cancel_steps, until=7.8, size="700x560", theme=theme)
        self.assertFalse(visible(cancelled_tree, key="admin-create-dialog"))
        self.assertTrue(any(
            node.get("key") == f"tree-db-{pg.database}" and node.get("focused") and not node.get("exiting")
            for node in cancelled_tree["elements"]
        ), "Escape must restore focus to the database row")
        self.assertEqual(
            pg.query(f"SELECT COUNT(*) FROM information_schema.schemata WHERE schema_name='{cancelled}';"),
            "0",
        )

        success_steps = [*open_dialog, *fill(5.5, "admin-create-name-input", created), key(7.2, "Enter")]
        succeeded = self.replay(success_steps, until=14.5, size="700x560", theme=theme)
        self.assertFalse(visible(succeeded, key="admin-create-dialog"))
        self.assertEqual(
            pg.query(f"SELECT COUNT(*) FROM information_schema.schemata WHERE schema_name='{created}';"),
            "1",
        )
        self.assertTrue(any(
            node.get("key") == f"tree-schema-{pg.database}-{created}" and not node.get("exiting")
            for node in succeeded["elements"]
        ), "the refreshed Navigator catalog must contain the created schema row")
        self.assertFalse(visible(succeeded, key="admin-create-error"))

        duplicate_menu = self.replay(menu_steps, until=5.0, size="700x560", theme=theme)
        duplicate_action = next((node for node in duplicate_menu["elements"]
                                 if node.get("text") in {"Create Schema", "创建 Schema"}
                                 and re.search(r"/navigator-sqlite-database-item\d+", node["path"])), None)
        self.assertIsNotNone(duplicate_action, "Create Schema must remain available after refreshing the database menu")
        duplicate_key = re.search(
            r"/(navigator-sqlite-database-item\d+)/", duplicate_action["path"]
        ).group(1)
        duplicate_steps = [*menu_steps, tap(5.15, duplicate_key),
                           *fill(5.5, "admin-create-name-input", "public"), key(6.7, "Enter")]
        failed = self.replay(duplicate_steps, until=10.0, size="700x560", theme=theme)
        self.expect_rendered(failed, key="admin-create-dialog")
        self.expect_rendered(failed, key="admin-create-error")
        self.assertEqual(
            pg.query("SELECT COUNT(*) FROM information_schema.schemata WHERE schema_name='public';"),
            "1",
        )
        dismissed = self.replay([*duplicate_steps, tap(10.2, "admin-create-cancel")],
                                until=11.0, size="700x560", theme=theme)
        self.assertFalse(visible(dismissed, key="admin-create-dialog"))
        self.assertEqual(
            pg.query(f"SELECT COUNT(*) FROM information_schema.schemata WHERE schema_name='{created}';"),
            "1",
        )


def with_create_schema_journey(suite, configs):
    if "postgresql" not in configs:
        return

    def light_journey(self):
        self.run_postgres_create_schema(configs["postgresql"], theme="light")

    def dark_journey(self):
        self.run_postgres_create_schema(configs["postgresql"], theme="dark")

    suite.test_postgresql_native_create_schema_database_dialog_lifecycle = light_journey
    suite.test_postgresql_native_create_schema_database_dialog_dark_lifecycle = dark_journey
