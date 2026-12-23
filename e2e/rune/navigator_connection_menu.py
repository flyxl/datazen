"""Native mounted Navigator connection menu, stock headless, no OS clipboard."""
import argparse
import json
import re
import sqlite3
from pathlib import Path
import unittest
from contextlib import closing

import run as native
from offline import key
from scenarios import desktop_backdrop, fixture, tap, visible


class NavigatorConnectionMenuJourney(native.NativeJourneys):
    def test_data_sync_prefills_the_selected_saved_source(self):
        fixture(self.store, self.db)
        other = self.root / "source-b.sqlite"
        with closing(sqlite3.connect(other)) as connection, connection:
            connection.execute("CREATE TABLE source_b(id INTEGER PRIMARY KEY)")
        profiles = json.loads(self.store.read_bytes())
        source = profiles["connections"][0]
        source.update(name="Shared display name", readOnly=True)
        profiles["connections"].append({**source, "id": "source-b", "database": str(other)})
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        (self.root / "settings.json").write_text('{"ui":{"language":"en","themeMode":"light"}}')
        before = {path: path.read_bytes() for path in (self.store, self.db, other)}

        backdrop = desktop_backdrop(self.root)
        child = "data-sync-singleton"
        opened_table = [tap(.5, "conn-open-e2e-sqlite"), tap(2.7, "tree-table-customers")]

        def context(t, source_id):
            return {"t": t, "type": "secondary-click", "key": f"nav-conn-{source_id}"}

        def menu_item(source_id):
            popup = self.replay([*opened_table, context(3.7, source_id)], until=4.4)
            action = next(node for node in popup["elements"]
                          if node.get("key") == "navigator-data-sync" and not node.get("exiting"))
            return re.search(r"/(navigator-connection-context-item\d+)/", action["path"]).group(1)

        action_a, action_b = map(menu_item, ("e2e-sqlite", "source-b"))
        actions = [
            *opened_table, context(3.7, "e2e-sqlite"), tap(4.5, action_a),
            tap(6.0, "data-sync-target-connection-field-trigger"),
            tap(6.6, "data-sync-target-connection-field-scroll-area/scroll/rows/option1"),
            {"t": 8.0, "window": "main"}, context(8.4, "source-b"), tap(9.1, action_b),
            {"t": 10.6, "close_request": True},
            context(11.6, "source-b"), tap(12.3, action_b),
        ]
        tree = self.replay(actions, until=14.6, desktop=backdrop, window=child,
                           theme="light", checkpoints=(7.7, 10.3, 11.3))
        opened, duplicate, closed = [
            json.loads((self.root / f"tree.{i}.json").read_bytes()) for i in range(3)
        ]

        for frame, label in ((opened, "Shared display name (sqlite)"),
                             (duplicate, "Shared display name (sqlite)"),
                             (tree, "Shared display name (2) (sqlite)")):
            self.expect_rendered(frame, text=label, within="data-sync-source")
            self.expect_rendered(frame, text="main", within="data-sync-source-database")
            live = [w for w in frame["windows"] if w["key"] == child and w["visible"]]
            self.assertEqual(len(live), 1)
            self.assertTrue(live[0]["focused"])
        for frame in (opened, duplicate):
            self.expect_rendered(frame, text="Shared display name (2) (sqlite)", within="data-sync-target")
            self.expect_rendered(frame, text="main", within="data-sync-target-database")
        self.expect_rendered(tree, text="Select target", within="data-sync-target")
        self.assertEqual(len([w for w in duplicate["windows"] if w["key"] == child]), 1)
        self.assertTrue(any(w["key"] == "main" and w["focused"] for w in closed["windows"]))
        self.assertFalse(any(w["key"] == child and w["visible"] for w in closed["windows"]))
        self.assertEqual(len([w for w in tree["windows"] if w["key"] == child]), 2)

        parent = self.replay(actions, until=14.6, desktop=backdrop, window="main", theme="light")
        self.expect_rendered(parent, text="fixture-ada", within="cell-0-1")

        for path, data in before.items():
            self.assertEqual(path.read_bytes(), data)

    def test_data_transfer_prefills_the_database_context_source(self):
        fixture(self.store, self.db)
        profiles = json.loads(self.store.read_bytes())
        profiles["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8"
        )
        before = {path: path.read_bytes() for path in (self.store, self.db)}

        prefix = [
            tap(.5, "conn-open-e2e-sqlite"),
            {"t": 2.7, "type": "secondary-click", "key": "tree-db-main"},
        ]
        popup = self.replay(prefix, until=3.25)
        action = next(
            node for node in popup["elements"]
            if node.get("text") == "Data Transfer"
            and "navigator-" in node["path"]
            and "-menu/" in node["path"]
        )
        item = re.search(r"/(navigator-[^/]+-item\d+)/", action["path"]).group(1)
        tree = self.replay(
            [*prefix, tap(3.4, item)],
            until=5.4,
            desktop=desktop_backdrop(self.root),
            window="data-transfer-singleton",
            theme="light",
        )

        self.expect_rendered(tree, key="data-transfer-source-connection-field-trigger")
        self.expect_rendered(tree, text="Rune SQLite E2E (sqlite)", within="data-transfer-source")
        self.expect_rendered(tree, text="main", within="data-transfer-source")
        self.assertFalse(
            visible(tree, text="Rune SQLite E2E (sqlite)", within="data-transfer-target")
        )
        self.assertTrue(
            any(window["key"] == "data-transfer-singleton" and window["visible"]
                for window in tree["windows"]),
            tree["windows"],
        )
        for path, data in before.items():
            self.assertEqual(path.read_bytes(), data)

    def test_database_and_schema_menus_open_the_migration_tools(self):
        fixture(self.store, self.db)
        profiles = json.loads(self.store.read_bytes())
        profiles["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        (self.root / "settings.json").write_text('{"ui":{"language":"en","themeMode":"light"}}')
        original = self.db.read_bytes()
        for row, action, form_key, source_table_key in (
            ("tree-db-main", "Data Transfer", "native-transfer-review", "native-transfer-source-pick-table-customers"),
            ("tree-db-main", "Compare Schema", "native-schema-endpoints-card", "native-compare-source-pick-table-customers"),
            ("tree-db-main", "Compare Data", "native-sync-scope", "native-compare-source-pick-table-customers"),
        ):
            with self.subTest(row=row, action=action):
                prefix = [tap(.5, "conn-open-e2e-sqlite"),
                          {"t": 2.7, "type": "secondary-click", "key": row}]
                popup = self.replay(prefix, until=3.25)
                label = next((node for node in popup["elements"] if node.get("text") == action
                              and "navigator-" in node["path"] and "-menu/" in node["path"]), None)
                self.assertIsNotNone(label, f"{action} missing from {row} menu")
                item = re.search(r"/(navigator-[^/]+-item\d+)/", label["path"]).group(1)
                window_or_fallback = self.replay([*prefix, tap(3.4, item)], until=5.4)
                self.expect_rendered(window_or_fallback, key=form_key)
                self.expect_rendered(window_or_fallback, key=source_table_key)
                self.assertFalse(visible(window_or_fallback, key=source_table_key.replace("-source-", "-target-")))
        self.assertEqual(self.db.read_bytes(), original)

    def test_copy_name_opens_at_saved_row_without_opening_connection(self):
        fixture(self.store, self.db)
        profiles = json.loads(self.store.read_text(encoding="utf-8"))
        original = profiles["connections"][0]
        original.update(name="同名 SQLite", readOnly=True)
        profiles["connections"].append({**original, "id": "same-name-decoy"})
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8"
        )
        before = self.store.read_bytes()
        db = self.db.read_bytes()
        menu = "navigator-connection-context"
        for row in ("nav-conn-e2e-sqlite", "nav-conn-same-name-decoy"):
            entry = [{"t": 1.5, "type": "secondary-click", "key": row}]
            popup = self.replay(entry, until=2.4)
            self.expect_rendered(popup, key=row)
            self.expect_rendered(popup, within=f"{menu}-menu", text="Connection")
            label = next(
                node for node in popup["elements"]
                if node.get("text") == "Connection" and f"/{menu}-menu/" in node["path"]
            )
            parent = re.search(rf"/({menu}-item\d+)/", label["path"]).group(1)
            item = f"{parent}-sub-item0"
            hovered = [*entry, {"t": 2.3, "type": "move", "key": parent}]
            submenu = self.replay(hovered, until=3.1)
            self.expect_rendered(submenu, key=item)
            self.expect_rendered(submenu, within=item, text="Copy Name")
            self.expect_rendered(submenu, within=f"{parent}-sub-item1", text="Object Filter")
            self.expect_rendered(popup, key="navigator-manage-connection")
            self.assertFalse(visible(popup, key="conn-toolbar-new-query"))
            self.expect_rendered(popup, key="tree-refresh")
            for event in (tap(3.25, item), key(3.25, "Escape")):
                closed = self.replay([*hovered, event], until=4.05)
                self.expect_rendered(closed, key=row)
                self.assertFalse(visible(closed, key=item))
                self.assertFalse(visible(closed, key="conn-toolbar-new-query"))
                self.expect_rendered(closed, key="tree-refresh")
        self.assertEqual(self.store.read_bytes(), before)
        self.assertEqual(self.db.read_bytes(), db)
        self.assertFalse((self.root / "query-history.json").exists())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--artifacts", type=Path)
    args = parser.parse_args()
    native.BINARY = args.binary.resolve(strict=True)
    native.ARTIFACTS = args.artifacts
    if native.ARTIFACTS:
        native.ARTIFACTS.mkdir(parents=True, exist_ok=True)
    suite = unittest.TestSuite([
        NavigatorConnectionMenuJourney("test_copy_name_opens_at_saved_row_without_opening_connection"),
        NavigatorConnectionMenuJourney("test_data_sync_prefills_the_selected_saved_source"),
        NavigatorConnectionMenuJourney("test_database_and_schema_menus_open_the_migration_tools"),
    ])
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    raise SystemExit(0 if result.wasSuccessful() and not result.skipped else 1)
