#!/usr/bin/env python3
"""Standalone ordinary Navigator SQLite Columns replay; no provider doubles."""
import argparse
from contextlib import closing
from hashlib import file_digest
import json
import os
from pathlib import Path
import sqlite3
import unittest
import uuid

import run
from scenarios import fixture, tap, visible
from tcp_sql import DisposableSql

THEME = os.environ.get("DATAZEN_NATIVE_THEME", "light")


class ConnectedColumnsLight(run.NativeJourneys):
    def test_connected_composite_pk_preserves_layout_and_edit_capability(self):
        fixture(self.store, self.db)
        profiles = json.loads(self.store.read_text())
        (self.root / "settings.json").write_text(json.dumps({
            "ui": {"language": "en", "themeMode": THEME},
        }))
        with closing(sqlite3.connect(self.db)) as seed:
            seed.executescript("""
                CREATE TABLE bound_columns_fixture (
                    tenant TEXT NOT NULL,
                    unique_name TEXT UNIQUE,
                    object_code INTEGER DEFAULT 17,
                    note TEXT DEFAULT 'draft default',
                    PRIMARY KEY (object_code, tenant)
                );
                CREATE TABLE bound_columns_decoy (decoy_only INTEGER PRIMARY KEY);
                INSERT INTO bound_columns_fixture VALUES ('a', 'unique', 7, NULL);
            """)
            # The writable driver connects in WAL mode. Adopt it before the
            # byte baseline instead of counting journal-mode negotiation as a write.
            self.assertEqual(seed.execute("PRAGMA journal_mode=WAL").fetchone()[0], "wal")
            metadata = seed.execute("PRAGMA table_info(bound_columns_fixture)").fetchall()
            self.assertEqual([(r[1], r[5]) for r in metadata],
                             [("tenant", 2), ("unique_name", 0), ("object_code", 1), ("note", 0)])
        entry = [tap(.65, "conn-open-e2e-sqlite"), tap(3.25, "tree-table-bound_columns_fixture"),
                 tap(5.15, "view-columns")]
        for width, height in ((960, 640), (1440, 900)):
            for read_only in (False, True):
                with self.subTest(width=width, read_only=read_only):
                    profiles["connections"][0]["readOnly"] = read_only
                    self.store.write_text(json.dumps(profiles))
                    before = {p: p.read_bytes() for p in (self.db, self.store, self.root / "settings.json")}
                    select = [
                        *entry, tap(6.1, "column-row-1"),
                        {"t": 6.4, "type": "key", "name": "Tab"},
                        {"t": 6.8, "type": "key", "name": "Enter"},
                    ]
                    steps = select if read_only else [
                        *select, tap(7.2, "draft-name-input"),
                        {"t": 7.3, "type": "key", "name": "a", "cmd": True},
                        {"t": 7.4, "type": "paste", "text": "draft_only"},
                        tap(7.8, "draft-add"), tap(9.4, "draft-cancel"),
                    ]
                    snapshot = (run.ARTIFACTS / f"columns-{width}x{height}-{read_only}.png"
                                if run.ARTIFACTS else None)
                    tree = self.replay(steps, until=7.5 if read_only else 10.5, size=f"{width}x{height}", snap=snapshot,
                                       checkpoints=(6.6,) if read_only else (6.6, 8.9))
                    before_enter = json.loads((self.root / "tree.0.json").read_text())
                    self.expect_rendered(before_enter, key="connected-column-selected-1")
                    self.assertFalse(visible(before_enter, key="connected-column-selected-2"))
                    if not read_only:
                        preview = json.loads((self.root / "tree.1.json").read_text())
                        self.expect_rendered(preview, key="draft-row-0")
                        self.expect_rendered(preview, key="draft-sql")
                        self.assertFalse(visible(tree, key="draft-row-0"))
                        self.assertFalse(visible(tree, key="draft-sql"))
                    self.expect_rendered(tree, key="connected-column-selected-2")
                    self.assertFalse(visible(tree, key="connected-column-selected-0"))
                    self.assertFalse(visible(tree, key="columns-structure-notice"))
                    self.assertFalse(visible(tree, text="decoy_only", within="columns-list"))
                    for control in ("column-drafts", "draft-add", "draft-retype"):
                        self.assertEqual(visible(tree, key=control), not read_only)
                    headings = [self._settled_rect(tree, "connected-column-header-" + field)
                               for field in ("name", "type", "nullable", "default", "primary-key", "comment")]
                    self.assertEqual([r[0] for r in headings], sorted(r[0] for r in headings))
                    self.assertLessEqual(headings[-1][0] + headings[-1][2], width)
                    for index, (name, sql_type, nullability, pk) in enumerate((
                        ("tenant", "TEXT", "NO", True), ("unique_name", "TEXT", "YES", False),
                        ("object_code", "INTEGER", "YES", True), ("note", "TEXT", "YES", False),
                    )):
                        self.expect_rendered(tree, text=name, within=f"connected-column-name-{index}")
                        self.expect_rendered(tree, text=sql_type, within=f"connected-column-type-{index}")
                        self.expect_rendered(tree, text=nullability, within=f"connected-column-nullable-{index}")
                        self.assertEqual(visible(tree, key=f"connected-column-pk-badge-{index}"), pk)
                        previous = None
                        for field, header in zip(("name", "type", "nullable", "default", "primary-key", "comment"), headings):
                            cell = self._settled_rect(tree, f"connected-column-{field}-{index}")
                            self.assertAlmostEqual(cell[0], header[0], delta=.5)
                            self.assertAlmostEqual(cell[2], header[2], delta=.5)
                            if previous is not None:
                                self.assertGreaterEqual(cell[0] + .5, previous)
                            previous = cell[0] + cell[2]
                    header = self._settled_rect(tree, "structure-view-header")
                    self.expect_rendered(tree, key="structure-view-table-name", text="bound_columns_fixture")
                    summary = self._settled_rect(tree, "structure-view-summary")
                    viewport = self._settled_rect(tree, "connected-columns-scroll")
                    pane = self._settled_rect(tree, "connected-columns-pane")
                    self.assertAlmostEqual(header[1] + header[3], viewport[1], delta=1)
                    self.assertAlmostEqual(viewport[1] + viewport[3], summary[1], delta=1)
                    self.assertAlmostEqual(pane[1] + pane[3], summary[1] + summary[3], delta=1)
                    self.assertGreaterEqual(headings[3][2], 110)
                    self.assertGreaterEqual(headings[5][2], 88)
                    self.expect_rendered(tree, key="connected-column-uq-1")
                    self.assertFalse(visible(tree, key="connected-column-uq-0"))
                    self.expect_rendered(tree, text="17", within="connected-column-default-2")
                    self.expect_rendered(tree, text="'draft default'", within="connected-column-default-3")
                    self.assertFalse(visible(tree, text="17", within="connected-column-default-0"))
                    for path, value in before.items():
                        self.assertEqual(path.read_bytes(), value)


    def test_connected_column_apply_mutates_only_the_selected_table(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(json.dumps({
            "ui": {"language": "en", "themeMode": THEME},
        }))
        with closing(sqlite3.connect(self.db)) as seed:
            seed.executescript("""
                CREATE TABLE bound_columns_fixture (id INTEGER PRIMARY KEY, original TEXT);
                CREATE TABLE bound_columns_decoy (id INTEGER PRIMARY KEY, original TEXT);
                INSERT INTO bound_columns_fixture VALUES (1, 'preserved');
                INSERT INTO bound_columns_decoy VALUES (1, 'decoy');
            """)
        steps = [
            tap(.65, "conn-open-e2e-sqlite"), tap(3.25, "tree-table-bound_columns_fixture"),
            tap(5.15, "view-columns"), tap(6.8, "draft-name-input"),
            {"t": 7.0, "type": "paste", "text": "actual_added"}, tap(7.5, "draft-add"),
            tap(8.6, "draft-apply"), tap(11.8, "draft-name-input"),
            {"t": 12.0, "type": "paste", "text": "actual_added"}, tap(12.4, "draft-add"),
            tap(13.5, "draft-apply"),
        ]
        tree = self.replay(steps, until=16.4, size="960x640", checkpoints=(11.5,))
        first = json.loads((self.root / "tree.0.json").read_text())
        self.expect_rendered(first, text="actual_added", within="connected-column-name-2")
        self.assertFalse(visible(first, key="draft-row-0"))
        self.expect_rendered(tree, key="draft-error")
        self.expect_rendered(tree, key="draft-row-0")
        with closing(sqlite3.connect(self.db)) as check:
            self.assertEqual(check.execute("SELECT * FROM bound_columns_fixture").fetchall(),
                             [(1, "preserved", None)])
            self.assertEqual(check.execute("SELECT * FROM bound_columns_decoy").fetchall(),
                             [(1, "decoy")])


    def test_postgres_retypes_only_the_open_table(self):
        pg = DisposableSql("postgresql", POSTGRES)
        tag = uuid.uuid4().hex[:8]
        schema = f"aaa_column_{tag}"
        table = f"aaa_retype_{tag}"
        target = f"{schema}.{table}"
        decoy = f"public.{table}"
        pg.query(f"""
            CREATE SCHEMA {schema};
            CREATE TABLE {target} (id INTEGER PRIMARY KEY, amount INTEGER DEFAULT 3);
            INSERT INTO {target} VALUES (1, 7);
            COMMENT ON COLUMN {target}.amount IS 'Amount';
        """)
        self.addCleanup(pg.query, f"DROP SCHEMA {schema} CASCADE; DROP TABLE IF EXISTS {decoy};")
        pg.write_profile(self)
        settings = self.root / "settings.json"
        ui = {"language": "en", "themeMode": THEME}
        settings.write_text(json.dumps({"safeMode": True, "ui": ui}))
        steps = [
            tap(.5, "conn-open-e2e-tcp-sql"), tap(4.0, f"tree-table-{table}"),
            tap(6.4, "view-columns"), tap(8.2, "column-row-1"),
            tap(8.6, "draft-type-input"), {"t": 8.8, "type": "key", "name": "a", "cmd": True},
            {"t": 9.0, "type": "paste", "text": "BIGINT"}, tap(9.5, "draft-retype"),
            tap(11.0, "draft-apply"),
        ]
        review = self.replay(steps, until=11.75, theme=THEME, size="960x640")
        self.expect_rendered(review, key="column-change-review")
        self.expect_rendered(review, key="column-change-review-message-text")
        message = next(node["text"] for node in review["elements"]
                       if node.get("key") == "column-change-review-message-text" and not node.get("exiting"))
        for token in (pg.database, schema, table, "amount", "BIGINT"):
            self.assertIn(token, message)
        self.assertEqual(pg.query(f"SELECT pg_typeof(amount), amount FROM {target}"), "integer|7")
        cancelled = self.replay([*steps, {"t": 12.0, "type": "key", "name": "Escape"}],
                                until=13.0, theme=THEME, size="960x640")
        self.assertFalse(visible(cancelled, key="column-change-review"))
        self.expect_rendered(cancelled, key="draft-row-0")
        self.assertTrue(any(node.get("key") == "draft-apply" and node.get("focused")
                            and not node.get("exiting") for node in cancelled["elements"]))
        self.assertEqual(pg.query(f"SELECT pg_typeof(amount), amount FROM {target}"), "integer|7")
        refused = self.replay([*steps, tap(12.1, "confirm-dialog-ok")],
                              until=14.0, theme=THEME, size="960x640")
        self.expect_rendered(refused, key="draft-error")
        self.expect_rendered(refused, key="draft-row-0")
        self.expect_rendered(refused, text="Amount", within="connected-column-comment-1")
        self.assertEqual(pg.query(f"SELECT pg_typeof(amount), amount FROM {target}"), "integer|7")

        def add_decoy():
            pg.query(f"""
                CREATE TABLE {decoy} (id INTEGER PRIMARY KEY, amount INTEGER DEFAULT 9);
                INSERT INTO {decoy} VALUES (1, 99);
            """)

        settings.write_text(json.dumps({"safeMode": False, "ui": ui}))
        result = self.replay([
            *steps[:4], {"t": 8.4, "type": "mark", "name": "catalog-open"}, *steps[4:-1],
            tap(10.0, "draft-name-input"), {"t": 10.2, "type": "paste", "text": "batch_note"},
            tap(10.55, "draft-add"), tap(11.7, "draft-apply"), tap(12.6, "confirm-dialog-ok"),
        ], until=15.2, theme=THEME, size="960x640", marker_callbacks={"catalog-open": add_decoy})
        self.assertFalse(visible(result, key="draft-error"))
        self.assertFalse(visible(result, key="draft-row-0"))
        self.expect_rendered(result, text="bigint", within="connected-column-type-1")
        self.assertEqual(pg.query(f"SELECT pg_typeof(amount), amount FROM {target}"), "bigint|7")
        self.assertEqual(pg.query(f"SELECT pg_typeof(amount), amount FROM {decoy}"), "integer|99")
        self.expect_rendered(result, text="3", within="connected-column-default-1")
        self.expect_rendered(result, text="Amount", within="connected-column-comment-1")
        self.assertEqual(pg.query(f"SELECT col_description('{target}'::regclass, 2)"), "Amount")
        self.expect_rendered(result, text="batch_note", within="connected-column-name-2")
        self.assertEqual(pg.query(f"SELECT batch_note IS NULL FROM {target}"), "t")

        pg.query(f"DROP TABLE {decoy};")
        rollback = self.replay([
            *steps[:3], tap(7.5, "draft-name-input"),
            {"t": 7.7, "type": "paste", "text": "rolled_back_note"}, tap(8.1, "draft-add"),
            tap(8.7, "column-row-1"), tap(9.1, "draft-type-input"),
            {"t": 9.3, "type": "key", "name": "a", "cmd": True},
            {"t": 9.5, "type": "paste", "text": "BOOLEAN"}, tap(10.0, "draft-retype"),
            tap(11.5, "draft-apply"), tap(12.5, "confirm-dialog-ok"),
        ], until=15.0, theme=THEME, size="960x640")
        self.expect_rendered(rollback, key="draft-error")
        self.expect_rendered(rollback, key="draft-row-0")
        self.expect_rendered(rollback, key="draft-row-1")
        self.assertEqual(pg.query(f"SELECT pg_typeof(amount), amount FROM {target}"), "bigint|7")
        self.assertEqual(pg.query(f"""SELECT count(*) FROM information_schema.columns
            WHERE table_schema='{schema}' AND table_name='{table}' AND column_name='rolled_back_note'"""), "0")


    def test_postgres_large_table_add_requires_review(self):
        pg = DisposableSql("postgresql", POSTGRES)
        table = f"rune_large_columns_{uuid.uuid4().hex[:8]}"
        pg.query(f"""
            CREATE TABLE {table} (id INTEGER PRIMARY KEY);
            INSERT INTO {table} SELECT generate_series(1, 100000);
            ANALYZE {table};
        """)
        self.addCleanup(pg.query, f"DROP TABLE {table};")
        pg.write_profile(self)
        (self.root / "settings.json").write_text(json.dumps({
            "rowCountMode": "exact",
            "ui": {"language": "en", "themeMode": THEME},
        }), encoding="utf-8")
        steps = [
            tap(.5, "conn-open-e2e-tcp-sql"), tap(3.8, f"tree-table-{table}"),
            tap(6.3, "view-columns"), tap(7.3, "draft-name-input"),
            {"t": 7.6, "type": "paste", "text": "reviewed_note"}, tap(8.2, "draft-add"),
            tap(9.0, "draft-apply"),
        ]
        review = self.replay(steps, until=10, theme=THEME, size="700x560")
        self.expect_rendered(review, key="column-change-review")
        self.expect_rendered(review, key="confirm-dialog-ok")
        message = next(node["text"] for node in review["elements"]
                       if node.get("key") == "column-change-review-message-text" and not node.get("exiting"))
        self.assertIn("100000", message)
        self.assertIn("reviewed_note", message)
        cancelled = self.replay([*steps, tap(10.1, "confirm-dialog-cancel")],
                                until=11, theme=THEME, size="700x560")
        self.assertFalse(visible(cancelled, key="column-change-review"))
        self.expect_rendered(cancelled, key="draft-row-0")
        self.assertEqual(pg.query(f"SELECT count(*) FROM {table}"), "100000")
        self.assertEqual(pg.query(f"""SELECT count(*) FROM information_schema.columns
            WHERE table_schema='public' AND table_name='{table}' AND column_name='reviewed_note'"""), "0")


if __name__ == "__main__":
    cli = argparse.ArgumentParser()
    cli.add_argument("--binary", required=True, type=Path)
    cli.add_argument("--sha256", required=True)
    cli.add_argument("--artifacts", required=True, type=Path)
    cli.add_argument("--postgres", type=Path)
    args = cli.parse_args()
    run.BINARY = args.binary.resolve(strict=True)
    with run.BINARY.open("rb") as stream:
        if file_digest(stream, "sha256").hexdigest() != args.sha256:
            cli.error("binary SHA-256 mismatch")
    run.ARTIFACTS = args.artifacts.resolve()
    run.ARTIFACTS.mkdir()
    POSTGRES = args.postgres
    names = [
        "test_connected_composite_pk_preserves_layout_and_edit_capability",
        "test_connected_column_apply_mutates_only_the_selected_table",
    ]
    if POSTGRES:
        names.extend(("test_postgres_retypes_only_the_open_table",
                      "test_postgres_large_table_add_requires_review"))
    suite = unittest.TestSuite(ConnectedColumnsLight(name) for name in names)
    raise SystemExit(not unittest.TextTestRunner(verbosity=2).run(suite).wasSuccessful())
