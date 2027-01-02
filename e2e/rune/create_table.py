"""Drive the Native workspace's create-table preview against real SQLite and PostgreSQL."""
from contextlib import closing
import json
import re
import sqlite3
import uuid

from scenarios import fixture, tap, type_text, visible
from tcp_sql import DisposableSql


class CreateTableJourneys:
    def test_create_table_from_database_and_schema_menus(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8",
        )
        with closing(sqlite3.connect(self.db)) as db:
            original = list(db.iterdump())

        steps = [tap(.5, "conn-open-e2e-sqlite"),
                 {"t": 3.2, "type": "secondary-click", "key": "tree-db-main"}]
        menu = self.replay(steps, until=4.0, size="700x560")
        # SQLite's single schema is named after its database, so the navigator
        # collapses the schema level (same rule as React `buildFlatRows.ts`):
        # the database menu is the only SQLite "New Table" entry. The schema
        # menu is covered by the PostgreSQL opt-in journey.
        self.assertFalse(visible(menu, key="tree-schema-main-main"))
        action = next((node for node in menu["elements"]
                       if node.get("text") == "New Table"
                       and re.search(r"/navigator-sqlite-(?:database|schema)-item\d+/", node["path"])), None)
        self.assertIsNotNone(action, "New Table missing from the SQLite database menu")
        key = re.search(r"/(navigator-sqlite-(?:database|schema)-item\d+)/",
                        action["path"]).group(1)
        editor = [*steps, tap(4.2, key), tap(5.5, "struct-editor-table-name"),
                  type_text(5.7, "customer_notes"), tap(7.0, "struct-editor-preview")]
        preview = self.replay(editor, until=8.4, size="700x560")
        self.assertTrue(any(node.get("key") == "struct-editor-target" and node.get("text") == "main"
                            for node in preview["elements"]))
        self.expect_rendered(preview, key="struct-plan-sql-0")
        returned = self.replay([*editor, tap(8.7, "struct-plan-close"),
                                tap(9.3, "struct-editor-cancel"),
                                tap(9.9, "confirm-dialog-ok")], until=11.0, size="700x560")
        self.assertFalse(visible(returned, key="native-create-table"))

        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(list(db.iterdump()), original)

    def test_create_table_narrow_field_grid_scrolls_with_its_header(self):
        fixture(self.store, self.db)
        steps = [tap(.5, "conn-open-e2e-sqlite"), tap(4.2, "home-quick-new-table")]
        standard = self.replay(steps, until=5.5, size="960x640", theme="light")
        standard_viewport = self._settled_rect(standard, "structure-column-table")
        standard_grid = self._settled_rect(standard, "structure-column-grid")
        self.assertAlmostEqual(standard_grid[2], standard_viewport[2], delta=1)
        remove_key = next(node["key"] for node in standard["elements"]
                          if (node.get("key") or "").startswith("structure-column-remove-col_"))
        remove = self._settled_rect(standard, remove_key)
        self.assertLessEqual(remove[0] + remove[2], standard_viewport[0] + standard_viewport[2])
        args = {"size": "700x560", "theme": "light"}
        before = self.replay(steps, until=5.5, **args)
        viewport = self._settled_rect(before, "structure-column-table")
        self.assertGreater(self._settled_rect(before, "structure-column-grid")[2], viewport[2])
        toolbar = self._settled_rect(before, "struct-editor-toolbar")
        before_headers = {node.get("key"): node["rect"] for node in before["elements"]
                          if (node.get("key") or "").startswith("structure-column-head-")}

        scrolled = self.replay([*steps, {"t": 5.6, "type": "wheel",
                                       "key": "structure-column-table", "dx": -390, "dy": 0}],
                               until=6.5, **args)
        default_header = self._settled_rect(scrolled, "structure-column-head-6")
        self.assertLess(default_header[0], before_headers["structure-column-head-6"][0])
        default_input = next(node["rect"] for node in scrolled["elements"]
                             if (node.get("key") or "").startswith("structure-column-default-col_"))
        self.assertAlmostEqual(default_input[0], default_header[0] + 8, delta=1)
        self.assertEqual(self._settled_rect(scrolled, "struct-editor-toolbar"), toolbar)

    def test_create_table_workspace_preview_and_cancel(self):
        fixture(self.store, self.db)
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute("PRAGMA journal_mode=WAL").fetchone(), ("wal",))
        before = self.db.read_bytes()
        steps = [
            tap(.5, "conn-open-e2e-sqlite"),
            tap(2.7, "tree-table-customers"),
            tap(4.2, "content-toolbar-new-table"),
            tap(5.3, "struct-editor-table-name"),
            type_text(5.7, "customer_notes"),
            tap(7.2, "struct-editor-preview"),
        ]
        preview = self.replay(steps, until=8.5, theme="light")
        self.expect_rendered(preview, key="native-create-table")
        self.expect_rendered(preview, key="struct-plan-sql-0")
        statement = next(n["text"] for n in preview["elements"]
                         if n.get("key") == "struct-plan-sql-0" and not n.get("exiting"))
        with closing(sqlite3.connect(":memory:")) as check:
            check.executescript(statement)
            self.assertEqual(check.execute(
                "SELECT pk FROM pragma_table_info('customer_notes') WHERE name='id'"
            ).fetchone(), (1,))
        returned = self.replay([
            *steps, tap(8.7, "struct-plan-close"), tap(9.3, "struct-editor-cancel"),
            tap(9.9, "confirm-dialog-ok"),
        ], until=11.2, theme="light")
        self.expect_rendered(returned, text="fixture-ada", within="cell-0-1")
        self.assertFalse(visible(returned, key="native-create-table"))
        self.assertEqual(self.db.read_bytes(), before)

    def test_create_table_workspace_submits_the_reviewed_sqlite_plan(self):
        fixture(self.store, self.db)
        steps = [
            tap(.5, "conn-open-e2e-sqlite"),
            tap(2.7, "tree-table-customers"),
            tap(4.2, "content-toolbar-new-table"),
            tap(5.3, "struct-editor-table-name"),
            type_text(5.7, "customers"),
            tap(7.2, "struct-editor-preview"),
            tap(8.7, "struct-editor-execute"),
            tap(10.6, "struct-editor-table-name"),
            {"t": 10.9, "type": "key", "name": "a", "cmd": True},
            type_text(11.2, "customer_notes"),
            tap(12.7, "struct-editor-preview"),
            tap(14.2, "struct-editor-execute"),
        ]
        result = self.replay(steps, until=16, theme="light", checkpoints=(10.3,))
        failed = json.loads((self.root / "tree.0.json").read_bytes())
        self.expect_rendered(failed, key="struct-editor-error-text")
        self.expect_rendered(failed, key="native-create-table")
        self.expect_rendered(result, key="result-message-text", text="customer_notes")
        self.assertFalse(visible(result, key="native-create-table"))
        with closing(sqlite3.connect(self.db)) as check:
            self.assertEqual(check.execute(
                "SELECT pk FROM pragma_table_info('customer_notes') WHERE name='id'"
            ).fetchone(), (1,))
            self.assertEqual(check.execute(
                "SELECT customer_name FROM customers ORDER BY id"
            ).fetchall(), [("fixture-ada",), ("fixture-lin",)])

    def test_create_table_workspace_reviews_and_submits_unique_index(self):
        fixture(self.store, self.db)
        steps = [
            tap(.5, "conn-open-e2e-sqlite"),
            tap(2.7, "tree-table-customers"),
            tap(4.2, "content-toolbar-new-table"),
            tap(5.3, "struct-editor-table-name"),
            type_text(5.7, "notes_with_index"),
            tap(7.0, "struct-editor-add-index"),
        ]
        draft = self.replay(steps, until=7.8, theme="light")
        index_key = next(n["key"] for n in draft["elements"]
                         if (n.get("key") or "").startswith("structure-index-row-idx_"))
        index_id = index_key.removeprefix("structure-index-row-")
        result = self.replay([
            *steps,
            tap(7.9, f"structure-index-add-{index_id}-id"),
            tap(8.4, f"structure-index-unique-{index_id}"),
            tap(8.9, f"structure-index-name-{index_id}"),
            {"t": 9.2, "type": "key", "name": "a", "cmd": True},
            type_text(9.6, "notes_unique_key"),
            tap(10.5, "struct-editor-preview"),
            tap(12.1, "struct-editor-execute"),
        ], until=14, theme="light", checkpoints=(11.7,))
        review = json.loads((self.root / "tree.0.json").read_bytes())
        self.expect_rendered(review, key="struct-plan-sql-0")
        self.expect_rendered(review, key="struct-plan-sql-1")
        self.assertTrue(any(n.get("key") == "struct-plan-sql-1" and "notes_unique_key" in n.get("text", "")
                            for n in review["elements"]))
        self.expect_rendered(result, key="result-message-text", text="notes_with_index")
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute(
                "SELECT [unique] FROM pragma_index_list('notes_with_index') WHERE name='notes_unique_key'"
            ).fetchall(), [(1,)])
            self.assertEqual(db.execute(
                "SELECT name FROM pragma_index_info((SELECT name FROM "
                "pragma_index_list('notes_with_index') WHERE origin='c'))"
            ).fetchall(), [("id",)])

    def run_postgres_create_table_in_selected_schema(self, config):
        pg = DisposableSql("postgresql", config)
        pg.write_profile(self)
        suffix = uuid.uuid4().hex[:8]
        schema = f"rune_scope_{suffix}"
        table = f"notes_{suffix}"
        pg.query(f"CREATE SCHEMA {schema};")
        self.addCleanup(pg.query, f"DROP SCHEMA {schema};")
        self.addCleanup(pg.query, f"DROP TABLE IF EXISTS {schema}.{table};")
        pg.query(f"CREATE TABLE public.{table}(marker INTEGER); INSERT INTO public.{table} VALUES (77);")
        self.addCleanup(pg.query, f"DROP TABLE public.{table};")

        steps = [
            tap(.5, "conn-open-e2e-tcp-sql"),
            tap(4.2, "home-quick-new-table"),
            tap(5.2, "struct-editor-table-name"),
            type_text(5.6, table),
            tap(6.8, "struct-editor-preview"),
            tap(7.5, f"create-table-schema-{schema}"),
            tap(8.2, "struct-editor-add-index"),
        ]
        draft = self.replay(steps, until=8.8, theme="light", size="960x640", checkpoints=(7.2,))
        missing_schema = json.loads((self.root / "tree.0.json").read_bytes())
        self.expect_rendered(missing_schema, key="struct-editor-error-text")
        self.assertFalse(visible(missing_schema, key="struct-plan-sql-0"))
        index_key = next(n["key"] for n in draft["elements"]
                         if (n.get("key") or "").startswith("structure-index-row-idx_"))
        index_id = index_key.removeprefix("structure-index-row-")
        review_steps = [
            *steps,
            tap(9, f"structure-index-add-{index_id}-id"),
            tap(9.5, f"structure-index-method-{index_id}"),
            tap(10, f"structure-index-method-{index_id}-hash"),
            tap(10.6, "struct-editor-preview"),
        ]
        review = self.replay(review_steps, until=12, theme="light", size="960x640")
        self.expect_rendered(review, key="struct-plan-sql-0")
        self.expect_rendered(review, key="struct-plan-sql-1")
        statements = {n.get("key"): n.get("text") for n in review["elements"] if not n.get("exiting")}
        self.assertIn(f'CREATE TABLE "{schema}"."{table}"', statements["struct-plan-sql-0"])
        self.assertIn(f'ON "{schema}"."{table}" USING hash ("id")', statements["struct-plan-sql-1"])
        self.assertEqual(pg.query(f"SELECT to_regclass('{schema}.{table}')"), "")

        result = self.replay([*review_steps, tap(12.2, "struct-editor-execute")],
                             until=15, theme="light", size="960x640")
        self.expect_rendered(result, key="result-message-text", text=table)
        self.assertEqual(pg.query(f"SELECT marker FROM public.{table}"), "77")
        self.assertEqual(pg.query(f"SELECT pg_get_constraintdef(oid) FROM pg_constraint "
                                  f"WHERE conrelid = '{schema}.{table}'::regclass AND contype = 'p'"),
                         "PRIMARY KEY (id)")
        self.assertEqual(pg.query(
            "SELECT am.amname || ':' || a.attname FROM pg_index i "
            "JOIN pg_class idx ON idx.oid = i.indexrelid "
            "JOIN pg_am am ON am.oid = idx.relam "
            "JOIN pg_attribute a ON a.attrelid = i.indrelid AND a.attnum = i.indkey[0] "
            f"WHERE i.indrelid = '{schema}.{table}'::regclass AND NOT i.indisprimary"
        ), "hash:id")
        self.assertEqual(pg.query(
            f"SELECT count(*) FROM pg_index WHERE indrelid = 'public.{table}'::regclass"
        ), "0")


    def run_postgres_create_table_from_schema_menu(self, config):
        pg = DisposableSql("postgresql", config)
        pg.write_profile(self)
        suffix = uuid.uuid4().hex[:8]
        schema = f"rune_scope_{suffix}"
        table = f"notes_{suffix}"
        pg.query(f"CREATE SCHEMA {schema};")
        self.addCleanup(pg.query, f"DROP SCHEMA {schema} CASCADE;")
        pg.query(f"CREATE TABLE public.{table}(marker INTEGER); INSERT INTO public.{table} VALUES (77);")
        self.addCleanup(pg.query, f"DROP TABLE public.{table};")
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8",
        )
        prefix = [tap(.5, "conn-open-e2e-tcp-sql"),
                  {"t": 4.2, "type": "secondary-click", "key": f"tree-schema-{pg.database}-{schema}"}]
        menu = self.replay(prefix, until=5.2, size="960x640")
        action = next((node for node in menu["elements"] if node.get("text") == "New Table"
                       and not node.get("exiting")
                       and "/navigator-sqlite-schema-menu/" in node["path"]), None)
        self.assertIsNotNone(action, "New Table missing from selected PostgreSQL schema")
        item = re.search(r"/(navigator-sqlite-schema-item\d+)/", action["path"])
        self.assertIsNotNone(item, "New Table must belong to the selected schema's context menu")
        key = item.group(1)
        self.expect_rendered(menu, key=key)
        steps = [*prefix, tap(5.4, key), tap(6.5, "struct-editor-table-name"),
                 type_text(6.8, table), tap(8.0, "struct-editor-preview")]
        preview = self.replay(steps, until=9.3, size="960x640")
        self.expect_rendered(preview, key=f"create-table-schema-{schema}")
        self.assertFalse(visible(preview, key="create-table-schema-public"))
        sql = next(node["text"] for node in preview["elements"]
                   if node.get("key") == "struct-plan-sql-0" and not node.get("exiting"))
        self.assertIn(f'CREATE TABLE "{schema}"."{table}"', sql)
        self.assertEqual(pg.query(f"SELECT to_regclass('{schema}.{table}')"), "")
        done = self.replay([*steps, tap(9.5, "struct-editor-execute")], until=11, size="960x640")
        self.expect_rendered(done, key="result-message-text", text=table)
        self.assertEqual(pg.query(f"SELECT marker FROM public.{table}"), "77")
        self.assertEqual(pg.query(f"SELECT pg_get_constraintdef(oid) FROM pg_constraint "
                                  f"WHERE conrelid = '{schema}.{table}'::regclass AND contype = 'p'"),
                         "PRIMARY KEY (id)")


def with_create_table_journey(suite, configs):
    if "postgresql" in configs:
        def journey(self):
            self.run_postgres_create_table_in_selected_schema(configs["postgresql"])

        suite.test_postgres_create_table_in_selected_schema = journey
        def navigator_journey(self):
            self.run_postgres_create_table_from_schema_menu(configs["postgresql"])

        suite.test_postgres_create_table_from_schema_menu = navigator_journey
