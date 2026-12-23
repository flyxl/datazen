"""Exercise the actual saved SSH editor with an isolated encrypted catalog."""
import json

from offline import key
from scenarios import tap, visible


def paste(at, field, value):
    return [tap(at, field), key(at + .1, "a", cmd=True),
            {"t": at + .2, "type": "paste", "text": value}]


class SavedSshEditorJourney:
    def test_saved_ssh_password_and_private_key_jump_keep_secrets_on_edit(self):
        settings = self.root / "settings.json"
        settings.write_text('{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8")
        catalog = self.root / "tunnels.json"
        key_path = self.root / "fixture-key"
        key_path.write_bytes(b"unused file-picker fixture")
        password = "fixture-target-ssh-credential"
        passphrase = "fixture-jump-key-credential"
        entry = [tap(.5, "rail-settings"), tap(1.4, "settings-nav-tunnels")]
        create = [*entry, tap(2.4, "tunnel-ssh-create")]
        def snap(name):
            return self.artifacts / f"saved-ssh-{name}.png" if self.artifacts else None

        opened = self.replay(create, until=3.1, size="960x640", snap=snap("light-960"))
        self.expect_rendered(opened, key="tunnel-ssh-dialog")
        target = [
            *create, *paste(3.2, "tunnel-ssh-name", "Saved SSH fixture"),
            *paste(4, "new-conn-ssh-host", "127.0.0.1"),
            *paste(4.8, "new-conn-ssh-username", "target"),
            {"t": 5.3, "type": "wheel", "key": "tunnel-ssh-dialog-body", "dy": -340},
            *paste(5.6, "new-conn-ssh-password", password),
        ]
        cancelled = self.replay([*target, key(6.4, "Escape")], until=7.5, size="960x640")
        self.assertFalse(visible(cancelled, key="tunnel-ssh-dialog"))
        self.assertTrue(any(n.get("key") == "tunnel-ssh-create" and n.get("focused")
                            for n in cancelled["elements"]))
        self.assertFalse(catalog.exists())

        with_jump = [
            *target, tap(6.4, "new-conn-ssh-jump-toggle"),
            {"t": 7, "type": "wheel", "key": "tunnel-ssh-dialog-body", "dy": -520},
            *paste(7.7, "new-conn-ssh-jump-host", "localhost"),
            *paste(8.5, "new-conn-ssh-jump-username", "jump"),
            tap(9.3, "new-conn-ssh-jump-auth-private_key"),
            {"t": 9.9, "type": "wheel", "key": "tunnel-ssh-dialog-body", "dy": -520},
            tap(10.6, "new-conn-ssh-jump-key-path-browse"),
            {"t": 11.2, "type": "file-dialog", "path": str(key_path)},
            *paste(12, "new-conn-ssh-jump-passphrase", passphrase),
        ]
        saved = self.replay([*with_jump, tap(13, "tunnel-ssh-save")], until=14, size="1440x900")
        self.assertFalse(visible(saved, key="tunnel-ssh-dialog"))
        original = catalog.read_bytes()
        self.assertNotIn(password.encode(), original)
        self.assertNotIn(passphrase.encode(), original)
        [row] = json.loads(original)
        ssh = row["ssh"]
        jump = ssh["jump"]
        self.assertEqual(ssh["authMethod"], "password")
        self.assertEqual(jump["authMethod"], "private_key")
        self.assertEqual(jump["privateKeyPath"], str(key_path))
        self.assertTrue(ssh["password"])
        self.assertTrue(jump["passphrase"])

        settings.write_text('{"ui":{"language":"en","themeMode":"dark"}}', encoding="utf-8")
        edit = [*entry, tap(2.4, "tunnel-ssh-edit-" + row["id"])]
        reopened = self.replay(edit, until=3.5, size="1440x900", theme="dark", snap=snap("dark-1440"))
        self.expect_rendered(reopened, key="tunnel-ssh-dialog")
        self.assertNotIn(password, json.dumps(reopened))
        self.assertNotIn(passphrase, json.dumps(reopened))
        edited = self.replay([
            *edit, *paste(3.6, "new-conn-ssh-port", "2222"), tap(4.7, "tunnel-ssh-save"),
        ], until=5.8, size="1440x900", theme="dark")
        self.assertFalse(visible(edited, key="tunnel-ssh-dialog"))
        [updated] = json.loads(catalog.read_bytes())
        self.assertEqual(updated["id"], row["id"])
        self.assertEqual(updated["ssh"]["port"], 2222)
        self.assertEqual(updated["ssh"]["password"], ssh["password"])
        self.assertEqual(updated["ssh"]["jump"], jump)

        agent = self.replay([
            *edit, tap(3.6, "new-conn-ssh-auth-agent"), tap(4.3, "new-conn-ssh-jump-toggle"),
            tap(5.1, "tunnel-ssh-save"),
        ], until=6.2, size="1440x900", theme="dark")
        self.assertFalse(visible(agent, key="tunnel-ssh-dialog"))
        [updated] = json.loads(catalog.read_bytes())
        self.assertEqual(updated["id"], row["id"])
        self.assertEqual(updated["ssh"]["authMethod"], "agent")
        self.assertNotIn("password", updated["ssh"])
        self.assertNotIn("jump", updated["ssh"])
