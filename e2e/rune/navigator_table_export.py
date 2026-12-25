"""Export one qualified Navigator table through native desktop export."""

import csv
from contextlib import closing
import json
import sqlite3

from offline import key
from scenarios import fixture, tap, visible


DIALOG = "content-view-export-dialog"
CONFIRM = f"{DIALOG}-confirm"
TABLE = "tree-table-customers"


class NavigatorTableExportJourney:
    table_export_theme = "light"

    def test_navigator_table_export_standard(self):
        self.check_navigator_table_export("960x640")

    def test_navigator_table_export_narrow(self):
        self.check_navigator_table_export("700x560")

    def test_navigator_table_export_dark_narrow_scope_footer_and_column_order(self):
        """Migrate navigator-table-export-dark.ts onto Rune's navigator form.

        The mounted navigator export pins the scope to Entire Table
        (`ExportVm::scope_labels` returns one entry when `navigator`), so the
        desktop footer always carries Cancel Export / Cancel / Export. The
        navigator column picker is `ExportColumnPicker`, which renders
        Select All, Deselect All and Reset to Default together (not the
        single select-all/clear-all toggle of `views/export_dialog.rs`), and
        the summary counts selected columns through `pagination.rowsUnknown`
        because a navigator export streams the whole table.
        """
        size = "700x560"
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": "dark"}}), encoding="utf-8",
        )
        with closing(sqlite3.connect(self.db)) as db, db:
            db.executescript("""
                ALTER TABLE customers ADD COLUMN score INTEGER NOT NULL DEFAULT 10;
                CREATE TABLE decoy (id INTEGER PRIMARY KEY, only_decoy TEXT);
                INSERT INTO decoy VALUES (88, 'must-not-export');
            """)
        profiles = json.loads(self.store.read_text())
        profiles["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profiles))

        def text_of(tree, suffix):
            nodes = [node for node in tree["elements"]
                     if node.get("key") == f"{DIALOG}-{suffix}" and not node.get("exiting")]
            self.assertEqual(len(nodes), 1, suffix)
            return nodes[0].get("text")

        def label_of(suffix):
            nodes = [node for node in form["elements"]
                     if node.get("key") == f"{DIALOG}-{suffix}" and not node.get("exiting")]
            self.assertEqual(len(nodes), 1, suffix)
            return nodes[0].get("label")

        shown = [tap(.5, "conn-open-e2e-sqlite"), tap(3.2, "tree-table-decoy"),
                 dict(tap(4.9, TABLE), button="secondary")]
        menu = self.replay(shown, size=size, until=5.7, theme="dark")
        export_items = [el["key"] for el in menu["elements"]
                        if el.get("key", "").startswith("navigator-table-structure-item")
                        and visible(menu, text="Export Data", within=el["key"])]
        self.assertEqual(len(export_items), 1)
        opened = [*shown, tap(6.05, export_items[0])]
        form = self.replay(opened, size=size, until=8.2, theme="dark")

        self.expect_rendered(form, key=DIALOG)
        self.assertEqual(form["viewport"], [700, 560])
        left, top, width, height = self._settled_rect(form, DIALOG)
        self.assertAlmostEqual(left + width / 2, 350, delta=1)
        self.assertAlmostEqual(top + height / 2, 280, delta=1)
        self.assertAlmostEqual(width, 576, delta=1)
        self.assertLessEqual(width, 700 - 32)
        self.assertLess(top + height, 560)

        # Scope: the navigator selects the whole table only.
        self.expect_rendered(form, text="Entire Table", within=f"{DIALOG}-scope-trigger")
        chooser = self.replay([*opened, tap(8.4, f"{DIALOG}-scope-trigger")],
                              size=size, until=9.2, theme="dark")
        options = [node for node in chooser["elements"]
                   if node.get("role") == "option" and not node.get("exiting")]
        self.assertEqual(len(options), 1)
        self.expect_rendered(chooser, text="Entire Table", within=options[0]["key"])
        for absent in ("Current Page", "Selected Rows"):
            self.assertFalse(visible(chooser, text=absent, within=DIALOG))

        # Footer: three labelled buttons on one row, left to right.
        self.assertEqual(label_of("cancel-export"), "Cancel Export")
        self.assertEqual(label_of("cancel"), "Cancel")
        self.assertEqual(label_of("confirm"), "Export")
        footer = self._settled_rect(form, f"{DIALOG}-footer")
        export_button = self._settled_rect(form, f"{DIALOG}-cancel-export")
        cancel_button = self._settled_rect(form, f"{DIALOG}-cancel")
        confirm_button = self._settled_rect(form, f"{DIALOG}-confirm")
        self.assertAlmostEqual(export_button[1], cancel_button[1], delta=.5)
        self.assertAlmostEqual(cancel_button[1], confirm_button[1], delta=.5)
        self.assertLess(export_button[0] + export_button[2], cancel_button[0])
        self.assertLess(cancel_button[0] + cancel_button[2], confirm_button[0])
        for button in (export_button, cancel_button, confirm_button):
            self.assertGreaterEqual(button[1], footer[1] - 1)
            self.assertLessEqual(button[1] + button[3], footer[1] + footer[3] + 1)

        # Column order and the selected-column count in the summary.
        order = {name: self._settled_rect(form, f"{DIALOG}-columns-column-{name}")[1]
                 for name in ("id", "customer_name", "score")}
        self.assertLess(order["id"], order["customer_name"])
        self.assertLess(order["customer_name"], order["score"])
        self.assertFalse(visible(form, text="only_decoy", within=DIALOG))
        self.assertEqual(text_of(form, "summary"), "Row count unavailable · 3 columns, as CSV")

        toggled = self.replay([*opened, tap(8.4, f"{DIALOG}-columns-column-score-checkbox")],
                              size=size, until=9.4, theme="dark")
        self.assertEqual(text_of(toggled, "summary"), "Row count unavailable · 2 columns, as CSV")

        # The picker's three actions are all mounted in one header row.
        for label in ("Select All", "Deselect All", "Reset to Default"):
            self.expect_rendered(form, text=label, within=f"{DIALOG}-columns-header")
        actions = [self._settled_rect(form, f"{DIALOG}-columns-{name}")
                   for name in ("select-all", "clear-all", "reset-default")]
        for action in actions:
            self.assertAlmostEqual(action[1], actions[0][1], delta=.5)
        self.assertLess(actions[0][0], actions[1][0])
        self.assertLess(actions[1][0], actions[2][0])

    def check_navigator_table_export(self, size):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": self.table_export_theme}}), encoding="utf-8",
        )
        with closing(sqlite3.connect(self.db)) as db, db:
            db.executescript("""
                ALTER TABLE customers ADD COLUMN score INTEGER NOT NULL DEFAULT 10;
                CREATE TABLE decoy (id INTEGER PRIMARY KEY, only_decoy TEXT);
                INSERT INTO decoy VALUES (88, 'must-not-export');
            """)
        profiles = json.loads(self.store.read_text())
        profiles["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profiles))

        def contents():
            with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
                return tuple(db.iterdump())

        def focused(tree, target):
            self.assertTrue(any(el.get("key") == target and el.get("focused")
                                and not el.get("exiting") for el in tree["elements"]), target)

        baseline = contents()
        shown = [tap(.5, "conn-open-e2e-sqlite"), tap(3.2, "tree-table-decoy"),
                 dict(tap(4.9, TABLE), button="secondary")]
        menu = self.replay(shown, size=size, until=5.7)
        export_items = [el["key"] for el in menu["elements"]
                        if el.get("key", "").startswith("navigator-table-structure-item")
                        and visible(menu, text="Export Data", within=el["key"])]
        self.assertEqual(len(export_items), 1)
        opened = [*shown, tap(6.05, export_items[0])]
        snap = self.artifacts / f"r34-{size}.png" if self.artifacts else None
        form = self.replay(opened, size=size, until=7.8, snap=snap)
        self.expect_rendered(form, text="Export data from table customers", within=DIALOG)
        self.expect_rendered(form, key=f"{DIALOG}-columns-column-customer_name-checkbox")
        self.assertFalse(visible(form, text="only_decoy", within=DIALOG))
        focused(form, f"{DIALOG}-close")
        left, top, width, height = self._settled_rect(form, DIALOG)
        window_w, window_h = map(int, size.split("x"))
        self.assertAlmostEqual(left + width / 2, window_w / 2, delta=1)
        self.assertAlmostEqual(top + height / 2, window_h / 2, delta=1)
        self.assertAlmostEqual(width, 576, delta=1)
        self.assertLess(top + height, window_h)

        cancelled = self.replay([*opened, key(8.0, "Escape")], size=size, until=8.7)
        self.assertFalse(visible(cancelled, key=DIALOG))
        focused(cancelled, TABLE)
        self.assertEqual(contents(), baseline)

        finished = self.root / "customers.csv"
        wrong = self.root / "wrong.json"
        export = [*opened, tap(8.0, f"{DIALOG}-columns-column-score-checkbox"),
                  tap(8.75, CONFIRM)]
        picker = self.replay(export, size=size, until=9.45)
        self.assertEqual(picker["fileDialog"]["kind"], "save")
        self.assertEqual(picker["fileDialog"]["title"], "Export Data")
        self.assertRegex(picker["fileDialog"]["fileName"], r"^export_data_[0-9-]+\.csv$")
        self.assertEqual(picker["fileDialog"]["filters"][0]["extensions"], ["csv"])
        self.assertFalse(finished.exists())

        closed_picker = [*export, {"t": 9.65, "type": "file-dialog-cancel"}]
        cancelled = self.replay(closed_picker, size=size, until=10.45)
        self.assertTrue(visible(cancelled, key=DIALOG))
        focused(cancelled, CONFIRM)
        self.assertFalse(finished.exists())
        self.assertEqual(contents(), baseline)

        retried = [*closed_picker, key(10.65, "Enter"),
                   {"t": 11.35, "type": "file-dialog", "path": str(wrong)}]
        error = self.replay(retried, size=size, until=12.25)
        self.expect_rendered(error, text="The selected file extension does not match the export format.")
        focused(error, CONFIRM)
        self.assertFalse(wrong.exists())
        self.assertFalse(finished.exists())

        saved = [*retried, key(12.4, "Enter"),
                 {"t": 13.15, "type": "file-dialog", "path": str(finished)}]
        success = self.replay(saved, size=size, until=14.85)
        self.expect_rendered(success, key=f"{DIALOG}-success")
        focused(success, CONFIRM)
        with finished.open(newline="") as handle:
            self.assertEqual(list(csv.reader(handle)), [["id", "customer_name"], ["1", "fixture-ada"],
                                                         ["2", "fixture-lin"]])
        self.assertEqual(contents(), baseline)
        finished.unlink()
        dismissed = self.replay([*saved, key(15.0, "Enter")], size=size, until=15.8)
        self.assertFalse(visible(dismissed, key=DIALOG))
        focused(dismissed, TABLE)
        self.assertTrue(finished.is_file())
        self.assertFalse(wrong.exists())
