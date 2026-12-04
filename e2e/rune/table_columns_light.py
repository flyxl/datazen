#!/usr/bin/env python3
"""Standalone ordinary Navigator SQLite Columns replay, Light only; no provider doubles."""
import argparse
from contextlib import closing
from hashlib import file_digest
import json
from pathlib import Path
import sqlite3
import unittest

import run
from scenarios import fixture, tap, visible


class ConnectedColumnsLight(run.NativeJourneys):
    def test_connected_composite_pk_preserves_layout_and_edit_capability(self):
        fixture(self.store, self.db)
        profiles = json.loads(self.store.read_text())
        (self.root / "settings.json").write_text(json.dumps({
            "ui": {"language": "en", "themeMode": "light"},
        }))
        with closing(sqlite3.connect(self.db)) as seed:
            seed.executescript("""
                CREATE TABLE bound_columns_fixture (
                    tenant TEXT NOT NULL,
                    unique_name TEXT UNIQUE,
                    object_code INTEGER,
                    note TEXT,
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
                    tree = self.replay(entry, until=7.5, size=f"{width}x{height}")
                    self.assertFalse(visible(tree, key="columns-structure-notice"))
                    self.assertFalse(visible(tree, text="decoy_only", within="columns-list"))
                    for control in ("column-drafts", "draft-add", "draft-retype"):
                        self.assertEqual(visible(tree, key=control), not read_only)
                    headings = [self._settled_rect(tree, "connected-column-header-" + field)
                               for field in ("name", "type", "nullable", "primary-key")]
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
                        for field, header in zip(("name", "type", "nullable", "primary-key"), headings):
                            cell = self._settled_rect(tree, f"connected-column-{field}-{index}")
                            self.assertAlmostEqual(cell[0], header[0], delta=.5)
                            self.assertAlmostEqual(cell[2], header[2], delta=.5)
                            if previous is not None:
                                self.assertGreaterEqual(cell[0] + .5, previous)
                            previous = cell[0] + cell[2]
                    for path, value in before.items():
                        self.assertEqual(path.read_bytes(), value)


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
    suite = unittest.TestSuite([ConnectedColumnsLight("test_connected_composite_pk_preserves_layout_and_edit_capability")])
    raise SystemExit(not unittest.TextTestRunner(verbosity=2).run(suite).wasSuccessful())
