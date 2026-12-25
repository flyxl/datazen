"""Confirm a staged table edit from the ordinary Navigator grid."""

from contextlib import closing
import json
import sqlite3

from offline import OPEN, key
from scenarios import fixture, tap, type_text, visible


class TableCommitJourney:
    table_commit_theme = "light"

    def test_table_commit_rejection_reports_error_retry_and_pending_hint(self):
        """A refused commit keeps staged work and shows the copyable error strip."""
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": "light"}}), encoding="utf-8")
        with sqlite3.connect(self.db) as connection:
            connection.executescript("""
                CREATE TABLE edit_audit (id INTEGER, name TEXT);
                CREATE TRIGGER reject_second_edit BEFORE UPDATE ON customers
                WHEN OLD.id=2 AND NEW.customer_name='reject-this'
                BEGIN SELECT RAISE(ABORT, 'fixture rejected row two'); END;
                CREATE TRIGGER log_edits AFTER UPDATE ON customers
                BEGIN INSERT INTO edit_audit VALUES (NEW.id, NEW.customer_name); END;
            """)

        def stored():
            connection = sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)
            try:
                return (
                    connection.execute("SELECT * FROM customers ORDER BY id").fetchall(),
                    connection.execute("SELECT * FROM edit_audit ORDER BY rowid").fetchall(),
                )
            finally:
                connection.close()

        def edit(at, cell, value):
            return [tap(at, cell), key(at + .35, "Enter"), tap(at + .6, "grid-editor"),
                    key(at + .95, "a", cmd=True), type_text(at + 1.3, value),
                    key(at + 2.15, "Enter")]

        def accessible(tree, target):
            def walk(node):
                if isinstance(node, dict):
                    if node.get("key") == target:
                        yield node
                    for child in node.get("children", ()):
                        yield from walk(child)
            return list(walk(tree["accessibility"]))

        baseline = ([(1, "fixture-ada"), (2, "fixture-lin")], [])
        rejected_steps = [*OPEN, *edit(4.8, "cell-0-1", "first-valid"),
                          *edit(7.4, "cell-1-1", "reject-this"),
                          tap(10.2, "pending-commit")]
        rejected = self.replay(rejected_steps, until=12.6)
        self.expect_rendered(rejected, key="table-status-banners")
        self.expect_rendered(rejected, key="table-status-error")
        # The host reports its failure classification, not SQLite's trigger text.
        self.expect_rendered(rejected, key="table-status-error-copy-text",
                             text="Table execution failed: Some(SqlError); "
                                  "effect outcome: Unknown")
        copy = accessible(rejected, "table-status-error-copy")
        self.assertEqual([node.get("role") for node in copy], ["alert"])
        self.assertNotIn("fixture rejected row two", copy[0].get("name") or "")
        retry = [node for node in rejected["elements"]
                 if node.get("key") == "table-status-retry" and not node.get("exiting")]
        self.assertEqual(len(retry), 1)
        self.assertTrue(retry[0].get("focusable"))
        self.assertEqual([node.get("name") for node in accessible(rejected, "table-status-retry")],
                         ["Retry"])
        self.expect_rendered(rejected, key="table-status-pending-hint")
        self.assertIn(
            "Unsaved changes remain staged. Retry, adjust the filter, or roll back "
            "before closing this tab.",
            [node.get("text") for node in rejected["elements"]
             if not node.get("exiting") and min(node["rect"][2:]) > 0],
        )
        self.expect_rendered(rejected, key="pending-changes-title",
                             text="2 rows with unsaved changes")
        self.expect_rendered(rejected, key="pending-cells-count", text="2 cells changed")
        self.expect_rendered(rejected, text="reject-this", within="cell-1-1")
        self.assertEqual(stored(), baseline, "the refused batch wrote nothing")

        retried = self.replay([*rejected_steps, tap(12.8, "table-status-retry")], until=15.0)
        self.expect_rendered(retried, key="table-status-error")
        self.expect_rendered(retried, key="table-status-pending-hint")
        self.expect_rendered(retried, key="pending-changes-title",
                             text="2 rows with unsaved changes")
        self.assertEqual(stored(), baseline, "retry re-runs the same refused batch")

        rolled_back = self.replay(
            [*rejected_steps, tap(12.8, "pending-rollback")], until=15.0)
        self.assertFalse(visible(rolled_back, key="table-status-error"))
        self.assertFalse(visible(rolled_back, key="table-status-pending-hint"))
        self.assertFalse(visible(rolled_back, key="pending-changes-bar"))
        self.expect_rendered(rolled_back, text="fixture-ada", within="cell-0-1")
        self.expect_rendered(rolled_back, text="fixture-lin", within="cell-1-1")
        self.assertEqual(stored(), baseline)

    def test_table_commit_confirmation_standard(self):
        self.check_table_commit_confirmation("960x640")

    def test_table_commit_confirmation_narrow(self):
        self.check_table_commit_confirmation("700x560")

    def check_table_commit_confirmation(self, size):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": self.table_commit_theme}}), encoding="utf-8",
        )
        with closing(sqlite3.connect(self.db)) as connection, connection:
            connection.executescript("""
                ALTER TABLE customers ADD COLUMN score INTEGER NOT NULL DEFAULT 0;
                UPDATE customers SET score = id * 10;
                CREATE TABLE edit_audit (id INTEGER);
                CREATE TRIGGER audit_customer_edit AFTER UPDATE ON customers
                BEGIN INSERT INTO edit_audit VALUES (NEW.id); END;
            """)

        def stored():
            with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as connection:
                return (
                    connection.execute("SELECT * FROM customers ORDER BY id").fetchall(),
                    connection.execute("SELECT id FROM edit_audit ORDER BY rowid").fetchall(),
                )

        def edit(at, cell, value):
            return [tap(at, cell), key(at + .35, "Enter"), tap(at + .6, "grid-editor"),
                    key(at + .95, "a", cmd=True), type_text(at + 1.3, value),
                    key(at + 2.15, "Enter")]

        def assert_focus(tree, target):
            self.assertTrue(any(item.get("key") == target and item.get("focused")
                                and not item.get("exiting") for item in tree["elements"]), target)

        baseline = stored()
        draft = [*OPEN, *edit(4.8, "cell-0-1", "Ada, staged"),
                 *edit(7.4, "cell-0-2", "17"), tap(10.2, "commit-staged")]
        snap = self.artifacts / f"r45-{size}.png" if self.artifacts else None
        confirm = self.replay(draft, size=size, until=11.1, snap=snap)
        self.expect_rendered(confirm, text="Commit 1 updates and 0 deletes?",
                             within="table-commit-confirm")
        assert_focus(confirm, "table-commit-confirm-close")
        left, top, width, height = self._settled_rect(confirm, "table-commit-confirm")
        window_width, window_height = map(int, size.split("x"))
        self.assertAlmostEqual(left + width / 2, window_width / 2, delta=1)
        self.assertAlmostEqual(top + height / 2, window_height / 2, delta=1)
        self.assertAlmostEqual(width, 512, delta=1)
        cancel = self._settled_rect(confirm, "confirm-dialog-cancel")
        commit = self._settled_rect(confirm, "confirm-dialog-ok")
        self.assertAlmostEqual(cancel[1], commit[1], delta=1)
        self.assertLessEqual(cancel[0] + cancel[2], commit[0])
        self.assertEqual(stored(), baseline)

        for cancel in (tap(11.2, "confirm-dialog-cancel"), key(11.2, "Escape")):
            retained = self.replay([*draft, cancel], size=size, until=12)
            self.assertFalse(visible(retained, key="table-commit-confirm"))
            assert_focus(retained, "commit-staged")
            self.expect_rendered(retained, text="Ada, staged", within="cell-0-1")
            self.expect_rendered(retained, text="17", within="cell-0-2")
            self.expect_rendered(retained, text="2 pending changes — use Commit/Rollback",
                                 within="pending-changes-bar")
            self.assertEqual(stored(), baseline)

        # Reopen from the restored button by keyboard. Extend the draft
        # in a separate replay to check the row count spans multiple rows.
        reopened = self.replay([*draft, key(11.2, "Escape"), key(11.8, "Enter")],
                               size=size, until=12.5)
        self.expect_rendered(reopened, text="Commit 1 updates and 0 deletes?",
                             within="table-commit-confirm")
        self.assertEqual(stored(), baseline)
        two_rows = [*draft[:-1], *edit(10.2, "cell-1-1", "Lin, staged"),
                    tap(12.95, "commit-staged")]
        reviewed = self.replay(two_rows, size=size, until=13.6)
        self.expect_rendered(reviewed, text="Commit 2 updates and 0 deletes?",
                             within="table-commit-confirm")
        self.assertEqual(stored(), baseline)
        saved = self.replay([*two_rows, key(13.6, "Tab"), key(13.9, "Tab"),
                             key(14.2, "Enter")], size=size, until=16)
        self.assertFalse(visible(saved, key="table-commit-confirm"))
        self.assertFalse(visible(saved, key="pending-changes-bar"))
        assert_focus(saved, "commit-staged")
        committed = ([(1, "Ada, staged", 17), (2, "Lin, staged", 20)], [(1,), (2,)])
        self.assertEqual(stored(), committed)

        locked_profile = json.loads(self.store.read_text())
        locked_profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(locked_profile))
        locked = self.replay([*OPEN, tap(4.8, "cell-0-1"), key(5.15, "Enter")],
                             size=size, until=6)
        self.expect_rendered(locked, key="grid-readonly")
        self.assertFalse(visible(locked, key="grid-editor"))
        self.assertFalse(visible(locked, key="commit-staged"))
        self.assertFalse(visible(locked, key="table-commit-confirm"))
        self.assertEqual(stored(), committed)
