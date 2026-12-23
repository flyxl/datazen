"""Use the real Native Settings delete path on isolated catalog and profile files."""
import json
import os
import unittest

from offline import key
from scenarios import tap, visible


class SavedSshDeleteJourney:
    @unittest.skipUnless(os.name == "posix", "Native file-backed SSH deletion requires sidecar locks")
    def test_saved_ssh_delete_reviews_exact_references_and_refuses_stale_or_busy_stores(self):
        import fcntl

        settings = self.root / "settings.json"
        settings.write_text('{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8")
        catalog = self.root / "tunnels.json"
        target = {"id": "reviewed", "name": "Reviewed SSH", "kind": "ssh",
                  "ssh": {"enabled": True, "host": "localhost", "port": 22,
                          "username": "fixture", "authMethod": "agent"}}
        neighbor = dict(target, id="neighbor", name="Independent SSH")
        orphan = dict(target, id="orphan", name="Unreferenced SSH")
        catalog.write_text(json.dumps([target, neighbor, orphan]), encoding="utf-8")
        profiles = {"connections": [
            {"id": "used", "name": "Affected connection", "databaseType": "sqlite",
             "tunnelId": "reviewed", "tunnelKind": "ssh", "future": {"keep": 3}},
            {"id": "used-two", "name": "Second affected connection", "databaseType": "sqlite",
             "tunnelId": "reviewed", "tunnelKind": "ssh"},
            {"id": "unrelated", "name": "Independent connection", "databaseType": "sqlite",
             "tunnelId": "neighbor", "tunnelKind": "ssh"},
            {"id": "direct", "name": "Direct connection", "databaseType": "sqlite"},
        ], "future": ["keep"]}
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        original = {path: path.read_bytes() for path in (catalog, self.store)}
        entry = [tap(.5, "rail-settings"), tap(1.4, "settings-nav-tunnels")]
        ask = [*entry, tap(2.4, "tunnel-delete-reviewed")]
        confirm = tap(4, "tunnel-delete-confirm")

        snap = self.artifacts / "ssh-delete-light-960.png" if self.artifacts else None
        review = self.replay(ask, until=3.6, size="960x640", snap=snap)
        self.expect_rendered(review, key="tunnel-delete-affected-0", text="Affected connection")
        self.expect_rendered(review, key="tunnel-delete-affected-1", text="Second affected connection")
        self.assertFalse(visible(review, text="Independent connection", within="tunnel-delete-dialog"))
        cancelled = self.replay([*ask, key(4, "Escape")], until=5, size="960x640")
        self.assertFalse(visible(cancelled, key="tunnel-delete-dialog"))
        self.assertTrue(any(n.get("key") == "tunnel-delete-reviewed" and n.get("focused")
                            for n in cancelled["elements"]))
        for path, expected in original.items():
            self.assertEqual(path.read_bytes(), expected)

        settings.write_text('{"ui":{"language":"en","themeMode":"dark"}}', encoding="utf-8")
        amended = json.loads(original[self.store])
        amended["connections"][3]["tunnelId"] = "reviewed"
        amended["connections"][3]["tunnelKind"] = "ssh"
        amended_bytes = json.dumps(amended).encode()
        def add_reference():
            self.store.write_bytes(amended_bytes)

        stale = self.replay([
            *ask, {"t": 3.5, "type": "mark", "name": "add-reference"}, confirm,
        ], until=5, size="1440x900", theme="dark", marker_callbacks={"add-reference": add_reference})
        self.expect_rendered(stale, key="tunnel-delete-error")
        self.assertEqual(self.store.read_bytes(), amended_bytes)
        self.assertEqual(catalog.read_bytes(), original[catalog])
        self.store.write_bytes(original[self.store])

        lock = self.store.with_name(self.store.name + ".lock").open("a+b")
        self.addCleanup(lock.close)
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            busy = self.replay([*ask, confirm], until=5, size="1440x900", theme="dark")
            self.expect_rendered(busy, key="tunnel-delete-error")
            for path, expected in original.items():
                self.assertEqual(path.read_bytes(), expected)
        finally:
            fcntl.flock(lock, fcntl.LOCK_UN)

        snap = self.artifacts / "ssh-delete-dark-1440.png" if self.artifacts else None
        opened = self.replay(ask, until=3.6, size="1440x900", theme="dark", snap=snap)
        self.expect_rendered(opened, key="tunnel-delete-affected-0", text="Affected connection")
        deleted = self.replay([*ask, confirm], until=5, size="1440x900", theme="dark")
        self.assertFalse(visible(deleted, key="tunnel-delete-dialog"))
        self.assertFalse(visible(deleted, key="tunnel-row-reviewed"))
        self.expect_rendered(deleted, key="tunnel-row-neighbor")
        self.assertTrue(any(n.get("key") == "tunnel-ssh-create" and n.get("focused")
                            for n in deleted["elements"]))
        self.assertEqual(json.loads(catalog.read_bytes()), [neighbor, orphan])
        for changed in profiles["connections"][:2]:
            changed.pop("tunnelId")
            changed.pop("tunnelKind")
        self.assertEqual(json.loads(self.store.read_bytes()), profiles)
        again = self.replay(entry, until=3, size="1440x900", theme="dark")
        self.assertFalse(visible(again, key="tunnel-row-reviewed"))
        self.expect_rendered(again, key="tunnel-row-neighbor")
        saved_profiles = self.store.read_bytes()
        ask_orphan = [*entry, tap(2.4, "tunnel-delete-orphan")]
        without_refs = self.replay(ask_orphan, until=3.6, size="1440x900", theme="dark")
        self.expect_rendered(without_refs, key="tunnel-delete-no-references")
        keyboard_deleted = self.replay([
            *ask_orphan, key(3.8, "Tab"), key(4.2, "Tab"), key(4.6, "Enter"),
        ], until=5.7, size="1440x900", theme="dark")
        self.assertFalse(visible(keyboard_deleted, key="tunnel-delete-dialog"))
        self.assertEqual(json.loads(catalog.read_bytes()), [neighbor])
        self.assertEqual(self.store.read_bytes(), saved_profiles)
