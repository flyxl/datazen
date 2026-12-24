"""Open, confirm and commit a binary file through the ordinary Native table grid."""
from contextlib import closing
import json
import sqlite3

from offline import OPEN, key
from scenarios import fixture, tap, visible
from temporal_edit import open_picker


class BinaryCellLoadJourney:
    binary_theme = "light"
    binary_dialog = "table-binary-load-confirm"

    def seed_binary_cells(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}')
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("ALTER TABLE customers ADD COLUMN payload BLOB")
            db.execute("UPDATE customers SET payload=? WHERE id=1", (bytes([0, 255, 80]),))

    def stored_binary_cells(self):
        with closing(sqlite3.connect(self.db)) as db:
            return db.execute("SELECT id, payload FROM customers ORDER BY id").fetchall()

    def test_binary_file_confirmation_uses_clicked_cell_and_exact_bytes(self):
        self.seed_binary_cells()
        payload = bytes([0, 255, 128, 10, 0, 65])
        path = self.root / "replacement.bin"
        path.write_bytes(payload)
        baseline = self.stored_binary_cells()
        options = {"theme": self.binary_theme, "size": "960x640"}
        actions = [*OPEN, tap(4.7, "cell-0-1"), *open_picker(5.3)]
        pick = {"t": 7.7, "type": "file-dialog", "path": str(path)}
        cancelled = self.replay([*actions, {"t": 7.7, "type": "file-dialog-cancel"}], until=8.6, **options)
        self.assertFalse(visible(cancelled, key=self.binary_dialog))
        self.assertFalse(visible(cancelled, key="pending-changes-bar"))
        self.assertEqual(self.stored_binary_cells(), baseline)
        cancel = self.replay([*actions, pick, key(8.6, "Escape")], until=9.5,
                             checkpoints=(8.4,), **options)
        dialog = json.loads((self.root / "tree.0.json").read_text())
        self.expect_rendered(dialog, text="replacement.bin · 6 bytes", within=self.binary_dialog)
        self.expect_rendered(dialog, text='Load this file into the column "payload"?', within=self.binary_dialog)
        self.assertFalse(visible(cancel, key=self.binary_dialog))
        self.assertTrue(any(el.get("key") == "data-grid-scroll" and el.get("focused")
                            for el in cancel["elements"]))
        self.assertEqual(self.stored_binary_cells(), baseline)
        button_cancel = self.replay([*actions, pick, tap(8.6, "confirm-dialog-cancel")],
                                    until=9.5, **options)
        self.assertFalse(visible(button_cancel, key=self.binary_dialog))
        self.assertFalse(visible(button_cancel, key="pending-changes-bar"))
        self.assertTrue(any(el.get("key") == "data-grid-scroll" and el.get("focused")
                            for el in button_cancel["elements"]))
        self.assertEqual(self.stored_binary_cells(), baseline)
        pending = self.replay(
            [*actions, pick, tap(8.7, "confirm-dialog-ok")],
            until=9.2,
            **options,
        )
        self.expect_rendered(pending, key="pending-changes-bar")
        self.assertEqual(self.stored_binary_cells(), baseline)
        committed = self.replay(
            [*actions, pick, tap(8.7, "confirm-dialog-ok"), tap(9.5, "pending-commit")],
            until=10.5,
            checkpoints=(9.2,),
            **options,
        )
        staged = json.loads((self.root / "tree.0.json").read_text())
        self.expect_rendered(staged, key="pending-changes-bar")
        self.assertFalse(visible(committed, key="pending-changes-bar"))
        self.assertFalse(visible(committed, key="table-commit-confirm"))
        self.assertEqual(self.stored_binary_cells(), [(1, baseline[0][1]), (2, payload)])

    def test_binary_file_failure_and_read_only_do_not_stage(self):
        self.seed_binary_cells()
        baseline = self.stored_binary_cells()
        file = self.root / "fixture.unsupported"
        file.write_bytes(b"fixture")
        actions = [*OPEN, *open_picker(5.3)]
        failed = self.replay([*actions, {"t": 7.7, "type": "file-dialog", "path": str(file)}],
                             until=8.7, size="960x640", theme=self.binary_theme)
        self.expect_rendered(failed, key="table-binary-load-error")
        self.assertFalse(visible(failed, key=self.binary_dialog))
        self.assertFalse(visible(failed, key="pending-changes-bar"))
        oversized = self.root / "oversized.bin"
        with oversized.open("wb") as stream:
            stream.truncate(16 * 1024 * 1024 + 1)
        too_large = self.replay([*actions, {"t": 7.7, "type": "file-dialog", "path": str(oversized)}],
                                until=8.7, size="960x640", theme=self.binary_theme)
        self.expect_rendered(too_large, key="table-binary-load-error")
        self.assertFalse(visible(too_large, key=self.binary_dialog))
        self.assertFalse(visible(too_large, key="pending-changes-bar"))
        profiles = json.loads(self.store.read_text())
        profiles["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profiles))
        readonly = self.replay([*OPEN, actions[-3]], until=6.5, size="960x640", theme=self.binary_theme)
        self.expect_rendered(readonly, key="table-cell-context-menu")
        self.assertFalse(visible(readonly, text="Set Value", within="table-cell-context-menu"))
        self.assertEqual(self.stored_binary_cells(), baseline)
