"""Real multi-table batch export through the live SQLite connection.

Only the operating-system save dialog response is scripted. The actual
navigator, typed selection, host job and ZIP writer are exercised.
"""
import csv
import hashlib
import io
import json
import re
import sqlite3
import zipfile
from contextlib import closing

from scenarios import fixture, tap, visible


DIALOG = "batch-export-dialog"
EXPORT = f"{DIALOG}-footer-export"


class NavigatorBatchExportJourney:
    def test_native_batch_export_selects_exact_multiple_tables_and_never_clobbers(self):
        fixture(self.store, self.db)
        profile = json.loads(self.store.read_text())
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile))
        with closing(sqlite3.connect(self.db)) as db, db:
            db.executescript("""
                PRAGMA journal_mode=DELETE;
                CREATE TABLE batch_a(id INTEGER PRIMARY KEY, label TEXT NOT NULL);
                CREATE TABLE batch_b(id INTEGER PRIMARY KEY, label TEXT NOT NULL);
                CREATE TABLE batch_decoy(id INTEGER PRIMARY KEY, label TEXT NOT NULL);
                INSERT INTO batch_a VALUES(1,'alpha, comma'),(2,'second');
                INSERT INTO batch_b VALUES(7,'beta'),(8,'quoted "value"');
                INSERT INTO batch_decoy VALUES(99,'never export this');
            """)
        expected = {}
        with closing(sqlite3.connect(self.db.as_uri() + "?mode=ro", uri=True)) as db:
            for name in ("batch_a", "batch_b"):
                expected[name] = [("id", "label"), *[
                    (str(row[0]), row[1])
                    for row in db.execute(f"SELECT id,label FROM {name} ORDER BY id")
                ]]
        before = self.db.read_bytes()
        self.root.joinpath("settings.json").write_text(json.dumps({
            "ui": {"language": "en", "themeMode": "light"},
        }))
        occupied = self.root / "already-exists.zip"
        occupied.write_bytes(b"pre-existing export must survive")
        output = self.root / "batch-selected.zip"
        size = "960x640"
        entry = [
            tap(.5, "conn-open-e2e-sqlite"),
            {"t": 3.4, "type": "secondary-click", "key": "tree-db-main"},
        ]
        menu = self.replay(entry, until=4.3, size=size, theme="light", fps=15)
        item_pattern = re.compile(r"/(navigator-(?:sqlite-database|batch-export-menu)-item\d+)/")
        choices = [node for node in menu["elements"]
                   if node.get("text") == "Export…"
                   and item_pattern.search(node["path"]) and not node.get("exiting")]
        self.assertEqual(len(choices), 1, "live database must expose exactly one Batch Export")
        action = item_pattern.search(choices[0]["path"]).group(1)
        opened = [*entry, tap(4.7, action)]
        steps = [
            *opened,
            tap(5.6, f"{DIALOG}-table-batch_a"),
            tap(6.0, f"{DIALOG}-table-batch_b"),
            tap(6.4, f"{DIALOG}-mode-group-item-1"),  # Data only; CSV + zip remain defaults.
            tap(7.2, EXPORT),
            {"t": 8.0, "type": "file-dialog-cancel"},
        ]
        # Probe the genuine system-picker cancellation before executing either job.
        cancelled = self.replay(steps, until=8.7, size=size, theme="light", fps=15)
        self.expect_rendered(cancelled, key=EXPORT)
        self.assertFalse(visible(cancelled, key=f"{DIALOG}-success"))
        self.assertFalse(visible(cancelled, key=f"{DIALOG}-error"))
        self.assertFalse(output.exists(), "picker cancellation creates no archive")
        self.assertEqual(occupied.read_bytes(), b"pre-existing export must survive")
        steps += [
            tap(9.2, EXPORT),
            {"t": 10.0, "type": "file-dialog", "path": str(occupied)},
        ]
        occupied_attempt = self.replay(steps, until=12.4, size=size, theme="light", fps=15)
        self.assertEqual(
            hashlib.sha256(occupied.read_bytes()).hexdigest(),
            hashlib.sha256(b"pre-existing export must survive").hexdigest(),
            "the existing destination changed (overwrite is not authorized by this picker receipt)",
        )
        self.expect_rendered(occupied_attempt, key=f"{DIALOG}-error")
        self.assertFalse(visible(occupied_attempt, key=f"{DIALOG}-success"))
        self.assertFalse(output.exists())
        steps += [
            tap(13.0, EXPORT),
            {"t": 13.8, "type": "file-dialog", "path": str(output)},
            tap(18.0, f"{DIALOG}-footer-close"),
        ]
        closed = self.replay(steps, until=19.0, size=size, theme="light",
                             fps=15, timeout=180,
                             checkpoints=(5.3, 6.8, 8.7, 12.4, 17.2))
        initial, selected, picker_cancelled, failed, success = [
            json.loads(self.root.joinpath(f"tree.{index}.json").read_text())
            for index in range(5)
        ]

        def present(tree, key):
            return next(node for node in tree["elements"] if node.get("key") == key
                        and not node.get("exiting"))

        for name in ("batch_a", "batch_b", "batch_decoy"):
            self.expect_rendered(initial, key=f"{DIALOG}-table-{name}")
        self.assertTrue(present(initial, EXPORT).get("disabled"))
        self.assertFalse(present(selected, EXPORT).get("disabled"))
        self.assertTrue(present(selected, f"{DIALOG}-mode-group-item-1").get("itemSelected"))
        self.assertTrue(present(selected, f"{DIALOG}-output-group-item-1").get("itemSelected"))
        x, y, w, h = present(initial, DIALOG)["rect"]
        self.assertGreater(w, 0)
        self.assertGreater(h, 0)
        self.assertGreaterEqual(x, 0)
        self.assertGreaterEqual(y, 0)
        self.assertLessEqual(x + w, 960.5)
        self.assertLessEqual(y + h, 640.5)

        self.expect_rendered(picker_cancelled, key=EXPORT)
        self.assertFalse(present(picker_cancelled, EXPORT).get("disabled"))
        self.assertFalse(visible(picker_cancelled, key=f"{DIALOG}-success"))
        self.assertFalse(visible(picker_cancelled, key=f"{DIALOG}-error"))
        self.expect_rendered(failed, key=f"{DIALOG}-error")
        self.assertFalse(visible(failed, key=f"{DIALOG}-success"))
        self.assertFalse(present(failed, EXPORT).get("disabled"))
        self.expect_rendered(success, key=f"{DIALOG}-success")
        self.assertFalse(visible(closed, key=DIALOG))
        self.assertTrue(any(node.get("key") == "tree-db-main" and node.get("focused")
                            and not node.get("exiting") for node in closed["elements"]))
        self.assertEqual(occupied.read_bytes(), b"pre-existing export must survive")
        self.assertTrue(output.is_file(), "real batch job writes a ZIP")
        with zipfile.ZipFile(output) as bundle:
            self.assertCountEqual(bundle.namelist(), ["batch_a.csv", "batch_b.csv"])
            for name, rows in expected.items():
                exported = list(csv.reader(io.StringIO(bundle.read(f"{name}.csv").decode("utf-8-sig"))))
                self.assertEqual(tuple(exported[0]), rows[0])
                self.assertCountEqual([tuple(row) for row in exported[1:]], rows[1:])
        self.assertEqual(self.db.read_bytes(), before, "read-only export must not change the DB")
