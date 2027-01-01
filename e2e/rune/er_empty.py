"""Exercise SQL Home and navigator ER entries with isolated database fixtures."""
import argparse
from contextlib import closing
import json
import re
from pathlib import Path
import sqlite3
import unittest

import run
from scenarios import fixture, tap, visible


class EmptyErJourney(run.NativeJourneys):
    def test_empty_schema_er_opens_and_returns_to_home(self):
        fixture(self.store, self.db)
        with closing(sqlite3.connect(self.db)) as db:
            db.execute("DROP TABLE customers")
            db.commit()
        profiles = json.loads(self.store.read_text())
        profiles["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profiles))
        (self.root / "settings.json").write_text(json.dumps({
            "ui": {"language": "en", "themeMode": "light"},
        }))
        before = self.db.read_bytes()
        result = self.replay([
            tap(.5, "conn-open-e2e-sqlite"),
            tap(3, "home-quick-er-diagram"),
            tap(6.2, "er-close"),
        ], until=7.6, size="960x640", theme="light", checkpoints=(5.8,))
        diagram = json.loads((self.root / "tree.0.json").read_text())
        self.expect_rendered(diagram, key="er-empty-schema-label", within="er-page")
        self.assertFalse(visible(diagram, key="er-canvas"))
        self.expect_rendered(result, key="home-quick-er-diagram")
        self.assertFalse(visible(result, key="er-page"))
        self.assertEqual(self.db.read_bytes(), before)

    def test_collapsed_schema_database_menu_opens_owned_er_and_returns_focus(self):
        fixture(self.store, self.db)
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("CREATE TABLE notes (id INTEGER PRIMARY KEY, customer INTEGER REFERENCES customers(id))")
        (self.root / "settings.json").write_text(json.dumps({
            "ui": {"language": "en", "themeMode": "dark"},
        }))
        profiles = json.loads(self.store.read_text())
        profiles["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profiles))
        before = self.db.read_bytes()
        # A single schema named after its SQLite database is collapsed to
        # the database row. A genuine separate schema menu is tested on PG.
        row = "tree-db-main"
        entry = [tap(.5, "conn-open-e2e-sqlite"),
                 {"t": 3.2, "type": "secondary-click", "key": row}]
        menu = self.replay(entry, until=4, size="960x640", theme="dark")
        self.assertFalse(visible(menu, key="tree-schema-main-main"))
        item = next((node for node in menu["elements"] if node.get("text") == "View ER Diagram"
                     and "navigator-sqlite-database-menu/" in node["path"]), None)
        self.assertIsNotNone(item, "Database menu must offer View ER Diagram")
        key = re.search(r"/(navigator-sqlite-database-item\d+)/", item["path"]).group(1)
        opened = [*entry, tap(4.4, key)]
        closed = self.replay([*opened, tap(7.4, "tab-close-1")], until=8.3,
                             size="960x640", theme="dark", checkpoints=(6.9,))
        graph = json.loads((self.root / "tree.0.json").read_text())
        self.expect_rendered(graph, key="tab-1", within="tab-strip")
        self.expect_rendered(graph, key="er-box-customers")
        self.expect_rendered(graph, key="er-box-notes")
        self.expect_rendered(graph, key="er-edge-notes-0")
        self.assertFalse(visible(closed, key="er-page"))
        self.expect_rendered(closed, key="home-quick-er-diagram")
        self.assertTrue(any(node.get("key") == row and node.get("focused") for node in closed["elements"]))
        self.assertEqual(self.db.read_bytes(), before)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--binary", required=True, type=Path)
    cli.add_argument("--artifacts", type=Path)
    cli.add_argument("--postgres-config", type=Path,
                     help="opt-in: private loopback PostgreSQL fixture config")
    args = cli.parse_args()
    run.BINARY = args.binary.resolve(strict=True)
    run.ARTIFACTS = args.artifacts
    if run.ARTIFACTS:
        run.ARTIFACTS.mkdir(parents=True, exist_ok=True)
    cases = [
        EmptyErJourney("test_empty_schema_er_opens_and_returns_to_home"),
        EmptyErJourney("test_collapsed_schema_database_menu_opens_owned_er_and_returns_focus"),
    ]
    if args.postgres_config is not None:
        from er_schema_menu_pg import PgErSchemaMenuJourney
        cases.append(PgErSchemaMenuJourney(
            "test_distinct_schema_menu_owns_exact_er_and_returns_focus",
            args.postgres_config,
        ))
    result = unittest.TextTestRunner(verbosity=2).run(unittest.TestSuite(cases))
    raise SystemExit(not result.wasSuccessful())
