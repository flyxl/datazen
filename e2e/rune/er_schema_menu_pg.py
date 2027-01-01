"""Exercise a true independent PostgreSQL schema's owned ER menu.

Only include this journey when explicitly passed the disposable loopback
fixture config; DisposableSql validates its database and marker before DDL.
"""
import json
from pathlib import Path
import re
import uuid

import run
from scenarios import tap, visible
from tcp_sql import DisposableSql


class PgErSchemaMenuJourney(run.NativeJourneys):
    def __init__(self, method_name: str, config_path: Path):
        super().__init__(method_name)
        self.config_path = config_path

    def test_distinct_schema_menu_owns_exact_er_and_returns_focus(self):
        pg = DisposableSql("postgresql", self.config_path)
        tag = uuid.uuid4().hex[:12]
        schema = "aaa_rune_er_" + tag
        customers = "customers_" + tag
        notes = "notes_" + tag
        outside = "outside_" + tag
        pg.query(f"CREATE SCHEMA {schema};")
        self.addCleanup(pg.query, f"DROP SCHEMA {schema} CASCADE;")
        pg.query(f"""
            CREATE TABLE {schema}.{customers}(id INTEGER PRIMARY KEY, actual_marker TEXT);
            CREATE TABLE {schema}.{notes}(id INTEGER PRIMARY KEY, customer INTEGER REFERENCES {schema}.{customers}(id));
            INSERT INTO {schema}.{customers} VALUES (1, 'er-target');
            INSERT INTO {schema}.{notes} VALUES (2, 1);
        """)
        pg.query(f"CREATE TABLE public.{customers}(id INTEGER, public_decoy TEXT);")
        self.addCleanup(pg.query, f"DROP TABLE public.{customers};")
        pg.query(f"CREATE TABLE public.{outside}(id INTEGER);")
        self.addCleanup(pg.query, f"DROP TABLE public.{outside};")
        pg.query(f"INSERT INTO public.{customers} VALUES (11, 'other-schema');")
        pg.query(f"INSERT INTO public.{outside} VALUES (17);")
        def snapshot():
            return (
                pg.query(f"SELECT id || ':' || actual_marker FROM {schema}.{customers};"),
                pg.query(f"SELECT id || ':' || customer FROM {schema}.{notes};"),
                pg.query(f"SELECT id || ':' || public_decoy FROM public.{customers};"),
                pg.query(f"SELECT id FROM public.{outside};"),
                pg.query(f"SELECT pg_get_constraintdef(oid) FROM pg_constraint WHERE conrelid = '{schema}.{notes}'::regclass AND contype = 'f';"),
            )
        before = snapshot()
        self.assertEqual(before[:4], ("1:er-target", "2:1", "11:other-schema", "17"))
        self.assertIn("FOREIGN KEY", before[4])
        pg.write_profile(self, read_only=True)
        self.root.joinpath("settings.json").write_text(json.dumps({
            "ui": {"language": "en", "themeMode": "dark"}
        }))
        row = f"tree-schema-{pg.database}-{schema}"
        entry = [tap(.5, "conn-open-e2e-tcp-sql"),
                 {"t": 4.2, "type": "secondary-click", "key": row}]
        menu = self.replay(entry, until=5.2, size="960x640", theme="dark")
        self.expect_rendered(menu, key=row)
        pattern = re.compile(r"/(navigator-(?:sqlite-schema|batch-export-menu)-item\d+)/")
        items = [node for node in menu["elements"]
                 if node.get("text") == "View ER Diagram"
                 and pattern.search(node.get("path", "")) and not node.get("exiting")]
        self.assertEqual(len(items), 1, "exact visible schema menu must offer View ER Diagram once")
        key = pattern.search(items[0]["path"]).group(1)
        opened = [*entry, tap(5.6, key)]
        closed = self.replay([*opened, tap(9.2, "tab-close-1")], until=10.1,
                             size="960x640", theme="dark", checkpoints=(8.6,))
        graph = json.loads(self.root.joinpath("tree.0.json").read_text())
        self.expect_rendered(graph, key="tab-1", within="tab-strip")
        self.expect_rendered(graph, key=f"er-box-{customers}")
        self.expect_rendered(graph, key=f"er-box-{notes}")
        self.expect_rendered(graph, key=f"er-edge-{notes}-0")
        wanted = {f"er-box-{customers}", f"er-box-{notes}"}
        wanted_columns = {f"er-col-{table}-{i}" for table in (customers, notes) for i in range(2)}
        keys = [node.get("key") or "" for node in graph["elements"]
                if not node.get("exiting") and node["opacity"] > 0]
        self.assertCountEqual([k for k in keys if k.startswith("er-box-")], wanted)
        self.assertCountEqual([k for k in keys if k.startswith("er-col-")], wanted_columns)
        self.assertCountEqual([k for k in keys if k.startswith("er-edge-")], [f"er-edge-{notes}-0"])
        self.expect_rendered(graph, text="actual_marker", within=f"er-box-{customers}")
        self.assertFalse(visible(graph, text="public_decoy", within="er-canvas"))
        self.assertFalse(visible(graph, key=f"er-box-{outside}"))
        self.assertFalse(visible(closed, key="er-page"))
        self.expect_rendered(closed, key="home-quick-er-diagram")
        self.assertTrue(any(node.get("key") == row and node.get("focused")
                            for node in closed["elements"]))
        # The separate-schema graph must activate the same exact authority.
        # Re-run the real journey, open the target from its secondary menu,
        # and observe the read-only rows rather than a public same-name table.
        node_open = [
            *opened,
            dict(tap(8.8, f"er-title-{customers}"), button="secondary"),
            tap(9.8, "er-open-table-item0"),
        ]
        rows = self.replay(node_open, until=12.4, size="960x640", theme="dark",
                           checkpoints=(9.4,))
        popup = json.loads(self.root.joinpath("tree.0.json").read_text())
        self.expect_rendered(popup, key="er-open-table-item0")
        self.expect_rendered(rows, text="er-target", within="data-grid")
        self.expect_rendered(rows, text="actual_marker", within="data-grid")
        self.assertFalse(visible(rows, text="other-schema"))
        self.assertFalse(visible(rows, text="public_decoy", within="data-grid"))
        self.assertFalse(visible(rows, key="commit-staged"))
        self.assertFalse(visible(rows, key="view-fks"))
        self.assertEqual(snapshot(), before)
