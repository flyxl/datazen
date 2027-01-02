"""Read-only native Data Sync previews with independent SQLite oracles."""
from contextlib import closing
import json
import sqlite3

from scenarios import desktop_backdrop, open_tool_steps, tap, visible


class DataSyncJourneys:
    def sync_wizard_profiles(self, target, *, read_only_target=False):
        self.store.write_text(json.dumps({"connections": [
            {"id": "sync-src", "name": "Sync source", "databaseType": "sqlite",
             "database": str(self.db), "readOnly": True, "connectionTimeout": 8},
            {"id": "sync-dst", "name": "Sync target", "databaseType": "sqlite",
             "database": str(target), "readOnly": read_only_target,
             "connectionTimeout": 8},
        ]}), encoding="utf-8")
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": "light"}}), encoding="utf-8",
        )

    def sync_wizard_replay(self, actions, *, until, checkpoints=()):
        return self.replay(
            actions, until=until, timeout=90, size="1000x700",
            desktop=desktop_backdrop(self.root), window="data-sync-singleton",
            theme="light", checkpoints=checkpoints,
        )

    def sync_wizard_start(self):
        """Open the detached Data Sync window and reach the Setup step."""
        return [
            *open_tool_steps(.5, .9, "data-sync"),
            tap(1.7, "data-sync-source-connection-field-trigger"),
            tap(2.0, "option0"),
            tap(4.0, "data-sync-target-connection-field-trigger"),
            tap(4.3, "option1"),
            tap(8.5, "data-sync-next"),
        ]

    def verify_mapping_objects(self, table, excluded, source_only, target_only, *, decoy=None, theme="light"):
        """One real detached wizard: matched, disabled, single sides and comparison scope."""
        excluded_key = f"data-sync-mapping-row-{excluded}->{excluded}"
        source_key = f"data-sync-mapping-row-{source_only}->"
        target_key = f"data-sync-mapping-row-->{target_only}"
        actions = [
            *self.sync_wizard_start(),
            tap(10.0, "data-sync-next"),
            tap(15.0, f"{excluded_key}-include"),
            {"t": 17.5, "type": "wheel", "key": "data-sync-mapping-panel-list-scroll-area", "dy": -900},
            tap(22.0, "native-sync-compare"),
        ]
        final = self.replay(actions, until=29.0, timeout=180, size="1000x700",
                            desktop=desktop_backdrop(self.root), window="data-sync-singleton",
                            theme=theme, checkpoints=[13.5, 16.5, 20.5])
        before, disabled, scrolled = [
            json.loads((self.root / f"tree.{index}.json").read_bytes()) for index in range(3)
        ]
        self.expect_rendered(before, key=f"{excluded_key}-status", text="Matched")
        self.expect_rendered(disabled, key=f"{excluded_key}-status", text="Disabled")
        self.assertFalse(visible(disabled, key=f"{excluded_key}-data-sync-recordset"))
        self.assertFalse(visible(disabled, key=f"{excluded_key}-data-sync-source-filter"))
        self.assertTrue(any(node.get("key") == "data-sync-mapping-summary"
                            and "2 unmapped" in (node.get("text") or "")
                            for node in scrolled["elements"]))
        for row, label in [(source_key, "Unmapped source"), (target_key, "Unmapped target")]:
            self.expect_rendered(scrolled, key=f"{row}-status", text=label)
            self.expect_disabled(scrolled, f"{row}-include")
            for action in ("data-sync-recordset", "data-sync-source-filter", "schema-diff", "data-sync-open-transfer"):
                self.assertFalse(any(node.get("key") == f"{row}-{action}" and not node.get("exiting")
                                     for node in scrolled["elements"]))
        if decoy:
            self.assertFalse(any(decoy in (node.get("key") or "") for node in scrolled["elements"]))
        self.expect_rendered(final, key=f"data-sync-compare-table-{table}")
        for name in (excluded, source_only, target_only):
            self.assertFalse(visible(final, key=f"data-sync-compare-table-{name}"))
        self.expect_rendered(final, key="data-sync-summary-inserts", text="+2 inserts")
        self.expect_rendered(final, key="data-sync-summary-updates", text="~1 updates")

    def expect_disabled(self, tree, key):
        self.expect_rendered(tree, key=key)
        self.assertFalse(any(
            node.get("focusable") for node in tree["elements"]
            if node.get("key") == key and not node.get("exiting")
        ), f"{key} must stay disabled")

    def sync_checkbox_states(self, tree, key):
        def walk(node):
            yield node
            for child in node.get("children", ()):
                yield from walk(child)

        matches = [
            node for node in walk(tree["accessibility"]) if node.get("key") == key
        ]
        self.assertEqual(len(matches), 1, key)
        return matches[0].get("states", ())

    def sync_texts(self, tree, within):
        parents = {
            node["path"] for node in tree["elements"] if node.get("key") == within
        }
        return [
            node.get("text") or "" for node in tree["elements"]
            if any(node["path"].startswith(parent + "/") for parent in parents)
        ]

    def sync_profiles(self, target):
        self.store.write_text(json.dumps({"connections": [
            {"id": "sync-src", "name": "Sync source", "databaseType": "sqlite",
             "database": str(self.db), "connectionTimeout": 8},
            {"id": "sync-dst", "name": "Sync target", "databaseType": "sqlite",
             "database": str(target), "connectionTimeout": 8},
        ]}), encoding="utf-8")

    def sync_steps(self):
        return [
            *open_tool_steps(.5, 1.2, "data-sync"),
            tap(2.0, "native-transfer-source-profile-sync-src"),
            tap(2.6, "native-transfer-target-profile-sync-dst"),
        ]

    def expect_sync_files_unchanged(self, originals):
        for path, original in originals.items():
            self.assertEqual(path.read_bytes(), original)
            for suffix in ("-wal", "-shm", "-journal"):
                self.assertFalse(path.with_name(path.name + suffix).exists())
            with closing(sqlite3.connect(f"{path.as_uri()}?mode=ro", uri=True)) as db:
                self.assertEqual(db.execute("PRAGMA journal_mode").fetchone(), ("delete",))

    def test_sqlite_sync_preview_counts_real_row_differences_without_writes(self):
        target = self.root / "sync-target.sqlite"
        with closing(sqlite3.connect(self.db)) as db:
            db.executescript("""
                CREATE TABLE a_no_pk (payload TEXT);
                CREATE TABLE b_intervening (unused TEXT);
                CREATE TABLE "z.items" (id INTEGER PRIMARY KEY, payload TEXT, weight INTEGER);
                INSERT INTO "z.items" VALUES
                  (1, NULL, 11), (2, NULL, 22), (4, 'new', 44), (7, 'another new', 77),
                  (12, 'equal', NULL), (15, '', 15);
            """)
        with closing(sqlite3.connect(target)) as db:
            db.executescript("""
                CREATE TABLE a_no_pk (payload TEXT);
                CREATE TABLE b_intervening (unused TEXT);
                CREATE TABLE "z.items" (weight INTEGER, payload TEXT, id INTEGER PRIMARY KEY);
                INSERT INTO "z.items" (id, payload, weight) VALUES
                  (1, NULL, 11), (2, '', 22), (3, 'keep 3', 33), (5, 'keep 5', 55),
                  (8, 'keep 8', 88), (9, 'keep 9', 99), (12, 'equal', NULL), (15, '', 15);
            """)
        self.sync_profiles(target)
        originals = {path: path.read_bytes() for path in (self.db, target)}

        def oracle():
            with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
                db.execute("ATTACH DATABASE ? AS dest", (f"{target.as_uri()}?mode=ro",))
                return db.execute("""
                    SELECT
                      (SELECT count(*) FROM main."z.items" s
                       WHERE NOT EXISTS (SELECT 1 FROM dest."z.items" t WHERE t.id=s.id)),
                      (SELECT count(*) FROM main."z.items" s JOIN dest."z.items" t USING (id)
                       WHERE s.weight IS NOT t.weight OR s.payload IS NOT t.payload),
                      (SELECT count(*) FROM main."z.items" s JOIN dest."z.items" t USING (id)
                       WHERE s.weight IS t.weight AND s.payload IS t.payload),
                      (SELECT count(*) FROM dest."z.items" t
                       WHERE NOT EXISTS (SELECT 1 FROM main."z.items" s WHERE s.id=t.id))
                """).fetchone()

        counts = oracle()
        self.assertEqual(counts, (2, 1, 3, 4))
        rejected = self.replay([*self.sync_steps(), tap(4.0, "native-sync-compare")], until=5.6)
        self.expect_rendered(rejected, key="native-sync-error")
        self.assertTrue(any(
            node.get("key") == "native-sync-error"
            and "both tables must have a PRIMARY KEY" in (node.get("text") or "")
            for node in rejected["elements"]
        ))
        self.assertFalse(visible(rejected, key="native-sync-results"))
        self.expect_sync_files_unchanged(originals)

        tree = self.replay([
            *self.sync_steps(), tap(3.8, "native-compare-source-pick-table-z.items"),
            tap(4.4, "native-compare-target-pick-table-z.items"), tap(5.7, "native-sync-compare"),
        ], until=7.5)
        self.expect_rendered(tree, key="native-sync-scope")
        self.expect_rendered(tree, key="native-sync-comparison-tables",
                             text="Sync source / z.items → Sync target / z.items")
        for suffix, caption, count in zip(
            ("insert", "update", "unchanged", "target-only"),
            ("Would insert", "Would update", "Unchanged", "Target-only (kept)"), counts,
        ):
            self.expect_rendered(tree, key=f"native-sync-{suffix}", text=f"{caption}: {count}")
        self.expect_rendered(tree, key="native-sync-updated-column-0", text="payload: 1")
        self.assertFalse(visible(tree, key="native-sync-updated-column-1"))
        self.assertFalse(visible(tree, key="native-sync-updated-columns-omitted"))
        self.assertFalse(visible(tree, key="native-sync-error"))
        self.assertFalse(visible(tree, key="native-transfer-yes"))
        self.assertEqual(oracle(), counts)
        self.expect_sync_files_unchanged(originals)

    def test_sqlite_sync_preview_refuses_to_report_partial_counts_beyond_limit(self):
        target = self.root / "sync-limit.sqlite"
        expected = {self.db: 1, target: 1001}
        for path, count in expected.items():
            with closing(sqlite3.connect(path)) as db:
                db.execute("CREATE TABLE records (id INTEGER PRIMARY KEY)")
                db.executemany("INSERT INTO records (id) VALUES (?)",
                               ((value,) for value in range(1, count + 1)))
                db.commit()
        self.sync_profiles(target)
        originals = {path: path.read_bytes() for path in expected}
        tree = self.replay([*self.sync_steps(), tap(4.0, "native-sync-compare")], until=6)
        self.expect_rendered(tree, key="native-sync-error",
                             text="Data Sync preview supports at most 1000 rows per table.")
        self.assertFalse(visible(tree, key="native-sync-results"))
        self.expect_sync_files_unchanged(originals)
        for path, count in expected.items():
            with closing(sqlite3.connect(f"{path.as_uri()}?mode=ro", uri=True)) as db:
                self.assertEqual(db.execute("SELECT count(*) FROM records").fetchone(), (count,))

    def test_sqlite_sync_preview_compares_composite_keys_at_exact_row_limit(self):
        target = self.root / "sync-boundary.sqlite"
        schema = """
            CREATE TABLE records (
                region TEXT NOT NULL,
                id INTEGER NOT NULL,
                value TEXT NOT NULL,
                PRIMARY KEY (region, id)
            ) WITHOUT ROWID
        """
        with closing(sqlite3.connect(self.db)) as db:
            db.execute(schema)
            db.executemany("INSERT INTO records VALUES (?, ?, ?)", [
                *(("A", value, f"row {value}") for value in range(1, 1000)),
                ("a", 1, "source lowercase"),
            ])
            db.commit()
        with closing(sqlite3.connect(target)) as db:
            db.execute(schema)
            db.executemany("INSERT INTO records VALUES (?, ?, ?)", [
                ("A", 1, "row 1"), ("a", 1, "target lowercase"), ("Z", 1, "target only")
            ])
            db.commit()
        self.sync_profiles(target)
        originals = {path: path.read_bytes() for path in (self.db, target)}

        def records(path):
            with closing(sqlite3.connect(f"{path.as_uri()}?mode=ro", uri=True)) as db:
                return {(region, row_id): value for region, row_id, value in
                        db.execute("SELECT region, id, value FROM records")}

        source_rows, target_rows = records(self.db), records(target)
        self.assertEqual(len(source_rows), 1000)
        common = source_rows.keys() & target_rows.keys()
        expected = {
            "insert": ("Would insert", len(source_rows.keys() - target_rows.keys())),
            "update": ("Would update", sum(source_rows[key] != target_rows[key] for key in common)),
            "unchanged": ("Unchanged", sum(source_rows[key] == target_rows[key] for key in common)),
            "target-only": ("Target-only (kept)", len(target_rows.keys() - source_rows.keys())),
        }
        self.assertEqual([count for _, count in expected.values()], [998, 1, 1, 1])
        tree = self.replay([*self.sync_steps(), tap(4.0, "native-sync-compare")], until=6)
        for suffix, (caption, count) in expected.items():
            self.expect_rendered(tree, key=f"native-sync-{suffix}", text=f"{caption}: {count}")
        self.assertFalse(visible(tree, key="native-sync-error"))
        self.expect_sync_files_unchanged(originals)
        self.assertEqual((records(self.db), records(target)), (source_rows, target_rows))

    def test_sqlite_sync_preview_clears_stale_counts_and_refuses_file_alias(self):
        target = self.root / "sync-distinct.sqlite"
        alias = self.root / "source-hardlink.sqlite"
        for path, row in ((self.db, (1, "from source")), (target, (2, "keep target"))):
            with closing(sqlite3.connect(path)) as db:
                db.execute("CREATE TABLE records (id INTEGER PRIMARY KEY, note TEXT)")
                db.execute("INSERT INTO records VALUES (?, ?)", row)
                db.commit()
        alias.hardlink_to(self.db)
        self.sync_profiles(target)
        saved = json.loads(self.store.read_text(encoding="utf-8"))
        saved["connections"].append({
            "id": "sync-alias", "name": "Source alias", "databaseType": "sqlite",
            "database": str(alias), "connectionTimeout": 8,
        })
        self.store.write_text(json.dumps(saved), encoding="utf-8")
        originals = {path: path.read_bytes() for path in (self.db, target, alias)}
        setup = [*self.sync_steps(), tap(4.0, "native-sync-compare")]

        initial = self.replay(setup, until=5.6)
        self.expect_rendered(initial, key="native-sync-insert", text="Would insert: 1")
        self.expect_rendered(initial, key="native-sync-target-only", text="Target-only (kept): 1")

        reopened = self.replay([
            *setup, tap(6.0, "native-tool-transfer"), tap(6.8, "data-transfer-limitations-close"),
            tap(7.6, "native-tool-data-sync"),
        ], until=8.8)
        self.expect_rendered(reopened, key="native-sync-compare")
        self.assertFalse(visible(reopened, key="native-sync-results"))

        rejected = self.replay([
            *setup, tap(6.0, "native-transfer-target-profile-sync-alias"),
            tap(7.65, "native-sync-compare"),
        ], until=9.0)
        self.expect_rendered(rejected, key="native-sync-error",
                             text="Select two different SQLite files.")
        self.assertFalse(visible(rejected, key="native-sync-results"))
        self.expect_sync_files_unchanged(originals)

    def test_sqlite_sync_preview_gates_read_only_execution_without_writes(self):
        target = self.root / "sync-gate-target.sqlite"
        with closing(sqlite3.connect(self.db)) as db:
            db.executescript("""
                CREATE TABLE z_items (id INTEGER PRIMARY KEY, payload TEXT);
                INSERT INTO z_items VALUES (1, 'a'), (2, 'b'), (3, 'c'), (4, 'd'), (5, 'e');
            """)
        with closing(sqlite3.connect(target)) as db:
            db.executescript("""
                CREATE TABLE z_items (id INTEGER PRIMARY KEY, payload TEXT);
                INSERT INTO z_items VALUES (1, 'a'), (2, 'B-old'), (3, 'c');
            """)
        self.sync_wizard_profiles(target)
        originals = {path: path.read_bytes() for path in (self.db, target)}
        actions = [
            *self.sync_wizard_start(),
            tap(9.9, "data-sync-next"),
            tap(14.5, "native-sync-compare"),
            tap(19.5, "data-sync-next"),
        ]
        tree = self.sync_wizard_replay(
            actions, until=21.5, checkpoints=(12.0, 17.0, 21.0),
        )
        objects, compare, _ = [
            json.loads((self.root / f"tree.{index}.json").read_bytes())
            for index in range(3)
        ]
        self.expect_rendered(objects, key="data-sync-objects")
        self.expect_rendered(
            objects, key="data-sync-mapping-row-z_items->z_items",
        )
        self.expect_rendered(compare, key="data-sync-compare-table-z_items")
        self.expect_rendered(compare, key="data-sync-summary-inserts", text="+2 inserts")
        self.expect_rendered(compare, key="data-sync-summary-updates", text="~1 updates")
        self.expect_rendered(compare, key="data-sync-summary-deletes", text="−0 deletes")
        self.expect_rendered(tree, key="data-sync-sql-preview")
        self.expect_rendered(tree, text="SQLite Data Sync is read-only.",
                             within="data-sync-sql-preview")
        self.expect_disabled(tree, "data-sync-execute")
        self.assertFalse(visible(tree, key="data-sync-execute-done"))
        self.assertFalse(visible(tree, key="data-sync-execute-confirm-dialog"))
        self.expect_sync_files_unchanged(originals)

        # A profile-level read-only target is rejected before SQLite's own
        # read-only Data Sync rule and names that reason in the action bar.
        self.sync_wizard_profiles(target, read_only_target=True)
        locked = self.sync_wizard_replay(actions, until=21.5)
        self.expect_rendered(locked, key="data-sync-sql-preview")
        self.expect_rendered(
            locked, text="Target connection is read-only — compare only",
            within="data-sync-preview-actions",
        )
        self.expect_rendered(
            locked, text="SQLite Data Sync is read-only.",
            within="data-sync-sql-preview",
        )
        self.expect_disabled(locked, "data-sync-execute")
        self.assertFalse(visible(locked, key="data-sync-execute-confirm-dialog"))
        self.expect_sync_files_unchanged(originals)

    def test_sqlite_sync_delete_confirmation_gates_target_only_rows(self):
        target = self.root / "sync-delete-target.sqlite"
        with closing(sqlite3.connect(self.db)) as db:
            db.executescript("""
                CREATE TABLE z_items (id INTEGER PRIMARY KEY, payload TEXT);
                INSERT INTO z_items VALUES (1, 'a'), (2, 'b'), (3, 'c');
            """)
        with closing(sqlite3.connect(target)) as db:
            db.executescript("""
                CREATE TABLE z_items (id INTEGER PRIMARY KEY, payload TEXT);
                INSERT INTO z_items VALUES (1, 'a'), (2, 'B-old'), (3, 'c'), (6, 'extra');
            """)
        self.sync_wizard_profiles(target)
        originals = {path: path.read_bytes() for path in (self.db, target)}
        later = [
            tap(12.6, "data-sync-next"),
            tap(14.2, "native-sync-compare"),
            tap(18.0, "data-sync-next"),
        ]
        cancelled = self.sync_wizard_replay(
            [
                *self.sync_wizard_start(),
                tap(10.6, "data-sync-delete"),
                tap(11.4, "data-sync-enable-delete-cancel"),
                *later,
            ],
            until=20.0, checkpoints=(11.0, 11.9, 17.0),
        )
        dialog, dismissed, no_delete = [
            json.loads((self.root / f"tree.{index}.json").read_bytes())
            for index in range(3)
        ]
        self.expect_rendered(dialog, key="data-sync-enable-delete-dialog")
        self.expect_rendered(
            dialog, key="data-sync-enable-delete-body",
            text="Delete operations remove rows from the target. "
                 "Enable only if you intend to propagate deletions.",
        )
        self.assertFalse(visible(dismissed, key="data-sync-enable-delete-dialog"))
        self.assertNotIn("checked", self.sync_checkbox_states(dismissed, "data-sync-delete"))
        self.assertFalse(visible(no_delete, key="data-sync-enable-delete-dialog"))
        # The diff still reports the target-only row, but the disabled delete
        # option keeps it out of the reviewed plan.
        self.expect_rendered(no_delete, key="data-sync-summary-deletes", text="−1 deletes")
        self.expect_rendered(cancelled, key="data-sync-sql-preview")
        self.assertFalse(any(
            statement.upper().startswith("DELETE")
            for statement in self.sync_texts(cancelled, "data-sync-sql-preview-content")
        ))
        self.expect_disabled(cancelled, "data-sync-execute")
        self.expect_sync_files_unchanged(originals)

        confirmed = self.sync_wizard_replay(
            [
                *self.sync_wizard_start(),
                tap(10.6, "data-sync-delete"),
                tap(11.4, "data-sync-enable-delete-cancel"),
                tap(12.4, "data-sync-delete"),
                tap(13.3, "data-sync-enable-delete-confirm"),
                tap(14.6, "data-sync-next"),
                tap(16.0, "native-sync-compare"),
                tap(19.2, "data-sync-table-filter-delete"),
                tap(20.3, "data-sync-select-page-DELETE"),
                tap(21.8, "data-sync-next"),
            ],
            until=24.0,
            checkpoints=(11.0, 11.9, 12.8, 13.8, 15.8, 18.6, 19.9, 21.0),
        )
        opened, dismissed_again, reopened, enabled, objects, compared, filtered, selected = [
            json.loads((self.root / f"tree.{index}.json").read_bytes())
            for index in range(8)
        ]
        self.expect_rendered(opened, key="data-sync-enable-delete-dialog")
        self.assertFalse(visible(dismissed_again, key="data-sync-enable-delete-dialog"))
        self.expect_rendered(reopened, key="data-sync-enable-delete-dialog")
        self.assertFalse(visible(enabled, key="data-sync-enable-delete-dialog"))
        self.assertIn("checked", self.sync_checkbox_states(enabled, "data-sync-delete"))
        self.expect_rendered(objects, key="data-sync-mapping-row-z_items->z_items")
        self.expect_rendered(compared, key="data-sync-summary-updates", text="~1 updates")
        self.expect_rendered(compared, key="data-sync-summary-deletes", text="−1 deletes")
        self.expect_rendered(filtered, key="data-sync-compare-table-z_items")
        self.expect_rendered(filtered, key="data-sync-diff-row-1")
        self.expect_rendered(
            filtered, text="DELETE", within="data-sync-rows-content",
        )
        self.assertIn(
            "checked", self.sync_checkbox_states(selected, "data-sync-diff-selected-1"),
        )
        self.expect_rendered(confirmed, key="data-sync-sql-preview")
        self.expect_rendered(
            confirmed, text="2 rows selected", within="data-sync-preview-actions",
        )
        self.assertTrue(any(
            statement.upper().startswith("DELETE")
            for statement in self.sync_texts(confirmed, "data-sync-sql-preview-content")
        ))
        self.expect_rendered(confirmed, text="SQLite Data Sync is read-only.",
                             within="data-sync-sql-preview")
        self.expect_disabled(confirmed, "data-sync-execute")
        self.assertFalse(visible(confirmed, key="data-sync-execute-confirm-dialog"))
        self.assertFalse(visible(confirmed, key="data-sync-execute-done"))
        self.expect_sync_files_unchanged(originals)
        with closing(sqlite3.connect(f"{target.as_uri()}?mode=ro", uri=True)) as db:
            self.assertEqual(
                db.execute("SELECT id, payload FROM z_items ORDER BY id").fetchall(),
                [(1, "a"), (2, "B-old"), (3, "c"), (6, "extra")],
            )

    def test_sqlite_sync_compare_filters_real_renamed_unicode_pair_without_writes(self):
        """Actual detached Compare list: full-result counters, Unicode search and opaque pair identity."""
        target = self.root / "sync-compare-filter-target.sqlite"
        with closing(sqlite3.connect(self.db)) as db:
            db.executescript("""
                CREATE TABLE "a_legacy_Σigma" (id INTEGER PRIMARY KEY, payload TEXT);
                INSERT INTO "a_legacy_Σigma" VALUES (1, 'same'), (2, 'inserted');
                CREATE TABLE b_updates (id INTEGER PRIMARY KEY, payload TEXT);
                INSERT INTO b_updates VALUES (1, 'source');
                CREATE TABLE c_deletes (id INTEGER PRIMARY KEY, payload TEXT);
                INSERT INTO c_deletes VALUES (1, 'same');
                CREATE TABLE d_unchanged (id INTEGER PRIMARY KEY, payload TEXT);
                INSERT INTO d_unchanged VALUES (1, 'same');
                CREATE TABLE e_drift (id INTEGER PRIMARY KEY, payload TEXT);
                INSERT INTO e_drift VALUES (1, 'text');
            """)
        with closing(sqlite3.connect(target)) as db:
            db.executescript("""
                CREATE TABLE a_MODERN (id INTEGER PRIMARY KEY, payload TEXT);
                INSERT INTO a_MODERN VALUES (1, 'same');
                CREATE TABLE b_updates (id INTEGER PRIMARY KEY, payload TEXT);
                INSERT INTO b_updates VALUES (1, 'before');
                CREATE TABLE c_deletes (id INTEGER PRIMARY KEY, payload TEXT);
                INSERT INTO c_deletes VALUES (1, 'same'), (2, 'target only');
                CREATE TABLE d_unchanged (id INTEGER PRIMARY KEY, payload TEXT);
                INSERT INTO d_unchanged VALUES (1, 'same');
                CREATE TABLE e_drift (id INTEGER PRIMARY KEY, payload INTEGER);
                INSERT INTO e_drift VALUES (1, 42);
            """)
        self.sync_wizard_profiles(target)
        originals = {path: path.read_bytes() for path in (self.db, target)}

        # The genuine catalog returns sorted tables; these are the initial
        # explicit anchor pair, plus exact-name matches in the same namespace.
        renamed = "a_legacy_Σigma"
        tables = [renamed, "b_updates", "c_deletes", "d_unchanged", "e_drift"]
        actions = [
            *self.sync_wizard_start(),
            tap(10.0, "data-sync-next"),
            tap(18.5, "native-sync-compare"),
        ]
        checkpoints = [25.5]
        for index, name in enumerate(["insert", "update", "delete", "unchanged", "incompatible", "all"]):
            at = 27.0 + 2.0 * index
            actions.append(tap(at, f"data-sync-table-filter-{name}"))
            checkpoints.append(at + 1.2)
        actions.extend([
            tap(39.5, "data-sync-table-search"),
            {"t": 40.2, "type": "ime", "commit": "  ΣIGMA → A_MODERN  "},
            tap(43.0, "data-sync-table-filter-update"),
        ])
        checkpoints.append(42.0)
        final = self.sync_wizard_replay(actions, until=44.5, checkpoints=checkpoints)
        frames = [
            json.loads((self.root / f"tree.{index}.json").read_bytes())
            for index in range(len(checkpoints))
        ]

        def shown(tree, expected):
            names = [name for name in tables if visible(tree, key=f"data-sync-compare-table-{name}")]
            self.assertEqual(names, expected)

        shown(frames[0], tables)
        self.expect_rendered(frames[0], key="data-sync-compare-table-a_legacy_Σigma")
        self.expect_rendered(frames[0], text="a_legacy_Σigma → a_MODERN")
        for key, value in [
            ("data-sync-summary-inserts", "+1 inserts"),
            ("data-sync-summary-updates", "~1 updates"),
            ("data-sync-summary-deletes", "−1 deletes"),
        ]:
            self.expect_rendered(frames[0], key=key, text=value)
        self.expect_rendered(frames[0], text="1 unchanged tables")
        self.expect_rendered(frames[0], text="1 incompatible")
        for frame, expected in zip(frames[1:7], [
            [renamed], ["b_updates"], ["c_deletes"], ["d_unchanged"], ["e_drift"], tables,
        ]):
            shown(frame, expected)
        shown(frames[7], [renamed])
        shown(final, [])
        self.expect_sync_files_unchanged(originals)

    def test_sqlite_objects_reports_unmapped_and_disabled_without_writes(self):
        target = self.root / "sync-mapping-verdict-target.sqlite"
        for path, values, one_side in [
            (self.db, "(1,'a'),(2,'B-new'),(3,'c'),(4,'d'),(5,'e')", "z_source_only"),
            (target, "(1,'a'),(2,'b'),(3,'c')", "z_target_only"),
        ]:
            with closing(sqlite3.connect(path)) as db:
                db.executescript(f"""
                    CREATE TABLE a_matched (id INTEGER PRIMARY KEY, value TEXT NOT NULL);
                    INSERT INTO a_matched VALUES {values};
                    CREATE TABLE b_disabled (id INTEGER PRIMARY KEY, value TEXT NOT NULL);
                    INSERT INTO b_disabled VALUES (1, '{one_side}');
                    CREATE TABLE c_incompatible (id INTEGER, value TEXT);
                    CREATE TABLE {one_side} (id INTEGER PRIMARY KEY, value TEXT);
                    INSERT INTO {one_side} VALUES (1, 'single-side sentinel');
                """)
        self.sync_wizard_profiles(target, read_only_target=True)
        originals = {path: path.read_bytes() for path in (self.db, target)}
        self.verify_mapping_objects("a_matched", "b_disabled", "z_source_only", "z_target_only")
        self.expect_sync_files_unchanged(originals)

    def test_saved_sync_profile_restores_exact_typed_source_scope_without_writes(self):
        """Real profile load (not history recovery) restores typed source
        filter and recordset, and retains a disabled table mapping."""
        target = self.root / "sync-profile-scope-target.sqlite"
        start = 9007199254740993
        source_rows = [(start - 1, "outside-low"), (start, "changed"),
                       (start + 1, "insert"), (start + 2, "outside-limit")]
        target_rows = [(start - 1, "old outside"), (start, "old"),
                       (start + 2, "old outside limit")]
        for path, rows, control in ((self.db, source_rows, "source control"),
                                    (target, target_rows, "target control")):
            with closing(sqlite3.connect(path)) as db:
                db.execute("CREATE TABLE a_records (id BIGINT NOT NULL PRIMARY KEY, note TEXT)")
                db.executemany("INSERT INTO a_records VALUES (?, ?)", rows)
                db.execute("CREATE TABLE z_control (id INTEGER PRIMARY KEY, note TEXT)")
                db.execute("INSERT INTO z_control VALUES (1, ?)", (control,))
                db.commit()
        self.sync_wizard_profiles(target)
        profile = self.root / "sync_profiles.json"
        profile.write_text(json.dumps([{
            "version": 1, "id": "4f860a18-b4e3-4a9c-8f8d-cc4c1ffef7a3", "name": "Exact range profile",
            "sourceConnectionId": "sync-src", "targetConnectionId": "sync-dst",
            "sourceDatabase": "main", "targetDatabase": "main",
            "sourceSchema": None, "targetSchema": None,
            "tables": [
                {"sourceTable": "a_records", "targetTable": "a_records", "enabled": True,
                 "sourceFilter": {"logic": "and", "filters": [
                     {"column": "id", "operator": "gt", "value": start - 1}],
                     "recordset": {"orderBy": "id", "start": {"value": start, "inclusive": True}, "limit": 2}}},
                {"sourceTable": "z_control", "targetTable": "z_control", "enabled": False},
            ],
            "options": {"insert": True, "update": True, "delete": False,
                        "matchingStrategy": "primaryKey", "batchSize": 1000, "largeValueMode": "full"},
            "createdAt": "2026-11-29T08:00:00Z", "updatedAt": "2026-11-29T09:00:00Z",
        }]), encoding="utf-8")
        originals = {path: path.read_bytes() for path in (self.db, target)}
        stored_profile = profile.read_bytes()
        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
            selected = db.execute("SELECT id,note FROM a_records WHERE id>? AND id>=? ORDER BY id LIMIT 2",
                                  (start - 1, start)).fetchall()
        self.assertEqual(selected, [(start, "changed"), (start + 1, "insert")])
        actual_target = dict(target_rows)
        self.assertEqual(sum(key not in actual_target for key, _ in selected), 1)
        self.assertEqual(sum(key in actual_target and actual_target[key] != note for key, note in selected), 1)
        row = "data-sync-mapping-row-a_records->a_records"
        actions = [
            *open_tool_steps(.5, .9, "data-sync"),
            tap(2.0, "data-sync-profile-select-trigger"), tap(2.5, "option0"),
            tap(3.5, "data-sync-profile-load"),
            tap(9.0, "data-sync-next"), tap(10.5, "data-sync-next"),
            tap(15.0, f"{row}-data-sync-recordset"),
        ]
        review = self.replay(actions, until=20.0, fps=15, timeout=240, size="1440x900",
                             desktop=desktop_backdrop(self.root), window="data-sync-singleton", theme="light",
                             checkpoints=(8.4, 14.4))
        loaded, objects = [json.loads((self.root / f"tree.{i}.json").read_bytes()) for i in range(2)]
        self.expect_rendered(loaded, key="data-sync-profile-status", text="Sync profile loaded; inspect will refresh the mapping")
        self.expect_rendered(loaded, text="Exact range profile", within="data-sync-profile-select-trigger")
        self.expect_rendered(objects, key=f"{row}-status", text="Matched")
        self.expect_rendered(objects, key="data-sync-mapping-row-z_control->z_control-status", text="Disabled")
        self.expect_rendered(review, key="data-sync-table-scope-a_records")
        self.expect_rendered(review, text=str(start), within="data-sync-recordset-start")
        self.expect_rendered(review, text="2", within="data-sync-recordset-limit")
        self.expect_rendered(review, text=str(start - 1), within="data-transfer-source-filter-row-0-value")
        self.assertFalse(visible(review, key="data-sync-compare-table-a_records"))
        self.expect_sync_files_unchanged(originals)
        self.assertEqual(profile.read_bytes(), stored_profile)

        compared = self.replay([
            *actions, tap(21.0, f"{row}-data-sync-recordset"), tap(23.0, "native-sync-compare"),
        ], until=30.0, fps=15, timeout=240, size="1440x900",
            desktop=desktop_backdrop(self.root), window="data-sync-singleton", theme="light")
        self.expect_rendered(compared, key="data-sync-compare-table-a_records")
        self.assertFalse(visible(compared, key="data-sync-compare-table-z_control"))
        self.expect_rendered(compared, key="data-sync-summary-inserts", text="+1 inserts")
        self.expect_rendered(compared, key="data-sync-summary-updates", text="~1 updates")
        self.expect_sync_files_unchanged(originals)
        self.assertEqual(profile.read_bytes(), stored_profile)
        with closing(sqlite3.connect(f"{target.as_uri()}?mode=ro", uri=True)) as db:
            self.assertEqual(db.execute("SELECT id,note FROM a_records ORDER BY id").fetchall(), target_rows)
            self.assertEqual(db.execute("SELECT * FROM z_control").fetchall(), [(1, "target control")])

    def test_manual_composite_recordset_edits_choose_only_exact_bigint_rows(self):
        """Real detached Sync tuple inputs, Enter commits and reviewed exact scope."""
        target = self.root / "manual-sync-tuple-target.sqlite"
        start = 9007199254740993
        source_rows = [
            ("A", start - 1, "source outside lower"),
            ("A", start, "desired update"),
            ("A", start + 1, "desired insert"),
            ("A", start + 2, "source outside limit"),
            ("B", start, "source outside region"),
            ("a", start, "source outside case"),
        ]
        target_rows = [
            ("A", start - 1, "target outside lower"),
            ("A", start, "old selected row"),
            ("A", start + 2, "target outside limit"),
            ("B", start, "target outside region"),
            ("a", start, "target outside case"),
        ]
        for path, rows, control in ((self.db, source_rows, "source control"),
                                    (target, target_rows, "target control")):
            with closing(sqlite3.connect(path)) as db:
                db.executescript("""
                    CREATE TABLE a_records (region TEXT NOT NULL, id BIGINT NOT NULL,
                        note TEXT, PRIMARY KEY(region,id)) WITHOUT ROWID;
                    CREATE TABLE z_control (id INTEGER PRIMARY KEY, note TEXT);
                """)
                db.executemany("INSERT INTO a_records VALUES (?, ?, ?)", rows)
                db.execute("INSERT INTO z_control VALUES (1, ?)", (control,))
                db.commit()
        self.sync_wizard_profiles(target)
        originals = {path: path.read_bytes() for path in (self.db, target)}

        def independent_rows(path):
            with closing(sqlite3.connect(f"{path.as_uri()}?mode=ro", uri=True)) as db:
                return db.execute("SELECT region,id,note FROM a_records ORDER BY region,id").fetchall()

        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
            selected = db.execute("SELECT region,id,note FROM a_records WHERE (region,id)>=(?,?) "
                                  "ORDER BY region,id LIMIT 2", ("A", start)).fetchall()
        self.assertEqual(selected, [("A", start, "desired update"), ("A", start + 1, "desired insert")])
        self.assertEqual(independent_rows(self.db), source_rows)
        self.assertEqual(independent_rows(target), target_rows)

        row = "data-sync-mapping-row-a_records->a_records"
        actions = [
            *self.sync_wizard_start(), tap(10.0, "data-sync-next"),
            tap(14.8, "data-sync-mapping-row-z_control->z_control-include"),
            tap(16.5, f"{row}-data-sync-recordset"),
            tap(18.5, "data-sync-recordset-toggle"),
            {"t": 19.5, "type": "wheel", "key": "data-sync-mapping-panel-list-scroll-area", "dy": -130},
            tap(21.0, "data-sync-recordset-start-0"),
            {"t": 21.3, "type": "paste", "text": "A"},
            {"t": 21.9, "type": "key", "name": "Enter"},
            tap(23.0, "data-sync-recordset-start-1"),
            {"t": 23.3, "type": "paste", "text": str(start)},
            {"t": 24.0, "type": "key", "name": "Enter"},
            {"t": 25.0, "type": "wheel", "key": "data-sync-mapping-panel-list-scroll-area", "dy": -180},
            tap(26.5, "data-sync-recordset-limit"),
            {"t": 26.8, "type": "paste", "text": "2"},
            {"t": 27.5, "type": "key", "name": "Enter"},
            {"t": 29.0, "type": "wheel", "key": "data-sync-mapping-panel-list-scroll-area", "dy": 900},
            tap(31.0, f"{row}-data-sync-recordset"),
            tap(33.0, "native-sync-compare"),
            tap(42.0, "data-sync-compare-table-a_records"),
        ]
        compared = self.replay(actions, until=48.0, fps=15, timeout=300, size="1440x900",
                               desktop=desktop_backdrop(self.root), window="data-sync-singleton",
                               theme="light", checkpoints=(15.9, 19.1, 24.6, 28.2),
                               snap=self.artifacts / "manual-sync-composite-reviewed.png" if self.artifacts else None)
        objects, enabled, typed, limited = [
            json.loads((self.root / f"tree.{i}.json").read_bytes()) for i in range(4)
        ]
        self.expect_rendered(objects, key=f"{row}-status", text="Matched")
        self.expect_rendered(objects, key="data-sync-mapping-row-z_control->z_control-status", text="Disabled")
        self.expect_rendered(enabled, key="data-sync-recordset-tuple-order", text="region → id")
        self.expect_rendered(typed, text="A", within="data-sync-recordset-start-0")
        self.expect_rendered(typed, text=str(start), within="data-sync-recordset-start-1")
        self.expect_rendered(limited, text="2", within="data-sync-recordset-limit")
        self.assertFalse(visible(limited, key="data-sync-recordset-limit-error"))
        self.expect_rendered(compared, key="data-sync-compare-table-a_records")
        self.assertFalse(visible(compared, key="data-sync-compare-table-z_control"))
        self.expect_rendered(compared, key="data-sync-summary-inserts", text="+1 inserts")
        self.expect_rendered(compared, key="data-sync-summary-updates", text="~1 updates")
        for op, row_id in (("UPDATE", start), ("INSERT", start + 1)):
            matching = [node for node in compared["elements"]
                        if (node.get("key") or "").startswith("data-sync-diff-row-")
                        and not node.get("exiting")
                        and op in self.sync_texts(compared, node["key"])
                        and f"A, {row_id}" in self.sync_texts(compared, node["key"])]
            self.assertEqual(len(matching), 1, (op, row_id))
        self.expect_sync_files_unchanged(originals)
        self.assertEqual(independent_rows(self.db), source_rows)
        self.assertEqual(independent_rows(target), target_rows)
        with closing(sqlite3.connect(f"{target.as_uri()}?mode=ro", uri=True)) as db:
            self.assertEqual(db.execute("SELECT * FROM z_control").fetchall(), [(1, "target control")])
        print("Independent SQL selected exactly two original BIGINT keys; source/target bytes and control unchanged.",
              flush=True)
