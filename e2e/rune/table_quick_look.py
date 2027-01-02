"""Native Quick Look, detail field search and Column Stats journeys."""

from contextlib import closing
import json
import re
import sqlite3

from offline import OPEN, key
from scenarios import fixture, tap, visible

DETAIL = "table-detail-quick-look"
CELL = "table-cell-quick-look"
JSON_VALUE = '{"user":"alice","role":"admin"}'
SECOND_JSON = '{"user":"bob","role":"user"}'


def chord(at, name, *, cmd=False, shift=False):
    return {"t": at, "type": "key", "name": name, "cmd": cmd, "shift": shift}


def type_steps(at, text, *, every=0.027):
    return {"t": at, "type": "type", "text": text, "every": every}


def right_click(at, raw):
    return {"t": at, "type": "secondary-click", "key": f"head-{raw}"}


class TableQuickLookJourneys:
    """Mirrors `table-quicklook-column-stats.ts` on the ordinary SQLite grid."""

    def _quick_look_fixture(self):
        fixture(self.store, self.db)
        with closing(sqlite3.connect(self.db)) as db, db:
            db.executescript("""
                ALTER TABLE customers ADD COLUMN score INTEGER;
                ALTER TABLE customers ADD COLUMN data_json TEXT;
                ALTER TABLE customers ADD COLUMN memo TEXT;
            """)
            db.execute(
                "UPDATE customers SET score=10, data_json=?, memo=? WHERE id=1",
                (JSON_VALUE, "long text value " * 20),
            )
            db.execute(
                "UPDATE customers SET score=20, data_json=?, memo='other' WHERE id=2",
                (SECOND_JSON,),
            )
        settings = self.root / "settings.json"
        settings.write_text(
            json.dumps({"ui": {"language": "en", "themeMode": "light", "tablePageSize": 25}}),
            encoding="utf-8",
        )
        return settings

    def _rows(self):
        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
            return db.execute(
                "SELECT id, customer_name, score, data_json, memo FROM customers ORDER BY id"
            ).fetchall()

    @staticmethod
    def _nodes(tree, predicate):
        return [node for node in tree["elements"]
                if predicate(node) and not node.get("exiting")]

    def _one(self, tree, target):
        nodes = self._nodes(tree, lambda node: node.get("key") == target)
        self.assertEqual(len(nodes), 1, target)
        return nodes[0]

    def _prefix_key(self, tree, prefix):
        nodes = self._nodes(tree, lambda node: str(node.get("key", "")).startswith(prefix))
        self.assertEqual(len(nodes), 1, prefix)
        return nodes[0]["key"]

    @staticmethod
    def _focused(tree):
        return [node.get("key") for node in tree["elements"]
                if node.get("focused") and not node.get("exiting")]

    def _field_ids(self, tree):
        return sorted(
            match.group(1)
            for node in tree["elements"]
            if not node.get("exiting")
            and (match := re.fullmatch(r"detail-owned-field-(\d+)", str(node.get("key", ""))))
        )

    def _editor(self, tree, modal):
        nodes = self._nodes(
            tree, lambda node: node.get("path", "").endswith(f"{modal}-editor/input")
        )
        self.assertEqual(len(nodes), 1, f"{modal} editor")
        return nodes[0]

    def _editor_point(self, tree, modal, at):
        x, y, width, height = self._editor(tree, modal)["rect"]
        return {"t": at, "type": "tap",
                "x": x + min(40.0, width / 2), "y": y + min(40.0, height / 2)}

    def _replace_editor(self, tree, modal, at, replacement, *, every=0.02):
        return [
            self._editor_point(tree, modal, at),
            key(at + 0.2, "a", cmd=True),
            type_steps(at + 0.45, replacement, every=every),
        ]

    @staticmethod
    def _detail_route():
        return [*OPEN, tap(4.3, "cell-0-0"), tap(4.9, "content-toolbar-detail-toggle")]

    def test_native_detail_json_quick_look_draft_escape_restores_focus(self):
        settings = self._quick_look_fixture()
        original = self._rows()
        original_bytes = (settings.read_bytes(), self.store.read_bytes())
        route = self._detail_route()
        options = {"size": "960x640", "theme": "light"}

        base = self.replay(route, until=5.6, **options)
        opener = self._prefix_key(base, "detail-owned-field-3-quick-look-")
        self.assertEqual(self._field_ids(base), ["0", "1", "2", "3", "4"])
        self.expect_rendered(base, text=JSON_VALUE, within="detail-owned-field-3")

        opened = self.replay([*route, tap(5.8, opener)], until=6.5, **options)
        self.expect_rendered(opened, key=DETAIL)
        self.expect_rendered(opened, key=f"{DETAIL}-title", text="data_json")
        self.assertEqual(self._editor(opened, DETAIL).get("text"), JSON_VALUE)
        self.assertEqual(self._focused(opened), [f"{DETAIL}-close"])

        draft = '{"user":"detail-draft-only"}'
        escaped = self.replay(
            [*route, tap(5.8, opener), *self._replace_editor(opened, DETAIL, 6.0, draft),
             key(7.9, "Escape")],
            until=8.5, checkpoints=(7.4,), **options,
        )
        typed = json.loads((self.root / "tree.0.json").read_text(encoding="utf-8"))
        self.assertEqual(self._editor(typed, DETAIL).get("text"), draft)
        self.assertFalse(visible(escaped, key=DETAIL))
        self.assertEqual(self._focused(escaped), [opener])
        self.expect_rendered(escaped, text=JSON_VALUE, within="detail-owned-field-3")
        self.assertFalse(visible(escaped, key="pending-changes-bar"))
        self.assertEqual(self._rows(), original)
        self.assertEqual((settings.read_bytes(), self.store.read_bytes()), original_bytes)

    def test_native_grid_middle_click_and_shortcut_quick_look(self):
        self._quick_look_fixture()
        original = self._rows()
        options = {"size": "960x640", "theme": "light"}
        route = [*OPEN, tap(4.3, "cell-0-0")]
        baseline = self.replay(route, until=4.7, **options)
        status = self._one(baseline, "data-grid-status")["text"]

        middle = {"t": 5.0, "type": "tap", "key": "cell-0-3", "button": "middle"}
        opened = self.replay([*route, middle], until=5.8, **options)
        self.expect_rendered(opened, key=CELL)
        self.expect_rendered(opened, key=f"{CELL}-title", text="data_json")
        self.assertEqual(self._editor(opened, CELL).get("text"), JSON_VALUE)
        self.assertEqual(self._focused(opened), [f"{CELL}-close"])

        draft = '{"user":"grid-draft-only"}'
        escaped = self.replay(
            [*route, middle, *self._replace_editor(opened, CELL, 6.0, draft),
             key(7.9, "Escape")],
            until=8.5, checkpoints=(7.4,), **options,
        )
        typed = json.loads((self.root / "tree.0.json").read_text(encoding="utf-8"))
        self.assertEqual(self._editor(typed, CELL).get("text"), draft)
        self.assertFalse(visible(escaped, key=CELL))
        self.assertEqual(self._focused(escaped), ["data-grid-scroll"])
        self.assertEqual(self._one(escaped, "data-grid-status")["text"], status)
        self.assertFalse(visible(escaped, key="pending-changes-bar"))
        self.assertEqual(self._rows(), original)

        shortcut = [
            *OPEN, tap(4.2, "cell-0-0"),
            key(4.4, "Right"), key(4.6, "Right"), key(4.8, "Right"),
            chord(5.2, "l", cmd=True, shift=True),
        ]
        looked = self.replay(shortcut, until=6.0, **options)
        self.expect_rendered(looked, key=CELL)
        self.expect_rendered(looked, key=f"{CELL}-title", text="data_json")
        self.assertEqual(self._editor(looked, CELL).get("text"), JSON_VALUE)
        closed = self.replay([*shortcut, key(6.3, "Escape")], until=7.0, **options)
        self.assertFalse(visible(closed, key=CELL))
        self.assertEqual(self._focused(closed), ["data-grid-scroll"])
        self.assertFalse(visible(closed, key="pending-changes-bar"))
        self.assertEqual(self._rows(), original)

    def test_native_quick_look_save_stages_json_and_long_text_until_commit(self):
        self._quick_look_fixture()
        original = self._rows()
        route = self._detail_route()
        options = {"size": "960x640", "theme": "light"}
        base = self.replay(route, until=5.6, **options)
        opener = self._prefix_key(base, "detail-owned-field-3-quick-look-")
        memo = self._prefix_key(base, "detail-owned-field-4-quick-look-")
        self.expect_rendered(base, text=original[0][4], within="detail-owned-field-4")

        opened = self.replay([*route, tap(5.8, opener)], until=6.5, **options)
        saved_json = '{"user":"detail-saved"}'
        saved = [
            *route, tap(5.8, opener),
            *self._replace_editor(opened, DETAIL, 6.0, saved_json),
            tap(7.5, f"{DETAIL}-save"),
        ]
        staged = self.replay(saved, until=8.3, **options)
        self.assertFalse(visible(staged, key=DETAIL))
        self.assertEqual(self._focused(staged), ["content-toolbar-detail-toggle"])
        self.expect_rendered(staged, key="pending-changes-bar")
        self.expect_rendered(staged, key="pending-changes-title",
                             text="1 rows with unsaved changes")
        self.expect_rendered(staged, key="pending-cells-count", text="1 cells changed")
        self.expect_rendered(staged, text=saved_json, within="detail-owned-field-3")
        self.assertEqual(self._rows(), original)

        rolled_back = self.replay([*saved, tap(8.5, "pending-rollback")], until=9.3, **options)
        self.assertFalse(visible(rolled_back, key="pending-changes-bar"))
        self.expect_rendered(rolled_back, text=JSON_VALUE, within="cell-0-3")
        self.assertEqual(self._rows(), original)

        committed = self.replay([*saved, tap(8.5, "pending-commit")], until=9.7, **options)
        self.assertFalse(visible(committed, key="pending-changes-bar"))
        expected = list(original)
        expected[0] = (1, "fixture-ada", 10, saved_json, original[0][4])
        self.assertEqual(self._rows(), expected)

        long_text = "quick look saved long text " + "z" * 140
        memo_steps = [
            *route, tap(5.8, memo),
            *self._replace_editor(opened, DETAIL, 6.0, long_text, every=0.015),
            tap(9.6, f"{DETAIL}-save"),
        ]
        memo_staged = self.replay(memo_steps, until=10.4, checkpoints=(5.95,), **options)
        before_typing = json.loads((self.root / "tree.0.json").read_text(encoding="utf-8"))
        self.expect_rendered(before_typing, key=f"{DETAIL}-title", text="memo")
        self.assertEqual(self._editor(before_typing, DETAIL).get("text"), original[0][4])
        self.expect_rendered(memo_staged, key="pending-changes-bar")
        self.assertEqual(self._rows(), expected)

        memo_committed = self.replay(
            [*memo_steps, tap(10.6, "pending-commit")], until=11.8, **options
        )
        self.assertFalse(visible(memo_committed, key="pending-changes-bar"))
        expected[0] = (1, "fixture-ada", 10, saved_json, long_text)
        self.assertEqual(self._rows(), expected)

    def test_native_table_detail_inline_text_null_empty_and_real_commit(self):
        """Real Table display affordance, Escape, textarea Enter, blur and Pending Changes."""
        fixture(self.store, self.db)
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("ALTER TABLE customers ADD COLUMN note TEXT")
            db.execute("UPDATE customers SET note='prior' WHERE id=1")
            db.execute("UPDATE customers SET note='' WHERE id=2")
            db.execute("INSERT INTO customers (id, customer_name, note) VALUES (3, 'fixture-null', NULL)")
        (self.root / "settings.json").write_text(json.dumps({
            "ui": {"language": "en", "themeMode": "light"},
            "safeMode": False,
        }), encoding="utf-8")

        def rows():
            with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
                return db.execute("SELECT id, note, note IS NULL FROM customers ORDER BY id").fetchall()

        original = [(1, "prior", 0), (2, "", 0), (3, None, 1)]
        self.assertEqual(rows(), original)
        route = self._detail_route()
        options = {"size": "1440x900", "theme": "light", "fps": 15, "timeout": 180}
        base = self.replay(route, until=5.6, **options)
        offer = "detail-owned-field-2-edit"
        self.expect_rendered(base, key=offer)
        self.expect_rendered(base, key="detail-owned-field-2-text", text="prior")
        self.assertFalse(visible(base, key="detail-owned-field-0-edit"))
        search = self._prefix_key(base, "detail-panel-search-input-")
        opened = [*route, tap(5.8, offer)]
        escape = self.replay(
            [*opened, chord(6.4, "a", cmd=True), type_steps(6.7, "discard"),
             key(7.2, "Escape")],
            until=7.8, checkpoints=(7.0,), **options,
        )
        typing = json.loads((self.root / "tree.0.json").read_text(encoding="utf-8"))
        editor = self._prefix_key(typing, "detail-panel-inline-2-")
        self.assertEqual(self._one(typing, editor).get("text"), "discard")
        self.assertFalse(visible(escape, key=editor))
        self.assertFalse(visible(escape, key="pending-changes-bar"))
        self.expect_rendered(escape, key=offer)
        self.assertEqual(self._focused(escape), [offer])
        self.assertEqual(rows(), original)

        cleared = [
            *opened, chord(6.4, "a", cmd=True), key(6.7, "Backspace"), tap(7.2, search),
        ]
        staged = self.replay(cleared, until=7.9, **options)
        self.expect_rendered(staged, key="detail-owned-field-2-staged-null", text="NULL")
        self.expect_rendered(staged, key="pending-cells-count", text="1 cells changed")
        self.assertEqual(rows(), original)
        committed = self.replay([*cleared, tap(8.2, "pending-commit")], until=9.8, **options)
        self.assertFalse(visible(committed, key="pending-changes-bar"))
        after_clear = [(1, None, 1), (2, "", 0), (3, None, 1)]
        self.assertEqual(rows(), after_clear)

        # The empty string is a real writable value even though its display
        # has no glyphs; unchanged empty and unchanged NULL must not stage.
        for row in (1, 2):
            unchanged = self.replay(
                [*route, tap(5.7, f"cell-{row}-0"), tap(6.1, offer), tap(6.8, search)],
                until=7.4, checkpoints=(6.5,), **options,
            )
            editing = json.loads((self.root / "tree.0.json").read_text(encoding="utf-8"))
            edit_key = self._prefix_key(editing, "detail-panel-inline-2-")
            self.assertEqual(self._one(editing, edit_key).get("text"), "")
            self.assertFalse(visible(unchanged, key="pending-changes-bar"))
            self.assertEqual(rows(), after_clear)

        filled = [
            *opened, type_steps(6.4, "first"), key(6.8, "Enter"),
            type_steps(7.1, "second"), tap(7.7, search),
        ]
        multiline = self.replay(filled, until=8.5, checkpoints=(7.5,), **options)
        editing = json.loads((self.root / "tree.0.json").read_text(encoding="utf-8"))
        edit_key = self._prefix_key(editing, "detail-panel-inline-2-")
        self.assertEqual(self._one(editing, edit_key).get("text"), "first\nsecond")
        self.expect_rendered(multiline, key="detail-owned-field-2-staged-text", text="first\nsecond")
        self.assertEqual(rows(), after_clear)
        filled_commit = self.replay([*filled, tap(8.9, "pending-commit")], until=10.5, **options)
        self.assertFalse(visible(filled_commit, key="pending-changes-bar"))
        self.assertEqual(rows(), [(1, "first\nsecond", 0), (2, "", 0), (3, None, 1)])

        # This new inline route independently fails closed in Safe Mode.
        settings_path = self.root / "settings.json"
        protected_settings = json.loads(settings_path.read_text(encoding="utf-8"))
        protected_settings["safeMode"] = True
        settings_path.write_text(json.dumps(protected_settings), encoding="utf-8")
        protected = self.replay(route, until=5.8, **options)
        self.expect_rendered(protected, key="detail-owned-field-2-text", text="first\nsecond")
        self.assertFalse(visible(protected, key=offer))
        self.assertFalse(visible(protected, key="pending-changes-bar"))
        self.assertEqual(rows(), [(1, "first\nsecond", 0), (2, "", 0), (3, None, 1)])
        protected_settings["safeMode"] = False
        settings_path.write_text(json.dumps(protected_settings), encoding="utf-8")

        locked = json.loads(self.store.read_text(encoding="utf-8"))
        locked["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(locked), encoding="utf-8")
        readonly = self.replay(route, until=5.8, **options)
        self.expect_rendered(readonly, key="detail-owned-field-2-text", text="first\nsecond")
        self.assertFalse(visible(readonly, key=offer))
        self.assertFalse(visible(readonly, key="pending-changes-bar"))
        self.assertEqual(rows(), [(1, "first\nsecond", 0), (2, "", 0), (3, None, 1)])

    def _bulk_detail_fixture(self, last):
        fixture(self.store, self.db)
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("ALTER TABLE customers ADD COLUMN note TEXT")
            db.execute("UPDATE customers SET note='first' WHERE id=1")
            db.execute("UPDATE customers SET note='' WHERE id=2")
            db.execute("INSERT INTO customers(id, customer_name, note) VALUES(3, 'fixture-third', ?)", (last,))
        (self.root / "settings.json").write_text(json.dumps({
            "ui": {"language": "en", "themeMode": "light", "tablePageSize": 25},
            "safeMode": False,
        }), encoding="utf-8")

    def _bulk_detail_rows(self):
        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
            return db.execute("SELECT id,note,note IS NULL FROM customers ORDER BY id").fetchall()

    def _bulk_detail_route(self, first, last):
        return [
            *self._detail_route(), tap(5.5, f"rownum-{first}"), {"t": 6.0, "hold": "cmd"},
            tap(6.3, f"rownum-{last}"), {"t": 6.7, "hold": ""},
        ]

    def test_real_table_detail_bulk_text_updates_only_selected_rows(self):
        """The former multi-row empty drawer becomes a real owned bulk-edit route."""
        self._bulk_detail_fixture("third")
        original = [(1, "first", 0), (2, "", 0), (3, "third", 0)]
        self.assertEqual(self._bulk_detail_rows(), original)
        route = self._bulk_detail_route(0, 2)
        options = {"size": "1440x900", "theme": "light", "fps": 15, "timeout": 180}
        base = self.replay(route, until=7.3, **options)
        self.assertTrue(visible(base, text="2/3 selected", within="table-grid-selection-bar"))
        self.expect_rendered(base, key="detail-panel-editing-rows", text="Editing 2 rows")
        self.expect_rendered(base, key="detail-owned-field-2-text", text="third")
        offer = "detail-owned-field-2-edit"
        self.expect_rendered(base, key=offer)
        self.assertFalse(visible(base, key="detail-owned-field-0-edit"))
        self.assertFalse(visible(base, key="detail-panel-export"))
        self.assertFalse(visible(base, key="detail-panel-no-selection"))
        search = self._prefix_key(base, "detail-panel-search-input-")
        opened = [
            *route, tap(7.6, offer), chord(8.1, "a", cmd=True), type_steps(8.4, "bulk"),
        ]
        escaped = self.replay(
            [*opened, key(8.9, "Escape")], until=9.5,
            checkpoints=(8.7,), **options,
        )
        typing = json.loads((self.root / "tree.0.json").read_text(encoding="utf-8"))
        edit_key = self._prefix_key(typing, "detail-panel-inline-2-")
        self.assertEqual(self._one(typing, edit_key).get("text"), "bulk")
        self.assertFalse(visible(escaped, key=edit_key))
        self.assertFalse(visible(escaped, key="pending-changes-bar"))
        self.assertEqual(self._focused(escaped), [offer])
        self.assertEqual(self._bulk_detail_rows(), original)

        # Changing the exact selected membership is not a blur commit to
        # either the old or the new set. It retires the old input ticket.
        changed = self.replay([
            *opened, {"t": 8.9, "hold": "cmd"}, tap(9.2, "rownum-1"),
            {"t": 9.6, "hold": ""},
        ], until=10.2, **options)
        self.assertTrue(visible(changed, text="3/3 selected", within="table-grid-selection-bar"))
        self.expect_rendered(changed, key="detail-panel-editing-rows", text="Editing 3 rows")
        self.assertFalse(visible(changed, key=edit_key))
        self.assertFalse(visible(changed, key="pending-changes-bar"))
        self.assertEqual(self._bulk_detail_rows(), original)

        staged_steps = [*opened, tap(8.9, search)]
        staged = self.replay(staged_steps, until=9.6, **options)
        self.expect_rendered(staged, key="pending-cells-count", text="2 cells changed")
        self.expect_rendered(staged, key="detail-owned-field-2-staged-text", text="bulk")
        self.assertEqual(self._bulk_detail_rows(), original)
        committed = self.replay([*staged_steps, tap(10.0, "pending-commit")], until=11.5, **options)
        self.assertFalse(visible(committed, key="pending-changes-bar"))
        self.assertEqual(self._bulk_detail_rows(), [(1, "bulk", 0), (2, "", 0), (3, "bulk", 0)])

    def _real_mixed_bulk_pending_setup(self):
        self._bulk_detail_fixture("third")
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("ALTER TABLE customers ADD COLUMN score INTEGER NOT NULL DEFAULT 0")
            db.execute("UPDATE customers SET score=id*10")

        def rows():
            with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
                return db.execute("SELECT id,note,score FROM customers ORDER BY id").fetchall()

        initial = [(1, "first", 10), (2, "", 20), (3, "third", 30)]
        self.assertEqual(rows(), initial)
        options = {"size": "1440x900", "theme": "light", "fps": 15, "timeout": 180}
        base_steps = [
            *OPEN,
            tap(4.4, "cell-0-3"), key(4.75, "Enter"),
            tap(5.0, "grid-editor"), key(5.25, "a", cmd=True),
            {"t": 5.5, "type": "paste", "text": "99"}, key(6.0, "Enter"),
            tap(6.6, "cell-0-0"), tap(7.1, "content-toolbar-detail-toggle"),
            tap(7.7, "rownum-0"), {"t": 8.2, "hold": "cmd"},
            tap(8.5, "rownum-2"), {"t": 8.9, "hold": ""},
        ]
        base = self.replay(base_steps, until=9.5, **options)
        self.expect_rendered(base, key="pending-cells-count", text="1 cells changed")
        self.expect_rendered(base, text="99", within="cell-0-3")
        self.expect_rendered(base, key="detail-panel-editing-rows", text="Editing 2 rows")
        self.expect_rendered(base, key="detail-owned-field-2-text", text="third")
        offer = "detail-owned-field-2-edit"
        self.expect_rendered(base, key=offer)
        search = self._prefix_key(base, "detail-panel-search-input-")
        self.assertEqual(rows(), initial)
        return rows, initial, options, base_steps, offer, search

    def test_real_table_detail_bulk_selection_controls_cancel_before_blur(self):
        """Selecting a cell or all rows invalidates the old inline ticket before blur."""
        rows, initial, options, base_steps, offer, search = self._real_mixed_bulk_pending_setup()
        opened = [
            *base_steps, tap(9.8, offer), key(10.25, "a", cmd=True),
            {"t": 10.55, "type": "paste", "text": "cancel-this-bulk"},
        ]
        for target, all_rows in (("cell-1-1", False), ("table-data-select-all", True)):
            with self.subTest(target=target):
                changed = self.replay([*opened, tap(11.1, target)], until=11.8,
                                      checkpoints=(10.9,), **options)
                editing = json.loads((self.root / "tree.0.json").read_text(encoding="utf-8"))
                inline_key = self._prefix_key(editing, "detail-panel-inline-2-")
                self.assertEqual(self._one(editing, inline_key).get("text"), "cancel-this-bulk")
                self.assertFalse(visible(changed, key=inline_key))
                # Preserve the genuine older pending cell; never copy the rejected draft.
                self.expect_rendered(changed, key="pending-cells-count", text="1 cells changed")
                self.expect_rendered(changed, text="99", within="cell-0-3")
                self.expect_rendered(changed, text="first", within="cell-0-2")
                self.expect_rendered(changed, text="third", within="cell-2-2")
                if all_rows:
                    self.expect_rendered(changed, key="detail-panel-editing-rows", text="Editing 3 rows")
                    self.assertTrue(visible(changed, text="3/3 selected", within="table-grid-selection-bar"))
                    self.assertFalse(visible(changed, key=offer))
                    self.assertEqual(self._focused(changed), ["table-data-select-all"])
                else:
                    self.assertFalse(visible(changed, key="detail-panel-editing-rows"))
                    self.assertEqual(self._focused(changed), ["data-grid-scroll"])
                self.assertEqual(rows(), initial)

    def test_real_mixed_scalar_and_copied_text_batch_refuses_all_and_retains_drafts(self):
        rows, initial, options, base_steps, offer, search = self._real_mixed_bulk_pending_setup()
        staged_steps = [
            *base_steps, tap(9.8, offer), key(10.25, "a", cmd=True),
            {"t": 10.55, "type": "paste", "text": "mixed-bulk"}, tap(11.1, search),
        ]
        staged = self.replay(staged_steps, until=11.8, **options)
        self.expect_rendered(staged, key="pending-cells-count", text="3 cells changed")
        self.expect_rendered(staged, key="detail-owned-field-2-staged-text", text="mixed-bulk")
        self.expect_rendered(staged, text="99", within="cell-0-3")
        self.expect_rendered(staged, text="mixed-bulk", within="cell-0-2")
        self.expect_rendered(staged, text="mixed-bulk", within="cell-2-2")
        self.assertEqual(rows(), initial, "stage-only changes must not write")

        preview_steps = [*staged_steps, tap(12.2, "pending-preview")]
        preview = self.replay(preview_steps, until=13.9, **options)
        self.expect_rendered(preview, key="pending-preview-error")
        self.assertFalse(visible(preview, key="pending-plan-dialog"))
        self.expect_rendered(preview, key="pending-cells-count", text="3 cells changed")
        self.expect_rendered(preview, text="99", within="cell-0-3")
        self.expect_rendered(preview, text="mixed-bulk", within="cell-0-2")
        self.expect_rendered(preview, text="mixed-bulk", within="cell-2-2")
        self.assertEqual(rows(), initial, "mixed preview rejects without writing any member")

        rejected_steps = [*preview_steps, tap(14.3, "pending-commit")]
        rejected = self.replay(rejected_steps, until=16.6, **options)
        self.expect_rendered(rejected, key="table-status-error")
        self.expect_rendered(rejected, key="pending-cells-count", text="3 cells changed")
        self.expect_rendered(rejected, text="99", within="cell-0-3")
        self.expect_rendered(rejected, text="mixed-bulk", within="cell-0-2")
        self.expect_rendered(rejected, text="mixed-bulk", within="cell-2-2")
        self.assertEqual(rows(), initial, "mixed explicit Commit refuses the whole group atomically")

        rolled = self.replay([*rejected_steps, tap(17.0, "pending-rollback")], until=18.1, **options)
        self.assertFalse(visible(rolled, key="pending-changes-bar"))
        self.assertFalse(visible(rolled, key="table-status-error"))
        self.expect_rendered(rolled, text="10", within="cell-0-3")
        self.expect_rendered(rolled, text="first", within="cell-0-2")
        self.expect_rendered(rolled, text="third", within="cell-2-2")
        self.assertEqual(rows(), initial)

    def test_real_table_detail_bulk_clear_and_ambiguous_selection(self):
        """An empty string and SQL NULL stay distinct; no implicit all-row edit."""
        self._bulk_detail_fixture(None)
        original = [(1, "first", 0), (2, "", 0), (3, None, 1)]
        self.assertEqual(self._bulk_detail_rows(), original)
        route = self._bulk_detail_route(2, 0)
        options = {"size": "1440x900", "theme": "light", "fps": 15, "timeout": 180}
        base = self.replay(route, until=7.3, **options)
        self.expect_rendered(base, key="detail-panel-editing-rows", text="Editing 2 rows")
        self.expect_rendered(base, key="detail-owned-field-2-text", text="first")
        offer = "detail-owned-field-2-edit"
        self.expect_rendered(base, key=offer)
        search = self._prefix_key(base, "detail-panel-search-input-")

        # Header Select All has no positively selected representative.
        all_rows = self.replay(
            [*route, tap(7.6, "table-data-select-all")], until=8.3, **options,
        )
        self.assertTrue(visible(all_rows, text="3/3 selected", within="table-grid-selection-bar"))
        self.expect_rendered(all_rows, key="detail-panel-editing-rows", text="Editing 3 rows")
        self.expect_rendered(all_rows, key="detail-owned-field-2-text", text="first")
        self.assertFalse(visible(all_rows, key=offer))
        self.assertFalse(visible(all_rows, key="pending-changes-bar"))
        self.assertEqual(self._bulk_detail_rows(), original)

        clear = [
            *route, tap(7.6, offer), chord(8.1, "a", cmd=True),
            key(8.4, "Backspace"), tap(8.9, search),
        ]
        staged = self.replay(clear, until=9.6, **options)
        self.expect_rendered(staged, key="pending-cells-count", text="1 cells changed")
        self.expect_rendered(staged, key="detail-owned-field-2-staged-null", text="NULL")
        self.assertEqual(self._bulk_detail_rows(), original)
        committed = self.replay([*clear, tap(10.0, "pending-commit")], until=11.5, **options)
        self.assertFalse(visible(committed, key="pending-changes-bar"))
        final = [(1, None, 1), (2, "", 0), (3, None, 1)]
        self.assertEqual(self._bulk_detail_rows(), final)

        settings = self.root / "settings.json"
        protected_settings = json.loads(settings.read_text(encoding="utf-8"))
        protected_settings["safeMode"] = True
        settings.write_text(json.dumps(protected_settings), encoding="utf-8")
        protected = self.replay(route, until=7.3, **options)
        self.expect_rendered(protected, key="detail-panel-editing-rows", text="Editing 2 rows")
        self.assertFalse(visible(protected, key=offer))
        self.assertFalse(visible(protected, key="pending-changes-bar"))
        self.assertEqual(self._bulk_detail_rows(), final)

    def test_native_table_inline_escape_does_not_clear_existing_pending_cell(self):
        """Escape cancels the focused TEXT field only, preserving sibling Grid drafts."""
        fixture(self.store, self.db)
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("ALTER TABLE customers ADD COLUMN note TEXT")
            db.execute("UPDATE customers SET note='prior' WHERE id=1")
        (self.root / "settings.json").write_text(json.dumps({
            "ui": {"language": "en", "themeMode": "light"}, "safeMode": False,
        }), encoding="utf-8")
        offer = "detail-owned-field-2-edit"
        escaped = self.replay([
            *OPEN, {**tap(4.3, "cell-0-1"), "type": "double-click"},
            chord(4.8, "a", cmd=True), type_steps(5.1, "prior-staged"), key(5.8, "Enter"),
            tap(6.4, "cell-0-0"), tap(7.0, "content-toolbar-detail-toggle"),
            tap(7.7, offer), chord(8.3, "a", cmd=True), type_steps(8.6, "discard-new"),
            key(9.2, "Escape"),
        ], until=10.0, checkpoints=(7.4, 9.0), size="1440x900", theme="light", fps=15, timeout=180)
        before, typing = [
            json.loads((self.root / f"tree.{i}.json").read_text(encoding="utf-8"))
            for i in range(2)
        ]
        self.expect_rendered(before, key="pending-cells-count", text="1 cells changed")
        self.expect_rendered(before, key="detail-owned-field-1-staged-text", text="prior-staged")
        editor = self._prefix_key(typing, "detail-panel-inline-2-")
        self.assertEqual(self._one(typing, editor).get("text"), "discard-new")
        self.assertFalse(visible(escaped, key=editor))
        self.expect_rendered(escaped, key=offer)
        self.assertEqual(self._focused(escaped), [offer])
        self.expect_rendered(escaped, key="pending-cells-count", text="1 cells changed")
        self.expect_rendered(escaped, key="detail-owned-field-1-staged-text", text="prior-staged")
        self.expect_rendered(escaped, key="detail-owned-field-2-text", text="prior")
        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
            self.assertEqual(db.execute("SELECT customer_name,note FROM customers ORDER BY id").fetchall(),
                             [("fixture-ada", "prior"), ("fixture-lin", None)])

    def test_native_detail_field_search_filters_clears_and_restores_quick_look(self):
        self._quick_look_fixture()
        original = self._rows()
        route = self._detail_route()
        options = {"size": "960x640", "theme": "light"}
        base = self.replay(route, until=5.6, **options)
        search = self._prefix_key(base, "detail-panel-search-input-")
        clear = f"detail-panel-search-clear-{search.rsplit('-', 1)[-1]}"
        initial_opener = self._prefix_key(base, "detail-owned-field-3-quick-look-")
        self.assertEqual(self._field_ids(base), ["0", "1", "2", "3", "4"])

        search_steps = [*route, tap(5.8, search), type_steps(6.0, "json", every=0.03)]
        filtered = self.replay(search_steps, until=6.9, **options)
        self.assertEqual(self._one(filtered, search)["text"], "json")
        self.assertEqual(self._focused(filtered), [search])
        self.assertEqual(self._field_ids(filtered), ["3"])
        self.expect_rendered(filtered, key=clear)
        opener = self._prefix_key(filtered, "detail-owned-field-3-quick-look-")
        self.assertNotEqual(opener, initial_opener)
        looked = self.replay([*search_steps, tap(6.9, opener)], until=7.6, **options)
        self.expect_rendered(looked, key=DETAIL)
        self.expect_rendered(looked, key=f"{DETAIL}-title", text="data_json")
        self.assertEqual(self._editor(looked, DETAIL).get("text"), JSON_VALUE)

        missing_steps = [*route, tap(5.8, search), type_steps(6.0, "missing", every=0.03)]
        missing = self.replay(missing_steps, until=7.0, **options)
        self.assertEqual(self._field_ids(missing), [])
        self.expect_rendered(missing, key="detail-panel-no-columns-text",
                             text="No matching columns")
        cleared = self.replay([*missing_steps, tap(7.2, clear)], until=7.9, **options)
        self.assertEqual(self._one(cleared, search)["text"], "")
        self.assertEqual(self._focused(cleared), [search])
        self.assertEqual(self._field_ids(cleared), ["0", "1", "2", "3", "4"])
        self.assertTrue(self._prefix_key(cleared, "detail-owned-field-3-quick-look-"))
        self.assertFalse(visible(cleared, key="detail-panel-no-columns-text"))
        self.assertEqual(self._rows(), original)

    def test_native_column_stats_dialog_from_header_menu_shows_aggregates(self):
        settings = self._quick_look_fixture()
        original = self._rows()
        original_bytes = (settings.read_bytes(), self.store.read_bytes())
        options = {"size": "960x640", "theme": "light"}
        menu = self.replay([*OPEN, right_click(4.8, 2)], until=5.4, **options)
        self.expect_rendered(menu, text="Column Stats", within="table-column-freeze-item5")

        stats_steps = [*OPEN, right_click(4.8, 2), tap(5.4, "table-column-freeze-item5")]
        stats = self.replay(stats_steps, until=6.8, **options)
        self.expect_rendered(stats, key="column-stats-dialog")
        self.expect_rendered(stats, key="column-stats-dialog-title", text="Column Stats — score")
        aggregates = [
            ("Total rows", "2"), ("Non-null values", "2"), ("NULL values", "0"),
            ("Distinct values", "2"), ("Minimum", "10"), ("Maximum", "20"),
            ("Average", "15"),
        ]
        for index, (label, value) in enumerate(aggregates):
            self.expect_rendered(stats, key=f"column-stats-dialog-cell-{index}-label", text=label)
            self.expect_rendered(stats, key=f"column-stats-dialog-cell-{index}-value", text=value)
        x, y, width, height = self._settled_rect(stats, "column-stats-dialog")
        viewport_width, viewport_height = stats["viewport"]
        self.assertAlmostEqual(x + width / 2, viewport_width / 2, delta=1.0)
        self.assertAlmostEqual(y + height / 2, viewport_height / 2, delta=1.0)

        escaped = self.replay([*stats_steps, key(6.9, "Escape")], until=7.6, **options)
        self.assertFalse(visible(escaped, key="column-stats-dialog"))
        self.assertEqual(self._focused(escaped), ["data-grid-scroll"])
        self.assertEqual(self._rows(), original)
        self.assertEqual((settings.read_bytes(), self.store.read_bytes()), original_bytes)

    def test_native_column_stats_text_and_empty_numeric_table_without_history_or_writes(self):
        settings = self._quick_look_fixture()
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("CREATE TABLE empty_stats(id INTEGER PRIMARY KEY, score INTEGER)")
            db.commit()
            self.assertEqual(db.execute("PRAGMA journal_mode=WAL").fetchone(), ("wal",))
        before = (self.db.read_bytes(), settings.read_bytes(), self.store.read_bytes())
        options = {"size": "960x640", "theme": "light"}
        cases = (
            (OPEN, 1, "customer_name", ["2", "2", "0", "2", "fixture-ada", "fixture-lin"], False),
            ((tap(.5, "conn-open-e2e-sqlite"), tap(3, "tree-table-empty_stats")),
             1, "score", ["0", "0", "0", "0", "—", "—", "—"], True),
        )
        for opened, raw, column, values, avg in cases:
            with self.subTest(column=column):
                steps = [*opened, right_click(4.8, raw), tap(5.4, "table-column-freeze-item5")]
                result = self.replay(steps, until=6.8, **options)
                self.expect_rendered(result, key="column-stats-dialog-title", text=f"Column Stats — {column}")
                for index, value in enumerate(values):
                    self.expect_rendered(result, key=f"column-stats-dialog-cell-{index}-value", text=value)
                self.assertEqual(visible(result, key="column-stats-dialog-cell-6-value"), avg)
                self.assertEqual(visible(result, key="column-stats-dialog-avg-note"), not avg)
                escaped = self.replay([*steps, key(6.9, "Escape")], until=7.6, **options)
                self.assertFalse(visible(escaped, key="column-stats-dialog"))
                self.assertEqual(self._focused(escaped), ["data-grid-scroll"])
        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
            self.assertEqual(db.execute("SELECT customer_name FROM customers ORDER BY id").fetchall(), [("fixture-ada",), ("fixture-lin",)])
            self.assertEqual(db.execute("SELECT COUNT(*) FROM empty_stats").fetchone(), (0,))
        history = self.root / "query-history.json"
        self.assertFalse(history.exists() and json.loads(history.read_text(encoding="utf-8")))
        self.assertEqual((self.db.read_bytes(), settings.read_bytes(), self.store.read_bytes()), before)
