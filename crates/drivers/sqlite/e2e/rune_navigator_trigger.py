"""Open a SQLite trigger definition through the mounted Native Navigator."""
import argparse
import json
from pathlib import Path
import sqlite3
import sys
import unittest

ROOT = Path(__file__).resolve().parents[4]
sys.path.insert(0, str(ROOT / "e2e" / "rune"))
import run as native
from scenarios import fixture, tap, visible


class TriggerJourney(native.NativeJourneys):
    def test_real_sqlite_trigger_branch_and_definition(self):
        fixture(self.store, self.db)
        profiles = json.loads(self.store.read_text(encoding="utf-8"))
        profiles["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        with sqlite3.connect(self.db) as db:
            db.executescript("""
                CREATE TRIGGER customers_audit AFTER INSERT ON customers
                BEGIN
                    SELECT new.id;
                END;
            """)
            before = tuple(db.iterdump())

        category = "tree-category-e2e-sqlite::main::main::trigger"
        leaf = "tree-trigger-customers_audit"
        connect = tap(.55, "conn-open-e2e-sqlite")
        collapsed = self.replay([connect], until=2.5)
        self.expect_rendered(collapsed, key=category, within="datazen-navigator")
        self.expect_rendered(collapsed, text="Triggers", within=category)
        self.assertFalse(visible(collapsed, key=leaf))

        opened = [connect, tap(2.7, category)]
        definition = self.replay([*opened, tap(3.7, leaf), tap(5.2, "db-object-refresh")],
                                 until=6.5)
        self.expect_rendered(definition, key=leaf, within="datazen-navigator")
        self.expect_rendered(definition, key="db-object-title", text="Triggers · customers_audit")
        ddl = next(node for node in definition["elements"] if node.get("key") == "db-object-ddl-ddl")
        self.assertIn("CREATE TRIGGER customers_audit AFTER INSERT ON customers", ddl.get("text", ""))
        self.assertIn("SELECT new.id", ddl.get("text", ""))
        self.assertFalse(visible(definition, key="navigator-actions"))

        popup = self.replay([
            *opened, {"t": 3.7, "type": "secondary-click", "key": leaf},
        ], until=4.7)
        self.expect_rendered(popup, text="Copy Name", within="navigator-trigger-context-menu")
        self.assertFalse(visible(popup, key="db-object-view"))
        with sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True) as db:
            self.assertEqual(tuple(db.iterdump()), before)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--artifacts", type=Path)
    args = parser.parse_args()
    native.BINARY = args.binary.resolve(strict=True)
    native.ARTIFACTS = args.artifacts
    if native.ARTIFACTS:
        native.ARTIFACTS.mkdir(parents=True, exist_ok=True)
    unittest.main(argv=[__file__, "TriggerJourney.test_real_sqlite_trigger_branch_and_definition"],
                  verbosity=2)
