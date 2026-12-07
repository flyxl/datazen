#!/usr/bin/env python3
"""Exercise a read-only View through the stock Rune Navigator."""

import argparse
from contextlib import closing
import json
from pathlib import Path
import sqlite3
import unittest

import run as native
from offline import key
from scenarios import fixture, tap, visible


VIEW = "customer_view"
DDL = "CREATE VIEW customer_view AS\nSELECT id AS customer_id, customer_name AS label\nFROM customers WHERE id = 2"
BROKEN_DDL = "CREATE VIEW broken_view AS SELECT value FROM missing_source"
CONNECT = tap(.5, "conn-open-e2e-sqlite")


class DatabaseViewJourney(native.NativeJourneys):
    def setUp(self):
        super().setUp()
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": "light"}}), encoding="utf-8",
        )
        with closing(sqlite3.connect(self.db)) as database, database:
            database.execute(DDL)
            database.execute(BROKEN_DDL)

    def capture(self, name, actions, *, size, until):
        snap = native.ARTIFACTS / f"{size}-{name}.png" if native.ARTIFACTS else None
        tree = self.replay(actions, size=size, until=until, snap=snap)
        if snap:
            self.assertTrue(snap.is_file())
        return tree

    def test_view_reads_data_structure_and_ddl_without_writing(self):
        with closing(sqlite3.connect(self.db)) as database:
            row = database.execute("SELECT * FROM customer_view").fetchone()
            metadata = database.execute("PRAGMA table_info(customer_view)").fetchall()
            ddl = database.execute("SELECT sql FROM sqlite_schema WHERE name=?", (VIEW,)).fetchone()[0]
            original = list(database.iterdump())
        opened = [CONNECT, tap(3.25, f"tree-table-{VIEW}")]
        columns = [*opened, tap(5.2, "view-columns")]
        definition = [*columns, key(6.5, "Tab"), key(6.75, "Enter")]
        for size in ("960x640", "700x560"):
            with self.subTest(size=size):
                data = self.capture("data", [*opened,
                    {**tap(4.65, "cell-0-1"), "type": "double-click"}, key(4.9, "Enter"),
                ], size=size, until=5.2)
                for index, value in enumerate(row):
                    self.expect_rendered(data, text=str(value), within=f"cell-0-{index}")
                self.expect_rendered(data, key="grid-readonly")
                self.expect_rendered(data, text="Read-only: This result comes from a view; editing views is not supported.",
                                     within="grid-readonly")
                self.assertFalse(visible(data, key="commit-staged"))
                self.assertFalse(any("grid-editor" in node.get("key", "") for node in data["elements"]))
                for name in ("view-data", "view-columns", "view-ddl"):
                    self.expect_rendered(data, key=name, within="table-view-switcher")
                for name in ("view-indexes", "view-fks"):
                    self.assertFalse(visible(data, key=name))

                structure = self.capture("structure", columns, size=size, until=6.3)
                self.expect_rendered(structure, key="structure-view-table-name", text=VIEW)
                self.expect_rendered(structure, key="structure-view-fields", text=f"{len(metadata)} fields")
                self.expect_rendered(structure, key="structure-view-fks", text="0 foreign keys")
                for _, name, sql_type, *_ in metadata:
                    self.expect_rendered(structure, key=f"struct-col-name-{name}", text=name)
                    self.expect_rendered(structure, key=f"struct-col-type-{name}", text=sql_type)
                self.assertFalse(visible(structure, key="struct-edit-structure"))

                ddl_view = self.capture("ddl", definition, size=size, until=7.8)
                self.expect_rendered(ddl_view, key="table-ddl-title", text=VIEW)
                for line in ddl.splitlines():
                    self.expect_rendered(ddl_view, text=line, within="table-ddl")
                self.expect_rendered(ddl_view, text="Copy", within="table-ddl-copy")

        copied = self.replay([*definition, tap(7.8, "table-ddl-copy")], until=8.4, size="960x640")
        self.expect_rendered(copied, text="Copied", within="table-ddl-copy")
        with closing(sqlite3.connect(self.db)) as database:
            self.assertEqual(list(database.iterdump()), original)

    def test_unreadable_view_keeps_its_definition_available(self):
        opened = [CONNECT, tap(3.25, "tree-table-broken_view")]
        data = self.replay(opened, until=5.1, size="960x640")
        self.expect_rendered(data, key="table-read-error")
        structure = self.replay([*opened, tap(5.2, "view-columns")], until=6.3, size="960x640")
        self.expect_rendered(structure, key="structure-view-error")
        ddl = self.replay([*opened, tap(5.2, "view-ddl")], until=6.4, size="960x640")
        self.expect_rendered(ddl, text=BROKEN_DDL, within="table-ddl")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--artifacts", type=Path)
    args, tests = parser.parse_known_args()
    native.BINARY = args.binary.resolve(strict=True)
    if args.artifacts:
        native.ARTIFACTS = args.artifacts.resolve()
        native.ARTIFACTS.mkdir(parents=True, exist_ok=True)
    unittest.main(argv=[__file__, *(tests or [
        "DatabaseViewJourney.test_view_reads_data_structure_and_ddl_without_writing",
        "DatabaseViewJourney.test_unreadable_view_keeps_its_definition_available",
    ])], verbosity=2)
