"""Real native CSV review and transactional SQLite append without external services."""
from contextlib import closing
import json
import sqlite3

from offline import DATA_SETTINGS, SETTINGS, fill, key
from scenarios import tap, visible

IMPORT = "content-view-import-dialog"
TABLE = "tree-table-q.records"
TABLE_MENU = "navigator-table-structure-menu"


class CsvImportJourneys:
    def csv_import_fixture(self):
        with closing(sqlite3.connect(self.db)) as db:
            db.executescript("""
                CREATE TABLE "q.records"(
                    id INTEGER PRIMARY KEY,
                    note TEXT NOT NULL,
                    tag TEXT,
                    memo TEXT DEFAULT 'original default'
                );
                INSERT INTO "q.records" VALUES (9, 'already here', 'retained', 'old memo');
            """)
        self.store.write_text(json.dumps({"connections": [
            {"id": "csv-dst", "name": "Writable fixture", "databaseType": "sqlite",
             "database": str(self.db), "connectionTimeout": 8},
            {"id": "csv-ro", "name": "Read-only fixture", "databaseType": "sqlite",
             "database": str(self.db), "readOnly": True, "connectionTimeout": 8},
        ]}), encoding="utf-8")

    def csv_steps(self, source, profile="csv-dst"):
        return [
            SETTINGS, DATA_SETTINGS, *fill(2.35, "import-source-input", str(source)),
            tap(5.6, "import-next"), tap(6.35, f"native-csv-profile-{profile}"),
            *fill(7.0, "import-target-input", "q.records"), tap(8.35, "import-finish"),
        ]

    def csv_target_rows(self):
        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
            return db.execute("""
                SELECT id, note, tag, typeof(tag), memo FROM "q.records" ORDER BY id
            """).fetchall()

    def expect_csv_unchanged(self, before, originals, *, navigator_open=False):
        self.assertEqual(self.csv_target_rows(), before)
        self.assertEqual(self.db.read_bytes(), originals)
        if navigator_open:
            # A connected SQLite pool can leave its WAL bookkeeping behind
            # when the snapshot process exits. It must contain no write frames.
            wal = self.db.with_name(self.db.name + "-wal")
            self.assertEqual(wal.read_bytes() if wal.exists() else b"", b"")
            self.assertFalse(self.db.with_name(self.db.name + "-journal").exists())
            return
        for suffix in ("-wal", "-shm", "-journal"):
            self.assertFalse(self.db.with_name(self.db.name + suffix).exists())

    def navigator_csv_menu(self, profile):
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        return [
            tap(.55, f"conn-open-{profile}"),
            {"t": 3.4, "type": "secondary-click", "key": TABLE},
        ]

    def navigator_csv_open(self, size):
        steps = self.navigator_csv_menu("csv-dst")
        menu = self.replay(steps, until=4.4, size=size)
        actions = [node for node in menu["elements"]
                   if node.get("label") == "Import Data" and f"/{TABLE_MENU}/" in node["path"]]
        self.assertEqual(len(actions), 1)
        return [*steps, tap(4.8, actions[0]["key"])]

    def expect_csv_focus(self, tree, target):
        self.assertEqual([node.get("key") for node in tree["elements"]
                          if node.get("focused") and not node.get("exiting")], [target])

    def test_native_navigator_csv_limits_read_only_and_restores_keyboard_focus_on_cancel(self):
        self.csv_import_fixture()
        source = self.root / "new.csv"
        source.write_text('id,note,tag\n1,Ada,""\n2,Lin,\n', encoding="utf-8")
        before = self.csv_target_rows()
        originals = self.db.read_bytes()
        size = "960x640"

        readonly = self.replay(self.navigator_csv_menu("csv-ro"), until=4.4, size=size)
        self.expect_rendered(readonly, within=TABLE_MENU, text="Open Table")
        self.assertFalse(visible(readonly, within=TABLE_MENU, text="Import Data"))
        self.expect_csv_unchanged(before, originals)

        opened = self.navigator_csv_open(size)
        # The writable connection initializes the database's journal mode.
        originals = self.db.read_bytes()
        self.expect_csv_unchanged(before, originals, navigator_open=True)
        choose = [*opened, key(5.6, "Enter")]
        picker_cancelled = self.replay([
            *choose, {"t": 6.2, "type": "file-dialog-cancel"},
        ], until=6.8, size=size)
        self.expect_rendered(picker_cancelled, key=f"{IMPORT}-select-file")
        self.expect_csv_focus(picker_cancelled, f"{IMPORT}-select-file")
        self.expect_csv_unchanged(before, originals, navigator_open=True)

        review = [*choose, {"t": 6.2, "type": "file-dialog", "path": str(source)}]
        preview = self.replay(review, until=7.4, size=size)
        self.expect_rendered(preview, key="import-mapping-table")
        self.expect_rendered(preview, key=f"{IMPORT}-confirm")
        self.expect_rendered(preview, key="vertical-scrollbar", within=f"{IMPORT}-body-scroll-area")
        self.expect_csv_unchanged(before, originals, navigator_open=True)

        scrolled = self.replay([*review, key(7.7, "End")], until=8.4, size=size)
        self.assertLess(self._settled_rect(scrolled, f"{IMPORT}-execution")[1],
                        self._settled_rect(preview, f"{IMPORT}-execution")[1])
        self.assertEqual(self._settled_rect(scrolled, f"{IMPORT}-footer"),
                         self._settled_rect(preview, f"{IMPORT}-footer"))

        for dismiss in (key(7.8, "Escape"), tap(7.8, f"{IMPORT}-cancel")):
            cancelled = self.replay([*review, dismiss], until=8.5, size=size)
            self.assertFalse(visible(cancelled, key=f"{IMPORT}-select-file"))
            self.expect_csv_focus(cancelled, TABLE)
            self.expect_csv_unchanged(before, originals, navigator_open=True)

    def test_native_navigator_csv_appends_and_rolls_back_a_later_sqlite_conflict(self):
        self.csv_import_fixture()
        source = self.root / "new.csv"
        before = self.csv_target_rows()
        size = "1440x900"
        opened = self.navigator_csv_open(size)
        originals = self.db.read_bytes()
        self.expect_csv_unchanged(before, originals, navigator_open=True)
        commit = [
            *opened, tap(5.6, f"{IMPORT}-select-file"),
            {"t": 6.2, "type": "file-dialog", "path": str(source)},
            tap(7.8, f"{IMPORT}-confirm"),
        ]
        source.write_text("id,note,tag\n12,would insert first,\n9,duplicate key,\n", encoding="utf-8")
        conflict = self.replay(commit, until=9, size=size)
        self.expect_rendered(conflict, key=f"{IMPORT}-result-stopped")
        self.assertTrue(any("A CSV row violates the target table constraints." in node.get("text", "")
                            for node in conflict["elements"]))
        self.expect_csv_unchanged(before, originals, navigator_open=True)

        incoming = 'id,note,tag\n1,Ada,""\n2,Lin,\n'
        source.write_text(incoming, encoding="utf-8")
        imported = self.replay(commit, until=9, size=size)
        self.expect_rendered(imported, key=f"{IMPORT}-result-completed")
        self.assertEqual(self.csv_target_rows(), [
            (1, "Ada", "", "text", "original default"),
            (2, "Lin", None, "null", "original default"),
            *before,
        ])
        self.assertEqual(source.read_text(encoding="utf-8"), incoming)

    def test_native_csv_import_reviews_cancels_and_appends_real_sqlite_rows(self):
        self.csv_import_fixture()
        with closing(sqlite3.connect(self.db)) as db:
            db.execute('ALTER TABLE "q.records" ADD COLUMN "Ä" TEXT')
            db.execute('ALTER TABLE "q.records" ADD COLUMN "ä" TEXT')
        source = self.root / "new.csv"
        incoming = 'id,note,tag,Ä,ä\r\n1,"O\'Brien said ""你好"", and left","",first,second\r\n2,"café, 東京",,third,fourth\r\n'
        source.write_bytes(incoming.encode("utf-8"))
        before = [(9, "already here", "retained", "text", "old memo")]
        original = self.db.read_bytes()
        self.expect_csv_unchanged(before, original)

        initial = self.csv_steps(source)
        pending = self.replay(initial, until=10)
        self.expect_rendered(pending, key="native-csv-review", text="new.csv → Writable fixture / q.records")
        self.expect_rendered(pending, key="native-csv-count", text="Rows to append: 2")
        for index, heading in enumerate(("id", "note", "tag", "Ä", "ä")):
            self.expect_rendered(pending, key=f"native-csv-column-{index}", text=f"{heading} → {heading}")
        self.expect_csv_unchanged(before, original)

        cancelled = self.replay([*initial, tap(10.4, "native-csv-cancel")], until=11.6)
        self.expect_rendered(cancelled, key="import-finish")
        self.assertFalse(visible(cancelled, key="native-csv-success"))
        self.assertFalse(visible(cancelled, key="native-csv-review"))
        self.expect_csv_unchanged(before, original)

        readonly = self.replay(self.csv_steps(source, "csv-ro"), until=10.1)
        self.expect_rendered(readonly, key="import-error", text="The CSV import target is read-only.")
        self.assertFalse(visible(readonly, key="native-csv-append"))
        self.expect_csv_unchanged(before, original)

        imported = self.replay([*initial, tap(10.4, "native-csv-append")], until=12.0)
        self.expect_rendered(imported, key="native-csv-success", text="Imported 2 rows.")
        self.assertEqual(self.csv_target_rows(), [
            (1, 'O\'Brien said "你好", and left', "", "text", "original default"),
            (2, "café, 東京", None, "null", "original default"),
            *before,
        ])
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute(
                'SELECT "Ä", "ä" FROM "q.records" WHERE id < 9 ORDER BY id'
            ).fetchall(), [("first", "second"), ("third", "fourth")])
        self.assertEqual(source.read_bytes(), incoming.encode("utf-8"))

    def test_native_csv_import_refuses_malformed_and_rolls_back_later_conflict(self):
        self.csv_import_fixture()
        source = self.root / "bad.csv"
        before = self.csv_target_rows()
        original = self.db.read_bytes()

        source.write_text('id,note\n1,"unterminated\n', encoding="utf-8")
        malformed = self.replay(self.csv_steps(source), until=10)
        self.expect_rendered(malformed, key="import-error",
                             text="The CSV contains an unterminated quoted field.")
        self.assertFalse(visible(malformed, key="native-csv-append"))
        self.expect_csv_unchanged(before, original)

        source.write_text("id,note\n12,would insert first\n9,duplicate key\n", encoding="utf-8")
        conflicted = self.replay([
            *self.csv_steps(source), tap(10.4, "native-csv-append"),
        ], until=12)
        self.expect_rendered(conflicted, key="import-error",
                             text="A CSV row violates the target table constraints.")
        self.assertFalse(visible(conflicted, key="native-csv-success"))
        self.expect_csv_unchanged(before, original)

    def test_native_csv_import_rejects_duplicate_headers_and_target_triggers(self):
        self.csv_import_fixture()
        with closing(sqlite3.connect(self.db)) as db:
            db.executescript("""
                CREATE TABLE import_audit (note TEXT);
                CREATE TRIGGER records_audit AFTER INSERT ON "Q.RECORDS"
                BEGIN INSERT INTO import_audit VALUES (NEW.note); END;
            """)
        source = self.root / "guard.csv"
        before = self.csv_target_rows()
        original = self.db.read_bytes()

        source.write_text("id,note,note\n1,first field,second field\n", encoding="utf-8")
        duplicate = self.replay(self.csv_steps(source), until=10)
        self.expect_rendered(duplicate, key="import-error", text="The CSV has duplicate headers.")
        self.assertFalse(visible(duplicate, key="native-csv-review"))
        self.expect_csv_unchanged(before, original)

        source.write_text("id,note\n2,must not be imported\n", encoding="utf-8")
        guarded = self.replay(self.csv_steps(source), until=10)
        self.expect_rendered(guarded, key="import-error",
                             text="Choose an existing ordinary SQLite table with no triggers.")
        self.assertFalse(visible(guarded, key="native-csv-append"))
        self.expect_csv_unchanged(before, original)
        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
            self.assertEqual(db.execute("SELECT note FROM import_audit").fetchall(), [])
