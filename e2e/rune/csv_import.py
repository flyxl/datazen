"""Real native CSV review and transactional SQLite append without external services."""
from contextlib import closing
import json
import sqlite3

from offline import DATA_SETTINGS, SETTINGS, fill, key
from scenarios import tap, type_text, visible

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
            SETTINGS, DATA_SETTINGS,
            # The Data Browsing page now ends with the export/import tools
            # section, below the first viewport.
            {"t": 1.55, "type": "wheel", "key": "settings-content", "dy": -1200},
            *fill(2.35, "import-source-input", str(source)),
            tap(5.6, "import-next"), tap(6.35, f"native-csv-profile-{profile}"),
            *fill(7.0, "import-target-input", "q.records"), tap(8.35, "import-finish"),
            # The native review/error block grows below the step-1 section; scroll
            # the settings page once more so its last line is inside the viewport.
            {"t": 9.0, "type": "wheel", "key": "settings-content", "dy": -240},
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
            # The transaction result grows the settings page after the append;
            # scroll its last line into the viewport before reading the tree.
            {"t": 11.5, "type": "wheel", "key": "settings-content", "dy": -1200},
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

    def table_import_grid(self, profile="csv-dst"):
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        return [
            tap(.55, f"conn-open-{profile}"), tap(2.8, TABLE),
            {"t": 4.1, "type": "secondary-click", "key": "cell-0-1"},
        ]

    def table_import_open_grid(self):
        path = self.table_import_grid()
        menu = self.replay(path, until=5)
        actions = [node for node in menu["elements"]
                   if node.get("label") == "Import Data" and "/table-cell-context-menu/" in node["path"]]
        self.assertEqual(len(actions), 1)
        return [*path, tap(5.3, actions[0]["key"])]

    @staticmethod
    def table_import_file(opened, source):
        return [*opened, key(6.0, "Enter"), {"t": 6.5, "type": "file-dialog", "path": str(source)}]

    @staticmethod
    def table_import_choose(when, field, index):
        return [tap(when, f"{IMPORT}-{field}-trigger"), tap(when + .65, f"option{index}")]

    def test_native_grid_json_import_requires_unique_mapping_and_skips_bad_rows(self):
        self.csv_import_fixture()
        source = self.root / "renamed.json"
        source.write_text(json.dumps([
            {"record": 11, "title": "first", "payload": {"n": 7}, "disregard": "skip"},
            {"record": 9, "title": "conflict", "payload": None, "disregard": "skip"},
            {"record": 12, "title": "after", "payload": "", "disregard": "skip"},
        ]), encoding="utf-8")
        readonly = self.replay(self.table_import_grid("csv-ro"), until=5)
        self.expect_rendered(readonly, key="table-cell-context-menu")
        self.assertFalse(visible(readonly, text="Import Data", within="table-cell-context-menu"))

        before = self.csv_target_rows()
        opened = self.table_import_open_grid()
        original = self.db.read_bytes()
        conflict = [
            *self.table_import_file(opened, source),
            *self.table_import_choose(7.5, "match-mode", 1),
            *self.table_import_choose(9, "mapping-record", 1),
            *self.table_import_choose(10.5, "mapping-title", 1),
        ]
        checked = self.replay([*conflict, tap(11.5, f"{IMPORT}-confirm")], until=11.9)
        self.expect_rendered(checked, key="import-conflict-warning")
        confirm = next(node for node in checked["elements"] if node.get("key") == f"{IMPORT}-confirm")
        self.assertFalse(confirm["focusable"])
        self.expect_csv_unchanged(before, original, navigator_open=True)

        imported = self.replay([
            *conflict, *self.table_import_choose(12.1, "mapping-title", 2),
            *self.table_import_choose(13.6, "mapping-payload", 3),
            key(14.7, "End"),
            tap(15.2, f"{IMPORT}-conflict-strategy-item-1"),
            tap(16.1, f"{IMPORT}-confirm"),
        ], until=17.5)
        self.expect_rendered(imported, key=f"{IMPORT}-result-completed")
        self.expect_rendered(imported, key=f"{IMPORT}-failure-1")
        self.assertEqual(self.csv_target_rows(), [
            *before,
            (11, "first", '{"n":7}', "text", "original default"),
            (12, "after", "", "text", "original default"),
        ])

    def test_native_grid_xlsx_import_selects_second_sheet(self):
        self.csv_import_fixture()
        source = self.root / "worksheets.xlsx"
        write_workbook(source)
        before = self.csv_target_rows()
        opened = self.table_import_open_grid()
        original = self.db.read_bytes()
        import_steps = [
            *self.table_import_file(opened, source),
            *self.table_import_choose(7.6, "sheet", 1),
        ]
        cancelled = self.replay([*import_steps, key(9.2, "Escape")], until=10)
        self.expect_csv_focus(cancelled, "data-grid-scroll")
        self.expect_csv_unchanged(before, original, navigator_open=True)

        imported = self.replay([*import_steps, tap(9.2, f"{IMPORT}-confirm")], until=10.5)
        self.expect_rendered(imported, key=f"{IMPORT}-result-completed")
        self.assertEqual(self.csv_target_rows(), [
            *before, (31, "第二页", None, "null", "original default"),
        ])

    def test_native_grid_import_searches_target_and_respects_keyboard_dismissal(self):
        self.csv_import_fixture()
        with closing(sqlite3.connect(self.db)) as db:
            db.execute("CREATE TABLE archive_records (id INTEGER PRIMARY KEY, note TEXT)")
            db.commit()
        source = self.root / "archive.json"
        note = "A long note makes the preview column wider"
        source.write_text(json.dumps([{"id": 51, "note": note}]), encoding="utf-8")
        before = self.csv_target_rows()
        opened = self.table_import_open_grid()
        picker = f"{IMPORT}-target-table"
        search = [
            *self.table_import_file(opened, source), tap(7.6, f"{picker}-trigger"),
            type_text(8.2, "archive"),
        ]
        options = self.replay(search, until=9)
        self.expect_rendered(options, key=f"{picker}-option-archive_records")
        self.assertFalse(visible(options, key=f"{picker}-option-q.records"))
        x, y, _, height = self._settled_rect(options, f"{picker}-trigger")
        popup = self._settled_rect(options, f"{picker}-content")
        self.assertAlmostEqual(popup[0], x, delta=1)
        self.assertGreaterEqual(popup[1], y + height)

        dismissed = self.replay([*search, key(9.2, "Escape")], until=9.8)
        self.expect_rendered(dismissed, key=f"{IMPORT}-select-file")
        self.expect_csv_focus(dismissed, f"{picker}-value-trigger")
        self.assertFalse(visible(dismissed, key=f"{picker}-option-archive_records"))
        self.assertEqual(self.csv_target_rows(), before)

        choose = [
            *search, key(9.2, "Escape"), key(9.9, "Down"),
            type_text(10.4, "archive"), key(11.1, "Enter"),
        ]
        preview = self.replay(choose, until=11.9)
        self.expect_rendered(preview, text="archive_records", within=f"{picker}-trigger")
        id_cell = self._settled_rect(preview, f"{IMPORT}-preview-cell-0-0")
        note_cell = self._settled_rect(preview, f"{IMPORT}-preview-cell-0-1")
        self.assertGreater(note_cell[2], id_cell[2])

        imported = self.replay([*choose, tap(12.4, f"{IMPORT}-confirm")], until=13.8)
        self.expect_rendered(imported, key=f"{IMPORT}-result-completed")
        self.assertEqual(self.csv_target_rows(), before)
        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
            self.assertEqual(db.execute("SELECT id, note FROM archive_records").fetchall(),
                             [(51, note)])

    def test_native_grid_csv_commit_modes_have_distinct_rollback_boundaries(self):
        self.csv_import_fixture()
        source = self.root / "batches.csv"
        source.write_text("id,note\n" + "".join(f"{index},row {index}\n" for index in range(100, 601))
                          + "9,duplicate key\n", encoding="utf-8")
        before = self.csv_target_rows()
        opened = self.table_import_open_grid()
        original = self.db.read_bytes()
        base = self.table_import_file(opened, source)
        stopped = self.replay([*base, tap(8.3, f"{IMPORT}-confirm")], until=10.8)
        self.expect_rendered(stopped, key=f"{IMPORT}-result-stopped")
        self.expect_csv_unchanged(before, original, navigator_open=True)

        batched = self.replay([
            *base, key(7.8, "End"), tap(8.4, f"{IMPORT}-commit-mode-item-1"),
            tap(9.2, f"{IMPORT}-confirm"),
        ], until=11.7)
        self.expect_rendered(batched, key=f"{IMPORT}-result-stopped")
        result = next(node["text"] for node in batched["elements"]
                      if node.get("key") == f"{IMPORT}-result-stopped-text")
        self.assertIn("500 committed rows", result)
        rows = self.csv_target_rows()
        self.assertEqual(len(rows), 501)
        self.assertEqual(rows[0], before[0])
        self.assertEqual([row[0] for row in rows[1:]], list(range(100, 600)))


def write_workbook(path):
    """A minimal OOXML workbook with a header-only sheet and a typed second sheet."""
    from zipfile import ZIP_DEFLATED, ZipFile

    namespace = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
    relations = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
    package = "http://schemas.openxmlformats.org/package/2006/relationships"
    book = f'<workbook xmlns="{namespace}" xmlns:r="{relations}"><sheets>'
    links = f'<Relationships xmlns="{package}">'
    header = ('<row r="1"><c r="A1" t="inlineStr"><is><t>id</t></is></c>'
              '<c r="B1" t="inlineStr"><is><t>note</t></is></c></row>')
    with ZipFile(path, "w", ZIP_DEFLATED) as archive:
        for index, name in enumerate(("Headers", "Records"), 1):
            book += f'<sheet name="{name}" sheetId="{index}" r:id="rId{index}"/>'
            links += f'<Relationship Id="rId{index}" Type="{relations}/worksheet" Target="worksheets/sheet{index}.xml"/>'
            data = "" if index == 1 else (
                '<row r="2"><c r="A2"><v>31</v></c>'
                '<c r="B2" t="inlineStr"><is><t>第二页</t></is></c></row>'
            )
            archive.writestr(f"xl/worksheets/sheet{index}.xml",
                             f'<worksheet xmlns="{namespace}"><sheetData>{header}{data}</sheetData></worksheet>')
        archive.writestr("xl/workbook.xml", book + "</sheets></workbook>")
        archive.writestr("xl/_rels/workbook.xml.rels", links + "</Relationships>")
        archive.writestr("_rels/.rels", f'<Relationships xmlns="{package}">'
                         f'<Relationship Id="rId1" Type="{relations}/officeDocument" Target="xl/workbook.xml"/>'
                         "</Relationships>")
        archive.writestr("[Content_Types].xml",
                         '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
                         '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
                         '<Default Extension="xml" ContentType="application/xml"/>'
                         '<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>'
                         '<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>'
                         '<Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>'
                         "</Types>")
