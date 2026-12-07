"""Real native replay for the legacy populated connections landing."""
import json
import os
import sqlite3
import sys
import unittest

from offline import fill, key
from scenarios import fixture, tap, visible


class ConnectionLandingJourney:
    def test_connection_import_ignores_picker_answer_from_dismissed_dialog(self):
        fixture(self.store, self.db)
        before = (self.store.read_bytes(), self.db.read_bytes())
        old_file = self.root / "retired-selection.tableplusconnection"
        current_file = self.root / "current-selection.tableplusconnection"
        # A picked file changes the dialog without running the parser.
        for path in (old_file, current_file):
            path.write_bytes(b"synthetic non-export fixture")
        base = [tap(.5, "import-connections"), tap(1.5, "connection-share-dialog-primary")]
        reopened = [*base, key(2.4, "Escape"), tap(3.1, "import-connections"),
                    {"t": 5, "type": "file-dialog", "path": str(old_file)}]
        stale = self.replay(reopened, until=6.05)
        self.expect_rendered(stale, key="connection-import-fields")
        for selector in ("import-selected-file", "import-password-input", "result-message-dialog"):
            self.assertFalse(visible(stale, key=selector))

        current = self.replay([*reopened, tap(6.2, "connection-share-dialog-primary"),
                               {"t": 7, "type": "file-dialog", "path": str(current_file)}],
                              until=8.2)
        self.expect_rendered(current, key="import-selected-file", text=current_file.name)
        self.expect_rendered(current, key="import-password-input")
        self.assertFalse(visible(current, key="result-message-dialog"))
        self.assertEqual((self.store.read_bytes(), self.db.read_bytes()), before)

    def test_connection_import_primary_opens_real_picker_without_importing(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text('{"ui":{"language":"en","themeMode":"light"}}',
                                                 encoding="utf-8")
        before = (self.store.read_bytes(), self.db.read_bytes())
        picked = self.root / "preview-only.tableplusconnection"
        picked.write_bytes(b"synthetic invalid export")
        chooser = [tap(.5, "import-connections"), tap(1.6, "connection-share-dialog-primary")]
        cancelled = self.replay([*chooser, {"t": 2.5, "type": "file-dialog-cancel"}], until=3.6)
        self.expect_rendered(cancelled, key="connection-share-dialog-primary")
        self.assertFalse(visible(cancelled, key="import-selected-file"))
        self.assertFalse(visible(cancelled, key="import-password-input"))
        selection = [*chooser, {"t": 2.5, "type": "file-dialog", "path": str(picked)}]
        picked_dialog = self.replay(selection, until=3.6)
        self.expect_rendered(picked_dialog, key="import-selected-file", text=picked.name)
        self.expect_rendered(picked_dialog, key="import-password-input")
        self.assertFalse(visible(picked_dialog, key="result-message-dialog"))
        invalid = self.replay([*selection, tap(3.6, "connection-share-dialog-primary")], until=4.6)
        self.expect_rendered(invalid, key="connection-import-error")
        rejected = self.replay([*selection, *fill(3.6, "import-password-input", "fixture phrase"),
                                tap(4.7, "connection-share-dialog-primary")], until=6.0)
        self.expect_rendered(rejected, key="result-message-dialog")
        self.assertEqual((self.store.read_bytes(), self.db.read_bytes()), before)

    def test_light_shell_caption_tracks_live_sqlite_and_settings_back(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8"
        )

        def caption(snapshot, text, chromium_reference_x):
            self.expect_rendered(snapshot, key="datazen-titlebar-label", text=text)
            x, _, width, _ = self._settled_rect(snapshot, "datazen-titlebar-label")
            sx, _, sw, _ = self._settled_rect(snapshot, "datazen-titlebar-title")
            self.assertAlmostEqual(x + width / 2, sx + sw / 2, delta=1)
            if sys.platform.startswith("linux"):
                # Fixed 1440x900 Chromium reference. A 5pt allowance keeps
                # the existing native menu and theme-control metrics intact.
                self.assertAlmostEqual(x + width / 2, chromium_reference_x, delta=5)

        home = self.replay([], until=2)
        self.expect_rendered(home, key="connections-home-title")
        caption(home, "Connections - DataZen", 723.5)
        actions = [tap(.5, "conn-open-e2e-sqlite")]
        active = self.replay(actions, until=3)
        self.expect_rendered(active, key="tree-table-customers")
        caption(active, "Rune SQLite E2E - SQLite - DataZen", 723.5)
        actions.append(tap(3.1, "rail-settings"))
        settings = self.replay(actions, until=4.3)
        self.expect_rendered(settings, key="settings-page")
        caption(settings, "Settings - DataZen", 739.5)
        actions.append(tap(4.4, "settings-back"))
        restored = self.replay(actions, until=5.8)
        self.expect_rendered(restored, key="tree-table-customers")
        caption(restored, "Rune SQLite E2E - SQLite - DataZen", 723.5)

    def test_legacy_connection_landing_actions_only_expose_query_after_real_connection(self):
        """Migrate EMPTY-001–004 through the ordinary Native connections landing."""
        fixture(self.store, self.db)
        saved_before = self.store.read_bytes()
        data_before = self.db.read_bytes()
        sql = "SELECT customer_name AS landing_row FROM customers WHERE id = 2;"
        def read_fixture():
            with sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True) as db:
                return (
                    db.execute(sql).fetchone()[0],
                    db.execute("SELECT * FROM customers ORDER BY id").fetchall(),
                    db.execute("SELECT name, sql FROM sqlite_schema ORDER BY name").fetchall(),
                )

        original = read_fixture()
        expected = original[0]

        waiting = self.replay([], until=1.0)
        self.expect_rendered(waiting, key="connections-home-title")
        self.expect_rendered(waiting, key="connections-home-subtitle")
        self.expect_rendered(waiting, key="conn-open-e2e-sqlite")
        self.expect_rendered(waiting, key="connection-new")
        self.expect_rendered(waiting, key="import-connections")
        self.assertFalse(visible(waiting, key="connections-empty"))
        self.assertFalse(visible(waiting, key="conn-toolbar-new-query"))

        new = [tap(1.0, "connection-new")]
        creating = self.replay(new, until=2.4)
        self.expect_rendered(creating, key="connection-name-input")
        self.expect_rendered(creating, key="connection-test")
        self.expect_rendered(creating, key="connection-save")
        self.assertFalse(visible(creating, key="connection-import-fields"))

        open_import = [*new, tap(2.7, "dialog-cancel"), tap(3.8, "import-connections")]
        importing = self.replay(open_import, until=5.3)
        self.expect_rendered(importing, key="connection-import-fields")
        self.expect_rendered(importing, key="import-formats-hint")
        self.expect_rendered(importing, key="connection-share-dialog-primary")
        self.assertFalse(visible(importing, key="connection-name-input"))

        dismissed = [*open_import, key(5.5, "Escape")]
        idle_again = self.replay(dismissed, until=7.0)
        self.expect_rendered(idle_again, key="connections-home-title")
        self.assertFalse(visible(idle_again, key="connection-import-fields"))
        self.assertFalse(visible(idle_again, key="conn-toolbar-new-query"))
        self.assertEqual(self.store.read_bytes(), saved_before)
        self.assertEqual(self.db.read_bytes(), data_before)

        connected = [*dismissed, tap(7.4, "conn-open-e2e-sqlite")]
        active = self.replay(connected, until=10.4)
        self.expect_rendered(active, key="conn-toolbar-new-query")
        self.expect_rendered(active, key="tree-table-customers")
        self.assertFalse(visible(active, key="connections-home-title"))
        self.assertFalse(visible(active, key="desktop-adapter-message"))

        result = self.replay([
            *connected, tap(10.8, "conn-toolbar-new-query"),
            *fill(11.8, "sql-editor-scroll", sql), tap(14.4, "sql-run"),
        ], until=16.2)
        self.expect_rendered(result, text="landing_row", within="result-workspace")
        self.expect_rendered(result, text=expected, within="result-workspace")
        # Opening a writable SQLite connection can change the journal-mode
        # header; assert no logical schema or data changes after the query.
        self.assertEqual(read_fixture(), original)

    def _new_folder_replay_fixture(self):
        fixture(self.store, self.db)
        document = json.loads(self.store.read_bytes())
        document["groups"] = ["Existing folder"]
        document["connections"][0].update(group="Existing folder", futureField={"keep": True})
        self.store.write_text(json.dumps(document), encoding="utf-8")
        settings = self.root / "settings.json"
        settings.write_text('{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8")
        return document, {p: p.read_bytes() for p in (self.store, self.db, settings)}

    def _new_folder_focused_input(self, tree, dialog):
        field = dialog + "-input"
        self.expect_rendered(tree, key=field)
        paths = [node["path"] for node in tree["elements"]
                 if node.get("key") == field and not node.get("exiting")]
        self.assertEqual(len(paths), 1)
        caret = [node for node in tree["elements"]
                 if node["path"] == paths[0] + "/value/input" and node.get("focusable")
                 and node.get("focused") and not node.get("exiting")]
        self.assertEqual(len(caret), 1, "opening New Folder must focus the real textbox")
        return caret[0]

    def test_native_navigator_new_folder_blank_dismiss_and_trimmed_enter(self):
        document, before = self._new_folder_replay_fixture()
        opener = "navigator-new-group"
        dialog = opener + "-dialog"
        old_row = "nav-folder-" + document["groups"][0].encode().hex()
        create = [tap(.8, opener)]

        def draft(text):
            return [*create, {"t": 1.65, "type": "paste", "text": text}]

        # Prove the whitespace reached the real bound editor, not an inert
        # key or the initial empty field.
        whitespace = "   "
        waiting = self.replay(draft(whitespace), until=2.5)
        self.assertEqual(self._new_folder_focused_input(waiting, dialog).get("text"), whitespace)
        self.assertEqual({p: p.read_bytes() for p in before}, before)

        for value in ("", whitespace):
            for submit in (key(2.7, "Enter"), tap(2.7, dialog + "-ok")):
                with self.subTest(value=value, route=submit["type"]):
                    closed = self.replay([*(draft(value) if value else create), submit], until=3.8)
                    self.assertFalse(visible(closed, key=dialog))
                    self.expect_rendered(closed, key=old_row)
                    self.assertEqual({p: p.read_bytes() for p in before}, before)

        for dismiss in (tap(2.7, dialog + "-cancel"), key(2.7, "Escape")):
            with self.subTest(dismiss=dismiss["type"]):
                closed = self.replay([*draft("Do not store"), dismiss], until=3.8)
                self.assertFalse(visible(closed, key=dialog))
                self.expect_rendered(closed, key=old_row)
                self.assertEqual({p: p.read_bytes() for p in before}, before)

        name = "New team 研究"
        new_row = "nav-folder-" + name.encode().hex()
        created = self.replay([*draft(f"  {name}  "), key(2.7, "Enter")], until=3.8)
        self.assertFalse(visible(created, key=dialog))
        self.expect_rendered(created, key=new_row)
        self.expect_rendered(created, key=old_row)
        document["groups"].append(name)
        created_bytes = self.store.read_bytes()
        self.assertEqual(json.loads(created_bytes), document)
        restarted = self.replay([], until=1.3)
        self.expect_rendered(restarted, key=new_row)
        self.expect_rendered(restarted, key=old_row)
        self.expect_rendered(restarted, key="nav-conn-e2e-sqlite")
        self.assertEqual(self.store.read_bytes(), created_bytes)
        for path, content in before.items():
            if path != self.store:
                self.assertEqual(path.read_bytes(), content)
        for suffix in ("-wal", "-shm", "-journal"):
            self.assertFalse(self.db.with_name(self.db.name + suffix).exists())

    def test_native_navigator_new_folder_returns_focus_to_real_trigger(self):
        _, before = self._new_folder_replay_fixture()
        opener = "navigator-new-group"
        dialog = opener + "-dialog"
        editing = [tap(.8, opener), {"t": 1.65, "type": "paste", "text": "Unsaved draft"}]

        waiting = self.replay(editing, until=2.5)
        self.assertEqual(self._new_folder_focused_input(waiting, dialog).get("text"), "Unsaved draft")
        self.assertEqual({p: p.read_bytes() for p in before}, before)
        for dismiss in (tap(2.7, dialog + "-cancel"), key(2.7, "Escape")):
            with self.subTest(dismiss=dismiss["type"]):
                closed = self.replay([*editing, dismiss], until=3.8)
                self.assertFalse(visible(closed, key=dialog))
                self.assertEqual({p: p.read_bytes() for p in before}, before)
                self.expect_rendered(closed, key=opener)
                self.assertTrue(
                    any(node.get("key") == opener and node.get("focusable")
                        and node.get("focused") and not node.get("exiting")
                        for node in closed["elements"]),
                    "focus must return to the real Navigator New Folder trigger",
                )

    def test_native_navigator_folder_create_rename_and_cancel_keep_real_members(self):
        fixture(self.store, self.db)
        document = json.loads(self.store.read_bytes())
        document["groups"] = ["old", "unrelated"]
        document["connections"][0].update(group="old", futureField={"keep": True})
        document["connections"].append(dict(document["connections"][0], id="other-id",
                                            name=document["connections"][0]["name"], group="unrelated"))
        document["connections"].append(dict(document["connections"][0], id="no-folder", group=None))
        self.store.write_text(json.dumps(document), encoding="utf-8")
        untouched = self.store.read_bytes()
        db_before = self.db.read_bytes()

        def row(name):
            return "nav-folder-" + name.encode().hex()

        def ask_rename(name):
            return [dict(tap(1.0, row(name)), button="secondary"),
                    tap(1.8, "navigator-folder-context-item2")]

        initial = self.replay([], until=1.2)
        for name in document["groups"]:
            self.expect_rendered(initial, key=row(name))
        for identifier in ("e2e-sqlite", "other-id", "no-folder"):
            self.expect_rendered(initial, key=f"nav-conn-{identifier}")
        cancel = self.replay([*ask_rename("old"),
                              *fill(2.4, "navigator-rename-group-dialog-input", "ignored"),
                              key(3.2, "Escape")], until=4.3)
        self.assertFalse(visible(cancel, key="navigator-rename-group-dialog"))
        self.assertEqual(self.store.read_bytes(), untouched)
        self.assertTrue(any(
            node.get("key") == row("old") and node.get("focused") and not node.get("exiting")
            for node in cancel["elements"]
        ), "cancelling a rename returns focus to the original group")

        create = self.replay([tap(.8, "navigator-new-group"),
                              *fill(1.6, "navigator-new-group-dialog-input", " new "),
                              tap(2.8, "navigator-new-group-dialog-ok")], until=3.8)
        self.expect_rendered(create, key=row("new"))
        self.expect_rendered(create, key="nav-conn-no-folder")
        document["groups"].append("new")
        self.assertEqual(json.loads(self.store.read_bytes()), document)

        # Rename into an existing group; the old member moves but the other
        # connection and all unknown profile fields survive.
        renamed = self.replay([*ask_rename("old"),
                               *fill(2.4, "navigator-rename-group-dialog-input", "new"),
                               tap(3.6, "navigator-rename-group-dialog-ok")], until=4.6)
        self.assertFalse(visible(renamed, key=row("old")))
        self.expect_rendered(renamed, key=row("new"))
        self.assertTrue(any(
            node.get("key") == row("new") and node.get("focused") and not node.get("exiting")
            for node in renamed["elements"]
        ), "renaming into an existing group moves focus to the surviving group")
        document["groups"] = ["new", "unrelated"]
        document["connections"][0]["group"] = "new"
        self.assertEqual(json.loads(self.store.read_bytes()), document)
        reopened = self.replay([], until=1.3)
        self.expect_rendered(reopened, key=row("new"))
        self.expect_rendered(reopened, key="nav-conn-other-id")
        self.assertEqual(self.db.read_bytes(), db_before)

    def _delete_group_fixture(self):
        fixture(self.store, self.db)
        document = json.loads(self.store.read_bytes())
        member = document["connections"][0]
        member.update(group="Team", readOnly=True, futureField={"keep": [1, 2]})
        document["connections"].extend([
            dict(member, id="second-member"),
            dict(member, id="decoy", group="team"),
        ])
        document["groups"] = ["Team", "team", "Empty"]
        self.store.write_text(json.dumps(document), encoding="utf-8")
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8"
        )
        return document

    def _open_group_delete(self, name):
        row = "nav-folder-" + name.encode().hex()
        return row, [dict(tap(.8, row), button="secondary"),
                     tap(1.75, "navigator-folder-context-item3")]

    def _expect_delete_focus(self, tree, target):
        self.assertTrue(any(node.get("key") == target and node.get("focusable")
                            and node.get("focused") and not node.get("exiting")
                            for node in tree["elements"]), f"Expected focus on {target}")

    def test_native_navigator_delete_group_retains_all_connections_through_restart(self):
        document = self._delete_group_fixture()
        untouched = self.store.read_bytes(), self.db.read_bytes()
        row, open_delete = self._open_group_delete("Team")
        dialog = "navigator-delete-group-dialog"
        narrow = {"size": "960x640"}
        review = self.replay(open_delete, until=2.45, **narrow)
        self.expect_rendered(review, key=dialog)
        self.expect_rendered(review, key=dialog + "-message-text", text=(
            'Are you sure you want to delete group "Team"? '
            'Connections in this group will be moved to ungrouped.'
        ))
        self.assertEqual((self.store.read_bytes(), self.db.read_bytes()), untouched)

        for dismiss in (tap(2.7, "confirm-dialog-cancel"), key(2.7, "Escape"),
                        tap(2.7, dialog + "-close")):
            with self.subTest(dismiss=dismiss):
                closed = self.replay([*open_delete, dismiss], until=3.45, **narrow)
                self.assertFalse(visible(closed, key=dialog))
                self._expect_delete_focus(closed, row)
                self.assertEqual((self.store.read_bytes(), self.db.read_bytes()), untouched)

        keyboard = [*open_delete, key(2.65, "Escape"), key(3.2, "ContextMenu"),
                    key(3.6, "Down"), key(3.9, "Down"), key(4.4, "Enter"),
                    key(5.0, "Tab"), key(5.3, "Tab")]
        ready = self.replay(keyboard, until=5.65, **narrow)
        self.expect_rendered(ready, key=dialog)
        self._expect_delete_focus(ready, "confirm-dialog-ok")
        self.assertEqual((self.store.read_bytes(), self.db.read_bytes()), untouched)
        deleted = self.replay([*keyboard, key(5.9, "Enter")], until=6.65, **narrow)
        self.assertFalse(visible(deleted, key=dialog))
        self.assertFalse(visible(deleted, key=row))
        self._expect_delete_focus(deleted, "nav-group-all")
        document["groups"].remove("Team")
        for member in document["connections"][:2]:
            del member["group"]
        self.assertEqual(json.loads(self.store.read_bytes()), document)

        empty, open_empty_delete = self._open_group_delete("Empty")
        deleted = self.replay([*open_empty_delete, tap(2.7, "confirm-dialog-ok")], until=3.45, **narrow)
        self.assertFalse(visible(deleted, key=empty))
        document["groups"].remove("Empty")
        saved = self.store.read_bytes()
        self.assertEqual(json.loads(saved), document)
        restarted = self.replay([], until=1.2, **narrow)
        self.assertFalse(visible(restarted, key=row))
        self.assertFalse(visible(restarted, key=empty))
        for identifier in ("e2e-sqlite", "second-member", "decoy"):
            self.expect_rendered(restarted, key=f"nav-conn-{identifier}")
        self.assertEqual((self.store.read_bytes(), self.db.read_bytes()), (saved, untouched[1]))

    @unittest.skipUnless(os.name == "posix", "replay markers require a POSIX pipe")
    def test_native_navigator_delete_group_refuses_stale_review_and_denied_write(self):
        document = self._delete_group_fixture()
        row, open_delete = self._open_group_delete("Team")
        dialog = "navigator-delete-group-dialog"
        failure = dialog + "-description"
        sidecar = self.store.with_name(self.store.name + ".lock")
        db_before = self.db.read_bytes()
        updated = self.store.read_bytes()

        def add_late_member():
            nonlocal updated
            document["connections"].append(dict(document["connections"][0], id="late-member"))
            updated = json.dumps(document).encode()
            staged = self.root / "store-external-update.json"
            staged.write_bytes(updated)
            staged.replace(self.store)

        def deny_write():
            sidecar.unlink(missing_ok=True)
            sidecar.mkdir()

        mark = {"t": 2.45, "type": "mark", "name": "before-group-delete", "key": dialog}
        confirm = tap(3.6, "confirm-dialog-ok")
        for change in (add_late_member, deny_write):
            with self.subTest(change=change.__name__):
                rejected = self.replay([*open_delete, mark, confirm], until=4.45,
                                       marker_callbacks={mark["name"]: change})
                self.expect_rendered(rejected, key=failure)
                self.expect_rendered(rejected, key=dialog)
                self.assertEqual((self.store.read_bytes(), self.db.read_bytes()), (updated, db_before))

        failed_cancel = self.replay([*open_delete, confirm, key(4.45, "Escape")], until=5.2)
        self.assertFalse(visible(failed_cancel, key=dialog))
        self._expect_delete_focus(failed_cancel, row)
        self.assertEqual((self.store.read_bytes(), self.db.read_bytes()), (updated, db_before))
        sidecar.rmdir()

        # Reopening after the refusal supplies a fresh review of the late member.
        recovered = self.replay([*open_delete, confirm], until=4.45)
        self.assertFalse(visible(recovered, key=row))
        self.expect_rendered(recovered, key="nav-conn-late-member")
        document["groups"].remove("Team")
        for member in document["connections"]:
            if member["group"] == "Team":
                del member["group"]
        self.assertEqual(json.loads(self.store.read_bytes()), document)
        self.assertEqual(self.db.read_bytes(), db_before)
