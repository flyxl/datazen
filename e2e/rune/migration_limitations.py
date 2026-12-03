"""First-open guidance through the stock Tools menu and the real settings port."""
import json

from scenarios import fixture, open_tool_steps, tap, visible


def key(t, name):
    return {"t": t, "type": "key", "name": name}


class MigrationLimitationsJourneys:
    def test_migration_limitations_remember_each_tool_independently(self):
        fixture(self.store, self.db)
        original_db = self.db.read_bytes()
        settings = self.root / "settings.json"
        baseline = {"ui": {"language": "en", "themeMode": "dark"}, "otherOwner": {"revision": 2}}
        settings.write_text(json.dumps(baseline))
        tools = (
            ("data-transfer", "native-tool-transfer", "datazen:transfer-limitations-dismissed",
             "Views, functions, triggers, and stored procedures are not migrated"),
            ("schema-diff", "native-tool-schema-diff", "datazen:schema-diff-limitations-dismissed",
             "Does not sync views, functions, triggers, or stored procedures"),
        )
        for tool, opener, pref, first in tools:
            with self.subTest(tool=tool):
                route = open_tool_steps(.5, 1.2, tool, dismiss_limitations=False)
                dialog = f"{tool}-limitations-dialog"
                checkbox = f"{tool}-limitations-dismiss"
                footer = f"{tool}-limitations-close"
                tree = self.replay(route, until=1.9, size="960x640")
                self.expect_rendered(tree, text="Current limitations", within=dialog)
                self.expect_rendered(tree, text=first, within=dialog)
                self.assertTrue(any(e.get("focused") and e.get("key") == dialog+"-close"
                                    for e in tree["elements"]))
                self.assertEqual(json.loads(settings.read_text()), baseline)
                canceled = self.replay([*route, tap(2, f"{dialog}-scrim"), key(2.5, "Escape")],
                                       until=2.9, size="960x640")
                self.assertFalse(visible(canceled, key=dialog))
                self.assertTrue(any(e.get("focused") and e.get("key") == opener
                                    for e in canceled["elements"]), "Escape returns focus")
                self.assertEqual(json.loads(settings.read_text()), baseline)
                # From the initial Close X, Tab reaches the checkbox, then
                # the footer Close. Space selects and Return confirms.
                keyboard = [*route, key(2, "Tab"), key(2.3, " ")]
                checked = self.replay(keyboard, until=2.55, size="960x640")
                self.expect_rendered(checked, key="mark", within=checkbox)
                self.assertEqual(json.loads(settings.read_text()), baseline, "only closing persists")
                closed = self.replay([*keyboard, key(2.7, "Tab"), key(3, "Enter")],
                                     until=3.5, size="960x640")
                self.assertFalse(visible(closed, key=dialog))
                self.assertTrue(any(e.get("focused") and e.get("key") == opener
                                    for e in closed["elements"]), "Close returns focus")
                baseline = {**baseline, pref: "1"}
                self.assertEqual(json.loads(settings.read_text()), baseline)
                reopened = self.replay(route, until=2)
                self.assertFalse(visible(reopened, key=dialog))
        self.assertEqual(self.db.read_bytes(), original_db)

    def test_migration_limitations_failed_write_closes_and_can_be_retried(self):
        fixture(self.store, self.db)
        settings = self.root / "settings.json"
        original = b'{"ui":{"language":"en"},"otherOwner":true}'
        settings.write_bytes(original)
        blocker = settings.with_suffix(".json.tmp")
        blocker.mkdir()
        tool = "data-transfer"
        route = open_tool_steps(.5, 1.2, tool, dismiss_limitations=False)
        dialog = f"{tool}-limitations-dialog"
        tree = self.replay([*route, tap(2, f"{tool}-limitations-dismiss"),
                            tap(2.4, f"{dialog}-close")], until=3)
        self.assertFalse(visible(tree, key=dialog))
        self.assertEqual(settings.read_bytes(), original)
        self.expect_rendered(self.replay(route, until=2), key=dialog)
        blocker.rmdir()
        tree = self.replay([*route, tap(2, f"{tool}-limitations-dismiss"),
                            tap(2.4, f"{tool}-limitations-close")], until=3)
        self.assertFalse(visible(tree, key=dialog))
        self.assertEqual(json.loads(settings.read_text()), {
            **json.loads(original), "datazen:transfer-limitations-dismissed": "1",
        })
