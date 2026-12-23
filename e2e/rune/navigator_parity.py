"""Exercise the mounted Navigator's saved-connection actions on a disposable profile."""
import argparse
import hashlib
import hmac
import json
from pathlib import Path
import unittest

import run as native
from scenarios import fixture, tap, type_text, visible


class NavigatorParity(native.NativeJourneys):
    theme = "light"

    def setUp(self):
        super().setUp()
        fixture(self.store, self.db)
        self.base = json.loads(self.store.read_text(encoding="utf-8"))
        primary = self.base["connections"][0]
        primary.update(group="Sandbox", readOnly=True)
        self.base["connections"].extend([
            {**primary, "id": "review-copy", "name": "Review Copy"},
            {**primary, "id": "archive-local", "name": "Archive Local", "group": "Archive"},
        ])
        self.base["groups"] = ["Sandbox", "Archive"]
        self.store.write_text(json.dumps(self.base), encoding="utf-8")
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": self.theme}}), encoding="utf-8",
        )

    def saved_profiles(self):
        return json.loads(self.store.read_text(encoding="utf-8"))["connections"]

    def row_center(self, tree, row_key):
        node = next(
            node for node in tree["elements"]
            if node.get("key") == row_key and not node.get("exiting")
        )
        x, y, width, height = node["rect"]
        self.assertGreater(height, 0, row_key)
        return x + width / 2, y + height / 2

    def drag(self, at, tree, source, target, target_offset=0):
        x, y = self.row_center(tree, source)
        target_x, target_y = self.row_center(tree, target)
        return {
            "t": at, "type": "drag", "key": source,
            "dx": target_x - x, "dy": target_y - y + target_offset, "dur": .7,
        }

    def test_export_password_validation_cancel_and_encrypted_file(self):
        password = "fixture-only-password"
        destination = self.root / "portable.datazenconnection"
        password_field = "connection-share-dialog-password/value/input"
        confirm_field = "connection-share-dialog-confirm-password/value/input"
        submit = "connection-share-dialog-primary"
        notice = "result-message-dialog"
        opening = [
            tap(.6, "navigator-export"),
            tap(1.2, password_field), type_text(1.4, password),
        ]
        before = self.store.read_bytes()
        invalid = self.replay([
            *opening, tap(2.3, confirm_field), type_text(2.5, "different"),
            tap(3.1, submit),
        ], until=4.0)
        self.expect_rendered(invalid, key="connection-share-dialog")
        self.expect_rendered(invalid, text="Passwords do not match", within="connection-share-dialog")
        self.assertFalse(visible(invalid, key=notice))

        submit_valid = [
            *opening, tap(2.3, confirm_field), type_text(2.5, password),
            tap(3.5, submit),
        ]
        cancelled = self.replay([
            *submit_valid, {"t": 4.5, "type": "file-dialog-cancel"},
        ], until=5.7)
        self.assertFalse(visible(cancelled, key="connection-share-dialog"))
        self.assertFalse(visible(cancelled, key=notice))
        self.assertFalse(destination.exists())

        save = [*submit_valid, {"t": 4.5, "type": "file-dialog", "path": str(destination)}]
        size = "960x640" if self.theme == "light" else "1440x900"
        snapshot = self.artifacts / f"result-share-success-{self.theme}.png" if self.artifacts else None
        saved = self.replay(save, until=6.8, size=size, theme=self.theme, snap=snapshot)
        self.expect_rendered(saved, text="Exported 3 connection(s)", within=notice)
        self.assertFalse(visible(saved, key="connection-share-dialog"))
        self.assertFalse(visible(saved, key="result-message-copy", within=notice))
        rect = next(node["rect"] for node in saved["elements"]
                    if node.get("key") == notice and not node.get("exiting"))
        width, height = saved["viewport"]
        self.assertAlmostEqual(rect[0] + rect[2] / 2, width / 2, delta=2)
        self.assertAlmostEqual(rect[1] + rect[3] / 2, height / 2, delta=2)
        closed = self.replay([
            *save, {"t": 6.2, "type": "key", "name": "Escape"},
        ], until=7.1, size=size, theme=self.theme)
        self.assertFalse(visible(closed, key=notice))
        self.assertTrue(any(node.get("key") == "navigator-export" and node.get("focused")
                            for node in closed["elements"]), "focus should return to Navigator Export")
        blob = destination.read_bytes()
        self.assertEqual(blob[:2], bytes([3, 1]))
        self.assertGreater(len(blob), 66)
        auth_key = hashlib.pbkdf2_hmac("sha1", password.encode(), blob[10:18], 10000, 32)
        self.assertTrue(hmac.compare_digest(hmac.digest(auth_key, blob[:-32], "sha256"), blob[-32:]))
        for profile in self.base["connections"]:
            self.assertNotIn(profile["name"].encode(), blob)
        self.assertEqual(self.store.read_bytes(), before)

    def test_pin_is_a_shortcut_and_unpin_persists(self):
        row = "nav-conn-review-copy"
        shortcut = "nav-conn-pinned-review-copy"
        menu = {"t": .7, "type": "secondary-click", "key": row}
        pinned = self.replay([
            menu, tap(1.2, "navigator-manage-connection"), tap(1.9, "navigator-pin-connection"),
        ], until=2.8)
        self.expect_rendered(pinned, key=row)
        self.expect_rendered(pinned, key="nav-tree-section-pinned")
        configs = self.saved_profiles()
        self.assertTrue(configs[1]["pinned"])
        self.assertEqual(configs[1]["group"], "Sandbox")
        self.assertEqual([config["id"] for config in configs],
                         [config["id"] for config in self.base["connections"]])
        restarted = self.replay([], until=1.3)
        self.expect_rendered(restarted, key=shortcut)
        self.expect_rendered(restarted, key=row)
        unpin = {"t": .7, "type": "secondary-click", "key": shortcut}
        unpinned = self.replay([
            unpin, tap(1.2, "navigator-manage-connection"), tap(1.9, "navigator-unpin-connection"),
        ], until=2.8)
        self.assertFalse(visible(unpinned, key=shortcut))
        self.expect_rendered(unpinned, key=row)
        self.assertFalse(self.saved_profiles()[1].get("pinned", False))
        self.assertEqual(self.saved_profiles()[1]["group"], "Sandbox")

    def test_drag_reorders_and_moves_connections_across_folders(self):
        primary = "nav-conn-e2e-sqlite"
        copy = "nav-conn-review-copy"
        archive = "nav-conn-archive-local"
        sandbox = "nav-folder-" + "Sandbox".encode().hex()
        initial = self.replay([], until=1.3)
        self.assertLess(self.row_center(initial, primary)[1], self.row_center(initial, copy)[1])

        reordered = self.replay([
            self.drag(1.0, initial, copy, primary, -9),
        ], until=2.8)
        self.assertLess(self.row_center(reordered, copy)[1], self.row_center(reordered, primary)[1])
        self.assertEqual([profile["id"] for profile in self.saved_profiles()],
                         ["review-copy", "e2e-sqlite", "archive-local"])

        moved = self.replay([
            self.drag(1.0, reordered, archive, sandbox),
        ], until=2.8)
        self.assertLess(self.row_center(moved, primary)[1], self.row_center(moved, archive)[1])
        self.assertEqual(self.saved_profiles()[2]["group"], "Sandbox")
        restarted = self.replay([], until=1.3)
        self.assertLess(self.row_center(restarted, copy)[1], self.row_center(restarted, primary)[1])
        self.assertLess(self.row_center(restarted, primary)[1], self.row_center(restarted, archive)[1])


class NavigatorParityDark(NavigatorParity):
    theme = "dark"

    def test_import_cancel_wrong_password_success_and_focus_return(self):
        archive = Path(__file__).resolve().parents[1] / "fixtures" / "r06-dark-connection-share.datazenconnection"
        self.assertTrue(archive.is_file(), "the synthetic encrypted R06 fixture must exist")
        before_store = self.store.read_bytes()
        before_database = self.db.read_bytes()
        baseline_ids = sorted(profile["id"] for profile in self.saved_profiles())
        fixture_ids = ["r06-dark-fixture-1", "r06-dark-fixture-2", "r06-dark-fixture-3"]
        self.assertTrue(set(baseline_ids).isdisjoint(fixture_ids))
        chooser = [tap(.5, "import-connections"), tap(1.6, "connection-share-dialog-primary")]

        cancelled = self.replay(
            [*chooser, {"t": 2.5, "type": "file-dialog-cancel"}],
            size="960x640", theme=self.theme, until=3.6,
        )
        self.expect_rendered(cancelled, key="connection-share-dialog-primary")
        self.assertFalse(visible(cancelled, key="import-selected-file"))
        self.assertFalse(visible(cancelled, key="import-password-input"))
        self.assertEqual((self.store.read_bytes(), self.db.read_bytes()), (before_store, before_database))

        escaped = self.replay(
            [*chooser, {"t": 2.5, "type": "file-dialog-cancel"},
             {"t": 3.1, "type": "key", "name": "Escape"}],
            size="960x640", theme=self.theme, until=4.0,
        )
        self.assertFalse(visible(escaped, key="connection-import-fields"))
        self.assertTrue(any(node.get("key") == "import-connections" and node.get("focused")
                            and not node.get("exiting") for node in escaped["elements"]))
        self.assertEqual((self.store.read_bytes(), self.db.read_bytes()), (before_store, before_database))

        selected = [*chooser, {"t": 2.5, "type": "file-dialog", "path": str(archive)}]
        wrong_password = self.replay(
            [*selected, tap(3.6, "import-password-input"), type_text(3.8, "wrong-password"),
             tap(4.7, "connection-share-dialog-primary")],
            size="960x640", theme=self.theme, until=5.8,
        )
        self.expect_rendered(wrong_password, key="result-message-dialog")
        self.assertEqual((self.store.read_bytes(), self.db.read_bytes()), (before_store, before_database))

        imported = self.replay(
            [*selected, tap(3.6, "import-password-input"), type_text(3.8, "fixture-only-password"),
             tap(4.7, "connection-share-dialog-primary")],
            size="960x640", theme=self.theme, until=5.8,
            snap=(self.artifacts / "r06-connection-import-dark.png" if self.artifacts else None),
        )
        self.expect_rendered(imported, key="result-message-text")
        success_text = next(
            node["text"] for node in imported["elements"]
            if node.get("key") == "result-message-text" and node.get("text")
        )
        self.assertTrue(success_text.startswith("Imported 3 new"), success_text)
        imported_ids = sorted(profile["id"] for profile in self.saved_profiles())
        self.assertEqual(imported_ids, sorted([*baseline_ids, *fixture_ids]))
        self.assertEqual(self.db.read_bytes(), before_database)

        closed = self.replay(
            [*selected, tap(3.6, "import-password-input"), type_text(3.8, "fixture-only-password"),
             tap(4.7, "connection-share-dialog-primary"),
             {"t": 5.0, "type": "key", "name": "Escape"}],
            size="960x640", theme=self.theme, until=5.8,
        )
        self.assertFalse(visible(closed, key="result-message-dialog"))
        self.assertTrue(any(node.get("key") == "import-connections" and node.get("focused")
                            and not node.get("exiting") for node in closed["elements"]))
        self.assertEqual(self.db.read_bytes(), before_database)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--artifacts", type=Path)
    args, tests = parser.parse_known_args()
    native.BINARY = args.binary.resolve(strict=True)
    native.ARTIFACTS = args.artifacts
    if native.ARTIFACTS:
        native.ARTIFACTS.mkdir(parents=True, exist_ok=True)
    unittest.main(argv=[__file__, *(tests or [
        "NavigatorParity.test_export_password_validation_cancel_and_encrypted_file",
        "NavigatorParity.test_pin_is_a_shortcut_and_unpin_persists",
        "NavigatorParity.test_drag_reorders_and_moves_connections_across_folders",
    ])], verbosity=2)
