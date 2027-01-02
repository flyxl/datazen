"""Native schema comparison and reviewed deployment against disposable SQLite files."""
from contextlib import closing
import json
import os
import sqlite3

from scenarios import desktop_backdrop, tap, visible, open_tool_steps, type_text

THEME = os.environ.get("DATAZEN_NATIVE_THEME", "light")
if THEME not in {"light", "dark"}:
    raise ValueError("DATAZEN_NATIVE_THEME must be light or dark")


class SchemaDiffJourney:
    def test_sqlite_schema_deployment_rolls_back_then_regenerates_without_indexes(self):
        target = self.root / "schema-deploy-target.sqlite"
        with closing(sqlite3.connect(self.db)) as source:
            source.executescript("""
                PRAGMA journal_mode=WAL;
                CREATE TABLE customers (id INTEGER PRIMARY KEY, label TEXT, note TEXT);
                CREATE UNIQUE INDEX customers_label_unique ON customers(label);
                INSERT INTO customers VALUES (3, 'source', 'example');
            """)
        with closing(sqlite3.connect(target)) as destination:
            destination.executescript("""
                PRAGMA journal_mode=WAL;
                CREATE TABLE customers (id INTEGER PRIMARY KEY, label TEXT);
                INSERT INTO customers VALUES (1, 'keep'), (2, 'keep');
            """)
        source_before, target_before = self.db.read_bytes(), target.read_bytes()
        self.store.write_text(json.dumps({"connections": [
            {"id": "source", "name": "A Source", "databaseType": "sqlite", "database": str(self.db)},
            {"id": "target", "name": "B Target", "databaseType": "sqlite", "database": str(target)},
        ]}), encoding="utf-8")
        self.store.chmod(0o600)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME}, "safeMode": False},
                       separators=(",", ":")), encoding="utf-8",
        )
        plan = [
            *open_tool_steps(.5, 1.2, "schema-diff"),
            tap(2.4, "schema-diff-source-connection-field-trigger"), tap(2.6, "option0"),
            tap(3.6, "schema-diff-target-connection-field-trigger"), tap(4.2, "option1"),
            tap(6, "schema-diff-next"), tap(7.5, "schema-diff-objects-select-all"),
            tap(9, "native-schema-compare"), tap(12.5, "schema-diff-next"),
        ]
        window = {"desktop": desktop_backdrop(self.root), "window": "schema-diff-singleton",
                  "size": "900x640", "theme": "light"}

        def capture_stage(name, until, key, extra_key=None):
            rendered = self.replay(plan, until=until, **window)
            self.expect_rendered(rendered, key=key)
            if extra_key:
                self.expect_rendered(rendered, key=extra_key)
            if self.artifacts:
                (self.artifacts / f"schema-diff-geometry-{name}.tree.json").write_text(
                    json.dumps(rendered, ensure_ascii=False, indent=2), encoding="utf-8",
                )
            return rendered

        capture_stage("objects", 8.2, "schema-diff-objects-panel", "schema-diff-table-row-customers")
        capture_stage("compare", 11.8, "schema-diff-detail-panel")
        capture_stage("plan", 14.2, "schema-diff-plan-step", "schema-diff-right-panel")

        def unchanged_before_write():
            self.assertEqual(self.db.read_bytes(), source_before)
            self.assertEqual(target.read_bytes(), target_before)

        def deploy(actions, at):
            reviewed = self.replay(actions, until=at - 1, **window)
            self.expect_rendered(reviewed, key="schema-diff-deploy-panel")
            unchanged_before_write()
            return self.replay([*actions, tap(at, "schema-diff-execute")], until=at + 4, **window)

        rolled_back = deploy([*plan, tap(15, "schema-diff-next")], 20)
        result = "schema-diff-deploy-result"
        self.expect_rendered(rolled_back, text="Deploy status: rolled_back", within=result)
        self.expect_rendered(rolled_back, text="0/2 executed", within=result)
        self.expect_rendered(rolled_back, text="Deployment did not commit. The transaction was rolled back.",
                             within=result)
        with closing(sqlite3.connect(f"{target.as_uri()}?mode=ro", uri=True)) as db:
            self.assertEqual(db.execute("SELECT name FROM pragma_table_info('customers')").fetchall(),
                             [("id",), ("label",)])
            self.assertEqual(db.execute("SELECT * FROM customers ORDER BY id").fetchall(),
                             [(1, "keep"), (2, "keep")])
        unchanged_before_write()

        committed = deploy([
            *plan, tap(14, "schema-diff-include-indexes"), tap(15, "schema-diff-regenerate-plan"),
            tap(18, "schema-diff-next"),
        ], 22)
        self.expect_rendered(committed, text="Deploy status: committed", within=result)
        self.expect_rendered(committed, text="1/1 executed", within=result)
        with closing(sqlite3.connect(f"{target.as_uri()}?mode=ro", uri=True)) as db:
            self.assertEqual(db.execute("SELECT id,label,note FROM customers ORDER BY id").fetchall(),
                             [(1, "keep", None), (2, "keep", None)])
            self.assertEqual(db.execute("SELECT name FROM pragma_index_list('customers')").fetchall(), [])
        self.assertEqual(self.db.read_bytes(), source_before)
        history, = self.root.rglob("migration-runs.json")
        records = json.loads(history.read_bytes())
        self.assertEqual({(run["outcome"], run["committedCount"]) for run in records},
                         {("rolled_back", 0), ("success", 1)})

    def test_sqlite_identical_schema_generates_clean_empty_plan_without_writes(self):
        target = self.root / "schema-empty-plan-target.sqlite"
        table = "z_equal"
        with closing(sqlite3.connect(self.db)) as source:
            source.executescript(f"""
                CREATE TABLE {table} (id INTEGER PRIMARY KEY, label TEXT NOT NULL);
                INSERT INTO {table} VALUES (2, 'source row');
            """)
        with closing(sqlite3.connect(target)) as destination:
            destination.executescript(f"""
                CREATE TABLE {table} (id INTEGER PRIMARY KEY, label TEXT NOT NULL);
                INSERT INTO {table} VALUES (3, 'target row');
            """)
        originals = [self.db.read_bytes(), target.read_bytes()]
        self.store.write_text(json.dumps({"connections": [
            {"id": "source", "name": "A Source", "databaseType": "sqlite",
             "database": str(self.db)},
            {"id": "target", "name": "B Target", "databaseType": "sqlite",
             "database": str(target)},
        ]}), encoding="utf-8")
        self.store.chmod(0o600)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME}, "safeMode": False},
                       separators=(",", ":")),
            encoding="utf-8",
        )
        plan = [
            *open_tool_steps(.5, 1.2, "schema-diff"),
            tap(2.4, "schema-diff-source-connection-field-trigger"), tap(2.6, "option0"),
            tap(3.6, "schema-diff-target-connection-field-trigger"), tap(4.2, "option1"),
            tap(6, "schema-diff-next"), tap(7.5, "schema-diff-objects-select-all"),
            tap(9, "native-schema-compare"), tap(12.5, "schema-diff-next"),
        ]
        window = {"desktop": desktop_backdrop(self.root), "window": "schema-diff-singleton",
                  "size": "900x640", "theme": "light"}
        screenshot = (self.artifacts / "schema-diff-empty-plan-native.png"
                      if self.artifacts else None)
        rendered = self.replay(plan, until=14.2, snap=screenshot, **window)
        if self.artifacts:
            (self.artifacts / "schema-diff-empty-plan-native.tree.json").write_text(
                json.dumps(rendered, ensure_ascii=False, indent=2), encoding="utf-8",
            )
        self.expect_rendered(rendered, key="schema-diff-empty-plan")
        self.expect_rendered(rendered, key="schema-diff-job-status-stage", text="prepare")
        self.expect_rendered(
            rendered,
            key="schema-diff-empty-plan-text",
            text="No executable statements: the selected schemas are already aligned for the enabled plan options.",
        )
        elements = {
            element.get("key"): element
            for element in rendered.get("elements", [])
            if element.get("key")
        }
        secondary_buttons = (
            "schema-diff-copy-sql",
            "schema-diff-profile-load",
            "schema-diff-profile-save",
        )
        for key in secondary_buttons:
            with self.subTest(control=key):
                self.assertEqual(elements[key]["fill"], "#00000000")
                self.assertTrue(
                    any(shadow.get("inset") for shadow in elements[key].get("shadows", [])),
                    f"{key} should retain the React secondary-button outline",
                )
        self.assertEqual(elements["schema-diff-profile-load"]["layerOpacity"], 0.5)
        self.assertEqual(elements["schema-diff-profile-save"]["layerOpacity"], 1.0)
        self.assertEqual(elements["schema-diff-next"]["fill"], "#4fc3f7ff")
        self.assertEqual(elements["schema-diff-next"]["layerOpacity"], 1.0)
        checkbox_control = next(
            (
                element
                for element in rendered.get("elements", [])
                if element.get("path", "").endswith(
                    "/schema-diff-include-indexes/control"
                )
            ),
            None,
        )
        self.assertIsNotNone(checkbox_control)
        self.assertEqual(checkbox_control["fill"], "#4fc3f7ff")
        self.assertFalse(visible(rendered, key="schema-diff-deploy-result"))
        self.assertEqual([self.db.read_bytes(), target.read_bytes()], originals)
        for path in (self.db, target):
            with closing(sqlite3.connect(f"{path.as_uri()}?mode=ro", uri=True)) as db:
                self.assertEqual(db.execute(f"SELECT * FROM {table}").fetchall(),
                                 [(2, "source row")] if path == self.db else [(3, "target row")])

    def test_sqlite_schema_selection_error_stays_on_objects_without_writes(self):
        target = self.root / "schema-selection-required-target.sqlite"
        for path, label in ((self.db, "source row"), (target, "target row")):
            with closing(sqlite3.connect(path)) as database:
                database.execute(
                    "CREATE TABLE z_equal (id INTEGER PRIMARY KEY, label TEXT NOT NULL)"
                )
                database.execute(
                    "INSERT INTO z_equal VALUES (?, ?)",
                    (2 if path == self.db else 3, label),
                )
                database.commit()
        source_before, target_before = self.db.read_bytes(), target.read_bytes()
        self.store.write_text(json.dumps({"connections": [
            {"id": "source", "name": "A Source", "databaseType": "sqlite",
             "database": str(self.db)},
            {"id": "target", "name": "B Target", "databaseType": "sqlite",
             "database": str(target)},
        ]}), encoding="utf-8")
        self.store.chmod(0o600)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME}, "safeMode": False},
                       separators=(",", ":")),
            encoding="utf-8",
        )
        actions = [
            *open_tool_steps(.5, 1.2, "schema-diff"),
            tap(2.4, "schema-diff-source-connection-field-trigger"), tap(2.6, "option0"),
            tap(3.6, "schema-diff-target-connection-field-trigger"), tap(4.2, "option1"),
            tap(6, "schema-diff-next"), tap(7.5, "schema-diff-objects-select-all"),
            tap(8.2, "schema-diff-objects-select-none"), tap(12, "native-schema-compare"),
        ]
        window = dict(
            desktop=desktop_backdrop(self.root),
            window="schema-diff-singleton",
            size="900x640",
            theme=THEME,
        )
        screenshot = (self.artifacts / "schema-diff-selection-error-native.png"
                      if self.artifacts else None)
        rendered = self.replay(actions, until=13, snap=screenshot, **window)
        self.expect_rendered(rendered, key="schema-diff-objects-panel")
        self.expect_rendered(rendered, key="schema-diff-table-row-z_equal")
        self.expect_rendered(rendered, key="native-schema-compare")
        self.expect_rendered(
            rendered, text="Select at least one table or schema object to migrate"
        )
        self.assertFalse(visible(rendered, key="schema-diff-detail-panel"))
        self.assertEqual(self.db.read_bytes(), source_before)
        self.assertEqual(target.read_bytes(), target_before)
        for path, expected in (
            (self.db, [(2, "source row")]),
            (target, [(3, "target row")]),
        ):
            with closing(sqlite3.connect(f"{path.as_uri()}?mode=ro", uri=True)) as database:
                self.assertEqual(
                    database.execute("SELECT id, label FROM z_equal ORDER BY id").fetchall(),
                    expected,
                )

    def test_sqlite_schema_object_picker_keeps_scoped_catalogs_and_selections_read_only(self):
        target = self.root / "schema-object-picker-target.sqlite"
        fixtures = (("source", self.db, 2), ("target", target, 3))

        def readback(side, path):
            with closing(sqlite3.connect(f"{path.as_uri()}?mode=ro", uri=True)) as database:
                return (
                    database.execute("SELECT id, label FROM z_equal ORDER BY id").fetchall(),
                    database.execute(f"SELECT id, label FROM {side}_catalog_view ORDER BY id").fetchall(),
                    database.execute(
                        "SELECT type, name, tbl_name, sql FROM sqlite_master ORDER BY type, name"
                    ).fetchall(),
                )

        before = {}
        for side, path, row_id in fixtures:
            with closing(sqlite3.connect(path)) as database:
                self.assertEqual(database.execute("PRAGMA journal_mode=WAL").fetchone(), ("wal",))
                database.execute("CREATE TABLE z_equal (id INTEGER PRIMARY KEY, label TEXT NOT NULL)")
                database.execute("INSERT INTO z_equal VALUES (?, ?)", (row_id, f"{side} row"))
                database.execute(f"CREATE VIEW {side}_catalog_view AS SELECT id, label FROM z_equal")
                database.execute(
                    f"CREATE TRIGGER {side}_catalog_trigger AFTER INSERT ON z_equal "
                    "BEGIN SELECT NEW.id; END"
                )
                database.commit()
            observed = readback(side, path)
            self.assertEqual(observed[0], [(row_id, f"{side} row")])
            self.assertEqual(observed[1], observed[0])
            self.assertEqual([row[:3] for row in observed[2]], [
                ("table", "z_equal", "z_equal"),
                ("trigger", f"{side}_catalog_trigger", "z_equal"),
                ("view", f"{side}_catalog_view", f"{side}_catalog_view"),
            ])
            before[side] = (path.read_bytes(), observed)
        self.store.write_text(json.dumps({"connections": [
            {"id": "source", "name": "A Source", "databaseType": "sqlite",
             "database": str(self.db)},
            {"id": "target", "name": "B Target", "databaseType": "sqlite",
             "database": str(target)},
        ]}), encoding="utf-8")
        self.store.chmod(0o600)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME}, "safeMode": False},
                       separators=(",", ":")), encoding="utf-8",
        )
        actions = [
            *open_tool_steps(.5, 1.2, "schema-diff"),
            tap(2.4, "schema-diff-source-connection-field-trigger"), tap(2.6, "option0"),
            tap(3.6, "schema-diff-target-connection-field-trigger"), tap(4.2, "option1"),
            tap(6, "schema-diff-next"),
            tap(8, "schema-diff-object-kind-toggle-source-trigger"),
            {"t": 8.3, "type": "wheel", "key": "migration-wizard-scroll", "dy": -240},
            tap(8.8, "schema-diff-object-kind-toggle-target-trigger"),
            tap(10.2, "schema-diff-object-row-source-view-0"),
            tap(10.8, "schema-diff-object-row-target-trigger-0"),
            tap(12, "schema-diff-object-select-all-source"),
            tap(12.7, "schema-diff-object-select-all-target"),
            tap(14, "schema-diff-object-select-none-source"),
            tap(14.6, "schema-diff-object-select-none-target"),
            {"t": 14.9, "type": "wheel", "key": "migration-wizard-scroll", "dy": 240},
            tap(15.2, "schema-diff-objects-select-all"),
            tap(15.8, "schema-diff-objects-select-none"),
            tap(17.5, "native-schema-compare"),
        ]
        rendered = self.replay(
            actions, until=19, timeout=180, checkpoints=(8.65, 9.6, 11.6, 13.6, 16.8),
            desktop=desktop_backdrop(self.root), window="schema-diff-singleton",
            size="1440x900", theme=THEME,
        )
        revealed, catalog, individually_selected, all_selected, cleared = [
            json.loads((self.root / f"tree.{index}.json").read_bytes()) for index in range(5)
        ]

        def expect_inside_wizard_scroll(tree, key):
            self.assertEqual(tree["viewport"], [900, 640])
            self.expect_rendered(tree, key=key)
            nodes = [node for node in tree["elements"] if node.get("key") == key]
            scrollers = [node for node in tree["elements"]
                         if node.get("key") == "migration-wizard-scroll" and node.get("clips")]
            self.assertEqual(len(nodes), 1)
            self.assertEqual(len(scrollers), 1)
            x, y, w, h = nodes[0]["rect"]
            sx, sy, sw, sh = scrollers[0]["rect"]
            self.assertGreater(w, 0)
            self.assertGreater(h, 0)
            self.assertGreaterEqual(x, sx)
            self.assertGreaterEqual(y, sy)
            self.assertLessEqual(x + w, sx + sw)
            self.assertLessEqual(y + h, sy + sh)

        expect_inside_wizard_scroll(revealed, "schema-diff-object-kind-toggle-target-trigger")
        expect_inside_wizard_scroll(catalog, "schema-diff-object-row-target-trigger-0")

        def expect_counts(tree, count):
            for side in ("source", "target"):
                self.expect_rendered(tree, text=f"{count} of 2 objects selected",
                                     within=f"schema-diff-object-side-head-{side}")

        self.expect_rendered(catalog, key="schema-diff-unified-object-picker")
        self.assertFalse(visible(catalog, key="schema-diff-object-partial-load"))
        self.assertFalse(visible(catalog, key="schema-diff-unified-object-picker-loading"))
        self.assertFalse(visible(catalog, key="schema-diff-object-retry"))
        for side, other in (("source", "target"), ("target", "source")):
            view = f"{side}_catalog_view"
            trigger = f"{side}_catalog_trigger → z_equal"
            within = f"schema-diff-object-side-{side}"
            self.expect_rendered(catalog, key=f"schema-diff-object-row-{side}-view-0", within=within)
            self.expect_rendered(catalog, key=f"schema-diff-object-row-{side}-trigger-0", within=within)
            self.expect_rendered(catalog, text=view, within=within)
            self.expect_rendered(catalog, text=trigger, within=within)
            self.assertFalse(visible(catalog, text=f"{other}_catalog_view", within=within))
            self.assertFalse(visible(catalog, text=f"{other}_catalog_trigger → z_equal", within=within))
        expect_counts(catalog, 0)
        expect_counts(individually_selected, 1)
        expect_counts(all_selected, 2)
        expect_counts(cleared, 0)
        self.expect_rendered(cleared, key="schema-diff-objects-count", text="0 of 1 tables selected")
        self.expect_rendered(rendered, key="schema-diff-objects-panel")
        self.expect_rendered(rendered, key="native-schema-compare")
        self.expect_rendered(rendered, text="Select at least one table or schema object to migrate")
        self.assertFalse(visible(rendered, key="schema-diff-detail-panel"))
        for side, path, _ in fixtures:
            self.assertEqual(readback(side, path), before[side][1])
            self.assertEqual(path.read_bytes(), before[side][0])

    def test_sqlite_schema_diff_reports_real_columns_without_writing_either_file(self):
        target = self.root / "schema-target.sqlite"
        alias = self.root / "schema-alias.sqlite"
        with closing(sqlite3.connect(self.db)) as source:
            source.executescript("""
                CREATE TABLE "a.desired" (id INTEGER PRIMARY KEY, amount INTEGER, source_note TEXT);
                INSERT INTO "a.desired" VALUES (1, 42, 'source fixture');
                CREATE TABLE b_intervening (unused TEXT);
                CREATE TABLE z_equal (id INTEGER PRIMARY KEY, label TEXT);
                INSERT INTO z_equal VALUES (2, 'source matched schema');
            """)
        with closing(sqlite3.connect(target)) as dest:
            dest.executescript("""
                CREATE TABLE "a.current" (id INTEGER PRIMARY KEY, amount TEXT, target_note TEXT);
                INSERT INTO "a.current" VALUES (11, 'keep', 'target fixture');
                CREATE TABLE b_intervening (unused TEXT);
                CREATE TABLE z_equal (id INTEGER PRIMARY KEY, label TEXT);
                INSERT INTO z_equal VALUES (3, 'target matched schema');
            """)
        alias.hardlink_to(self.db)

        def snapshot(path, table):
            # A separate SQLite connection is the oracle, not application DTOs
            # or the rendered tree. Capture real column flags, rows and journals.
            with closing(sqlite3.connect(f"{path.as_uri()}?mode=ro", uri=True)) as db:
                return (db.execute("SELECT name, type, [notnull], pk FROM pragma_table_info(?)",
                                   (table,)).fetchall(),
                        db.execute(f'SELECT * FROM "{table}" ORDER BY id').fetchall(),
                        db.execute("PRAGMA journal_mode").fetchone())

        pairs = [(self.db, "a.desired"), (target, "a.current"),
                 (self.db, "z_equal"), (target, "z_equal")]
        baseline = [snapshot(path, table) for path, table in pairs]
        self.assertEqual(baseline, [
            ([("id", "INTEGER", 0, 1), ("amount", "INTEGER", 0, 0),
              ("source_note", "TEXT", 0, 0)], [(1, 42, "source fixture")], ("delete",)),
            ([("id", "INTEGER", 0, 1), ("amount", "TEXT", 0, 0),
              ("target_note", "TEXT", 0, 0)], [(11, "keep", "target fixture")], ("delete",)),
            ([("id", "INTEGER", 0, 1), ("label", "TEXT", 0, 0)],
             [(2, "source matched schema")], ("delete",)),
            ([("id", "INTEGER", 0, 1), ("label", "TEXT", 0, 0)],
             [(3, "target matched schema")], ("delete",)),
        ])
        originals = [path.read_bytes() for path in (self.db, target)]

        def expect_unchanged():
            self.assertEqual([snapshot(path, table) for path, table in pairs], baseline)
            self.assertEqual([path.read_bytes() for path in (self.db, target)], originals)
            for path in (self.db, target, alias):
                for suffix in ("-wal", "-shm", "-journal"):
                    self.assertFalse(path.with_name(path.name + suffix).exists())

        def profile(identifier, name, path, read_only):
            return {"id": identifier, "name": name, "databaseType": "sqlite",
                    "database": str(path), "readOnly": read_only, "connectionTimeout": 8}

        self.store.write_text(json.dumps({"connections": [
            profile("schema-src", "Schema Source", self.db, False),
            profile("schema-dst", "Schema Target", target, True),
            profile("schema-alias", "Schema Source Alias", alias, False),
        ]}), encoding="utf-8")
        setup = [*open_tool_steps(.5, 1.2, "schema-diff"),
                 tap(2.0, "native-transfer-source-profile-schema-src")]
        alias_steps = [*setup, tap(2.6, "native-transfer-target-profile-schema-alias"),
                       tap(4.0, "native-schema-compare")]
        rejected = self.replay(alias_steps, until=5.3)
        self.expect_rendered(rejected, key="native-schema-error",
                             text="Select two different SQLite files.")
        self.assertFalse(visible(rejected, key="native-schema-results"))
        expect_unchanged()

        diff_steps = [*setup, tap(2.6, "native-transfer-target-profile-schema-dst"),
                      tap(4.1, "native-schema-compare")]
        rendered = self.replay(diff_steps, until=6.0)
        self.expect_rendered(rendered, key="native-schema-scope",
                             text="Read-only comparison of columns, named CHECK constraints and ordinary secondary indexes. No SQL is applied.")
        self.expect_rendered(rendered, key="native-schema-comparison-tables",
                             text="Schema Source / a.desired → Schema Target / a.current")
        self.expect_rendered(rendered, key="native-compare-source-pick-table-b_intervening")
        self.expect_rendered(rendered, key="native-schema-missing-0",
                             text="Missing on target: source_note")
        self.expect_rendered(rendered, key="native-schema-extra-0",
                             text="Extra on target: target_note")
        self.expect_rendered(rendered, key="native-schema-changed-0",
                             text="Changed on target: amount (type: source INTEGER, target TEXT)")
        self.assertFalse(visible(rendered, key="native-transfer-yes"))
        self.assertFalse(visible(rendered, key="native-schema-equal"))
        expect_unchanged()

        named = [*diff_steps, tap(6.4, "native-compare-source-pick-table-z_equal"),
                 tap(7.0, "native-compare-target-pick-table-z_equal")]
        changed = self.replay(named, until=7.9)
        self.assertFalse(visible(changed, key="native-schema-comparison-tables"))
        self.assertFalse(visible(changed, key="native-schema-results"))
        equal = self.replay([*named, tap(8.2, "native-schema-compare")], until=10.2)
        self.expect_rendered(equal, key="native-schema-comparison-tables",
                             text="Schema Source / z_equal → Schema Target / z_equal")
        self.expect_rendered(equal, key="native-schema-equal", text="No differences in the compared columns, named CHECK constraints or ordinary secondary indexes.")
        self.assertFalse(visible(equal, key="native-schema-results"))
        self.assertFalse(visible(equal, key="native-transfer-yes"))
        expect_unchanged()

    def test_sqlite_schema_diff_detects_nullability_and_default_without_ddl(self):
        target = self.root / "column-options.sqlite"
        for path, table in (
            (self.db, "CREATE TABLE records (id INTEGER PRIMARY KEY, label TEXT NOT NULL DEFAULT 'source')"),
            (target, "CREATE TABLE records (id INTEGER PRIMARY KEY, label TEXT DEFAULT 'target')"),
        ):
            with closing(sqlite3.connect(path)) as connection:
                connection.execute(table)
                connection.execute("INSERT INTO records (id) VALUES (1)")
                connection.commit()
        before = {path: path.read_bytes() for path in (self.db, target)}

        def profile(identifier, name, path):
            return {"id": identifier, "name": name, "databaseType": "sqlite",
                    "database": str(path), "connectionTimeout": 8}

        self.store.write_text(json.dumps({"connections": [
            profile("options-src", "Options Source", self.db),
            profile("options-dst", "Options Target", target),
        ]}), encoding="utf-8")
        setup = [*open_tool_steps(.5, 1.2, "schema-diff")]
        empty = self.replay([*setup, tap(2.0, "native-schema-compare")], until=3)
        self.expect_rendered(empty, key="native-schema-error",
                             text="Select an existing source and target table.")
        self.assertFalse(visible(empty, key="native-schema-results"))
        rendered = self.replay([
            *setup, tap(2.0, "native-transfer-source-profile-options-src"),
            tap(2.6, "native-transfer-target-profile-options-dst"),
            tap(4.1, "native-schema-compare"),
        ], until=6.2)
        self.expect_rendered(rendered, key="native-schema-changed-0",
                             text="Changed on target: label (nullability, default)")
        for key in ("native-schema-missing-0", "native-schema-extra-0", "native-schema-changed-1",
                    "native-schema-error", "native-transfer-yes"):
            self.assertFalse(visible(rendered, key=key), f"Unexpected rendered node {key}")
        for path, required, default in ((self.db, 1, "source"), (target, 0, "target")):
            self.assertEqual(path.read_bytes(), before[path])
            with closing(sqlite3.connect(f"{path.as_uri()}?mode=ro", uri=True)) as db:
                self.assertEqual(db.execute("""
                    SELECT [notnull], dflt_value FROM pragma_table_info('records') WHERE name = 'label'
                """).fetchall(), [(required, f"'{default}'")])
                self.assertEqual(db.execute("SELECT label FROM records").fetchall(), [(default,)])

    def test_sqlite_schema_diff_compares_real_named_checks_and_secondary_indexes(self):
        target = self.root / "schema-objects.sqlite"
        self.seed_schema_comparison(target, """
            CREATE TABLE records (
                id INTEGER PRIMARY KEY, amount INTEGER, label TEXT UNIQUE,
                CONSTRAINT amount_floor CHECK (amount > 0),
                CONSTRAINT source_label CHECK (label <> '')
            );
            CREATE UNIQUE INDEX idx_amount_label ON records (amount, label);
            CREATE INDEX idx_source ON records (label);
            INSERT INTO records VALUES (1, 5, 'source');
        """, """
            CREATE TABLE records (
                id INTEGER PRIMARY KEY, amount INTEGER, label TEXT UNIQUE,
                CONSTRAINT amount_floor CHECK (amount >= 0),
                CONSTRAINT target_label CHECK (length(label) > 1)
            );
            CREATE INDEX idx_amount_label ON records (label, amount);
            CREATE INDEX idx_target ON records (label);
            INSERT INTO records VALUES (2, 0, 'target');
        """)

        # SQLite's raw DDL and native index metadata, not driver DTOs.
        before = self.snapshot_schema_comparison(target)
        (_, (source_ddl, source_indexes, source_rows, _)), (
            _, (target_ddl, target_indexes, target_rows, _)
        ) = before
        self.assertIn('CONSTRAINT amount_floor CHECK (amount > 0)', dict(source_ddl)['records'])
        self.assertIn("CONSTRAINT source_label CHECK (label <> '')", dict(source_ddl)['records'])
        self.assertIn('CONSTRAINT amount_floor CHECK (amount >= 0)', dict(target_ddl)['records'])
        self.assertIn('CONSTRAINT target_label CHECK (length(label) > 1)', dict(target_ddl)['records'])
        self.assertEqual(source_indexes, [
            ("idx_amount_label", 1, "c", 0, [("amount", 0, "BINARY"), ("label", 0, "BINARY")]),
            ("idx_source", 0, "c", 0, [("label", 0, "BINARY")]),
            ("sqlite_autoindex_records_1", 1, "u", 0, [("label", 0, "BINARY")]),
        ])
        self.assertEqual(target_indexes, [
            ("idx_amount_label", 0, "c", 0, [("label", 0, "BINARY"), ("amount", 0, "BINARY")]),
            ("idx_target", 0, "c", 0, [("label", 0, "BINARY")]),
            ("sqlite_autoindex_records_1", 1, "u", 0, [("label", 0, "BINARY")]),
        ])
        self.assertEqual((source_rows, target_rows), ([(1, 5, "source")], [(2, 0, "target")]))
        rendered = self.replay(self.schema_comparison_steps(), until=6.2)
        for key, expected in (
            ("check-expected-0", "Expected on target: CHECK amount_floor (amount > 0)"),
            ("check-expected-1", "Expected on target: CHECK source_label (label <> '')"),
            ("check-unexpected-0", "Unexpected on target: CHECK amount_floor (amount >= 0)"),
            ("check-unexpected-1", "Unexpected on target: CHECK target_label (length(label) > 1)"),
            ("index-expected-0", "Expected on target: Index idx_amount_label (unique (amount, label))"),
            ("index-expected-1", "Expected on target: Index idx_source (non-unique (label))"),
            ("index-unexpected-0", "Unexpected on target: Index idx_amount_label (non-unique (label, amount))"),
            ("index-unexpected-1", "Unexpected on target: Index idx_target (non-unique (label))"),
        ):
            self.expect_rendered(rendered, key=f"native-schema-{key}", text=expected)
        for key in ("changed-0", "equal", "error", "unresolved", "index-expected-2",
                    "index-unexpected-2"):
            self.assertFalse(visible(rendered, key=f"native-schema-{key}"), key)
        self.assertFalse(visible(rendered, key="native-transfer-yes"))
        self.assertEqual(self.snapshot_schema_comparison(target), before)

    def test_sqlite_schema_diff_warns_when_partial_indexes_and_ambiguous_checks_are_unresolved(self):
        target = self.root / "partial-schema.sqlite"
        self.seed_schema_comparison(target, """
            CREATE TABLE records (id INTEGER PRIMARY KEY, amount INTEGER, label TEXT,
                                  CONSTRAINT source_floor CHECK (amount > 0));
            CREATE INDEX idx_scope ON records (amount) WHERE amount > 0;
            INSERT INTO records VALUES (1, 5, 'source');
        """, """
            CREATE TABLE records (id INTEGER PRIMARY KEY, amount INTEGER, label TEXT,
                                  CHECK (amount >= 0),
                                  CONSTRAINT repeated CHECK (label <> ''),
                                  CONSTRAINT repeated CHECK (length(label) < 10));
            CREATE INDEX idx_scope ON records (amount) WHERE amount >= 0;
            INSERT INTO records VALUES (2, 0, 'target');
        """)
        before = self.snapshot_schema_comparison(target)
        (_, (source_ddl, source_indexes, _, _)), (_, (target_ddl, target_indexes, _, _)) = before
        self.assertIn("WHERE amount > 0", dict(source_ddl)["idx_scope"])
        self.assertIn("WHERE amount >= 0", dict(target_ddl)["idx_scope"])
        self.assertEqual(dict(target_ddl)["records"].count("CONSTRAINT repeated CHECK"), 2)
        self.assertIn("CHECK (amount >= 0)", dict(target_ddl)["records"])
        # Same projected index keys, genuinely different excluded predicates.
        self.assertEqual(source_indexes, target_indexes)
        self.assertEqual(target_indexes, [
            ("idx_scope", 0, "c", 1, [("amount", 0, "BINARY")]),
        ])
        rendered = self.replay(self.schema_comparison_steps(), until=6.2)
        self.expect_rendered(rendered, key="native-schema-unresolved",
                             text="Comparison incomplete: CHECK constraints and indexes were not compared.")
        for index, message in enumerate((
            "Source: Partial index `idx_scope` is not represented by Schema Diff",
            "Target: Partial index `idx_scope` is not represented by Schema Diff",
            "Target: Repeated CHECK name `repeated` cannot be compared.",
            "Target: Unnamed or ambiguously named CHECK constraints cannot be compared.",
        )):
            self.expect_rendered(rendered, key=f"native-schema-unresolved-{index}", text=message)
        for key in ("changed-0", "equal", "error", "index-expected-0", "index-unexpected-0",
                    "check-expected-0", "check-unexpected-0"):
            self.assertFalse(visible(rendered, key=f"native-schema-{key}"), key)
        self.assertFalse(visible(rendered, key="native-transfer-yes"))
        self.assertEqual(self.snapshot_schema_comparison(target), before)

    def seed_schema_comparison(self, target, source_sql, target_sql):
        for path, sql in ((self.db, source_sql), (target, target_sql)):
            with closing(sqlite3.connect(path)) as db:
                db.executescript(sql)
        self.store.write_text(json.dumps({"connections": [{
            "id": name, "name": name, "databaseType": "sqlite",
            "database": str(path), "readOnly": read_only, "connectionTimeout": 8,
        } for name, path, read_only in (
            ("objects-src", self.db, False), ("objects-dst", target, True),
        )]}), encoding="utf-8")

    def snapshot_schema_comparison(self, target):
        def snapshot(path):
            with closing(sqlite3.connect(f"{path.as_uri()}?mode=ro", uri=True)) as db:
                ddl = db.execute("""
                    SELECT name, sql FROM sqlite_schema
                    WHERE tbl_name = 'records' ORDER BY name
                """).fetchall()
                indexes = [(*index, db.execute("""
                    SELECT name, [desc], coll FROM pragma_index_xinfo(?)
                    WHERE key = 1 ORDER BY seqno
                """, (index[0],)).fetchall()) for index in db.execute("""
                    SELECT name, [unique], origin, partial
                    FROM pragma_index_list('records') ORDER BY name
                """)]
                rows = db.execute("SELECT * FROM records ORDER BY id").fetchall()
                journal_mode = db.execute("PRAGMA journal_mode").fetchone()
            for suffix in ("-wal", "-shm", "-journal"):
                self.assertFalse(path.with_name(path.name + suffix).exists())
            return path.read_bytes(), (ddl, indexes, rows, journal_mode)

        return [snapshot(path) for path in (self.db, target)]

    def schema_comparison_steps(self):
        return [*open_tool_steps(.5, 1.2, "schema-diff"),
                tap(2.0, "native-transfer-source-profile-objects-src"),
                tap(2.6, "native-transfer-target-profile-objects-dst"),
                tap(4.1, "native-schema-compare")]

    def seed_customers_plan(self, target, target_sql):
        """Two SQLite endpoints for the reviewed-plan panel: a `customers`
        source plus the target script that gives the plan its difference."""
        with closing(sqlite3.connect(self.db)) as source:
            source.executescript("""
                CREATE TABLE customers (id INTEGER PRIMARY KEY, label TEXT, note TEXT);
                INSERT INTO customers VALUES (3, 'source', 'example');
            """)
        with closing(sqlite3.connect(target)) as destination:
            destination.executescript(target_sql)
        self.store.write_text(json.dumps({"connections": [
            {"id": "source", "name": "A Source", "databaseType": "sqlite",
             "database": str(self.db)},
            {"id": "target", "name": "B Target", "databaseType": "sqlite",
             "database": str(target)},
        ]}), encoding="utf-8")
        self.store.chmod(0o600)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME}, "safeMode": False},
                       separators=(",", ":")),
            encoding="utf-8",
        )

    def schema_plan_steps(self):
        """The wizard route to the reviewed plan (plan generated on Next)."""
        return [
            *open_tool_steps(.5, 1.2, "schema-diff"),
            tap(2.4, "schema-diff-source-connection-field-trigger"), tap(2.6, "option0"),
            tap(3.6, "schema-diff-target-connection-field-trigger"), tap(4.2, "option1"),
            tap(6, "schema-diff-next"), tap(7.5, "schema-diff-objects-select-all"),
            tap(9, "native-schema-compare"), tap(12.5, "schema-diff-next"),
        ]

    def schema_plan_window(self):
        return {"desktop": desktop_backdrop(self.root), "window": "schema-diff-singleton",
                "size": "900x640", "theme": "light"}

    @staticmethod
    def plan_statement_sql(tree):
        return [node["text"] for node in tree["elements"]
                if (node.get("path") or "").find("/schema-diff-plan-statements/") >= 0
                and (node.get("key") or "").endswith("-sql")
                and not node.get("exiting") and node.get("text")]

    @staticmethod
    def plan_risk_chips(tree):
        return [node["text"] for node in tree["elements"]
                if (node.get("path") or "").find("/schema-diff-plan-statements/") >= 0
                and (node.get("key") or "").endswith("-risk")
                and not node.get("exiting")]

    def plan_checkbox(self, tree, key):
        return next((element for element in tree["elements"]
                     if (element.get("path") or "").endswith(f"/{key}/control")), None)

    def test_sqlite_plan_options_skip_destructive_changes_until_enabled(self):
        """SD-OPT-001/002: the default plan skips the target-only column and
        reports it as a skipped destructive operation; enabling
        `allow-destructive` and regenerating turns that column into the
        SQLite rebuild plan with its rewrite warnings. Neither file changes."""
        target = self.root / "schema-options-target.sqlite"
        self.seed_customers_plan(
            target,
            "CREATE TABLE customers (id INTEGER PRIMARY KEY, label TEXT, note TEXT, "
            "orphan_col TEXT);"
            "INSERT INTO customers VALUES (1, 'keep', 'x', 'stale');",
        )
        originals = [self.db.read_bytes(), target.read_bytes()]
        plan = self.schema_plan_steps()
        window = self.schema_plan_window()

        default = self.replay(plan, until=14.2, **window)
        if self.artifacts:
            (self.artifacts / "schema-diff-default-plan.tree.json").write_text(
                json.dumps(default, ensure_ascii=False, indent=2), encoding="utf-8",
            )
        self.expect_rendered(default, key="schema-diff-plan-warnings-title", text="Warnings")
        self.expect_rendered(
            default,
            key="schema-diff-plan-warning-Skipped destructive operation "
                "column:customers.orphan_col",
            text="Skipped destructive operation column:customers.orphan_col",
        )
        self.expect_rendered(default, key="schema-diff-plan-dialects",
                             text="sqlite → sqlite · 0 statements")
        self.expect_rendered(
            default,
            key="schema-diff-empty-plan-text",
            text="No executable statements were generated. Review the warnings above; "
                 "some differences may have been skipped because they are destructive "
                 "or unsupported.",
        )
        self.assertEqual(self.plan_statement_sql(default), [])
        self.assertEqual(self.plan_risk_chips(default), [])
        self.assertFalse(any(
            "may require a table rewrite" in (node.get("text") or "")
            for node in default["elements"]
        ))
        # Include indexes stays checked by default; allow-destructive is off.
        self.assertEqual(self.plan_checkbox(default, "schema-diff-include-indexes")["fill"],
                         "#4fc3f7ff")
        self.assertEqual(self.plan_checkbox(default, "schema-diff-allow-destructive")["fill"],
                         "#ffffffff")

        destructive = self.replay([
            *plan, tap(14.2, "schema-diff-allow-destructive"),
            tap(15.4, "schema-diff-regenerate-plan"),
        ], until=19.0, **window)
        if self.artifacts:
            (self.artifacts / "schema-diff-destructive-plan.tree.json").write_text(
                json.dumps(destructive, ensure_ascii=False, indent=2), encoding="utf-8",
            )
        self.expect_rendered(
            destructive,
            key="schema-diff-plan-warning-column:customers.orphan_col "
                "may require a table rewrite on sqlite",
            text="column:customers.orphan_col may require a table rewrite on sqlite",
        )
        self.expect_rendered(
            destructive,
            key="schema-diff-plan-warning-This window cannot verify every object that "
                "depends on a rebuilt SQLite table.",
            text="This window cannot verify every object that depends on a rebuilt SQLite table.",
        )
        self.expect_rendered(destructive, key="schema-diff-plan-dialects",
                             text="sqlite → sqlite · 5 statements")
        self.assertFalse(any(
            "Skipped destructive operation" in (node.get("text") or "")
            for node in destructive["elements"]
        ))
        self.assertFalse(visible(destructive, key="schema-diff-empty-plan"))
        self.assertEqual(self.plan_checkbox(destructive, "schema-diff-allow-destructive")["fill"],
                         "#4fc3f7ff")
        self.assertEqual(self.plan_statement_sql(destructive), [
            "PRAGMA defer_foreign_keys = ON",
            'CREATE TABLE "__datazen_rebuild_customers" ("id" INTEGER, "label" TEXT, '
            '"note" TEXT, PRIMARY KEY ("id"))',
            'INSERT INTO "__datazen_rebuild_customers" ("id", "label", "note") '
            'SELECT "id", "label", "note" FROM "customers"',
            'DROP TABLE "customers"',
            'ALTER TABLE "__datazen_rebuild_customers" RENAME TO "customers"',
        ])
        self.assertEqual(self.plan_risk_chips(destructive), ["DESTRUCTIVE"] * 5)

        # Reviewing options never writes either endpoint.
        self.assertEqual([self.db.read_bytes(), target.read_bytes()], originals)
        for path, expected in ((self.db, [(3, "source", "example")]),
                               (target, [(1, "keep", "x", "stale")])):
            with closing(sqlite3.connect(f"{path.as_uri()}?mode=ro", uri=True)) as db:
                self.assertEqual(db.execute("SELECT * FROM customers ORDER BY id").fetchall(),
                                 expected)

    def test_schema_diff_plan_copy_and_config_export(self):
        """SD-007/SD-009 + layout constants: the plan-step geometry, the copy
        control and the exported `version: 2` config file. The live window's
        copy actions carry no `Copied` feedback state (see
        `target/e2e-align/impl/diff.md`), so the copy assertion is the
        control's caption; the export asserts the real JSON on disk."""
        target = self.root / "schema-export-target.sqlite"
        self.seed_customers_plan(
            target,
            "CREATE TABLE customers (id INTEGER PRIMARY KEY, label TEXT);"
            "INSERT INTO customers VALUES (1, 'keep');",
        )
        originals = [self.db.read_bytes(), target.read_bytes()]
        plan = self.schema_plan_steps()
        window = self.schema_plan_window()

        rendered = self.replay(plan, until=14.2, **window)
        self.expect_rendered(rendered, key="schema-diff-plan-step")
        self.expect_rendered(rendered, text="Copy SQL", within="schema-diff-copy-sql")
        self.expect_rendered(rendered, text="Export config JSON",
                             within="schema-diff-export-config")
        self.assertEqual(self.plan_statement_sql(rendered),
                         ['ALTER TABLE "customers" ADD COLUMN "note" TEXT'])

        # The 900x640 plan-step constants measured on the native window.
        root = self._settled_rect(rendered, "native-schema-diff-window")
        self.assertEqual(root, [0.0, 0.0, 900.0, 640.0])
        chrome = self._settled_rect(rendered, "schema-diff-window-chrome")
        self.assertEqual(chrome, [0.0, 0.0, 900.0, 40.0])
        band = self._settled_rect(rendered, "schema-diff-progress-band")
        self.assertEqual(band, [0.0, 40.0, 900.0, 49.0])
        nav = self._settled_rect(rendered, "schema-diff-wizard-nav")
        self.assertEqual(nav, [0.0, 539.0, 900.0, 61.0])
        status = self._settled_rect(rendered, "schema-diff-status-bar")
        self.assertEqual(status, [0.0, 600.0, 900.0, 40.0])
        self.assertAlmostEqual(nav[1] + nav[3], status[1], delta=.5)
        self.assertAlmostEqual(chrome[1] + chrome[3], band[1], delta=.5)
        step = self._settled_rect(rendered, "schema-diff-plan-step")
        self.assertEqual(step, [24.0, 154.0, 852.0, 361.0])
        panel = self._settled_rect(rendered, "schema-diff-right-panel")
        self.assertEqual(panel, [24.0, 246.0, 852.0, 269.0])
        self.assertAlmostEqual(panel[0], step[0], delta=.5)

        config = self.root / "exported-schema-config.json"
        exported = self.replay([
            *plan,
            tap(15.5, "schema-diff-export-config"),
            {"t": 16.1, "type": "file-dialog", "path": str(config)},
        ], until=19.5, **window)
        self.expect_rendered(exported, text="Config saved",
                             within="schema-diff-export-config")
        self.assertFalse(visible(exported, key="schema-diff-export-config-error"))
        self.assertTrue(config.is_file(), "the export must write a real JSON file")
        self.assertEqual(json.loads(config.read_text(encoding="utf-8")), {
            "version": 2,
            "sourceConnectionId": "source",
            "targetConnectionId": "target",
            "tables": ["customers"],
            "targetOnlyTables": [],
            "sourceObjects": [],
            "targetObjects": [],
            "allowDestructive": False,
            "includeIndexes": True,
            "requireRollback": False,
        })
        self.assertEqual([self.db.read_bytes(), target.read_bytes()], originals)


    def test_sqlite_single_table_rebuild_refuses_unverified_dependencies_after_optional_off(self):
        """The single-table file path cannot prove its rebuild dependencies.
        A forced transaction and correct destructive confirmation do not authorize it."""
        target = self.root / "schema-required-tx.sqlite"
        self.seed_customers_plan(
            target,
            "CREATE TABLE customers (id INTEGER PRIMARY KEY, label TEXT, orphan_col TEXT);"
            "INSERT INTO customers VALUES (1, 'keep', 'old');"
            "INSERT INTO customers VALUES (2, 'keep2', 'old2');",
        )
        source_before, target_before = self.db.read_bytes(), target.read_bytes()
        window = self.schema_plan_window()
        # First plan has one additive statement, with the destructive column
        # skipped. Turn off its optional transaction, return to Plan, opt in
        # to the destructive rewrite, and prepare a fresh required plan.
        actions = [
            *self.schema_plan_steps(),
            tap(15.0, "schema-diff-next"),
            tap(16.5, "schema-diff-use-transaction"),
            tap(19.0, "schema-diff-back"),
            tap(20.5, "schema-diff-allow-destructive"),
            tap(21.8, "schema-diff-regenerate-plan"),
            tap(26.0, "schema-diff-next"),
            tap(28.0, "schema-diff-confirm-text"), type_text(28.3, "DEPLOY"),
        ]
        ready = self.replay(actions, until=30.0, timeout=240, fps=15,
                            checkpoints=(14.2, 18.1, 25.1), **window)
        additive, optional_off, required = [
            json.loads((self.root / f"tree.{i}.json").read_bytes()) for i in range(3)
        ]

        def element(tree, key):
            matches = [node for node in tree["elements"]
                       if node.get("key") == key and not node.get("exiting")
                       and min(node.get("rect", [0, 0, 0, 0])[2:]) > 0]
            self.assertEqual(len(matches), 1, key)
            return matches[0]

        def transaction_mark(tree):
            return any((node.get("path") or "").endswith(
                "/schema-diff-use-transaction/control/mark")
                and not node.get("exiting") and node.get("opacity", 0) > .95
                for node in tree["elements"])

        self.assertEqual(self.plan_statement_sql(additive),
                         ['ALTER TABLE "customers" ADD COLUMN "note" TEXT'])
        self.expect_rendered(additive, text="Skipped destructive operation column:customers.orphan_col")
        self.expect_rendered(optional_off, key="schema-diff-deploy-panel")
        self.assertTrue(element(optional_off, "schema-diff-use-transaction")["focusable"])
        self.assertFalse(transaction_mark(optional_off), "the earlier optional setting really was off")
        self.assertTrue(element(optional_off, "schema-diff-execute")["focusable"])
        self.assertEqual(self.plan_statement_sql(required), [
            "PRAGMA defer_foreign_keys = ON",
            'CREATE TABLE "__datazen_rebuild_customers" ("id" INTEGER, "label" TEXT, '
            '"note" TEXT, PRIMARY KEY ("id"))',
            'INSERT INTO "__datazen_rebuild_customers" ("id", "label") '
            'SELECT "id", "label" FROM "customers"',
            'DROP TABLE "customers"',
            'ALTER TABLE "__datazen_rebuild_customers" RENAME TO "customers"',
        ])
        self.assertEqual(self.plan_risk_chips(required), ["DESTRUCTIVE"] * 5)
        self.expect_rendered(ready, key="schema-diff-deploy-panel")
        typed = [node for node in ready["elements"]
                 if (node.get("path") or "").endswith("/schema-diff-confirm-text/value/input")
                 and not node.get("exiting") and node.get("role") == "textbox"]
        self.assertEqual(len(typed), 1)
        self.assertEqual(typed[0].get("text"), "DEPLOY")
        self.assertTrue(typed[0].get("focused"), "the confirmation input received the real typed token")
        self.assertFalse(element(ready, "schema-diff-use-transaction")["focusable"])
        self.assertTrue(transaction_mark(ready), "new reviewed plan visibly forces the transaction on")
        # Review, including typed confirmation, must never write either DB.
        self.assertEqual(self.db.read_bytes(), source_before)
        self.assertEqual(target.read_bytes(), target_before)
        with closing(sqlite3.connect(f"{target.as_uri()}?mode=ro", uri=True)) as db:
            self.assertEqual(db.execute("SELECT id,label,orphan_col FROM customers ORDER BY id").fetchall(),
                             [(1, "keep", "old"), (2, "keep2", "old2")])
        if self.artifacts:
            (self.artifacts / f"{self._testMethodName}-ready.tree.json").write_text(
                json.dumps(ready, ensure_ascii=False, indent=2), encoding="utf-8")
        self.expect_rendered(
            required,
            text="This window cannot verify every object that depends on a rebuilt SQLite table.",
        )
        self.assertFalse(element(ready, "schema-diff-execute")["focusable"],
                         "the unsupported dependency gate must still reject a required transaction")
        refused = self.replay([*actions, tap(32.0, "schema-diff-execute")],
                              until=37.0, timeout=240, fps=15, **window)
        self.expect_rendered(refused, key="schema-diff-deploy-panel")
        self.assertFalse(element(refused, "schema-diff-execute")["focusable"])
        self.assertEqual(self.db.read_bytes(), source_before)
        self.assertEqual(target.read_bytes(), target_before)
        self.assertFalse(list(self.root.rglob("migration-runs.json")),
                         "refused unverified plan must not execute or record a deployment")
