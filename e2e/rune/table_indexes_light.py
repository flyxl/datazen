#!/usr/bin/env python3
"""Real ordinary Navigator Indexes tab over a disposable SQLite fixture."""
import argparse
from contextlib import closing
from hashlib import file_digest
import json
import os
from pathlib import Path
import sqlite3
import unittest

import run
from offline import key
from scenarios import fixture, tap, visible

THEME = os.environ.get("DATAZEN_NATIVE_THEME", "light")


class ConnectedIndexesLight(run.NativeJourneys):
    def test_escape_closes_index_dialogs_and_returns_focus(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(json.dumps({
            "ui": {"language": "en", "themeMode": THEME}, "safeMode": False,
        }))
        name = "idx_customers_name"
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("CREATE INDEX idx_customers_name ON customers(customer_name)")
        route = [tap(.65, "conn-open-e2e-sqlite"), tap(3.25, "tree-table-customers"),
                 tap(5.15, "view-indexes")]
        for opener, dialog in (("idx-new-index", "idx-create-dialog"),
                               (f"idx-delete-index-{name}", "idx-delete-dialog")):
            with self.subTest(dialog=dialog):
                actions = [*route, tap(6.5, opener), key(7.5, "Escape")]
                closed = self.replay(actions, until=8.2, size="960x640", theme=THEME,
                                     checkpoints=(7.2,))
                opened = json.loads((self.root / "tree.0.json").read_text())
                left, top, width, height = self._settled_rect(opened, dialog)
                self.assertAlmostEqual(left + width / 2, 480, delta=1)
                self.assertAlmostEqual(top + height / 2, 320, delta=1)
                self.assertLessEqual(width, 480)
                self.assertFalse(visible(closed, key=dialog))
                self.assertTrue(any(
                    node.get("key") == opener and node.get("focused") and not node.get("exiting")
                    for node in closed["elements"]
                ), f"Escape did not restore focus to {opener}")
                self._expect_index(name)

        create = [*route, tap(6.5, "idx-new-index"), tap(7.2, "idx-name-input"),
                  key(7.7, "Tab"), key(8.2, "Enter")]
        preview = self.replay(create, until=8.9, size="960x640", theme=THEME)
        self.expect_rendered(preview, key="idx-sql-text")
        self.assertTrue(any(
            node.get("key") == "idx-col-toggle-id" and node.get("focused")
            for node in preview["elements"]
        ))

        cancelled = self.replay([*route, tap(6.5, f"idx-delete-index-{name}"), key(7.5, "Enter")],
                                until=8.2, size="960x640", theme=THEME, checkpoints=(7.2,))
        opened = json.loads((self.root / "tree.0.json").read_text())
        self.assertTrue(any(
            node.get("key") == "idx-delete-cancel" and node.get("focused")
            for node in opened["elements"]
        ))
        self.assertFalse(visible(cancelled, key="idx-delete-dialog"))
        self._expect_index(name)

    def test_create_index_method_list_returns_focus_to_trigger(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(json.dumps({"ui": {"language": "en", "themeMode": THEME}}))
        trigger = "idx-method-trigger"
        route = [tap(.65, "conn-open-e2e-sqlite"), tap(3.25, "tree-table-customers"),
                 tap(5.15, "view-indexes"), tap(6.5, "idx-new-index")]
        tree = self.replay([*route, tap(7.25, trigger), key(8.25, "Escape")],
                           until=8.9, theme=THEME, size="960x640", checkpoints=(7.9,))
        opened = json.loads((self.root / "tree.0.json").read_text())
        self.expect_rendered(opened, key="option0")
        self.expect_rendered(tree, key="idx-create-dialog")
        self.assertFalse(visible(tree, key="option0"))
        self.assertTrue(any(
            node.get("key") == trigger and node.get("focused")
            for node in tree["elements"]
        ))

    def test_duplicate_index_retry_reloads_and_reopens_a_fresh_draft(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(json.dumps({"ui": {"language": "en", "themeMode": THEME}}))
        name = "idx_customers_customer_name"
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("CREATE INDEX idx_customers_customer_name ON customers(customer_name)")
        route = [tap(.65, "conn-open-e2e-sqlite"), tap(3.25, "tree-table-customers"),
                 tap(5.15, "view-indexes")]
        actions = [*route, tap(6.5, "idx-new-index"), tap(7.4, "idx-col-toggle-customer_name"),
                   tap(8.35, "idx-create-submit"), tap(10.5, "idx-retry"),
                   tap(12.4, "idx-col-toggle-id"), tap(13.4, "idx-create-submit")]
        done = self.replay(actions, until=15.5, size="960x640", theme=THEME,
                           checkpoints=(10.0, 12.0))
        error = json.loads((self.root / "tree.0.json").read_text())
        self.expect_rendered(error, key="idx-error")
        self.assertFalse(visible(error, key="idx-create-dialog"))
        _, y, _, height = self._settled_rect(error, "idx-error")
        _, message_y, _, _ = self._settled_rect(error, "idx-error-text")
        _, retry_y, _, retry_height = self._settled_rect(error, "idx-retry")
        self.assertGreater(height, 200)
        self.assertAlmostEqual((message_y + retry_y + retry_height) / 2, y + height / 2, delta=2)
        fresh = json.loads((self.root / "tree.1.json").read_text())
        self.expect_rendered(fresh, key="idx-create-dialog")
        self.assertFalse(visible(fresh, key="idx-sql-text"))
        self.assertFalse(visible(done, key="idx-create-dialog"))
        self._expect_index(name)
        self._expect_index("idx_customers_id")

    def test_delete_retry_does_not_reopen_confirmation_for_a_removed_index(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(json.dumps({"ui": {"language": "en", "themeMode": THEME}, "safeMode": False}))
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("CREATE INDEX idx_customers_name ON customers(customer_name)")
            db.execute("CREATE INDEX idx_customers_id ON customers(id)")

        def remove_target():
            with closing(sqlite3.connect(self.db)) as db, db:
                db.execute("DROP INDEX idx_customers_name")

        actions = [
            tap(.65, "conn-open-e2e-sqlite"), tap(3.25, "tree-table-customers"),
            tap(5.15, "view-indexes"), tap(6.5, "idx-delete-index-idx_customers_name"),
            {"t": 7.2, "type": "mark", "name": "remove-target"},
            tap(8.0, "idx-delete-confirm"), tap(10.2, "idx-retry"),
        ]
        tree = self.replay(actions, until=12.2, size="960x640", theme=THEME,
                           marker_callbacks={"remove-target": remove_target},
                           checkpoints=(9.5,))
        failure = json.loads((self.root / "tree.0.json").read_text())
        self.expect_rendered(failure, key="idx-error")
        self.assertFalse(visible(tree, key="idx-delete-dialog"))
        self.assertFalse(visible(tree, key="idx-delete-index-idx_customers_name"))
        self.expect_rendered(tree, key="idx-delete-index-idx_customers_id")
        self._expect_index("idx_customers_id")

    def test_live_index_create_cancel_delete_and_confirm(self):
        fixture(self.store, self.db)
        settings = self.root / "settings.json"
        document = {"ui": {"language": "en", "themeMode": THEME}, "safeMode": True}
        settings.write_text(json.dumps(document))
        name = "idx_customers_customer_name_id"
        route = [tap(.65, "conn-open-e2e-sqlite"), tap(3.25, "tree-table-customers"),
                 tap(5.15, "view-indexes")]
        created = self.replay([*route, tap(6.5, "idx-new-index"),
                               tap(7.4, "idx-col-toggle-customer_name"),
                               tap(8.3, "idx-col-toggle-id"), tap(9.4, "idx-create-submit")],
                              until=12.3, size="960x640", theme=THEME)
        self.expect_rendered(created, text=name, within="connected-index-name-0")
        self.assertFalse(visible(created, key=f"idx-delete-index-{name}"))
        self.assertFalse(visible(created, key="connected-index-header-actions"),
                         "safe mode removes only the destructive action column")
        with closing(sqlite3.connect(self.db)) as oracle:
            self.assertEqual([row[2] for row in oracle.execute(f"PRAGMA index_info({name})")],
                             ["customer_name", "id"])

        document["safeMode"] = False
        settings.write_text(json.dumps(document))
        drop = f"idx-delete-index-{name}"
        cancelled = [*route, tap(6.5, drop), tap(7.5, "idx-delete-cancel")]
        finished = self.replay([*cancelled,
                                {"t": 8.2, "type": "mark", "name": "cancelled", "key": drop},
                                tap(9.3, drop), tap(10.4, "idx-delete-confirm")],
                               until=13.2, size="960x640", theme=THEME,
                               marker_callbacks={"cancelled": lambda: self._expect_index(name)})
        self.expect_rendered(finished, key="indexes-empty")
        with closing(sqlite3.connect(self.db)) as oracle:
            self.assertEqual(oracle.execute(f"PRAGMA index_info({name})").fetchall(), [])
            self.assertEqual(oracle.execute("SELECT COUNT(*) FROM customers").fetchone(), (2,))

    def test_edit_index_structure_navigation_reuses_real_selected_table(self):
        fixture(self.store, self.db)
        profiles = json.loads(self.store.read_text())
        settings = self.root / "settings.json"
        settings.write_text(json.dumps({
            "ui": {"language": "en", "themeMode": THEME}, "safeMode": False,
        }))
        with closing(sqlite3.connect(self.db)) as seed:
            seed.executescript("""
                CREATE TABLE nav_populated (id INTEGER PRIMARY KEY, owned_marker TEXT);
                CREATE INDEX nav_owned_idx ON nav_populated(owned_marker);
                CREATE TABLE nav_empty (id INTEGER PRIMARY KEY, empty_marker TEXT);
            """)
            seed.commit()
            self.assertEqual(seed.execute("PRAGMA journal_mode=WAL").fetchone()[0], "wal")
        for read_only in (False, True):
            profiles["connections"][0]["readOnly"] = read_only
            self.store.write_text(json.dumps(profiles))
            before = {path: path.read_bytes() for path in (self.db, self.store, settings)}
            for table, opener, marker in (
                ("nav_populated", "idx-edit-in-structure", "owned_marker"),
                ("nav_empty", "idx-edit-in-structure-empty", "empty_marker"),
            ):
                with self.subTest(table=table, read_only=read_only):
                    route = [tap(.65, "conn-open-e2e-sqlite"),
                             tap(3.25, f"tree-table-{table}"), tap(5.15, "view-indexes")]
                    tree = self.replay(route, until=6.4, size="960x640", theme=THEME)
                    self.assertEqual(visible(tree, key=opener), not read_only)
                    if read_only:
                        self.assertFalse(visible(tree, key="idx-new-index"))
                        self.assertFalse(visible(tree, key="idx-create-first"))
                    else:
                        switched = self.replay([*route, tap(6.5, opener)], until=8.5,
                                               size="960x640", theme=THEME)
                        self.expect_rendered(switched, text=marker, within="connected-column-name-1")
                        self.assertFalse(visible(switched, key="idx-create-dialog"))
                        self.assertFalse(visible(switched, key="idx-delete-dialog"))
                        self.expect_rendered(switched, key="view-columns-active-indicator")
                        self.assertFalse(visible(switched, key="view-indexes-active-indicator"))
                    for path, content in before.items():
                        self.assertEqual(path.read_bytes(), content)

    def test_first_index_create_uses_real_owner_and_cancel_restores_focus(self):
        fixture(self.store, self.db)
        settings = self.root / "settings.json"
        settings.write_text(json.dumps({
            "ui": {"language": "en", "themeMode": THEME}, "safeMode": False,
        }))
        with closing(sqlite3.connect(self.db)) as seed:
            seed.execute("CREATE TABLE first_index_owner(id INTEGER PRIMARY KEY, marker TEXT)")
            seed.commit()
            self.assertEqual(seed.execute("PRAGMA journal_mode=WAL").fetchone()[0], "wal")
        route = [tap(.65, "conn-open-e2e-sqlite"), tap(3.25, "tree-table-first_index_owner"),
                 tap(5.15, "view-indexes")]
        before = {path: path.read_bytes() for path in (self.db, self.store, settings)}
        initial = self.replay(route, until=6.4, size="960x640", theme=THEME)
        self.expect_rendered(initial, key="indexes-empty")
        self.expect_rendered(initial, key="idx-create-first")
        cancelled = self.replay([*route, tap(6.5, "idx-create-first"),
                                 tap(7.2, "idx-col-toggle-marker"), key(8.25, "Escape")],
                                until=9.0, size="960x640", theme=THEME, checkpoints=(7.8,))
        opened = json.loads((self.root / "tree.0.json").read_text())
        self.expect_rendered(opened, key="idx-create-dialog")
        self.expect_rendered(opened, key="idx-name-input")
        self.assertTrue(any(
            node.get("key") == "idx-sql-text" and "idx_first_index_owner_marker" in node.get("text", "")
            and not node.get("exiting") for node in opened["elements"]
        ))
        self.assertFalse(visible(cancelled, key="idx-create-dialog"))
        self.assertTrue(any(
            node.get("key") == "idx-create-first" and node.get("focused")
            and not node.get("exiting") for node in cancelled["elements"]
        ))
        for path, content in before.items():
            self.assertEqual(path.read_bytes(), content)
        created = self.replay([*route, tap(6.5, "idx-create-first"),
                               tap(7.2, "idx-col-toggle-marker"), tap(8.5, "idx-create-submit")],
                              until=10.5, size="960x640", theme=THEME)
        name = "idx_first_index_owner_marker"
        self.expect_rendered(created, text=name, within="connected-index-name-0")
        self.assertFalse(visible(created, key="indexes-empty"))
        self.assertFalse(visible(created, key="idx-create-dialog"))
        with closing(sqlite3.connect(self.db)) as oracle:
            self.assertEqual(oracle.execute(
                "SELECT tbl_name FROM sqlite_schema WHERE type='index' AND name=?", (name,),
            ).fetchall(), [("first_index_owner",)])
            self.assertEqual(oracle.execute(
                f"PRAGMA index_info({name})",
            ).fetchall(), [(0, 1, "marker")])
        self.assertEqual(self.store.read_bytes(), before[self.store])
        self.assertEqual(settings.read_bytes(), before[settings])

    def _expect_index(self, name):
        with closing(sqlite3.connect(self.db)) as oracle:
            self.assertEqual(oracle.execute(
                "SELECT name FROM sqlite_schema WHERE type='index' AND name=?", (name,)
            ).fetchall(), [(name,)])

    def test_ordinary_indexes_show_only_delivered_metadata_and_true_empty(self):
        fixture(self.store, self.db)
        profiles = json.loads(self.store.read_text())
        settings = self.root / "settings.json"
        settings.write_text(json.dumps({
            "ui": {"language": "en", "themeMode": THEME}, "safeMode": False,
        }))
        with closing(sqlite3.connect(self.db)) as seed:
            seed.executescript("""
                CREATE TABLE typed_indexes (tenant TEXT, code INTEGER, marker TEXT,
                    PRIMARY KEY (code, tenant));
                CREATE UNIQUE INDEX unique_pair_idx ON typed_indexes (tenant, code);
                CREATE INDEX plain_marker_idx ON typed_indexes (marker);
                CREATE TABLE no_named_indexes (id INTEGER PRIMARY KEY, marker TEXT);
                CREATE TABLE many_indexes (item TEXT);
                INSERT INTO typed_indexes VALUES ('owned', 7, 'source');
                INSERT INTO no_named_indexes VALUES (7, 'not an index');
            """)
            for i in range(24):
                seed.execute(f"CREATE INDEX bulk_index_{i:02d} ON many_indexes(item)")
            seed.commit()
            self.assertEqual(seed.execute("PRAGMA journal_mode=WAL").fetchone()[0], "wal")
            expected = []
            for _, name, unique, origin, _ in seed.execute("PRAGMA index_list(typed_indexes)"):
                columns = ", ".join(row[2] for row in seed.execute(f'PRAGMA index_info("{name}")'))
                expected.append((name, columns, "YES" if unique else "NO", origin))
            expected.sort()
            self.assertEqual({(cols, unique, origin) for _, cols, unique, origin in expected},
                             {("tenant, code", "YES", "c"), ("marker", "NO", "c"),
                              ("code, tenant", "YES", "pk")})
            self.assertEqual(seed.execute("PRAGMA index_list(no_named_indexes)").fetchall(), [])
        for width, height in ((960, 640), (1440, 900)):
            for read_only in (False, True):
                with self.subTest(width=width, read_only=read_only):
                    profiles["connections"][0]["readOnly"] = read_only
                    self.store.write_text(json.dumps(profiles))
                    protected = {path: path.read_bytes() for path in (self.db, self.store, settings)}
                    start, tab = tap(.65, "conn-open-e2e-sqlite"), tap(5.15, "view-indexes")
                    route = lambda name: [start, tap(3.25, f"tree-table-{name}"), tab]
                    size = f"{width}x{height}"
                    list_shot = (
                        run.ARTIFACTS / f"indexes-{width}x{height}-list.png"
                        if run.ARTIFACTS and not read_only
                        else None
                    )
                    tree = self.replay(route("typed_indexes"), until=7.5, size=size, snap=list_shot)
                    self.assertFalse(visible(tree, key="indexes-empty"))
                    self.assertFalse(visible(tree, key="indexes-structure-notice"))
                    for idx, (name, columns, unique, origin) in enumerate(expected):
                        fields = ("name", "columns", "type", "unique", "primary")
                        values = (name, columns, "btree", unique, "YES" if origin == "pk" else "NO")
                        for field, value in zip(fields, values):
                            self.expect_rendered(tree, text=value, within=f"connected-index-{field}-{idx}")
                            head = self._settled_rect(tree, f"connected-index-header-{field}")
                            cell = self._settled_rect(tree, f"connected-index-{field}-{idx}")
                            self.assertAlmostEqual(head[0], cell[0], delta=.5)
                            self.assertAlmostEqual(head[2], cell[2], delta=.5)
                            self.assertLessEqual(cell[0] + cell[2], width + .5)
                    self.assertFalse(visible(tree, key="index-row-3"))
                    self.assertEqual(visible(tree, key="idx-new-index"), not read_only)
                    self.assertEqual(visible(tree, key="connected-index-header-actions"), not read_only)
                    if not read_only:
                        # Real labels must be painted in the owning table's visible text role,
                        # not merely exposed in the semantic tree with white-on-white ink.
                        def ink_of(snapshot, key, text):
                            matches = [node["color"] for node in snapshot["elements"]
                                       if key in node.get("path", "").split("/")
                                       and node.get("text") == text and not node.get("exiting")]
                            self.assertEqual(len(matches), 1, key)
                            return matches[0]
                        ink = ink_of(tree, "connected-index-name-0", expected[0][0])
                        self.assertEqual(ink_of(tree, "idx-edit-in-structure", "Edit in Table Structure"), ink)
                        self.assertEqual(ink_of(tree, "idx-new-index", "New Index"), ink)
                        self.expect_rendered(tree, text="Actions", within="connected-index-header-actions")
                        action_head = self._settled_rect(tree, "connected-index-header-actions")
                        primary_head = self._settled_rect(tree, "connected-index-header-primary")
                        self.assertAlmostEqual(action_head[0], primary_head[0] + primary_head[2], delta=.5)
                        self.assertLessEqual(action_head[0] + action_head[2], width + .5)
                        for name, _, _, origin in expected:
                            delete_key = f"idx-delete-index-{name}"
                            if origin == "pk":
                                self.assertFalse(visible(tree, key=delete_key))
                            else:
                                delete = self._settled_rect(tree, delete_key)
                                self.assertEqual(ink_of(tree, delete_key, "Delete"), ink)
                                self.assertGreaterEqual(delete[0] + .5, action_head[0])
                                self.assertLessEqual(delete[0] + delete[2], action_head[0] + action_head[2] + .5)
                    empty_shot = (
                        run.ARTIFACTS / f"indexes-{width}x{height}-empty.png"
                        if run.ARTIFACTS and not read_only
                        else None
                    )
                    empty = self.replay(route("no_named_indexes"), until=7.5, size=size, snap=empty_shot)
                    self.expect_rendered(empty, key="indexes-empty")
                    if not read_only:
                        self.assertEqual(ink_of(empty, "idx-edit-in-structure-empty", "Edit in Table Structure"), ink)
                        self.assertEqual(ink_of(empty, "idx-create-first", "Create First Index"), ink)
                    self.assertFalse(visible(empty, key="indexes-structure-notice"))
                    self.assertFalse(visible(empty, key="index-row-0"))
                    if width == 960 and read_only:
                        wheel = {"t": 7.7, "type": "wheel", "key": "connected-indexes-scroll", "dy": -1500}
                        end = self.replay([*route("many_indexes"), wheel], until=9.4, size=size)
                        bounds = self._settled_rect(end, "connected-indexes-scroll")
                        last = self._settled_rect(end, "connected-index-name-23")
                        self.expect_rendered(end, text="bulk_index_23", within="connected-index-name-23")
                        self.assertGreaterEqual(last[1] + .5, bounds[1])
                        self.assertLessEqual(last[1] + last[3], bounds[1] + bounds[3] + .5)
                    for path, before in protected.items():
                        self.assertEqual(path.read_bytes(), before)


if __name__ == "__main__":
    cli = argparse.ArgumentParser()
    cli.add_argument("--binary", required=True, type=Path)
    cli.add_argument("--sha256", required=True)
    cli.add_argument("--artifacts", required=True, type=Path)
    args = cli.parse_args()
    run.BINARY = args.binary.resolve(strict=True)
    with run.BINARY.open("rb") as stream:
        if file_digest(stream, "sha256").hexdigest() != args.sha256:
            cli.error("binary SHA-256 mismatch")
    run.ARTIFACTS = args.artifacts.resolve()
    run.ARTIFACTS.mkdir()
    names = [
        "test_escape_closes_index_dialogs_and_returns_focus",
        "test_create_index_method_list_returns_focus_to_trigger",
        "test_duplicate_index_retry_reloads_and_reopens_a_fresh_draft",
        "test_delete_retry_does_not_reopen_confirmation_for_a_removed_index",
        "test_live_index_create_cancel_delete_and_confirm",
        "test_edit_index_structure_navigation_reuses_real_selected_table",
        "test_first_index_create_uses_real_owner_and_cancel_restores_focus",
        "test_ordinary_indexes_show_only_delivered_metadata_and_true_empty",
    ]
    suite = unittest.TestSuite(ConnectedIndexesLight(name) for name in names)
    raise SystemExit(not unittest.TextTestRunner(verbosity=2).run(suite).wasSuccessful())
