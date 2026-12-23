"""Replay typed table cell editing against an isolated SQLite database."""

from contextlib import closing
import json
import sqlite3

from offline import OPEN, fill, key
from scenarios import fixture, tap, visible


def open_picker(at):
    return [
        {"t": at, "type": "secondary-click", "key": "cell-1-2"},
        tap(at + .6, "table-cell-context-item2"),
        tap(at + 1.25, "table-cell-context-item2-sub-item0"),
    ]


class TemporalEditJourney:
    def test_date_context_picker_stages_only_the_clicked_cell(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("ALTER TABLE customers ADD COLUMN joined_on DATE")
            db.execute("UPDATE customers SET joined_on = '2026-12-01'")

        def stored():
            with closing(sqlite3.connect(self.db)) as db:
                return db.execute("SELECT id, joined_on FROM customers ORDER BY id").fetchall()

        layout = {"theme": "light", "size": "960x640"}
        dialog = "set-value-date-dialog"

        def pick(at):
            return [
                *open_picker(at),
                tap(at + 1.95, "set-value-calendar-button"),
                tap(at + 2.65, "set-value-calendar-grid-day-2026-12-21"),
            ]

        reopened = [*OPEN, tap(4.7, "cell-0-1"), *pick(5.25), key(8.55, "Escape"), *pick(9.2)]
        staged = [*reopened, tap(12.65, "set-value-date-apply")]
        tree = self.replay(staged, until=13.35, checkpoints=(7.65, 8.9, 12.3), **layout)
        calendar = json.loads((self.root / "tree.0.json").read_text())
        self.expect_rendered(calendar, key="set-value-calendar-grid-day-2026-12-31")
        self.assertFalse(visible(calendar, key="set-value-calendar-grid-day-2026-11-30"))
        self.assertFalse(visible(calendar, key="set-value-calendar-grid-prev-year"))
        cancelled = json.loads((self.root / "tree.1.json").read_text())
        self.assertFalse(visible(cancelled, key=dialog))
        self.assertFalse(visible(cancelled, key="pending-changes-bar"))
        self.assertTrue(any(
            node.get("key") == "data-grid-scroll" and node.get("focused")
            for node in cancelled["elements"]
        ))
        selected = json.loads((self.root / "tree.2.json").read_text())
        self.expect_rendered(selected, text="2026-12-21", within=dialog)
        self.expect_rendered(tree, text="2026-12-21", within="cell-1-2")
        self.assertEqual(stored(), [(1, "2026-12-01"), (2, "2026-12-01")])

        actions = [*staged, tap(13.65, "commit-staged"), tap(14.35, "confirm-dialog-ok")]
        tree = self.replay(actions, until=16.1, **layout)
        self.assertFalse(visible(tree, key="pending-changes-bar"))
        self.assertEqual(stored(), [(1, "2026-12-01"), (2, "2026-12-21")])

    def test_datetime_context_picker_adjusts_time_without_changing_the_selected_date(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("ALTER TABLE customers ADD COLUMN joined_on DATETIME")
            db.execute("UPDATE customers SET joined_on = '2026-12-01T10:00:00'")
        actions = [
            *OPEN, *open_picker(5.25), tap(7.2, "set-value-calendar-button"),
            tap(7.9, "set-value-calendar-grid-day-2026-12-21"),
            tap(8.6, "set-value-calendar-time-hour"), key(9.2, "Up"),
            key(9.8, "Escape"),
        ]
        tree = self.replay(actions, until=10.4, size="960x640", theme="light", checkpoints=(7.7,))
        calendar = json.loads((self.root / "tree.0.json").read_text())
        _, popup_top, _, popup_height = self._settled_rect(calendar, "set-value-calendar-content")
        _, anchor_top, _, _ = self._settled_rect(calendar, "set-value-calendar-trigger")
        self.assertLess(popup_top + popup_height, anchor_top)
        self.expect_rendered(tree, text="2026-12-21T11:00:00", within="set-value-date-dialog")
        self.assertFalse(visible(tree, key="set-value-calendar-grid"))
        self.assertFalse(visible(tree, key="pending-changes-bar"))
        actions += [
            tap(10.7, "set-value-date-apply"), tap(11.5, "commit-staged"),
            tap(12.2, "confirm-dialog-ok"),
        ]
        tree = self.replay(actions, until=13.9, size="960x640", theme="light")
        self.assertFalse(visible(tree, key="pending-changes-bar"))
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute("SELECT joined_on FROM customers ORDER BY id").fetchall(),
                             [("2026-12-01T10:00:00",), ("2026-12-21T11:00:00",)])

    def test_read_only_date_cell_does_not_offer_the_picker(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("ALTER TABLE customers ADD COLUMN joined_on DATE")
            db.execute("UPDATE customers SET joined_on = '2026-12-01'")
        saved = json.loads(self.store.read_text())
        saved["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(saved))
        right_click = {"t": 5.25, "type": "secondary-click", "key": "cell-1-2"}
        tree = self.replay([*OPEN, right_click], until=6.1, size="960x640", theme="light")
        self.expect_rendered(tree, key="table-cell-context-menu")
        self.assertFalse(visible(tree, text="Set Value", within="table-cell-context-menu"))

    def test_context_calendar_keyboard_navigates_across_month_boundary(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("ALTER TABLE customers ADD COLUMN joined_on DATETIME")
            db.execute("UPDATE customers SET joined_on = '2026-12-01T10:00:00'")
        day = "set-value-calendar-grid-day-2026-11-30"
        actions = [
            *OPEN, *open_picker(5.25), tap(7.2, "set-value-calendar-button"),
            tap(7.9, "set-value-calendar-grid-day-2026-12-01"), key(8.6, "Left"),
        ]
        tree = self.replay(actions, until=9.2, size="960x640", theme="light")
        self.assertTrue(any(node.get("key") == day and node.get("focused")
                            for node in tree["elements"]))
        self.assertFalse(visible(tree, key="set-value-calendar-grid-day-2026-12-01"))
        self.assertFalse(visible(tree, key="pending-changes-bar"))

    def test_date_context_picker_rejects_invalid_date_and_clears_to_sql_null(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("ALTER TABLE customers ADD COLUMN joined_on DATE")
            db.execute("UPDATE customers SET joined_on = '2026-12-01'")
        picker = "set-value-date-picker-input"
        actions = [
            *OPEN, *open_picker(5.25), *fill(7.2, picker, "2026-02-30"),
            tap(8.2, "set-value-date-apply"), tap(8.75, picker),
            key(9.1, "a", cmd=True), key(9.45, "Backspace"), tap(10.0, "set-value-date-apply"),
            tap(10.7, "commit-staged"), tap(11.35, "confirm-dialog-ok"),
        ]
        tree = self.replay(actions, until=13, size="960x640", theme="light", checkpoints=(8.5,))
        invalid = json.loads((self.root / "tree.0.json").read_text())
        self.expect_rendered(invalid, key="set-value-date-picker-error")
        self.assertFalse(visible(invalid, key="pending-changes-bar"))
        self.assertFalse(visible(tree, key="pending-changes-bar"))
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute("SELECT joined_on FROM customers ORDER BY id").fetchall(),
                             [("2026-12-01",), (None,)])

    def test_temporal_cell_rejects_invalid_input_and_commits_sql_null(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("ALTER TABLE customers ADD COLUMN joined_at DATETIME")
            db.execute("UPDATE customers SET joined_at = '2026-12-01 10:00:00' WHERE id = 1")

        def stored():
            with closing(sqlite3.connect(self.db)) as db:
                return db.execute("SELECT id, joined_at FROM customers ORDER BY id").fetchall()

        before = [(1, "2026-12-01 10:00:00"), (2, None)]
        self.assertEqual(stored(), before)
        layout = {"theme": "light", "size": "960x640"}
        editor = "grid-temporal-editor-input"
        pending = "pending-changes-bar"
        opened = [*OPEN, tap(4.7, "cell-0-2"), key(5.2, "Enter")]
        invalid = [*opened, *fill(5.75, editor, "2026-02-30 12:00:00"), key(7.05, "Enter")]
        tree = self.replay(invalid, until=7.5, **layout)
        self.expect_rendered(tree, key="grid-temporal-editor-error")
        self.assertFalse(visible(tree, key=pending))
        self.assertEqual(stored(), before)

        cancel = [*invalid, key(7.9, "Escape")]
        tree = self.replay(cancel, until=8.55, **layout)
        self.assertFalse(visible(tree, key=editor))
        self.assertEqual(stored(), before)

        staged = [
            *cancel, key(9, "Enter"), key(9.5, "a", cmd=True), key(9.8, "Backspace"),
            key(10.15, "Enter"), tap(10.8, "cell-1-2"), key(11.2, "Enter"),
            *fill(11.6, editor, "2026-12-13 09:15:00"), key(12.9, "Enter"),
        ]
        tree = self.replay(staged, until=13.4, **layout)
        self.expect_rendered(tree, text="2 pending changes — use Commit/Rollback", within=pending)
        self.assertEqual(stored(), before)

        actions = [*staged, tap(13.6, "commit-staged"), tap(14.3, "confirm-dialog-ok")]
        tree = self.replay(actions, until=16.1, **layout)
        self.assertFalse(visible(tree, key=pending))
        self.assertEqual(stored(), [(1, None), (2, "2026-12-13 09:15:00")])
