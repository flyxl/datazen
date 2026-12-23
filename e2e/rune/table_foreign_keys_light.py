#!/usr/bin/env python3
"""Standalone ordinary Navigator Foreign Keys replay on synthetic SQLite."""
import argparse
from contextlib import closing
from hashlib import file_digest
import json
import os
from pathlib import Path
import sqlite3
import unittest

import run
from scenarios import fixture, tap, visible

THEME = os.environ.get("DATAZEN_NATIVE_THEME", "light")


class ConnectedForeignKeysLight(run.NativeJourneys):
    def test_composite_jump_uses_all_members_and_exact_matching(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME}}),
            encoding="utf8",
        )
        with closing(sqlite3.connect(self.db)) as db, db:
            db.executescript("""
                CREATE TABLE parent_fk (tenant TEXT NOT NULL, code INTEGER NOT NULL,
                    payload TEXT NOT NULL, PRIMARY KEY (code, tenant));
                CREATE TABLE child_fk (local_tenant TEXT, local_code INTEGER,
                    FOREIGN KEY (local_code, local_tenant) REFERENCES parent_fk (code, tenant));
                INSERT INTO parent_fk VALUES ('owned',7,'expected-parent'),
                    ('owned',17,'decoy-tenant'), ('other',7,'decoy-code');
                INSERT INTO child_fk VALUES ('owned',7);
            """)
            self.assertEqual(db.execute("PRAGMA journal_mode=WAL").fetchone()[0], "wal")
        original = self.db.read_bytes()
        source = [tap(.65, "conn-open-e2e-sqlite"), tap(3.25, "tree-table-child_fk"),
                  tap(5.15, "cell-0-1")]
        jump = [*source, tap(6.7, "fk-go-to")]
        tree = self.replay(jump, until=8.9, size="960x640", theme=THEME)
        self.expect_rendered(tree, key="fk-crumb-current", text="parent_fk")
        self.expect_rendered(tree, text="expected-parent", within="data-grid")
        for decoy in ("decoy-tenant", "decoy-code"):
            self.assertFalse(visible(tree, text=decoy, within="data-grid"), decoy)

        back = self.replay([*jump, tap(9.1, "fk-crumb-0")], until=11.3,
                           size="960x640", theme=THEME)
        self.expect_rendered(back, text="owned", within="data-grid")
        self.assertFalse(visible(back, key="fk-crumb-current"))
        self.assertFalse(visible(back, text="expected-parent", within="data-grid"))
        self.assertEqual(self.db.read_bytes(), original)

    def test_exact_composite_relationship_and_loaded_empty(self):
        fixture(self.store, self.db)
        profiles = json.loads(self.store.read_text())
        settings = self.root / "settings.json"
        settings.write_text(json.dumps({"ui": {"language": "en", "themeMode": THEME}}))
        with closing(sqlite3.connect(self.db)) as seed:
            seed.executescript("""
                CREATE TABLE parent_fk (tenant TEXT NOT NULL, code INTEGER NOT NULL,
                    PRIMARY KEY (code, tenant));
                CREATE TABLE child_fk (local_tenant TEXT, local_code INTEGER,
                    FOREIGN KEY (local_code, local_tenant) REFERENCES parent_fk (code, tenant) ON UPDATE CASCADE ON DELETE SET NULL);
                CREATE TABLE no_fks (unique_code TEXT UNIQUE);
                INSERT INTO parent_fk VALUES ('owned', 7);
                INSERT INTO child_fk VALUES ('owned', 7);
                INSERT INTO no_fks VALUES ('unique-is-not-a-reference');
            """)
            self.assertEqual(seed.execute("PRAGMA journal_mode=WAL").fetchone()[0], "wal")
            self.assertEqual([(row[1], row[2], row[3], row[4])
                              for row in seed.execute("PRAGMA foreign_key_list(child_fk)")],
                             [(0, "parent_fk", "local_code", "code"),
                              (1, "parent_fk", "local_tenant", "tenant")])
        for width, height in ((960, 640), (1440, 900)):
            for read_only in (False, True):
                with self.subTest(width=width, read_only=read_only):
                    profiles["connections"][0]["readOnly"] = read_only
                    self.store.write_text(json.dumps(profiles))
                    protected = {p: p.read_bytes() for p in (self.db, self.store, settings)}
                    routes = [tap(.65, "conn-open-e2e-sqlite"), tap(3.25, "tree-table-child_fk"),
                              tap(5.15, "view-fks")]
                    size = f"{width}x{height}"
                    list_shot = (
                        run.ARTIFACTS / f"foreign-keys-{size}-list.png"
                        if run.ARTIFACTS and not read_only
                        else None
                    )
                    tree = self.replay(routes, until=7.5, size=size, snap=list_shot)
                    self.assertFalse(visible(tree, key="fks-empty"))
                    self.assertFalse(visible(tree, key="fks-structure-notice"))
                    fields = ("name", "source", "target-table", "target-columns")
                    for field, expected in zip(fields[1:],
                            ("local_code, local_tenant", "parent_fk", "code, tenant")):
                        self.expect_rendered(tree, text=expected, within=f"connected-fk-{field}-0")
                    previous = None
                    for field in fields:
                        head = self._settled_rect(tree, f"connected-fk-header-{field}")
                        cell = self._settled_rect(tree, f"connected-fk-{field}-0")
                        self.assertAlmostEqual(head[0], cell[0], delta=.5)
                        self.assertAlmostEqual(head[2], cell[2], delta=.5)
                        self.assertGreater(cell[2], 60)
                        if previous is not None:
                            self.assertGreaterEqual(head[0] + .5, previous)
                        previous = head[0] + head[2]
                    self.assertLessEqual(previous, width + .5)
                    self.assertFalse(visible(tree, key="fk-row-1"))
                    for field, value in (("on-update", "CASCADE"), ("on-delete", "SET NULL")):
                        self.expect_rendered(tree, text=value, within=f"connected-fk-{field}-0")
                        head = self._settled_rect(tree, f"connected-fk-header-{field}")
                        cell = self._settled_rect(tree, f"connected-fk-{field}-0")
                        self.assertAlmostEqual(head[0], cell[0], delta=.5)
                        self.assertGreaterEqual(head[0] + .5, previous)
                        self.assertLessEqual(head[0] + head[2], width + .5)
                        previous = head[0] + head[2]
                    empty_shot = (
                        run.ARTIFACTS / f"foreign-keys-{size}-empty.png"
                        if run.ARTIFACTS and not read_only
                        else None
                    )
                    empty = self.replay(
                        [routes[0], tap(3.25, "tree-table-no_fks"), routes[2]],
                        until=7.5,
                        size=size,
                        snap=empty_shot,
                    )
                    self.expect_rendered(empty, key="fks-empty")
                    self.assertFalse(visible(empty, key="fks-structure-notice"))
                    self.assertFalse(visible(empty, key="fk-row-0"))
                    self.assertFalse(visible(empty, key="connected-fk-header-on-delete"))
                    self.assertFalse(visible(empty, key="connected-fk-header-on-update"))
                    self.assertFalse(visible(empty, text="parent_fk", within="fks-list"))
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
        "test_composite_jump_uses_all_members_and_exact_matching",
        "test_exact_composite_relationship_and_loaded_empty",
    ]
    suite = unittest.TestSuite(ConnectedForeignKeysLight(name) for name in names)
    raise SystemExit(not unittest.TextTestRunner(verbosity=2).run(suite).wasSuccessful())
