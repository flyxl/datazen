"""Capability-filtered object overview and DDL in the Native workspace."""
from contextlib import closing
import json
import os
import sqlite3
import uuid

from scenarios import fixture, tap, visible
from tcp_sql import DisposableSql

THEME = os.environ.get("DATAZEN_NATIVE_THEME", "light")


class ObjectBrowserJourneys:
    def test_sqlite_object_browser_loads_a_real_trigger_read_only(self):
        self.run_sqlite_object_browser(read_only=True)

    def test_sqlite_object_browser_opens_ddl_in_a_writable_query(self):
        self.run_sqlite_object_browser(read_only=False)

    def test_sqlite_direct_object_definition_refresh_and_copy(self):
        """Use the actual Navigator object tab, not the overview or fake stage."""
        from offline import key
        from query_editor_assertions import sql_document

        self.write_ui_settings()
        fixture(self.store, self.db)
        profile = json.loads(self.store.read_bytes())
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        trigger = "customers_definition_fixture"
        with closing(sqlite3.connect(self.db)) as db:
            db.executescript(f"""
                CREATE TRIGGER {trigger} BEFORE DELETE ON customers
                BEGIN SELECT RAISE(ABORT, 'definition fixture 雪'); END;
            """)
            expected = db.execute("SELECT sql FROM sqlite_schema WHERE type = 'trigger' AND name = ?",
                                  (trigger,)).fetchone()[0]
            before = tuple(db.iterdump())
        history = self.root / "query-history.json"
        history_before = history.read_bytes() if history.exists() else None

        initial = [tap(.5, "conn-open-e2e-sqlite")]
        observed = self.replay(initial, until=4, theme=THEME, size="960x720", timeout=120)
        categories = {node.get("key") for node in observed["elements"]
                      if (node.get("key") or "").startswith("tree-category-e2e-sqlite::main")
                      and (node.get("key") or "").endswith("::trigger")
                      and not node.get("exiting")}
        self.assertEqual(len(categories), 1, categories)
        category = categories.pop()
        steps = [*initial, tap(4.4, category), tap(5.8, f"tree-trigger-{trigger}")]

        def assert_definition(tree):
            for name in ("db-object-view", "db-object-title", "db-object-refresh",
                         "db-object-execute", "db-object-ddl-copy", "db-object-ddl-ddl"):
                self.expect_rendered(tree, key=name)
            self.expect_rendered(tree, key="db-object-title", text=f"Triggers · {trigger}")
            self.expect_rendered(tree, key="db-object-ddl-ddl", text=expected)
            self.expect_disabled(tree, "db-object-execute")
            self.assertFalse(visible(tree, key="object-browser"))
            self.assertFalse(visible(tree, key="sql-editor-scroll"))
            self.assertFalse(visible(tree, key="db-object-loading"))

        narrow = self.replay(steps, until=8, theme=THEME, size="960x720", timeout=120,
                             snap=(self.artifacts / "native-direct-object-960x720.png") if self.artifacts else None)
        assert_definition(narrow)
        route = [*steps, tap(8.3, "db-object-refresh"), tap(10.5, "db-object-ddl-copy"),
                 tap(11.2, "conn-toolbar-new-query"), tap(12.5, "sql-editor-scroll"),
                 key(12.8, "a", cmd=True), key(13.0, "Backspace"), key(13.5, "v", cmd=True)]
        result = self.replay(route, until=15, theme=THEME, size="1440x900", timeout=120,
                             checkpoints=(8.0, 10.1))
        for index in range(2):
            tree_bytes = (self.root / f"tree.{index}.json").read_bytes()
            tree = json.loads(tree_bytes)
            assert_definition(tree)
            if self.artifacts:
                (self.artifacts / f"native-direct-object-wide-{index}.tree.json").write_bytes(tree_bytes)
        self.assertEqual(sql_document(result), expected, "real Copy then actual Query Paste preserves the definition")
        self.expect_rendered(result, key="query-idle-hint")
        self.assertFalse(visible(result, key="result-workspace"))
        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
            self.assertEqual(tuple(db.iterdump()), before)
        self.assertEqual(history.read_bytes() if history.exists() else None, history_before)

    def write_ui_settings(self):
        path = self.root / "settings.json"
        path.write_text(
            json.dumps({"safeMode": False, "ui": {"language": "en", "themeMode": THEME}}),
            encoding="utf-8",
        )

    def run_sqlite_object_browser(self, *, read_only):
        self.write_ui_settings()
        fixture(self.store, self.db)
        profile = json.loads(self.store.read_bytes())
        profile["connections"][0]["readOnly"] = read_only
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        with closing(sqlite3.connect(self.db)) as db:
            db.executescript("""
                PRAGMA journal_mode=WAL;
                CREATE TRIGGER customers_before_delete BEFORE DELETE ON customers
                BEGIN SELECT RAISE(ABORT, 'fixture trigger'); END;
            """)
        before = self.db.read_bytes()
        steps = [
            tap(.5, "conn-open-e2e-sqlite"),
            tap(2.7, "tree-table-customers"),
            tap(4.2, "content-toolbar-objects"),
            tap(5.5, "object-browser-item-0"),
        ]
        if read_only:
            small_snap = self.artifacts / "native-object-browser-960x720.png" if self.artifacts else None
            wide_snap = self.artifacts / "native-object-browser-1440x900.png" if self.artifacts else None
            tree = self.replay(
                steps, until=7, theme=THEME, size="960x720", snap=small_snap,
            )
            self.assert_object_browser_layout(tree, (960, 720))
            wide = self.replay(
                steps, until=7, theme=THEME, size="1440x900", snap=wide_snap,
            )
            self.assert_object_browser_layout(wide, (1440, 900))
            self.assertFalse(visible(tree, key="object-browser-edit-sql"))
        else:
            final = self.replay(steps + [tap(7.3, "object-browser-edit-sql")],
                                until=8.5, theme=THEME, checkpoints=(7,))
            tree = json.loads((self.root / "tree.0.json").read_bytes())
            self.expect_rendered(tree, key="object-browser-edit-sql")
            self.expect_rendered(final, key="sql-editor-scroll")
            self.assertTrue(any("fixture trigger" in (node.get("text") or "")
                                for node in final["elements"] if not node.get("exiting")))

        self.assert_database_context(tree, "main")
        self.expect_rendered(tree, key="object-browser-trigger")
        self.expect_rendered(tree, key="object-browser-item-name-0", text="customers_before_delete")
        self.expect_rendered(tree, key="object-browser-selection", text="trigger · customers_before_delete")
        self.assertTrue(any("fixture trigger" in (node.get("text") or "")
                            for node in tree["elements"] if not node.get("exiting")))
        for key in ("object-browser-function", "object-browser-procedure", "object-browser-sequence",
                    "object-browser-type", "object-browser-execute", "content-toolbar-privileges"):
            self.assertFalse(visible(tree, key=key), key)
        self.assertEqual(self.db.read_bytes(), before)

    def assert_object_browser_layout(self, tree, viewport):
        self.assertEqual(tuple(tree["viewport"]), viewport)
        aside = self._settled_rect(tree, "object-browser-aside")
        detail = self._settled_rect(tree, "object-browser-detail")
        self.assertAlmostEqual(aside[1], 136.0, delta=0.5)
        self.assertAlmostEqual(aside[2], 256.0, delta=0.5)
        self.assertAlmostEqual(detail[0], aside[0] + aside[2], delta=0.5)

    def assert_database_context(self, tree, database):
        self.expect_rendered(tree, key="status-context")
        labels = [
            node.get("text", "")
            for node in tree["elements"]
            if node.get("key") == "status-context" and not node.get("exiting")
        ]
        self.assertTrue(any(database in label for label in labels), (database, labels))

    def measured_object_browser_nav(self, steps, target, wheel_at, click_at):
        """Reveal the same exact PG target by measuring its actual tree rect."""
        view = "960x640"
        def rectangles(snapshot):
            def one(key):
                matches = [node["rect"] for node in snapshot["elements"]
                           if node.get("key") == key and not node.get("exiting")
                           and min(node["rect"][2:]) > 0 and node.get("opacity", 0) > .95]
                self.assertEqual(len(matches), 1, key)
                return matches[0]
            row = one(target)
            clip = one("navigator-connections")
            return row, clip

        def revealed(row, clip):
            return row[1] >= clip[1] and row[1] + row[3] <= clip[1] + clip[3]

        # Fresh projection of the actual fixture; no fabricated node position
        # and no SQL execution. The final journey still taps the same key.
        observed = self.replay(steps, until=wheel_at - .1, theme=THEME,
                               size=view, timeout=120)
        row, clip = rectangles(observed)
        if revealed(row, clip):
            return [*steps, tap(click_at, target)]
        delta = 0
        for _ in range(3):
            delta += round(clip[1] + clip[3] / 2 - row[1] - row[3] / 2)
            wheel = {"t": wheel_at, "type": "wheel", "key": "navigator-connections", "dy": delta}
            observed = self.replay([*steps, wheel], until=click_at - .05, theme=THEME,
                                   size=view, timeout=120)
            row, clip = rectangles(observed)
            if revealed(row, clip):
                return [*steps, wheel, tap(click_at, target)]
        self.fail(f"The exact PG Navigator target {target} stayed outside the scroll viewport: {row} / {clip}")

    def run_postgres_object_browser(self, config):
        self.write_ui_settings()
        pg = DisposableSql("postgresql", config)
        pg.write_profile(self, read_only=True)
        schema = f"rune_objects_{uuid.uuid4().hex[:8]}"
        pg.query(f"CREATE TABLE {schema}_anchor(id integer); CREATE SCHEMA {schema};")
        self.addCleanup(pg.query, f"DROP TABLE {schema}_anchor;")
        self.addCleanup(pg.query, f"DROP SCHEMA {schema} CASCADE;")
        pg.query(f"""
            CREATE TABLE {schema}.entries(id INTEGER);
            CREATE FUNCTION {schema}.a_lookup(integer) RETURNS integer
              LANGUAGE sql AS $$ SELECT 34111 $$;
            CREATE FUNCTION {schema}.a_lookup(text) RETURNS integer
              LANGUAGE sql AS $$ SELECT 34222 $$;
            CREATE FUNCTION {schema}.z_trigger_fn() RETURNS trigger
              LANGUAGE plpgsql AS $$ BEGIN RETURN NEW; END $$;
            CREATE TRIGGER fixture_trigger BEFORE INSERT ON {schema}.entries
              FOR EACH ROW EXECUTE FUNCTION {schema}.z_trigger_fn();
            CREATE PROCEDURE {schema}.fixture_procedure()
              LANGUAGE sql AS $$ SELECT 34333 $$;
            CREATE SEQUENCE {schema}.fixture_sequence START 34444;
            CREATE TYPE {schema}.fixture_enum AS ENUM ('fixture_enum_label');
        """)
        steps = self.measured_object_browser_nav(
            [tap(.5, "conn-open-e2e-tcp-sql")], f"tree-table-{schema}_anchor", 2.8, 3.2)
        steps.extend([tap(5.7, "content-toolbar-objects"), tap(6.8, "object-browser-item-0"),
                      tap(8.3, "object-browser-item-1")])
        overload_steps = list(steps)
        checks = [(7.6, "function", "a_lookup", "34111"),
                  (9.1, "function", "a_lookup", "34222")]
        sequence_probe = self.replay(
            [*steps, tap(9.6, "object-browser-sequence")],
            until=12, theme=THEME, size="960x640", checkpoints=(11.5,),
        )
        sequence_tree = json.loads((self.root / "tree.0.json").read_bytes())
        self.assert_kind_tabs_do_not_overlap(sequence_tree)
        sequence_index = next(
            (
                int(node["key"].rsplit("-", 1)[1])
                for node in sequence_tree.get("elements", [])
                if node.get("key", "").startswith("object-browser-item-name-")
                and node.get("text") == "fixture_sequence"
            ),
            None,
        )
        self.assertIsNotNone(sequence_index, "PostgreSQL sequence fixture did not appear in the UI list")
        for i, (kind, name, marker) in enumerate((
            ("procedure", "fixture_procedure", "34333"),
            ("trigger", "fixture_trigger", "z_trigger_fn"),
            ("sequence", "fixture_sequence", "34444"),
            ("type", "fixture_enum", "fixture_enum_label"),
        )):
            start = 9.6 + 2.8 * i
            item_key = f"object-browser-item-{sequence_index}" if kind == "sequence" else "object-browser-item-0"
            if kind == "type":
                steps.append({"t": start, "type": "wheel", "key": "object-browser-tabs", "dx": -160})
                steps.append(tap(start + .5, f"object-browser-{kind}"))
            else:
                steps.append(tap(start, f"object-browser-{kind}"))
            if kind == "sequence":
                steps.append({"t": start + .8, "type": "wheel", "key": "object-browser-list", "dy": -120})
            steps.append(tap(start + 1.2, item_key))
            checks.append((start + 2.2, kind, name, marker))
        self.replay(steps, until=22, theme=THEME, size="960x640",
                    checkpoints=tuple(time for time, *_ in checks))
        for i, (_, kind, name, marker) in enumerate(checks):
            tree = json.loads((self.root / f"tree.{i}.json").read_bytes())
            if self.artifacts:
                relevant = [
                    {key: node.get(key) for key in ("key", "text", "rect", "exiting")}
                    for node in tree.get("elements", [])
                    if (node.get("key") or "").startswith("object-browser-")
                ]
                (self.artifacts / f"native-postgres-objects-{THEME}-checkpoint-{i}.json").write_text(
                    json.dumps({"viewport": tree.get("viewport"), "elements": relevant}, indent=2) + "\n",
                    encoding="utf-8",
                )
            self.assert_database_context(tree, "datazen_e2e")
            self.expect_rendered(tree, key="object-browser-selection", text=f"{kind} · {name}")
            self.assertFalse(visible(tree, key="object-browser-execute"))
            self.assertFalse(visible(tree, key="object-browser-edit-sql"))
            self.assertTrue(any(marker in (node.get("text") or "")
                                for node in tree["elements"] if not node.get("exiting")), name)
            if i < 2:
                self.expect_rendered(tree, key="object-browser-item-signature-0", text="(integer)")
                self.expect_rendered(tree, key="object-browser-item-signature-1", text="(text)")

        # Capture the same scoped overload detail shown by the React/Tauri
        # layout journey at both reference sizes.
        for size in ("960x720", "1440x900"):
            snapshot = (
                self.artifacts / f"native-postgres-objects-{THEME}-{size}.png"
                if self.artifacts else None
            )
            layout = self.replay(overload_steps, until=9.1, theme=THEME, size=size, snap=snapshot)
            viewport = tuple(int(part) for part in size.split("x"))
            self.assert_object_browser_layout(layout, viewport)
            if self.artifacts:
                geometry = {
                    "viewport": layout["viewport"],
                    "aside": self._settled_rect(layout, "object-browser-aside"),
                    "detail": self._settled_rect(layout, "object-browser-detail"),
                }
                (self.artifacts / f"native-postgres-objects-{THEME}-{size}.json").write_text(
                    json.dumps(geometry, indent=2) + "\n", encoding="utf-8",
                )
        self.assertEqual(pg.query(f"SELECT count(*) FROM {schema}.entries"), "0")

    def assert_kind_tabs_do_not_overlap(self, tree):
        rectangles = [
            self._settled_rect(tree, f"object-browser-{kind}")
            for kind in ("function", "procedure", "trigger", "sequence", "type")
        ]
        for left, right in zip(rectangles, rectangles[1:]):
            self.assertGreaterEqual(right[0] + 0.5, left[0] + left[2])


    def run_postgres_object_browser_edit(self, config, *, alternate=False):
        primary = DisposableSql("postgresql", config)
        target = DisposableSql("postgresql", config, alternate=True) if alternate else primary
        primary.write_profile(self, default_database=not alternate)
        schema = f"rune_edit_{uuid.uuid4().hex[:8]}"
        primary.query(f"CREATE TABLE {schema}_anchor(id integer);")
        self.addCleanup(primary.query, f"DROP TABLE {schema}_anchor;")
        primary_value = 35444 if alternate else 35111
        for database in (primary, target) if alternate else (primary,):
            marker = primary_value if database is primary else 35111
            database.query(f"CREATE SCHEMA {schema};")
            self.addCleanup(database.query, f"DROP SCHEMA {schema} CASCADE;")
            database.query(f"""
                CREATE FUNCTION {schema}.aaa_fixture_edit(integer) RETURNS integer
                  LANGUAGE sql AS $$ SELECT {marker} $$;
                CREATE FUNCTION {schema}.aaa_fixture_edit(text) RETURNS integer
                  LANGUAGE sql AS $$ SELECT 35222 $$;
            """)
        values = (f"SELECT {schema}.aaa_fixture_edit(1), "
                  f"{schema}.aaa_fixture_edit('other'::text);")
        self.write_ui_settings()
        steps = self.measured_object_browser_nav(
            [tap(.5, "conn-open-e2e-tcp-sql")], f"tree-table-{schema}_anchor", 2.7, 3.1)
        if alternate:
            steps = self.measured_object_browser_nav(
                steps, f"tree-db-{target.database}", 3.6, 4.1)
        steps.extend([
            tap(4.6, "content-toolbar-objects"),
            tap(5.5, "object-browser-item-0"),
            tap(7.0, "object-browser-edit-sql"),
        ])
        edited = (f"CREATE OR REPLACE FUNCTION {schema}.aaa_fixture_edit(integer) "
                  "RETURNS integer LANGUAGE sql AS $$ SELECT 35333 $$;")

        def before_execute():
            self.assertEqual(primary.query(values), f"{primary_value}|35222")
            self.assertEqual(target.query(values), "35111|35222")

        result = self.replay([
            *steps, {"t": 8.2, "type": "key", "name": "a", "cmd": True},
            {"t": 8.6, "type": "paste", "text": edited},
            {"t": 9.1, "type": "mark", "name": "reviewed-draft"},
            tap(9.8, "sql-run"),
        ], until=12.3, size="960x640", theme=THEME, checkpoints=(6.4, 7.8, 9.0),
            marker_callbacks={"reviewed-draft": before_execute})
        catalog = json.loads((self.root / "tree.0.json").read_bytes())
        self.assert_database_context(catalog, target.database)
        draft = json.loads((self.root / "tree.1.json").read_bytes())
        self.expect_rendered(draft, key="sql-editor-scroll")
        self.assertTrue(any("35111" in (node.get("text") or "")
                            for node in draft["elements"] if not node.get("exiting")))
        reviewed = json.loads((self.root / "tree.2.json").read_bytes())
        self.assertTrue(any("35333" in (node.get("text") or "")
                            for node in reviewed["elements"] if not node.get("exiting")))
        self.assertFalse(visible(result, key="query-error-message"))
        self.assertEqual(target.query(values), "35333|35222")
        if alternate:
            self.assertEqual(primary.query(values), f"{primary_value}|35222")


def with_object_browser_journey(suite, configs):
    if "postgresql" in configs:
        def journey(self):
            self.run_postgres_object_browser(configs["postgresql"])

        suite.test_postgres_object_browser_reads_all_supported_kinds = journey

        def edit(self):
            self.run_postgres_object_browser_edit(configs["postgresql"])

        suite.test_postgres_object_browser_executes_the_explicitly_edited_ddl = edit

        def edit_alternate(self):
            config = configs["postgresql"]
            if json.loads(config.read_bytes()).get("alternateDatabase") != "datazen_e2e_alt":
                self.skipTest("an allowlisted disposable alternate database is required")
            self.run_postgres_object_browser_edit(config, alternate=True)

        suite.test_postgres_object_browser_pins_the_edited_ddl_to_its_database = edit_alternate
