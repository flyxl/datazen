"""Dark production Native journey for the saved Navigator object filter."""
import argparse
import json
import re
import sqlite3
from contextlib import closing
from pathlib import Path
import unittest

import run as native
from offline import key
from scenarios import fixture, tap, type_text, visible


class ObjectFilterJourney(native.NativeJourneys):
    def test_dark_saved_object_filter_opens_cancels_saves_and_reloads(self):
        fixture(self.store, self.db)
        with closing(sqlite3.connect(self.db)) as connection, connection:
            connection.execute("CREATE TABLE app_users (id INTEGER PRIMARY KEY, name TEXT)")
            connection.execute("CREATE TABLE legacy_users (id INTEGER PRIMARY KEY, name TEXT)")
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en","themeMode":"dark"}}', encoding="utf-8"
        )
        database_before = self.db.read_bytes()
        profiles_before = json.loads(self.store.read_text(encoding="utf-8"))

        row = "nav-conn-e2e-sqlite"
        menu = "navigator-connection-context"
        context = [{"t": 1.5, "type": "secondary-click", "key": row}]
        opened_menu = self.replay(context, until=2.4, size="960x640", theme="dark")
        label = next(
            node for node in opened_menu["elements"]
            if node.get("text") == "Connection" and f"/{menu}-menu/" in node["path"]
        )
        parent = re.search(rf"/({menu}-item\d+)/", label["path"]).group(1)
        filter_item = f"{parent}-sub-item1"
        hovered = [*context, {"t": 2.2, "type": "move", "key": parent}]
        submenu = self.replay(hovered, until=3.1, size="960x640", theme="dark")
        self.expect_rendered(submenu, key=filter_item)
        self.expect_rendered(submenu, within=filter_item, text="Object Filter")

        cancelled = self.replay(
            [
                *context,
                {"t": 2.2, "type": "move", "key": parent},
                tap(2.9, filter_item),
                key(5.0, "Escape"),
            ],
            until=5.8,
            size="960x640",
            theme="dark",
        )
        self.assertFalse(visible(cancelled, key="object-filter-dialog"))
        self.assertTrue(
            any(node.get("key") == row and node.get("focused") for node in cancelled["elements"]),
            "Escape closes the modal and restores focus to its saved-connection origin",
        )
        self.assertEqual(json.loads(self.store.read_text(encoding="utf-8")), profiles_before)

        saved_and_reopened = self.replay(
            [
                *context,
                {"t": 2.2, "type": "move", "key": parent},
                tap(2.9, filter_item),
                tap(4.0, "object-filter-include"),
                type_text(4.2, "app_*"),
                tap(5.4, "object-filter-save"),
                {"t": 6.4, "type": "secondary-click", "key": row},
                {"t": 7.1, "type": "move", "key": parent},
                tap(7.7, filter_item),
            ],
            until=9.8,
            size="960x640",
            theme="dark",
        )
        self.expect_rendered(saved_and_reopened, key="object-filter-dialog")
        self.expect_rendered(saved_and_reopened, key="object-filter-include")
        profile = json.loads(self.store.read_text(encoding="utf-8"))["connections"][0]
        self.assertEqual(
            profile.get("options", {}).get("objectFilter", {}).get("tableNameInclude"), "app_*"
        )
        self.assertEqual(self.db.read_bytes(), database_before, "filtering is profile-only")

        wide = self.replay(
            [
                *context,
                {"t": 2.2, "type": "move", "key": parent},
                tap(2.9, filter_item),
            ],
            until=4.8,
            size="1440x900",
            theme="dark",
        )
        self.expect_rendered(wide, key="object-filter-dialog")
        dialog = next(node for node in wide["elements"] if node.get("key") == "object-filter-dialog")
        x, y, width, height = dialog["rect"]
        self.assertGreater(width, 0)
        self.assertGreater(height, 0)
        self.assertGreaterEqual(x, -0.5)
        self.assertGreaterEqual(y, -0.5)
        self.assertLessEqual(x + width, 1440.5)
        self.assertLessEqual(y + height, 900.5)
        self.assertEqual(self.db.read_bytes(), database_before)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--artifacts", type=Path)
    args = parser.parse_args()
    native.BINARY = args.binary.resolve(strict=True)
    native.ARTIFACTS = args.artifacts
    if native.ARTIFACTS:
        native.ARTIFACTS.mkdir(parents=True, exist_ok=True)
    result = unittest.TextTestRunner(verbosity=2).run(
        unittest.TestSuite(
            [ObjectFilterJourney("test_dark_saved_object_filter_opens_cancels_saves_and_reloads")]
        )
    )
    raise SystemExit(0 if result.wasSuccessful() and not result.skipped else 1)
