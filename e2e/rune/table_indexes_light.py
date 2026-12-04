#!/usr/bin/env python3
"""Real ordinary Navigator Indexes tab over a disposable SQLite fixture, Light only."""
import argparse
from contextlib import closing
from hashlib import file_digest
import json
from pathlib import Path
import sqlite3
import unittest

import run
from scenarios import fixture, tap, visible


class ConnectedIndexesLight(run.NativeJourneys):
    def test_ordinary_indexes_show_only_delivered_metadata_and_true_empty(self):
        fixture(self.store, self.db)
        profiles = json.loads(self.store.read_text())
        settings = self.root / "settings.json"
        settings.write_text(json.dumps({"ui": {"language": "en", "themeMode": "light"}}))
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
                    tree = self.replay(route("typed_indexes"), until=7.5, size=size)
                    self.assertFalse(visible(tree, key="indexes-empty"))
                    self.assertFalse(visible(tree, key="indexes-structure-notice"))
                    for idx, (name, columns, unique, _) in enumerate(expected):
                        for field, value in zip(("name", "columns", "unique"), (name, columns, unique)):
                            self.expect_rendered(tree, text=value, within=f"connected-index-{field}-{idx}")
                            head = self._settled_rect(tree, f"connected-index-header-{field}")
                            cell = self._settled_rect(tree, f"connected-index-{field}-{idx}")
                            self.assertAlmostEqual(head[0], cell[0], delta=.5)
                            self.assertAlmostEqual(head[2], cell[2], delta=.5)
                            self.assertLessEqual(cell[0] + cell[2], width + .5)
                    self.assertFalse(visible(tree, key="index-row-3"))
                    self.assertFalse(visible(tree, key="idx-new-index"))
                    empty = self.replay(route("no_named_indexes"), until=7.5, size=size)
                    self.expect_rendered(empty, key="indexes-empty")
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
    suite = unittest.TestSuite([ConnectedIndexesLight("test_ordinary_indexes_show_only_delivered_metadata_and_true_empty")])
    raise SystemExit(not unittest.TextTestRunner(verbosity=2).run(suite).wasSuccessful())
