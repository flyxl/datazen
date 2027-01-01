#!/usr/bin/env python3
"""Stock Rune bound SQL preview against fresh, explicitly marked DB fixtures.

PostgreSQL/MySQL exercise exact dotted relations with same-name decoys and a
real statement log at the click boundary. SQLite exercises a real bound view.
The SQL shown by Rune is independently evaluated only after the preview ends.
"""
import argparse
import json
from pathlib import Path
import sqlite3
import unittest
import uuid

import run
from filter_sql_preview import text_at
from offline import fill, key
from scenarios import fixture, tap, visible
from tcp_sql import DisposableSql


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("engine", choices=("postgresql", "mysql", "sqlite"))
    parser.add_argument("--fixture", type=Path)
    parser.add_argument("--artifacts", type=Path, required=True)
    args = parser.parse_args()
    if (args.engine != "sqlite") != bool(args.fixture):
        parser.error("only PostgreSQL/MySQL require a marked loopback fixture")
    run.BINARY = args.binary.resolve(strict=True)
    run.ARTIFACTS = args.artifacts.resolve()
    run.ARTIFACTS.mkdir(parents=True, exist_ok=False)

    class BoundPreview(run.NativeJourneys):
        def statements(self, tree):
            self.expect_rendered(tree, key="filter-sql-preview-dialog")
            self.assertFalse(visible(tree, key="filter-sql-preview-error"))
            self.assertFalse(visible(tree, key="filter-mode-rawSql"))
            return (text_at(tree, "filter-sql-preview-data-text"),
                    text_at(tree, "filter-sql-preview-exact-count-text"))

        def read_only_settings(self):
            (self.root / "settings.json").write_text(json.dumps({
                "ui": {"language": "en", "themeMode": "light"},
                "rowCountMode": "exact", "defaultTableSort": "primaryKeyAsc",
            }), encoding="utf-8")

        def tcp(self):
            db = DisposableSql(args.engine, args.fixture.resolve(strict=True))
            pg = args.engine == "postgresql"
            tag = uuid.uuid4().hex[:10]
            table = f"aaa_preview_{tag}.literal"
            first, second = ((f"aaa_preview_{tag}", "public") if pg
                             else (db.database, f"dz_preview_{tag}"))
            quote = '"' if pg else "`"
            def relation(namespace):
                return f"{quote}{namespace}{quote}.{quote}{table}{quote}"

            if pg:
                # Only the marked disposable datazen_e2e instance is modified.
                # New connections inherit this setting, not a global host rule.
                log = args.fixture.resolve().parent / "postgres.log"
                self.assertTrue(log.is_file())
                db.query(f"ALTER DATABASE {db.database} SET log_statement='all';")
                self.addCleanup(db.query, f"ALTER DATABASE {db.database} RESET log_statement;")
                db.query(f"CREATE SCHEMA {first};")
                self.addCleanup(db.query, f"DROP SCHEMA {first};")
            else:
                # Private fixture launcher creates a fresh MySQL instance and
                # grants only the synthetic test account. Refuse to alter any
                # preexisting enabled query log.
                original = db.query("SELECT @@GLOBAL.general_log, @@GLOBAL.log_output, @@GLOBAL.general_log_file;").split("\t")
                self.assertEqual(original[0], "0")
                self.assertTrue(original[1] in {"FILE", "TABLE", "NONE", "FILE,TABLE"})
                log = args.fixture.resolve().parent / "bound-preview-general.log"
                self.assertFalse(log.exists())
                self.addCleanup(db.query, "SET GLOBAL general_log=OFF;")
                db.query("SET GLOBAL log_output='FILE';")
                db.query("SET GLOBAL general_log_file=" + "'" + str(log).replace("'", "''") + "';")
                db.query("SET GLOBAL general_log=ON;")
                db.query(f"CREATE DATABASE {second};")
                self.addCleanup(db.query, f"DROP DATABASE {second};")
            for namespace, marker, identity in ((first, "first-schema-row", 1),
                                                 (second, "second-schema-row", 2)):
                exact = relation(namespace)
                db.query(f"CREATE TABLE {exact} (id INTEGER PRIMARY KEY, marker VARCHAR(80) NOT NULL);")
                self.addCleanup(db.query, f"DROP TABLE {exact};")
                db.query(f"INSERT INTO {exact} VALUES ({identity}, '{marker}');")
            db.write_profile(self, read_only=True)
            self.read_only_settings()

            def read_log():
                # Only return the unique target's SELECT queries; do not
                # retain a general log or any connection diagnostics.
                return [line for line in log.read_text(errors="replace").splitlines()
                        if f"FROM {relation(first)}" in line and "SELECT " in line]

            seen = {}
            bind = f"tree-table-{table}"
            events = [
                tap(.5, "conn-open-e2e-tcp-sql"), tap(4.7, bind),
                {"t": 7.0, "type": "mark", "name": "loaded"},
                tap(7.5, "filter-preview-sql"),
                {"t": 9.0, "type": "mark", "name": "previewed"},
                key(9.4, "Escape"), tap(10.1, bind + "-2"),
                tap(12.8, "filter-preview-sql"),
            ]
            first_tree, second_tree = None, self.replay(
                events, until=15, size="1440x900", theme="light",
                marker_callbacks={
                    "loaded": lambda: seen.update(loaded=read_log()),
                    "previewed": lambda: seen.update(previewed=read_log()),
                },
                checkpoints=(8.8,),
                snap=run.ARTIFACTS / f"{args.engine}-bound-preview.png",
            )
            first_tree = json.loads((self.root / "tree.0.json").read_text())
            first_sql, first_count = self.statements(first_tree)
            second_sql, second_count = self.statements(second_tree)
            self.assertIn(f"FROM {relation(first)}", first_sql)
            self.assertIn(f"FROM {relation(second)}", second_sql)
            # Independent statement log: actual row/count SELECT before the
            # action; no additional target SELECT during metadata preview.
            self.assertTrue(any(first_sql in line for line in seen["loaded"]))
            self.assertEqual(seen["previewed"], seen["loaded"])
            self.assertNotEqual(first_sql, second_sql)
            for data, count, identity, marker in (
                (first_sql, first_count, 1, "first-schema-row"),
                (second_sql, second_count, 2, "second-schema-row"),
            ):
                # Scope was asserted on the emitted page SQL above; the
                # independent query runs only after the UI observation.
                self.assertTrue(data.lstrip().upper().startswith("SELECT "))
                self.assertTrue(count.lstrip().upper().startswith("SELECT "))
                self.assertEqual(db.query(data + ";"), f"{identity}{'|' if pg else chr(9)}{marker}")
                self.assertEqual(db.query(count + ";"), "1")
            self.assertEqual(db.query(f"SELECT marker FROM {relation(first)};"), "first-schema-row")
            self.assertEqual(db.query(f"SELECT marker FROM {relation(second)};"), "second-schema-row")
            (run.ARTIFACTS / f"{args.engine}-receipt.json").write_text(json.dumps({
                "sameNameDottedScopes": True, "readOnlyPreview": True,
                "targetSelectBefore": len(seen["loaded"]), "targetSelectAfter": len(seen["previewed"]),
                "firstSql": first_sql, "secondSql": second_sql,
            }, indent=2))

        def sqlite(self):
            fixture(self.store, self.db)
            with sqlite3.connect(self.db) as db:
                db.executescript('''
                    CREATE VIEW "published.preview" AS SELECT id, customer_name FROM customers WHERE id=1;
                ''')
                expected = db.execute('SELECT * FROM "published.preview"').fetchall()
                original = tuple(db.iterdump())
            profiles = json.loads(self.store.read_text())
            profiles["connections"][0]["readOnly"] = True
            self.store.write_text(json.dumps(profiles))
            self.read_only_settings()
            tree = self.replay([
                tap(.5, "conn-open-e2e-sqlite"),
                tap(3, "tree-table-published.preview"),
                tap(5.5, "table-filter-toggle"),
                tap(6.6, "filter-preview-sql"),
            ], until=8.3, theme="light", snap=run.ARTIFACTS / "sqlite-bound-view-preview.png")
            data, count = self.statements(tree)
            self.assertIn('"published.preview"', data)
            with sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True) as db:
                db.execute("PRAGMA query_only=ON")
                self.assertEqual(db.execute(data).fetchall(), expected)
                self.assertEqual(db.execute(count).fetchone(), (len(expected),))
                self.assertEqual(tuple(db.iterdump()), original)

        def test_exact_bound_preview(self):
            if args.engine == "sqlite":
                self.sqlite()
            else:
                self.tcp()
    suite = unittest.TestSuite([BoundPreview("test_exact_bound_preview")])
    return 0 if unittest.TextTestRunner(verbosity=2).run(suite).wasSuccessful() else 1


if __name__ == "__main__":
    raise SystemExit(main())
