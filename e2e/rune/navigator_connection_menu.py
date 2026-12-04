"""Native mounted Navigator connection menu, stock headless, no OS clipboard."""
import argparse
import json
import re
from pathlib import Path
import unittest

import run as native
from offline import key
from scenarios import fixture, tap, visible


class NavigatorConnectionMenuJourney(native.NativeJourneys):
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
    result = unittest.TextTestRunner(verbosity=2).run(unittest.TestSuite([
        NavigatorConnectionMenuJourney("test_copy_name_opens_at_saved_row_without_opening_connection")
    ]))
    raise SystemExit(0 if result.wasSuccessful() and result.testsRun == 1 and not result.skipped else 1)
