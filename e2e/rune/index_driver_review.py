#!/usr/bin/env python3
"""Real driver-owned index review, without executing a provisional draft."""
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
from offline import key
from scenarios import fixture, tap, visible
from tcp_sql import DisposableSql


THEME = os.environ.get("DATAZEN_NATIVE_THEME", "light")


class IndexDriverReviewJourneys(run.NativeJourneys):
    def _settings(self):
        settings = self.root / "settings.json"
        settings.write_text(json.dumps({
            "safeMode": False, "ui": {"language": "en", "themeMode": THEME},
        }))
        return settings

    def _sql(self, tree, expected):
        self.expect_rendered(tree, key="idx-sql-text", text=expected)
        self.assertEqual(sum(node.get("key") == "idx-sql-text" and not node.get("exiting")
                             for node in tree["elements"]), 1)
        # These real quoted/qualified statements exceed a single line. The
        # exact text alone was insufficient: an unwrapped label clipped at
        # the right edge of the modal while its tree retained the whole SQL.
        x, y, width, height = self._settled_rect(tree, "idx-sql-text")
        self.assertGreater(height, 18.0, "the whole reviewed SQL must wrap")
        for parent in ("idx-sql-preview", "idx-create-dialog"):
            px, py, pw, ph = self._settled_rect(tree, parent)
            self.assertGreaterEqual(x + 1.0, px, parent)
            self.assertLessEqual(x + width, px + pw + 1.0, parent)
            self.assertGreaterEqual(y + 1.0, py, parent)
            self.assertLessEqual(y + height, py + ph + 1.0, parent)
        vw, vh = tree["viewport"]
        self.assertLessEqual(x + width, vw + 1.0)
        self.assertLessEqual(y + height, vh + 1.0)

    def test_sqlite_exact_quoted_driver_review_is_read_only_until_submit(self):
        fixture(self.store, self.db)
        settings = self._settings()
        with closing(sqlite3.connect(self.db)) as seed:
            seed.executescript('''
                CREATE TABLE quoted_index_owner (id INTEGER PRIMARY KEY, "quote""name" TEXT);
                INSERT INTO quoted_index_owner VALUES (1, 'original');
            ''')
            seed.commit()
            self.assertEqual(seed.execute("PRAGMA journal_mode=WAL").fetchone()[0], "wal")
        before = {path: path.read_bytes() for path in (self.db, self.store, settings)}
        name = 'idx_quoted_index_owner_quote"name'
        route = [tap(.65, "conn-open-e2e-sqlite"), tap(3.25, "tree-table-quoted_index_owner"),
                 tap(5.15, "view-indexes"), tap(6.5, "idx-new-index"),
                 tap(7.4, 'idx-col-toggle-quote"name')]
        sql = 'CREATE INDEX "idx_quoted_index_owner_quote""name" ON "quoted_index_owner" ("quote""name")'
        review = self.replay(route, until=8.7, size="960x640", theme=THEME,
                             snap=run.ARTIFACTS / "sqlite-review-960.png")
        # Assert independent storage before the visible SQL assertion so a
        # preview-text failure cannot hide an unintended write.
        for path, content in before.items():
            self.assertEqual(path.read_bytes(), content)
        with closing(sqlite3.connect(self.db)) as oracle:
            self.assertEqual(oracle.execute(
                "SELECT count(*) FROM sqlite_schema WHERE type='index' AND tbl_name='quoted_index_owner'",
            ).fetchone(), (0,))
            self.assertEqual(oracle.execute(
                'SELECT "quote""name" FROM quoted_index_owner WHERE id=1',
            ).fetchone(), ("original",))
        self._sql(review, sql)
        narrow = self.replay(route, until=8.7, size="700x560", theme=THEME,
                             snap=run.ARTIFACTS / "sqlite-review-700.png")
        for path, content in before.items():
            self.assertEqual(path.read_bytes(), content)
        with closing(sqlite3.connect(self.db)) as oracle:
            self.assertEqual(oracle.execute(
                "SELECT count(*) FROM sqlite_schema WHERE type='index' AND tbl_name='quoted_index_owner'",
            ).fetchone(), (0,))
        self._sql(narrow, sql)
        cancelled = self.replay([*route, key(8.9, "Escape")], until=9.5,
                                size="960x640", theme=THEME)
        self.assertFalse(visible(cancelled, key="idx-create-dialog"))
        for path, content in before.items():
            self.assertEqual(path.read_bytes(), content)

        created = self.replay([*route, tap(8.9, "idx-create-submit")],
                              until=11.5, size="960x640", theme=THEME)
        self.expect_rendered(created, text=name, within="connected-index-name-0")
        self.assertFalse(visible(created, key="idx-create-dialog"))
        with closing(sqlite3.connect(self.db)) as oracle:
            self.assertEqual(oracle.execute(
                "SELECT tbl_name FROM sqlite_schema WHERE type='index' AND name=?", (name,),
            ).fetchall(), [("quoted_index_owner",)])
            self.assertEqual(oracle.execute(
                "SELECT name FROM pragma_index_info(?)", (name,),
            ).fetchall(), [('quote"name',)])
            self.assertEqual(oracle.execute(
                'SELECT "quote""name" FROM quoted_index_owner WHERE id=1',
            ).fetchone(), ("original",))
        self.assertEqual(self.store.read_bytes(), before[self.store])
        self.assertEqual(settings.read_bytes(), before[settings])

    def test_postgres_driver_methods_and_qualified_review_follow_latest_draft(self):
        pg = DisposableSql("postgresql", POSTGRES)
        suffix = uuid.uuid4().hex[:8]
        schema, table = f"aaa_index_review_{suffix}", f"aaa_index_owner_{suffix}"
        target = f"{schema}.{table}"
        pg.query(f"""
            CREATE SCHEMA {schema};
            CREATE TABLE {target} (id INTEGER PRIMARY KEY, amount INTEGER);
            INSERT INTO {target} VALUES (1, 7), (2, 8);
        """)
        self.addCleanup(pg.query, f"DROP SCHEMA {schema} CASCADE;")
        pg.write_profile(self)
        settings = self._settings()
        settings_before, profile_before = settings.read_bytes(), self.store.read_bytes()
        prefix = [tap(.5, "conn-open-e2e-tcp-sql"), tap(4.0, f"tree-table-{table}"),
                  tap(6.4, "view-indexes"), tap(7.4, "idx-new-index"),
                  tap(8.3, "idx-col-toggle-amount"), tap(9.15, "idx-method-trigger")]
        amount_name, id_name = f"idx_{table}_amount", f"idx_{table}_id"
        query = lambda: pg.query(f"""SELECT count(*) FROM pg_indexes
                                      WHERE schemaname='{schema}' AND indexname IN ('{amount_name}','{id_name}')""")
        with self.subTest(driver_methods=True):
            menu = self.replay(prefix, until=9.8, size="960x640", theme=THEME)
            self.assertEqual(query(), "0")
            self.assertEqual(pg.query(f"SELECT id, amount FROM {target} ORDER BY id"), "1|7\n2|8")
            self.assertEqual(settings.read_bytes(), settings_before)
            self.assertEqual(self.store.read_bytes(), profile_before)
            # PG17 actually declares six methods, not the four copied UI
            # dialect choices. The last two remain the driver's exact values.
            self.expect_rendered(menu, key="option4")
            self.expect_rendered(menu, key="option5")
            self.expect_rendered(menu, text="spgist")
            self.expect_rendered(menu, text="brin")

        with self.subTest(qualified_latest_draft=True):
            steps = [*prefix, tap(10.0, "option1")]  # Hash is an actual offered method.
            amount_sql = f'CREATE INDEX "{amount_name}" ON "{schema}"."{table}" USING hash ("amount")'
            id_sql = f'CREATE INDEX "{id_name}" ON "{schema}"."{table}" USING hash ("id")'
            preview = self.replay(steps, until=11.1, size="960x640", theme=THEME,
                                  snap=run.ARTIFACTS / "pg-review-960.png")
            self.assertEqual(query(), "0")
            self.assertEqual(pg.query(f"SELECT id, amount FROM {target} ORDER BY id"), "1|7\n2|8")
            self.assertEqual(settings.read_bytes(), settings_before)
            self.assertEqual(self.store.read_bytes(), profile_before)
            self._sql(preview, amount_sql)
            narrow = self.replay(steps, until=11.1, size="700x560", theme=THEME,
                                 snap=run.ARTIFACTS / "pg-review-700.png")
            self.assertEqual(query(), "0")
            self.assertEqual(pg.query(f"SELECT id, amount FROM {target} ORDER BY id"), "1|7\n2|8")
            self.assertEqual(settings.read_bytes(), settings_before)
            self.assertEqual(self.store.read_bytes(), profile_before)
            self._sql(narrow, amount_sql)
            edited = [*steps, tap(11.3, "idx-col-toggle-amount"), tap(12.2, "idx-col-toggle-id")]
            latest = self.replay(edited, until=13.5, size="960x640", theme=THEME,
                                 snap=run.ARTIFACTS / "pg-latest-draft-960.png")
            self._sql(latest, id_sql)
            self.assertFalse(visible(latest, key="idx-sql-text", text=amount_sql))
            self.assertEqual(query(), "0")
            created = self.replay([*edited, tap(13.6, "idx-create-submit")],
                                  until=16.0, size="960x640", theme=THEME)
            self.expect_rendered(created, text=id_name, within="connected-indexes-rows")
            self.assertFalse(visible(created, key="idx-create-dialog"))
            self.assertEqual(query(), "1")
            self.assertEqual(pg.query(f"""SELECT indexname FROM pg_indexes
                                           WHERE schemaname='{schema}' AND indexname IN ('{amount_name}','{id_name}')"""), id_name)
            definition = pg.query(f"""SELECT indexdef FROM pg_indexes
                                       WHERE schemaname='{schema}' AND indexname='{id_name}'""")
            self.assertIn("USING hash (id)", definition)
            self.assertEqual(pg.query(f"SELECT id, amount FROM {target} ORDER BY id"), "1|7\n2|8")
            self.assertEqual(settings.read_bytes(), settings_before)
            self.assertEqual(self.store.read_bytes(), profile_before)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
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
    names = ["test_sqlite_exact_quoted_driver_review_is_read_only_until_submit"]
    if POSTGRES:
        names.append("test_postgres_driver_methods_and_qualified_review_follow_latest_draft")
    suite = unittest.TestSuite(IndexDriverReviewJourneys(name) for name in names)
    raise SystemExit(not unittest.TextTestRunner(verbosity=2).run(suite).wasSuccessful())
