#!/usr/bin/env python3
"""Exercise a read-only View through the stock Rune Navigator."""

import argparse
from contextlib import closing
import json
from pathlib import Path
import sqlite3
import unittest

import run as native
from offline import key
from scenarios import fixture, tap, type_text, visible


VIEW = "customer_view"
DDL = "CREATE VIEW customer_view AS\nSELECT id AS customer_id, customer_name AS label\nFROM customers WHERE id = 2"
BROKEN_DDL = "CREATE VIEW broken_view AS SELECT value FROM missing_source"
CONNECT = tap(.5, "conn-open-e2e-sqlite")


class DatabaseViewJourney(native.NativeJourneys):
    theme = "light"

    def setUp(self):
        super().setUp()
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": self.theme}}), encoding="utf-8",
        )
        with closing(sqlite3.connect(self.db)) as database, database:
            database.execute(DDL)
            database.execute(BROKEN_DDL)

    def replay(self, actions, **kwargs):
        return super().replay(actions, theme=self.theme, **kwargs)

    def capture(self, name, actions, *, size, until):
        snap = native.ARTIFACTS / f"{size}-{name}.png" if native.ARTIFACTS else None
        tree = self.replay(actions, size=size, until=until, snap=snap)
        if snap:
            self.assertTrue(snap.is_file())
        return tree

    def test_view_reads_data_structure_and_ddl_without_writing(self):
        with closing(sqlite3.connect(self.db)) as database:
            row = database.execute("SELECT * FROM customer_view").fetchone()
            metadata = database.execute("PRAGMA table_info(customer_view)").fetchall()
            ddl = database.execute("SELECT sql FROM sqlite_schema WHERE name=?", (VIEW,)).fetchone()[0]
            original = list(database.iterdump())
        opened = [CONNECT, tap(3.25, f"tree-table-{VIEW}")]
        columns = [*opened, tap(5.2, "view-columns")]
        definition = [*columns, key(6.5, "Tab"), key(6.75, "Enter")]
        wide_range_width = None
        for size in ("960x640", "700x560"):
            with self.subTest(size=size):
                idle = self.capture("data", opened, size=size, until=5.1)
                for control in ("table-data-refresh", "table-filter-toggle", "table-column-filter-toggle",
                                "table-data-select-all", "table-page-size-trigger", "table-no-primary-key-tip",
                                "table-quick-filter"):
                    self.expect_rendered(idle, key=control)
                # React reserves 40 px for row numbers and sizes these columns
                # to 127.5 px and 150 px for the corresponding fixture.
                for column, width in (("head-rownum", 40), ("head-0", 128), ("head-1", 150)):
                    self.assertAlmostEqual(self._settled_rect(idle, column)[2], width, delta=1)
                header_width = self._settled_rect(idle, "data-grid-header")[2]
                viewport_width = self._settled_rect(idle, "data-grid-scroll")[2]
                self.assertAlmostEqual(header_width, viewport_width, delta=2)
                refresh = self._settled_rect(idle, "table-data-refresh")
                quick = self._settled_rect(idle, "table-quick-filter")
                self.assertAlmostEqual(refresh[1], quick[1], delta=2)
                self.assertGreaterEqual(quick[2], 72)
                self.assertFalse(visible(idle, key="grid-readonly"))
                range_width = self._settled_rect(idle, "grid-page-range")[2]
                if wide_range_width is None:
                    wide_range_width = range_width
                self.assertGreaterEqual(range_width, wide_range_width)
                data = self.capture("read-only", [*opened,
                    {**tap(4.65, "cell-0-1"), "type": "double-click"}, key(4.9, "Enter"),
                ], size=size, until=5.2)
                for index, value in enumerate(row):
                    self.expect_rendered(data, text=str(value), within=f"cell-0-{index}")
                self.expect_rendered(data, key="grid-readonly")
                self.expect_rendered(data, key="table-read-only-title",
                                     text="Cannot edit cells: connection or driver is read-only.", within="grid-readonly")
                self.expect_rendered(data, key="table-read-only-reason",
                                     text="Views and materialized views are read-only in the data grid.", within="grid-readonly")
                self.assertFalse(visible(data, key="commit-staged"))
                self.assertFalse(any("grid-editor" in node.get("key", "") for node in data["elements"]))
                for name in ("view-data", "view-columns", "view-ddl"):
                    self.expect_rendered(data, key=name, within="table-view-switcher")
                for name in ("view-indexes", "view-fks"):
                    self.assertFalse(visible(data, key=name))

                structure = self.capture("structure", columns, size=size, until=6.3)
                self.expect_rendered(structure, key="structure-view-table-name", text=VIEW)
                self.expect_rendered(structure, key="conn-toolbar-new-query", within="content-toolbar")
                self.expect_rendered(structure, key="content-toolbar-er-diagram-button",
                                     within="content-toolbar")
                toolbar = self._settled_rect(structure, "content-toolbar")
                tabs = self._settled_rect(structure, "tab-strip")
                self.assertAlmostEqual(toolbar[3], 48, delta=1)
                self.assertAlmostEqual(toolbar[1] + toolbar[3], tabs[1], delta=1)
                new_query = self._settled_rect(structure, "conn-toolbar-new-query")
                self.assertAlmostEqual(new_query[3], 32, delta=1)
                self.assertLessEqual(new_query[2], 32)
                self.expect_rendered(structure, key="tab-view-icon-1", within="tab-strip")
                view_tab = self._settled_rect(structure, "tab-1")
                underline = self._settled_rect(structure, "tab-underline-1")
                self.assertAlmostEqual(view_tab[2], 266, delta=2)
                self.assertAlmostEqual(underline[2], view_tab[2], delta=2)

                self.expect_rendered(structure, text=f"Rune SQLite E2E · main · {VIEW}",
                                     within="tab-strip")


                self.expect_rendered(structure, key="structure-view-fields", text=f"{len(metadata)} fields")
                self.expect_rendered(structure, key="structure-view-fks", text="0 foreign keys")
                for _, name, sql_type, *_ in metadata:
                    self.expect_rendered(structure, key=f"struct-col-name-{name}", text=name)
                    self.expect_rendered(structure, key=f"struct-col-type-{name}", text=sql_type)
                self.assertFalse(visible(structure, key="struct-edit-structure"))
                table = self._settled_rect(structure, "structure-view-table")
                viewport = self._settled_rect(structure, "structure-view-table-scroll")
                self.assertAlmostEqual(table[2], max(viewport[2], 600), delta=2)
                for col, offset in enumerate((0, .24, .41, .57, .72, .84)):
                    # The narrow viewport intentionally clips the last columns.
                    headings = [node["rect"] for node in structure["elements"]
                                if node.get("key") == f"structure-view-head-{col}"
                                and not node.get("exiting")]
                    self.assertEqual(len(headings), 1)
                    self.assertAlmostEqual(headings[0][0], table[0] + table[2] * offset, delta=2)

                ddl_view = self.capture("ddl", definition, size=size, until=7.8)
                self.expect_rendered(ddl_view, key="table-ddl-title", text=VIEW)
                for line in ddl.splitlines():
                    self.expect_rendered(ddl_view, text=line, within="table-ddl")
                self.expect_rendered(ddl_view, text="Copy", within="table-ddl-copy")

        copied = self.replay([*definition, tap(7.8, "table-ddl-copy")], until=8.4, size="960x640")
        self.expect_rendered(copied, text="Copied", within="table-ddl-copy")
        with closing(sqlite3.connect(self.db)) as database:
            self.assertEqual(list(database.iterdump()), original)

    def test_bound_structure_and_ddl_exact_post_data_obligations(self):
        # Run the original structure/DDL assertions independently so a Data
        # grid layout failure cannot hide read-only structure regressions.
        with closing(sqlite3.connect(self.db)) as database:
            metadata = database.execute("PRAGMA table_info(customer_view)").fetchall()
            ddl = database.execute("SELECT sql FROM sqlite_schema WHERE name=?", (VIEW,)).fetchone()[0]
            original = list(database.iterdump())
        opened = [CONNECT, tap(3.25, f"tree-table-{VIEW}")]
        columns = [*opened, tap(5.2, "view-columns")]
        definition = [*columns, key(6.5, "Tab"), key(6.75, "Enter")]
        for size in ("960x640", "700x560"):
            with self.subTest(size=size):
                structure = self.capture("structure", columns, size=size, until=6.3)
                self.expect_rendered(structure, key="structure-view-table-name", text=VIEW)
                self.expect_rendered(structure, key="conn-toolbar-new-query", within="content-toolbar")
                self.expect_rendered(structure, key="content-toolbar-er-diagram-button",
                                     within="content-toolbar")
                toolbar = self._settled_rect(structure, "content-toolbar")
                tabs = self._settled_rect(structure, "tab-strip")
                self.assertAlmostEqual(toolbar[3], 48, delta=1)
                self.assertAlmostEqual(toolbar[1] + toolbar[3], tabs[1], delta=1)
                new_query = self._settled_rect(structure, "conn-toolbar-new-query")
                self.assertAlmostEqual(new_query[3], 32, delta=1)
                self.assertLessEqual(new_query[2], 32)
                self.expect_rendered(structure, key="tab-view-icon-1", within="tab-strip")
                view_tab = self._settled_rect(structure, "tab-1")
                underline = self._settled_rect(structure, "tab-underline-1")
                self.assertAlmostEqual(view_tab[2], 266, delta=2)
                self.assertAlmostEqual(underline[2], view_tab[2], delta=2)

                self.expect_rendered(structure, text=f"Rune SQLite E2E · main · {VIEW}",
                                     within="tab-strip")


                self.expect_rendered(structure, key="structure-view-fields", text=f"{len(metadata)} fields")
                self.expect_rendered(structure, key="structure-view-fks", text="0 foreign keys")
                for _, name, sql_type, *_ in metadata:
                    self.expect_rendered(structure, key=f"struct-col-name-{name}", text=name)
                    self.expect_rendered(structure, key=f"struct-col-type-{name}", text=sql_type)
                self.assertFalse(visible(structure, key="struct-edit-structure"))
                table = self._settled_rect(structure, "structure-view-table")
                viewport = self._settled_rect(structure, "structure-view-table-scroll")
                self.assertAlmostEqual(table[2], max(viewport[2], 600), delta=2)
                for col, offset in enumerate((0, .24, .41, .57, .72, .84)):
                    # The narrow viewport intentionally clips the last columns.
                    headings = [node["rect"] for node in structure["elements"]
                                if node.get("key") == f"structure-view-head-{col}"
                                and not node.get("exiting")]
                    self.assertEqual(len(headings), 1)
                    self.assertAlmostEqual(headings[0][0], table[0] + table[2] * offset, delta=2)

                ddl_view = self.capture("ddl", definition, size=size, until=7.8)
                self.expect_rendered(ddl_view, key="table-ddl-title", text=VIEW)
                for line in ddl.splitlines():
                    self.expect_rendered(ddl_view, text=line, within="table-ddl")
                self.expect_rendered(ddl_view, text="Copy", within="table-ddl-copy")

        copied = self.replay([*definition, tap(7.8, "table-ddl-copy")], until=8.4, size="960x640")
        self.expect_rendered(copied, text="Copied", within="table-ddl-copy")
        with closing(sqlite3.connect(self.db)) as database:
            self.assertEqual(list(database.iterdump()), original)

    def test_view_toolbar_opens_query_and_schema_diagram(self):
        opened = [CONNECT, tap(3.25, f"tree-table-{VIEW}")]
        query = self.replay([*opened, tap(5.2, "conn-toolbar-new-query")],
                            until=6.4, size="960x640")
        self.expect_rendered(query, key="query-editor-pane")
        self.expect_rendered(query, key="tab-view-icon-1", within="tab-strip")
        diagram = self.replay([*opened, tap(5.2, "content-toolbar-er-diagram-button")],
                              until=6.8, size="960x640")
        self.expect_rendered(diagram, key="er-title-customers")
        self.expect_rendered(diagram, key="tab-view-icon-1", within="tab-strip")

    def test_unreadable_view_keeps_its_definition_available(self):
        opened = [CONNECT, tap(3.25, "tree-table-broken_view")]
        data = self.replay(opened, until=5.1, size="960x640")
        self.expect_rendered(data, key="table-read-error")
        structure = self.replay([*opened, tap(5.2, "view-columns")], until=6.3, size="960x640")
        self.expect_rendered(structure, key="structure-view-error")
        ddl = self.replay([*opened, tap(5.2, "view-ddl")], until=6.4, size="960x640")
        self.expect_rendered(ddl, text=BROKEN_DDL, within="table-ddl")

    def test_view_uses_live_shared_data_controls(self):
        with closing(sqlite3.connect(self.db)) as database, database:
            database.execute(
                "CREATE VIEW paged_view AS WITH RECURSIVE seq(n) AS "
                "(VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<60) "
                "SELECT n, printf('entry-%02d',n) AS label FROM seq"
            )
        opened = [CONNECT, tap(3.25, "tree-table-paged_view")]
        paging = [*opened, tap(4.8, "table-page-size-trigger"), tap(5.5, "option1"),
                  tap(6.5, "page-next"), tap(7.6, "table-data-refresh")]
        second = self.capture("page-two", paging, size="700x560", until=8.65)
        self.expect_rendered(second, text="Page 2 / 2", within="grid-footer")
        self.expect_rendered(second, text="entry-51", within="cell-0-1")
        self.expect_rendered(second, text="50", within="table-page-size-trigger")
        self.assertFalse(visible(second, key="commit-staged"))

        toolbar = [*opened, tap(4.7, "table-filter-toggle"), tap(5.4, "filter-condition-column-trigger"),
                   tap(5.9, "option1"), tap(6.3, "filter-condition-value"), type_text(6.55, "entry-57"),
                   tap(7.3, "filter-apply")]
        filtered = self.capture("filtered", toolbar, size="960x640", until=8.25)
        self.expect_rendered(filtered, text="entry-57", within="cell-0-1")
        self.assertFalse(visible(filtered, key="cell-1-1"))

        quick = [*opened, tap(4.7, "table-quick-filter"),
                 type_text(4.95, "label = 'entry-57'"), key(5.45, "Enter")]
        expression = self.capture("quick-filter", quick, size="700x560", until=6.4)
        self.expect_rendered(expression, text="entry-57", within="cell-0-1")
        self.assertFalse(visible(expression, key="cell-1-1"))
        invalid = [*quick, tap(6.6, "table-quick-filter"), key(6.8, "End"),
                   type_text(7.05, " AND missing = 1"), key(7.55, "Enter")]
        error = self.capture("quick-filter-error", invalid, size="700x560", until=8.35)
        self.expect_rendered(error, text="Filter not applied: Unknown filter column: missing.",
                             within="table-quick-filter-error")
        self.expect_rendered(error, text="entry-57", within="cell-0-1")
        self.assertFalse(visible(error, key="cell-1-1"))

        blur = [*opened, tap(4.7, "table-quick-filter"),
                type_text(4.95, "label = 'entry-57'"), tap(5.65, "table-data-select-all")]
        blurred = self.capture("quick-filter-blur", blur, size="700x560", until=6.55)
        self.expect_rendered(blurred, text="entry-57", within="cell-0-1")
        self.assertFalse(visible(blurred, key="cell-1-1"))

        projection = [*opened, tap(4.8, "table-column-filter-toggle"),
                      tap(5.6, "column-filter-checkbox-label"), key(6.15, "Escape"),
                      tap(6.85, "table-data-refresh")]
        fields = self.capture("field-filter", projection, size="960x640", until=7.8)
        self.expect_rendered(fields, key="head-0")
        self.assertFalse(visible(fields, key="head-1"))
        self.assertFalse(visible(fields, key="table-column-filter-popover"))

    def test_view_resizes_and_scrolls_columns_in_a_narrow_window(self):
        opened = [CONNECT, tap(3.25, f"tree-table-{VIEW}")]
        resize = {"t": 4.7, "type": "drag", "key": "table-head-resize-0", "dx": 155, "dur": .35}
        resized = self.capture("resized-grid", [*opened, resize, tap(5.65, "table-data-refresh")],
                               size="700x560", until=6.6)
        self.assertAlmostEqual(self._settled_rect(resized, "head-0")[2], 283, delta=2)
        self.expect_rendered(resized, key="horizontal-scrollbar")

        reopened = self.capture("scrolled-grid", [*opened,
            {"t": 4.85, "type": "drag", "key": "horizontal-scrollbar/thumb", "dx": 125, "dur": .35},
        ], size="700x560", until=5.9)
        self.assertAlmostEqual(self._settled_rect(reopened, "head-0")[2], 283, delta=2)
        self.assertLess(self._settled_rect(reopened, "head-1")[0], self._settled_rect(resized, "head-1")[0])
        self.expect_rendered(reopened, text="fixture-lin", within="cell-0-1")

    def test_customers_table_data_layout_light_parity(self):
        settings = self.root / "settings.json"
        settings.write_text(
            json.dumps({"ui": {"language": "zh-CN", "themeMode": "light"}}),
            encoding="utf-8",
        )
        opened = [CONNECT, tap(3.25, "tree-table-customers")]
        for size in ("960x640", "1440x900"):
            with self.subTest(size=size):
                tree = self.capture("customers-table-data", opened, size=size, until=5.1)
                self.expect_rendered(tree, key="table-data-refresh")
                self.expect_rendered(tree, key="data-grid-header")
                self.expect_rendered(tree, key="grid-page-range")
                self.expect_rendered(tree, text="fixture-ada", within="cell-0-1")
                self.expect_rendered(tree, text="fixture-lin", within="cell-1-1")
                header_y = self._settled_rect(tree, "data-grid-header")[1]
                self.assertAlmostEqual(header_y, 263, delta=5)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--artifacts", type=Path)
    parser.add_argument("--theme", choices=("light", "dark"), default="light")
    args, tests = parser.parse_known_args()
    native.BINARY = args.binary.resolve(strict=True)
    DatabaseViewJourney.theme = args.theme
    native.ARTIFACTS = args.artifacts.resolve() if args.artifacts else None
    if native.ARTIFACTS:
        native.ARTIFACTS.mkdir(parents=True, exist_ok=True)
    unittest.main(argv=[__file__, *(tests or [
        "DatabaseViewJourney.test_view_reads_data_structure_and_ddl_without_writing",
        "DatabaseViewJourney.test_bound_structure_and_ddl_exact_post_data_obligations",
        "DatabaseViewJourney.test_view_toolbar_opens_query_and_schema_diagram",
        "DatabaseViewJourney.test_unreadable_view_keeps_its_definition_available",
        "DatabaseViewJourney.test_view_uses_live_shared_data_controls",
        "DatabaseViewJourney.test_view_resizes_and_scrolls_columns_in_a_narrow_window",
    ])], verbosity=2)
