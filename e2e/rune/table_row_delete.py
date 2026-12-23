"""Stage and commit deletion from the ordinary table grid over isolated SQLite."""
from contextlib import closing
import json
import sqlite3

from offline import OPEN, key
from scenarios import fixture, tap, visible


class TableRowDeleteJourney:
    deletion_theme = "light"

    def test_command_selected_noncontiguous_rows_delete_only_the_selection(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en"}, "safeMode": False}), encoding="utf-8",
        )
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("INSERT INTO customers VALUES (3, 'fixture-grace')")
            db.execute("INSERT INTO customers VALUES (4, 'fixture-lin')")

        def stored():
            with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
                return db.execute("SELECT id, customer_name FROM customers ORDER BY id").fetchall()

        baseline = stored()
        options = {"size": "960x640", "theme": self.deletion_theme}
        selection = [
            *OPEN,
            tap(5.1, "rownum-0"),
            {"t": 5.7, "hold": "cmd"},
            tap(6.0, "rownum-2"),
            {"t": 6.3, "hold": ""},
        ]
        keyboard = [*selection, key(6.8, "Delete")]
        dialog = self.replay(keyboard, until=7.6, **options)
        self.expect_rendered(
            dialog,
            text="Delete 2 selected row(s)? This cannot be undone.",
            within="table-delete-row-confirm",
        )
        self.assertEqual(stored(), baseline)

        staged = self.replay(
            [*keyboard, tap(7.9, "confirm-dialog-ok")], until=9.0, **options
        )
        self.expect_rendered(staged, key="pending-changes-bar")
        self.assertEqual(stored(), baseline)

        commit_prompt = self.replay(
            [*keyboard, tap(7.9, "confirm-dialog-ok"), tap(9.5, "pending-commit")],
            until=10.2,
            **options,
        )
        self.expect_rendered(commit_prompt, text="Commit 0 updates and 2 deletes?",
                             within="table-commit-confirm")
        self.assertEqual(stored(), baseline)

        cancelled = self.replay(
            [*keyboard, tap(7.9, "confirm-dialog-ok"), tap(9.5, "pending-commit"),
             key(10.2, "Escape")],
            until=11.0,
            **options,
        )
        self.assertFalse(visible(cancelled, key="table-commit-confirm"))
        self.expect_rendered(cancelled, key="pending-changes-bar")
        self.assertTrue(any(item.get("key") == "pending-commit" and item.get("focused")
                            and not item.get("exiting") for item in cancelled["elements"]))
        self.assertEqual(stored(), baseline)

        committed = self.replay(
            [*keyboard, tap(7.9, "confirm-dialog-ok"), tap(9.5, "pending-commit"),
             tap(10.4, "confirm-dialog-ok")],
            until=12.1,
            **options,
        )
        self.assertFalse(visible(committed, key="pending-changes-bar"))
        self.assertEqual(stored(), [baseline[1], baseline[3]])

    def test_staged_row_delete_is_confirmed_previewed_and_committed(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en"}, "safeMode": False}), encoding="utf-8",
        )

        def stored():
            with closing(sqlite3.connect(self.db)) as db:
                return db.execute("SELECT id, customer_name FROM customers ORDER BY id").fetchall()

        def focus(tree, target):
            self.assertTrue(any(item.get("key") == target and item.get("focused")
                                and not item.get("exiting") for item in tree["elements"]), target)

        baseline = stored()
        options = {"size": "960x640", "theme": self.deletion_theme}
        selection = [*OPEN, tap(5.1, "rownum-1")]
        keyboard = [*selection, key(5.7, "Delete")]
        dialog = self.replay(keyboard, until=6.5, **options)
        self.expect_rendered(dialog, text="Delete 1 selected row(s)? This cannot be undone.",
                             within="table-delete-row-confirm")
        focus(dialog, "table-delete-row-confirm-close")
        self.assertEqual(stored(), baseline)
        cancelled = self.replay([*keyboard, key(6.7, "Escape")], until=7.5, **options)
        self.assertFalse(visible(cancelled, key="pending-changes-bar"))
        focus(cancelled, "data-grid-scroll")
        self.assertEqual(stored(), baseline)

        pointer_dialog = [*selection, tap(5.7, "table-delete-row")]
        cancelled = self.replay([*pointer_dialog, tap(6.7, "confirm-dialog-cancel")], until=7.5, **options)
        self.assertFalse(visible(cancelled, key="pending-changes-bar"))
        focus(cancelled, "table-delete-row")
        self.assertEqual(stored(), baseline)

        staged = [*pointer_dialog, tap(6.6, "confirm-dialog-ok")]
        preview = [*staged, tap(7.5, "pending-preview")]
        tree = self.replay(preview, until=8.7, **options)
        self.expect_rendered(tree, key="pending-plan-dialog")
        self.assertTrue(any("DELETE" in item.get("text", "")
                            for item in tree["elements"] if not item.get("exiting")))
        self.assertEqual(stored(), baseline)

        restored = self.replay([*staged, tap(7.5, "table-delete-row")], until=8.3, **options)
        self.assertFalse(visible(restored, key="pending-changes-bar"))
        self.assertEqual(stored(), baseline)

        result = self.replay([*preview, key(8.8, "Escape"), tap(9.6, "pending-commit"),
                              tap(10.5, "confirm-dialog-ok")], until=12.1, **options)
        self.assertFalse(visible(result, key="pending-changes-bar"))
        self.assertEqual(stored(), baseline[:1])

    def test_read_only_table_does_not_offer_deletion(self):
        fixture(self.store, self.db)
        profiles = json.loads(self.store.read_text())
        profiles["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profiles))
        tree = self.replay([*OPEN, tap(5.1, "rownum-1"), key(5.7, "Delete")],
                           until=6.7, size="960x640", theme=self.deletion_theme)
        self.assertFalse(visible(tree, key="table-delete-row"))
        self.assertFalse(visible(tree, key="table-delete-row-confirm"))
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute("SELECT id FROM customers ORDER BY id").fetchall(), [(1,), (2,)])

    def test_failed_multi_row_delete_rolls_back_and_keeps_staging(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text('{"ui":{"language":"en"},"safeMode":false}')
        with closing(sqlite3.connect(self.db)) as db, db:
            db.executescript("""
                CREATE TRIGGER refuse_second_row BEFORE DELETE ON customers
                WHEN OLD.id = 2 BEGIN SELECT RAISE(ABORT, 'fixture refusal'); END;
            """)
        actions = [*OPEN, {"t": 5.1, "type": "down", "key": "cell-0-1"},
                   {"t": 5.5, "type": "move", "key": "cell-1-1"},
                   {"t": 5.9, "type": "up", "key": "cell-1-1"},
                   tap(6.3, "table-delete-row"), tap(7.2, "confirm-dialog-ok"),
                   tap(8.1, "pending-commit"), tap(9, "confirm-dialog-ok")]
        tree = self.replay(actions, until=11.3, size="960x640", theme=self.deletion_theme,
                           checkpoints=(7, 8.8))
        delete = json.loads((self.root / "tree.0.json").read_text())
        commit = json.loads((self.root / "tree.1.json").read_text())
        self.expect_rendered(delete, text="Delete 2 selected row(s)? This cannot be undone.",
                             within="table-delete-row-confirm")
        self.expect_rendered(commit, text="Commit 0 updates and 2 deletes?", within="table-commit-confirm")
        self.expect_rendered(tree, key="pending-changes-bar")
        self.expect_rendered(tree, key="pending-preview-error")
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute("SELECT id FROM customers ORDER BY id").fetchall(), [(1,), (2,)])

    def test_delete_confirmation_opt_out_still_requires_commit(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en"},"confirmOnDelete":false,"safeMode":false}',
        )
        actions = [*OPEN, tap(5.1, "rownum-1"), key(5.7, "Delete")]
        options = {"size": "960x640", "theme": self.deletion_theme}
        staged = self.replay(actions, until=6.6, **options)
        self.assertFalse(visible(staged, key="table-delete-row-confirm"))
        self.expect_rendered(staged, key="pending-changes-bar")
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute("SELECT id FROM customers ORDER BY id").fetchall(), [(1,), (2,)])

        saved = self.replay([*actions, tap(7.1, "pending-commit"), tap(8, "confirm-dialog-ok")],
                            until=10.1, **options)
        self.assertFalse(visible(saved, key="pending-changes-bar"))
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute("SELECT id FROM customers ORDER BY id").fetchall(), [(1,)])
