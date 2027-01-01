"""Stock native query/result divider, retained SQLite rows and real geometry."""
import csv
import json
import os
import sqlite3
from contextlib import closing

from scenarios import fixture, query_steps, tap, type_text, visible
from dashboard_retained_overlays import check_query_overlays, check_failed_history

THEME_MODE = os.environ.get("DATAZEN_NATIVE_THEME")
if THEME_MODE not in ("light", "dark"):
    THEME_MODE = "light"


class QueryResultsLayoutJourney:
    def _result_grid_frame(self, tree):
        panel = self._settled_rect(tree, "result-grid")
        frame = self._settled_rect(tree, "result-data-grid-scroll-scroll-area")
        self.assertAlmostEqual(frame[0], panel[0] + 1, delta=.25)
        self.assertAlmostEqual(frame[1], panel[1], delta=.25)
        self.assertAlmostEqual(frame[0] + frame[2] + 1, panel[0] + panel[2], delta=.25)
        self.assertAlmostEqual(frame[1] + frame[3] + 1, panel[1] + panel[3], delta=.25)
        return panel, frame

    def test_published_sqlite_result_exports_original_jsonl(self):
        fixture(self.store, self.db)
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en","themeMode":"dark"}}', encoding="utf-8",
        )
        original_db = self.db.read_bytes()
        destination = self.root / "result.jsonl"
        protected = self.root / "existing.jsonl"
        protected.write_text("keep this file", encoding="utf-8")
        prefix = "query-artifact-export"
        button = f"{prefix}-button-0"
        tree = self.replay([
            *query_steps("SELECT customer_name FROM customers ORDER BY id;"),
            tap(10.0, button),
            {"t": 11.0, "type": "file-dialog-cancel"},
            tap(12.0, button),
            {"t": 13.0, "type": "file-dialog", "path": str(protected)},
        ], until=15.0, size="960x640")
        self.expect_rendered(tree, key=f"{prefix}-error")
        self.assertEqual(protected.read_text(encoding="utf-8"), "keep this file")
        self.assertFalse(destination.exists())

        tree = self.replay([
            *query_steps("SELECT customer_name FROM customers ORDER BY id;"),
            tap(10.0, button),
            {"t": 11.0, "type": "file-dialog", "path": str(destination)},
        ], until=14.0, size="960x640")
        self.expect_rendered(tree, key=f"{prefix}-saved")
        output = destination.read_text(encoding="utf-8")
        records = [json.loads(line) for line in output.splitlines()]
        self.assertTrue(records)
        self.assertIn("fixture-ada", output)
        self.assertIn("fixture-lin", output)
        self.assertEqual(self.db.read_bytes(), original_db)

    def test_published_export_survives_sqlite_display_limit(self):
        fixture(self.store, self.db)
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("INSERT INTO customers VALUES (?, ?)", (3, "published-probe-row"))
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en","themeMode":"dark","queryMaxRows":2}}',
            encoding="utf-8",
        )
        destination = self.root / "capped-result.jsonl"
        tree = self.replay([
            *query_steps("SELECT customer_name FROM customers ORDER BY id;"),
            tap(10.0, "query-artifact-export-button-0"),
            {"t": 11.0, "type": "file-dialog", "path": str(destination)},
        ], until=14.0, size="960x640")
        self.expect_rendered(tree, key="result-truncated")
        self.expect_rendered(tree, key="query-artifact-export-saved")
        self.assertFalse(visible(tree, text="published-probe-row", within="result-grid"))
        self.assertIn("published-probe-row", destination.read_text(encoding="utf-8"))

    def test_script_csv_exports_only_the_selected_statement(self):
        fixture(self.store, self.db)
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        original = self.db.read_bytes()
        sql = "SELECT customer_name AS first_name FROM customers WHERE id=1;\nSELECT 42 AS second_metric;"
        steps = [
            *query_steps(sql)[:-2],
            {"t": 4.8, "type": "paste", "text": sql},
            tap(6.0, "sql-run-script"),
            tap(8.0, "query-result-tab-2"),
            tap(9.4, "data-table-export"),
        ]
        destination = self.root / "selected-statement.csv"
        published = self.root / "published-script.jsonl"
        saved = self.replay([
            *steps,
            tap(10.8, "data-export-dialog-footer-export"),
            {"t": 12.0, "type": "file-dialog", "path": str(destination)},
            {"t": 14.3, "type": "key", "name": "Escape"},
            tap(15.1, "query-artifact-export-button-0"),
            {"t": 16.2, "type": "file-dialog", "path": str(published)},
        ], until=18.2)
        self.expect_rendered(saved, key="query-csv-saved")
        self.expect_rendered(saved, key="query-artifact-export-saved")
        output = published.read_text(encoding="utf-8")
        self.assertIn("first_name", output)
        self.assertIn("second_metric", output)
        self.expect_rendered(saved, text="42", within="result-cell-0-0")
        self.assertFalse(visible(saved, text="fixture-ada", within="result-table-view"))
        with destination.open(newline="", encoding="utf-8") as stream:
            self.assertEqual(list(csv.reader(stream)), [["second_metric"], ["42"]])
        self.assertEqual(self.db.read_bytes(), original)

    def test_query_result_export_respects_selected_columns_and_returns_focus(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        sql = "SELECT id, customer_name FROM customers ORDER BY id;"
        destination = self.root / "projected.csv"
        opened = [*query_steps(sql), tap(10.0, "data-table-export")]
        review = self.replay(opened, until=11.4)
        box = "data-export-dialog-columns-column-id-checkbox"
        self.expect_rendered(review, key=box)
        saved = self.replay([
            *opened, tap(11.5, box), {"t": 12.05, "type": "key", "name": " "}, {"t": 12.6, "type": "key", "name": " "},
            tap(13.5, "data-export-dialog-footer-export"),
            {"t": 14.6, "type": "file-dialog", "path": str(destination)},
            {"t": 17.0, "type": "key", "name": "Escape"},
        ], until=18.0)
        self.expect_rendered(saved, key="query-csv-saved")
        self.assertFalse(visible(saved, key="data-export-dialog"))
        self.assertTrue(any(n.get("key") == "data-table-export" and n.get("focused") for n in saved["elements"]))
        with destination.open(newline="", encoding="utf-8") as stream:
            self.assertEqual(list(csv.reader(stream)), [["customer_name"], ["fixture-ada"], ["fixture-lin"]])

    def test_query_export_destination_error_returns_to_export_button(self):
        fixture(self.store, self.db)
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME_MODE}}), encoding="utf-8",
        )
        snapshot = self.db.read_bytes()
        sql = "SELECT id, customer_name FROM customers ORDER BY id;"
        steps = query_steps(sql)
        steps[1] = tap(3.35, "home-quick-new-query")
        steps[-2] = {"t": 4.8, "type": "paste", "text": sql}
        destination = self.root / "directory.csv"
        destination.mkdir()
        export_button = "data-export-dialog-footer-export"
        failed = self.replay([
            *steps, tap(10.1, "data-table-export"), tap(11.5, export_button),
            {"t": 12.6, "type": "file-dialog", "path": str(destination)},
        ], until=14.2, size="960x640")
        self.expect_rendered(failed, key="data-export-dialog-error")
        self.assertTrue(any(node.get("key") == export_button and node.get("focused")
                            and not node.get("exiting") for node in failed["elements"]))
        self.assertTrue(destination.is_dir())
        self.assertFalse(list(destination.iterdir()))
        self.assertEqual(self.db.read_bytes(), snapshot)

    def test_query_csv_selects_a_single_ordinal_when_sql_aliases_repeat(self):
        """Real retained SQLite Query CSV; a scripted picker only, no OS Save As."""
        fixture(self.store, self.db)
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        settings = self.root / "settings.json"
        settings.write_text(json.dumps({"ui": {"language": "en", "themeMode": THEME_MODE}}), encoding="utf-8")
        protected = {path: path.read_bytes() for path in (self.store, self.db, settings)}
        sql = "SELECT 111 AS repeated, 222 AS repeated, 333 AS tail;"
        opened = [*query_steps(sql), tap(10.0, "data-table-export")]
        first = "data-export-dialog-columns-column-query-slot-0-checkbox"
        second = "data-export-dialog-columns-column-query-slot-1-checkbox"
        tail = "data-export-dialog-columns-column-tail-checkbox"
        review = self.replay(opened, until=11.2, size="960x640")
        for key in (first, second, tail):
            self.expect_rendered(review, key=key)
        self.expect_rendered(review, key="data-export-dialog-summary-line",
                             text="Will export 1 rows, 3 columns, as")
        chosen = [*opened, tap(11.5, "data-export-dialog-columns-clear-all"), tap(12.2, second)]
        only_second = self.replay(chosen, until=13.0, size="960x640")
        self.expect_rendered(only_second, key="data-export-dialog-summary-line",
                             text="Will export 1 rows, 1 columns, as")
        self.assertFalse(list(self.root.glob("*.csv")))
        destination = self.root / "only-second-alias.csv"
        saved = self.replay([
            *chosen, tap(13.5, "data-export-dialog-footer-export"),
            {"t": 14.6, "type": "file-dialog", "path": str(destination)},
            {"t": 17.0, "type": "key", "name": "Escape"},
        ], until=18.0, size="960x640")
        self.expect_rendered(saved, key="query-csv-saved")
        self.assertFalse(visible(saved, key="data-export-dialog"))
        self.assertTrue(any(n.get("key") == "data-table-export" and n.get("focused")
                            for n in saved["elements"]))
        with destination.open(newline="", encoding="utf-8") as stream:
            self.assertEqual(list(csv.reader(stream)), [["repeated"], ["222"]])
        self.assertEqual({path: path.read_bytes() for path in protected}, protected)

    def test_query_valid_empty_alias_remains_a_real_ordinal_and_exports_empty_header(self):
        """A valid SQLite empty alias is not missing column metadata."""
        fixture(self.store, self.db)
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME_MODE}}),
            encoding="utf-8",
        )
        sql = 'SELECT 111 AS "", 222 AS repeated, 333 AS repeated;'
        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
            cursor = db.execute(sql)
            self.assertEqual([column[0] for column in cursor.description],
                             ["", "repeated", "repeated"])
            self.assertEqual(cursor.fetchall(), [(111, 222, 333)])
        before = self.db.read_bytes()
        steps = query_steps(sql)
        grid = self.replay(steps, until=9.8, size="1440x900")
        for ordinal, value in enumerate(("111", "222", "333")):
            self.expect_rendered(grid, key=f"result-head-{ordinal}")
            headers = [node for node in grid["elements"]
                       if node.get("key") == f"result-head-{ordinal}" and not node.get("exiting")]
            self.assertEqual(len(headers), 1)
            self.assertEqual(headers[0]["role"], "columnheader")
            self.expect_rendered(grid, text=value, within=f"result-cell-0-{ordinal}")
        for ordinal in (1, 2):
            self.expect_rendered(grid, text="repeated", within=f"result-head-{ordinal}")
        empty_header = next(node for node in grid["elements"]
                            if node.get("key") == "result-head-0" and not node.get("exiting"))
        descendant_text = [node.get("text") for node in grid["elements"]
                           if node["path"].startswith(empty_header["path"] + "/")
                           and not node.get("exiting") and node.get("text")]
        self.assertFalse(any(text in ("c0", "c1", "Column 1", "repeated")
                             for text in descendant_text), descendant_text)
        path = self.root / "empty-alias-only.csv"
        dialog = self.replay([*steps, tap(10.3, "data-table-export")],
                             until=11.4, size="1440x900")
        blank = "data-export-dialog-columns-column--checkbox"
        for key in (blank, "data-export-dialog-columns-column-query-slot-1-checkbox",
                    "data-export-dialog-columns-column-query-slot-2-checkbox"):
            self.expect_rendered(dialog, key=key)
        final = self.replay([
            *steps, tap(10.3, "data-table-export"),
            tap(11.7, "data-export-dialog-columns-clear-all"),
            tap(12.6, blank),
            tap(13.8, "data-export-dialog-footer-export"),
            {"t": 15.0, "type": "file-dialog", "path": str(path)},
        ], until=17.2, size="1440x900")
        self.expect_rendered(final, key="query-csv-saved")
        with path.open(newline="", encoding="utf-8") as stream:
            self.assertEqual(list(csv.reader(stream)), [[""], ["111"]])
        self.assertEqual(self.db.read_bytes(), before)

    def test_query_details_uses_real_rows_ordinal_null_and_owned_search(self):
        """Read-only SQLite result: details are not a label-only migration shell."""
        fixture(self.store, self.db)
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME_MODE}}),
            encoding="utf-8",
        )
        before = self.db.read_bytes()
        first_sql = ("SELECT customer_name AS repeated, 'value-' || customer_name AS repeated, "
                     "NULL AS nullable, '' AS empty_text FROM customers ORDER BY id")
        second_sql = "SELECT 'other-only' AS other_col"
        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
            expected = db.execute(first_sql).fetchall()
            self.assertEqual(expected[1], ("fixture-lin", "value-fixture-lin", None, ""))
            self.assertEqual(db.execute(second_sql).fetchall(), [("other-only",)])
        script = first_sql + ";\n" + second_sql + ";"
        prefix = [
            *query_steps(script)[:-2],
            {"t": 4.8, "type": "paste", "text": script},
            tap(6.0, "sql-run-script"),
            tap(8.0, "query-result-tab-1"),
            tap(9.4, "result-find-toggle"),
            {"t": 10.1, "type": "paste", "text": expected[1][0]},
            tap(11.4, "result-cell-0-0"),
            tap(12.5, "content-toolbar-detail-toggle"),
        ]
        opened = self.replay(prefix, until=13.6, size="1440x900")
        self.expect_rendered(opened, key="result-find-count", text="1 of 2 rows")
        self.expect_rendered(opened, key="content-view-detail")
        self.expect_rendered(opened, key="detail-owned-field-0-name", text="repeated")
        self.expect_rendered(opened, key="detail-owned-field-1-name", text="repeated")
        self.expect_rendered(opened, key="detail-owned-field-0-scalar", text=expected[1][0])
        self.expect_rendered(opened, key="detail-owned-field-1-scalar", text=expected[1][1])
        self.expect_rendered(opened, key="detail-owned-field-2-null", text="NULL")
        self.expect_rendered(opened, key="detail-owned-field-3-name", text="empty_text")
        empty = [node for node in opened["elements"]
                 if node.get("key") == "detail-owned-field-3-scalar" and not node.get("exiting")]
        self.assertEqual(len(empty), 1)
        self.assertEqual(empty[0].get("text") or "", "")
        self.assertFalse(visible(opened, key="detail-owned-field-3-null"))
        self.assertFalse(visible(opened, key="detail-owned-field-3-unavailable"))
        self.assertFalse(visible(opened, text=expected[0][0], within="content-view-detail"))
        self.assertFalse(visible(opened, text="other-only", within="content-view-detail"))
        input_key = next(n["key"] for n in opened["elements"]
                         if (n.get("key") or "").startswith("query-detail-search-input-")
                         and not n.get("exiting"))
        clear_key = input_key.replace("-input-", "-clear-", 1)
        actions = [
            *prefix, tap(14.3, input_key),
            {"t": 15.0, "type": "paste", "text": "nullable"},
            tap(17.1, clear_key),
            tap(19.0, "content-view-detail-close"),
            tap(21.0, "content-toolbar-detail-toggle"),
            tap(22.3, "query-result-tab-2"),
            tap(23.5, "result-cell-0-0"),
        ]
        final = self.replay(actions, until=25.0, size="1440x900",
                            checkpoints=(16.0, 18.0, 20.0))
        filtered, cleared, closed = [
            json.loads((self.root / f"tree.{i}.json").read_bytes()) for i in range(3)
        ]
        self.expect_rendered(filtered, key=input_key, text="nullable")
        self.expect_rendered(filtered, key="detail-owned-field-2-null", text="NULL")
        self.assertFalse(visible(filtered, key="detail-owned-field-0-name"))
        self.assertFalse(visible(filtered, key="detail-owned-field-1-name"))
        self.expect_rendered(cleared, key="detail-owned-field-1-scalar", text=expected[1][1])
        self.assertTrue(any(n.get("key") == input_key and n.get("focused")
                            for n in cleared["elements"]))
        self.assertFalse(visible(closed, key="content-view-detail"))
        self.assertTrue(any(n.get("key") == "content-toolbar-detail-toggle" and n.get("focused")
                            for n in closed["elements"]))
        self.expect_rendered(final, key="detail-owned-field-0-name", text="other_col")
        self.expect_rendered(final, key="detail-owned-field-0-scalar", text="other-only")
        self.assertFalse(visible(final, text=expected[1][0], within="content-view-detail"))
        self.assertFalse(visible(final, text="nullable", within="content-view-detail"))
        self.assertFalse(visible(final, key=input_key))
        self.assertFalse(any("quick-look" in (n.get("key") or "")
                             or "field-editor" in (n.get("key") or "")
                             for n in final["elements"]
                             if "content-view-detail" in n.get("path", "") and not n.get("exiting")))
        self.assertEqual(self.db.read_bytes(), before)

    def test_real_empty_result_detail_has_no_selection(self):
        """A true SQLite zero-row result still has a header, but no detail row."""
        fixture(self.store, self.db)
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8",
        )
        sql = "SELECT id, customer_name FROM customers WHERE id=-1;"
        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
            cursor = db.execute(sql)
            self.assertEqual([column[0] for column in cursor.description],
                             ["id", "customer_name"])
            self.assertEqual(cursor.fetchall(), [])
        before = self.db.read_bytes()
        final = self.replay([
            *query_steps(sql), tap(10.1, "content-toolbar-detail-toggle"),
            tap(12.2, "content-view-detail-close"),
        ], until=13.6, size="1440x900", theme="light", checkpoints=(11.3,))
        opened = json.loads((self.root / "tree.0.json").read_bytes())
        self.expect_rendered(opened, key="content-view-detail")
        self.expect_rendered(opened, key="detail-panel-no-selection")
        self.assertFalse(visible(opened, key="result-grid-readonly-reason", within="content-view-detail"))
        self.expect_rendered(opened, key="result-grid-readonly-reason", within="result-table-view")
        self.assertFalse(any((n.get("key") or "").startswith("detail-owned-field-")
                             for n in opened["elements"] if not n.get("exiting")))
        self.assertFalse(visible(final, key="content-view-detail"))
        self.assertTrue(any(n.get("key") == "content-toolbar-detail-toggle" and n.get("focused")
                            for n in final["elements"] if not n.get("exiting")))
        self.assertEqual(self.db.read_bytes(), before)

    def test_real_selected_query_reason_moves_once_between_grid_and_detail(self):
        """The actual read-only response belongs in the open selected row's 288pt drawer."""
        fixture(self.store, self.db)
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        (self.root / "settings.json").write_text(json.dumps({
            "ui": {"language": "en", "themeMode": "light"}, "safeMode": False,
        }), encoding="utf-8")
        before = self.db.read_bytes()
        key = "result-grid-readonly-reason"
        message = "Cannot determine where this result came from, so it is read-only."
        for size in ("1440x900", "960x640"):
            with self.subTest(size=size):
                final = self.replay([
                    *query_steps("SELECT id, customer_name FROM customers ORDER BY id;"),
                    tap(9.4, "result-cell-0-0"),
                    tap(10.5, "content-toolbar-detail-toggle"),
                    tap(12.4, "content-view-detail-close"),
                ], until=13.5, size=size, theme="light", fps=15, timeout=180,
                    checkpoints=(10.0, 11.5))
                closed, opened = [
                    json.loads((self.root / f"tree.{i}.json").read_text(encoding="utf-8"))
                    for i in range(2)
                ]
                for tree, drawer in ((closed, False), (opened, True), (final, False)):
                    reasons = [n for n in tree["elements"]
                               if n.get("key") == key and not n.get("exiting")]
                    self.assertEqual(len(reasons), 1, reasons)
                    self.expect_rendered(tree, key=key, text=message,
                                         within="content-view-detail" if drawer else "result-table-view")
                    self.assertFalse(visible(
                        tree, key=key,
                        within="result-table-view" if drawer else "content-view-detail"))
                reason, panel, header = [self._settled_rect(opened, target) for target in
                                        (key, "detail-panel", "detail-panel-header")]
                self.assertAlmostEqual(panel[2], 288.0, delta=.5)
                self.assertGreaterEqual(reason[0], panel[0] - .5)
                self.assertLessEqual(reason[0] + reason[2], panel[0] + panel[2] + .5)
                self.assertGreaterEqual(reason[1], panel[1] - .5)
                self.assertLessEqual(reason[1] + reason[3], header[1] + .5)
                self.expect_rendered(opened, text="fixture-ada", within="content-view-detail")
                self.assertFalse(visible(final, key="content-view-detail"))
                self.assertTrue(any(n.get("key") == "content-toolbar-detail-toggle"
                                    and n.get("focused") and not n.get("exiting")
                                    for n in final["elements"]))
                self.assertEqual(self.db.read_bytes(), before)

    def _exercise_real_details_ai_order(self, panel):
        fixture(self.store, self.db)
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        # Fresh profile and no AI credentials. Only open/close the local AI
        # aside; no send/run action or remote model request is issued.
        (self.root / "settings.json").write_text(
            '{"ui":{"themeMode":"light","language":"en"}}', encoding="utf-8",
        )
        before = self.db.read_bytes()
        if panel == "query":
            steps = [
                *query_steps("SELECT id, customer_name FROM customers ORDER BY id;"),
                tap(9.4, "result-cell-0-0"),
            ]
            start, detail, close = 10.5, "content-view-detail", "content-view-detail-close"
        else:
            steps = [tap(.65, "conn-open-e2e-sqlite"), tap(3.0, "tree-table-customers"),
                     tap(4.3, "cell-0-0")]
            start, detail, close = 4.9, "detail-panel", "content-toolbar-detail-toggle"
        for size in ("1440x900", "960x640"):
            with self.subTest(panel=panel, size=size):
                final = self.replay([
                    *steps, tap(start, "content-toolbar-detail-toggle"),
                    tap(start+1.4, "conn-toolbar-ai"),
                    tap(start+3.7, close),
                    tap(start+5.5, "content-toolbar-detail-toggle"),
                    tap(start+7.2, "conn-toolbar-ai"),
                ], until=start+8.5, size=size, theme="light",
                    checkpoints=(start+2.6, start+4.7, start+6.5))
                both, detail_closed, reopened = [
                    json.loads((self.root / f"tree.{i}.json").read_bytes()) for i in range(3)
                ]
                for tree in (both, reopened):
                    self.expect_rendered(tree, text="fixture-ada", within=detail)
                    main, middle, ai = [self._settled_rect(tree, key) for key in (
                        "workspace-content", detail, "ai-chat-aside")]
                    ai_body = self._settled_rect(tree, "ai-chat-aside-body")
                    self.assertGreater(main[2], 0)
                    self.assertAlmostEqual(middle[2], 288, delta=.5)
                    self.assertAlmostEqual(ai_body[2], 320, delta=.5)
                    self.assertLessEqual(main[0]+main[2], middle[0]+.5)
                    self.assertLessEqual(middle[0]+middle[2], ai[0]+.5,
                                         "Detail precedes AI as it does in React")
                    viewport_w, viewport_h = tree["viewport"]
                    for x,y,w,h in (main,middle,ai):
                        self.assertGreaterEqual(x, -.5)
                        self.assertGreaterEqual(y, -.5)
                        self.assertLessEqual(x+w, viewport_w+.5)
                        self.assertLessEqual(y+h, viewport_h+.5)
                    self.expect_rendered(tree, key="content-toolbar-detail-toggle")
                    self.expect_rendered(tree, key="conn-toolbar-ai")
                self.assertFalse(visible(detail_closed, key=detail))
                self.expect_rendered(detail_closed, key="ai-chat-aside")
                self.assertTrue(any(n.get("key") == "content-toolbar-detail-toggle"
                                    and n.get("focused") and not n.get("exiting")
                                    for n in detail_closed["elements"]))
                self.assertFalse(visible(final, key="ai-chat-aside"))
                self.expect_rendered(final, text="fixture-ada", within=detail)
                self.assertEqual(self.db.read_bytes(), before)

    def test_real_query_detail_and_ai_drawers_follow_shared_order(self):
        self._exercise_real_details_ai_order("query")

    def test_real_table_detail_and_ai_drawers_follow_shared_order(self):
        self._exercise_real_details_ai_order("table")

    def test_real_ai_splitter_shrinks_with_detail_open(self):
        """A narrow workspace can resize the actual AI aside without moving or losing Details."""
        fixture(self.store, self.db)
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        (self.root / "settings.json").write_text(
            '{"ui":{"themeMode":"light","language":"en"}}', encoding="utf-8",
        )
        before = self.db.read_bytes()
        final = self.replay([
            *query_steps("SELECT id, customer_name FROM customers ORDER BY id;"),
            tap(9.4, "result-cell-0-0"), tap(10.5, "content-toolbar-detail-toggle"),
            tap(11.9, "conn-toolbar-ai"),
            {"t":14.0, "type":"drag", "key":"splitter:ai-sidebar-width", "dx":100, "dur":.5},
            tap(16.8, "sql-editor-scroll"),
            tap(18.5, "conn-toolbar-ai"),
            tap(20.2, "content-view-detail-close"),
        ], until=21.5, size="960x640", theme="light", checkpoints=(13.1, 15.8, 17.6, 19.4))
        both, shrunk, focused, ai_closed = [
            json.loads((self.root / f"tree.{i}.json").read_bytes()) for i in range(4)
        ]
        geometry = []
        for phase, tree, width, content_width in (
            ("both", both, 320, 30), ("shrunk", shrunk, 240, 110),
            ("editor_focused", focused, 240, 110),
        ):
            self.expect_rendered(tree, text="fixture-ada", within="content-view-detail")
            main, detail, ai, body = [self._settled_rect(tree, key) for key in (
                "workspace-content", "content-view-detail", "ai-chat-aside", "ai-chat-aside-body")]
            editor = self._settled_rect(tree, "sql-editor-scroll")
            geometry.append(dict(phase=phase, main=main, detail=detail, ai=ai, body=body,
                                 editor=editor, focus=[dict(key=n.get("key"), path=n.get("path"))
                                                       for n in tree["elements"]
                                                       if n.get("focused") and not n.get("exiting")]))
            self.assertAlmostEqual(main[2], content_width, delta=1)
            self.assertAlmostEqual(detail[2], 288, delta=.5)
            self.assertAlmostEqual(body[2], width, delta=.5)
            self.assertLessEqual(main[0]+main[2], detail[0]+.5)
            self.assertLessEqual(detail[0]+detail[2], ai[0]+.5)
            self.assertLessEqual(ai[0]+ai[2], 960.5)
        if self.artifacts:
            (self.artifacts / "drawer-splitter-960-geometry.json").write_text(
                json.dumps(geometry, indent=2)+"\n", encoding="utf-8",
            )
        # The Rune query canvas accepts the wrapper or its real editor's
        # focused descendant, not an arbitrary text input elsewhere.
        self.assertTrue(any(
            (n.get("key") == "sql-editor-scroll" or
             "/query-code-editor/" in n.get("path", "") or
             n.get("key") == "query-code-editor")
            and n.get("focused") and not n.get("exiting")
            for n in focused["elements"]
        ))
        self.assertFalse(visible(ai_closed, key="ai-chat-aside"))
        self.expect_rendered(ai_closed, text="fixture-ada", within="content-view-detail")
        self.assertFalse(visible(final, key="content-view-detail"))
        self.assertTrue(any(n.get("key") == "content-toolbar-detail-toggle"
                            and n.get("focused") and not n.get("exiting")
                            for n in final["elements"]))
        self.assertEqual(self.db.read_bytes(), before)

    def test_query_result_export_json_preserves_result_types(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        sql = "SELECT id, customer_name, NULL AS missing FROM customers ORDER BY id;"
        destination = self.root / "query-result.json"
        saved = self.replay([
            *query_steps(sql), tap(10.0, "data-table-export"),
            tap(11.0, "data-export-dialog-format-field-trigger"), tap(11.9, "option2"),
            tap(13.0, "data-export-dialog-footer-export"),
            {"t": 14.2, "type": "file-dialog", "path": str(destination)},
        ], until=17.2)
        self.expect_rendered(saved, key="data-export-dialog-success")
        self.assertEqual(json.loads(destination.read_text(encoding="utf-8")), [
            {"id": 1, "customer_name": "fixture-ada", "missing": None},
            {"id": 2, "customer_name": "fixture-lin", "missing": None},
        ])

    def test_query_chart_axis_panel_scrolls_independently_in_both_themes(self):
        fixture(self.store, self.db)
        sql = "SELECT customer_name AS label, id AS metric FROM customers ORDER BY id;"
        steps = [*query_steps(sql), tap(10.0, "result-workspace-view-chart")]
        axis = "chart-axis-config-scroll"
        strip = "vertical-scrollbar"
        target = "chart-axis-color-mono"

        def rect_in(tree, key, within):
            return next(node["rect"] for node in tree["elements"]
                        if node.get("key") == key and within in node["path"]
                        and not node.get("exiting"))

        drag = {"t": 11.9, "type": "drag",
                "key": "chart-axis-config-scroll-scroll-area/vertical-scrollbar/thumb",
                "dy": 390, "dur": .45}
        for theme in ("light", "dark"):
            with self.subTest(theme=theme):
                (self.root / "settings.json").write_text(json.dumps({
                    "ui": {"language": "en", "themeMode": theme}
                }), encoding="utf-8")
                initial = self.replay(steps, until=11.6, size="960x640", theme=theme)
                viewport = rect_in(initial, axis, "chart-axis-configurator")
                track = rect_in(initial, strip, "chart-axis-config-scroll-scroll-area")
                self.assertGreater(track[3], 60)
                self.assertAlmostEqual(track[0], viewport[0] + viewport[2], delta=1)
                self.assertGreater(rect_in(initial, target, axis)[1], viewport[1] + viewport[3])

                scrolled = self.replay([*steps, drag], until=14.0, size="960x640", theme=theme)
                option = rect_in(scrolled, target, axis)
                self.assertGreaterEqual(option[1], viewport[1])
                self.assertLessEqual(option[1] + option[3], viewport[1] + viewport[3] + 1)
                self.expect_rendered(scrolled, key="pie-chart")

    def test_query_chart_writes_png_and_vector_svg(self):
        from struct import unpack
        from xml.etree import ElementTree

        fixture(self.store, self.db)
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        sql = "SELECT customer_name AS label, id AS metric FROM customers ORDER BY id;"
        chart = [*query_steps(sql), tap(10.0, "result-workspace-view-chart")]
        png = self.root / "chart.png"
        svg = self.root / "chart.svg"
        saved = self.replay([
            *chart, tap(11.4, "chart-export-button"), tap(12.25, "chart-export-item0"),
            {"t": 13.6, "type": "file-dialog", "path": str(png)},
            tap(16.0, "chart-toolbar-expand"), tap(17.4, "chart-view-expand-svg"),
            {"t": 18.7, "type": "file-dialog", "path": str(svg)},
        ], until=21.5)
        self.expect_rendered(saved, key="chart-export-saved")
        contents = png.read_bytes()
        self.assertEqual(contents[:8], b"\x89PNG\r\n\x1a\n")
        width, height = unpack(">II", contents[16:24])
        self.assertGreater(width, 120)
        self.assertGreater(height, 100)
        root = ElementTree.parse(svg).getroot()
        namespace = "{http://www.w3.org/2000/svg}"
        self.assertTrue(root.findall(f".//{namespace}polygon"))
        self.assertFalse(root.findall(f".//{namespace}image"))
        self.assertIn("fixture-ada", [node.text for node in root.findall(f".//{namespace}title")])

    def test_query_chart_attaches_retained_execution_to_exact_dashboard(self):
        fixture(self.store, self.db)
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        settings = self.root / "settings.json"
        settings.write_text(json.dumps({"ui": {"language": "en", "themeMode": THEME_MODE}}), encoding="utf-8")
        board_path = self.root / "dashboards.json"
        workflow_path = self.root / "workflows.json"
        self.replay([tap(.55, "rail-dashboards"), tap(2.05, "dashboard-create-first")], until=3.4)
        board_before = board_path.read_bytes()
        workflows_before = workflow_path.read_bytes() if workflow_path.exists() else None
        original = self.db.read_bytes()
        sql = "SELECT customer_name AS label, id AS metric FROM customers ORDER BY id"
        open_dialog = [
            *query_steps(sql),
            tap(10.0, "result-workspace-view-chart"),
            tap(11.0, "sql-editor-scroll"),
            {"t": 11.45, "type": "key", "name": "a", "cmd": True},
            {"t": 11.75, "type": "paste", "text": "SELECT 'never executed'"},
            tap(12.6, "query-add-to-dashboard"),
        ]
        for theme in ("light", "dark"):
            with self.subTest(theme=theme):
                settings.write_text(json.dumps({
                    "ui": {"language": "en", "themeMode": theme},
                }), encoding="utf-8")
                opened = self.replay(open_dialog, until=13.6, size="960x640", theme=theme)
                self.expect_rendered(opened, key="query-add-dashboard-dialog")
                self.expect_rendered(opened, key="dashboard-target-select-trigger")
                self.expect_rendered(opened, text="New Dashboard", within="dashboard-target-select-trigger")
                self.assertEqual(board_path.read_bytes(), board_before)
                cancelled = self.replay([
                    *open_dialog, {"t": 13.7, "type": "key", "name": "Escape"},
                ], until=14.6, size="960x640", theme=theme)
                self.assertFalse(visible(cancelled, key="query-add-dashboard-dialog"))
                self.assertTrue(any(node.get("key") == "query-add-to-dashboard"
                                    and node.get("focused") for node in cancelled["elements"]))
                self.assertEqual(board_path.read_bytes(), board_before)
                self.assertEqual(
                    workflow_path.read_bytes() if workflow_path.exists() else None, workflows_before,
                )

        saved = self.replay([
            *open_dialog, tap(14, "add-to-dashboard-confirm"),
        ], until=15.5, size="960x640", theme=THEME_MODE)
        self.expect_rendered(saved, key="dashboard-exact-query-chart")
        document = json.loads(board_path.read_text(encoding="utf-8"))
        (board,) = document["dashboards"]
        (widget,) = document["widgets"]
        (capture,) = document["query_captures"]
        self.assertEqual(board["id"], "default")
        self.assertEqual(widget["dashboardId"], board["id"])
        self.assertEqual(capture["widgetId"], widget["id"])
        self.assertEqual(capture["source"]["statementIndex"], 0)
        recipes = workflow_path.read_text(encoding="utf-8")
        self.assertIn(sql, recipes)
        self.assertNotIn("never executed", recipes)

        reopened = self.replay([tap(.55, "rail-dashboards")], until=2.2, size="960x640", theme=THEME_MODE)
        self.expect_rendered(reopened, key="dashboard-exact-query-chart")
        self.assertEqual(self.db.read_bytes(), original)

    def test_script_chart_dashboard_refreshes_only_the_attached_statement_after_expiry(self):
        fixture(self.store, self.db)
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en","themeMode":"dark"}}', encoding="utf-8",
        )
        with closing(sqlite3.connect(self.db)) as db, db:
            db.executescript("CREATE TABLE r58_first(label TEXT, metric INTEGER);"
                             "INSERT INTO r58_first VALUES ('first; statement',81);")
        first = "SELECT label, metric FROM r58_first"
        second = "SELECT customer_name AS label, id AS metric FROM customers ORDER BY id"
        script = f"{first};\n{second};"
        board_path = self.root / "dashboards.json"
        workflow_path = self.root / "workflows.json"
        history_path = self.root / "query-history.json"
        sql_steps = query_steps(script)[:-2]
        sql_steps[1] = tap(3, "home-quick-new-query")
        opened = [
            *sql_steps,
            {"t": 4.8, "type": "paste", "text": script},
            tap(6.0, "sql-run-script"),
            tap(8.3, "query-result-tab-2"),
            tap(9.5, "result-workspace-view-chart"),
            tap(10.7, "query-add-to-dashboard"),
        ]
        cancelled = self.replay([
            *opened, {"t": 12.0, "type": "key", "name": "Escape"},
        ], until=13, size="960x640")
        self.assertFalse(visible(cancelled, key="query-add-dashboard-dialog"))
        self.assertTrue(any(node.get("key") == "query-add-to-dashboard"
                            and node.get("focused") for node in cancelled["elements"]))
        self.assertFalse(board_path.exists())
        self.assertFalse(workflow_path.exists())

        saved = self.replay([*opened, tap(12.4, "add-to-dashboard-confirm")],
                            until=14, size="960x640")
        self.expect_rendered(saved, key="dashboard-exact-query-chart")
        self.expect_rendered(saved, text="fixture-lin", within="dashboard-exact-query-chart")
        self.assertFalse(visible(saved, text="first; statement", within="dashboard-exact-query-chart"))
        document = json.loads(board_path.read_text(encoding="utf-8"))
        (capture,) = document["query_captures"]
        self.assertEqual(capture["source"]["statementIndex"], 1)
        self.assertEqual(capture["source"]["columns"], ["label", "metric"])
        recipes = workflow_path.read_bytes()
        self.assertIn(second.encode(), recipes)
        self.assertNotIn(first.encode(), recipes)
        recorded = history_path.read_bytes()

        board_without_runs = board_path.read_bytes()
        no_history = self.replay([tap(.55, "rail-dashboards"),
                                  tap(2.4, f'dashboard-query-history-open-{capture["widgetId"]}')],
                                 until=3.4, size="960x640", theme="dark")
        self.expect_rendered(no_history, key="dashboard-query-history-empty",
                             within="dashboard-query-history-index")
        self.assertEqual(board_path.read_bytes(), board_without_runs)

        # Expire only the original artifact in this isolated profile. The next
        # process exercises repository recovery and cannot use an in-memory chart.
        metadata = self.root / "result-artifacts" / capture["source"]["artifactId"] / "metadata.json"
        artifact = json.loads(metadata.read_text(encoding="utf-8"))
        artifact["expires"] = 1
        metadata.write_text(json.dumps(artifact), encoding="utf-8")
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("DROP TABLE r58_first")
            db.execute("UPDATE customers SET customer_name='fresh customer' WHERE id=2")
        after_fixture_changes = self.db.read_bytes()
        open_board = [tap(.55, "rail-dashboards")]
        expired = self.replay(open_board, until=2.3, size="960x640")
        self.expect_rendered(expired, key="dashboard-exact-query-result-expired")
        self.assertFalse(visible(expired, key="dashboard-exact-query-chart"))
        refresh = f'dashboard-exact-query-refresh-{capture["widgetId"]}'
        refreshed = self.replay(
            [*open_board, tap(2.4, refresh)], until=5.7, size="960x640",
        )
        self.expect_rendered(refreshed, text="fresh customer", within="dashboard-exact-query-chart")
        self.assertTrue(any(node.get("key") == refresh and node.get("focused")
                            for node in refreshed["elements"]))
        updated_document = json.loads(board_path.read_text(encoding="utf-8"))
        (updated,) = updated_document["query_captures"]
        self.assertEqual(updated["source"], capture["source"])
        self.assertNotEqual(updated["refreshedSource"]["artifactId"], capture["source"]["artifactId"])
        self.assertEqual(updated["refreshedSource"]["statementIndex"], 0)
        self.assertEqual(workflow_path.read_bytes(), recipes)
        self.assertEqual(history_path.read_bytes(), recorded)
        self.assertEqual(self.db.read_bytes(), after_fixture_changes)
        restarted = self.replay(open_board, until=2.3, size="960x640")
        self.expect_rendered(restarted, text="fresh customer", within="dashboard-exact-query-chart")

        check_query_overlays(self, open_board, capture["widgetId"], updated["runs"][-1]["observedAtMs"],
                             [board_path, workflow_path, history_path, self.db])

        other = self.root / "unexpected-target.sqlite"
        with closing(sqlite3.connect(other)) as db, db:
            db.executescript("CREATE TABLE customers(id INTEGER, customer_name TEXT);"
                             "INSERT INTO customers VALUES (1,'must not be opened');")
        profile_before = self.store.read_bytes()
        profile["connections"][0]["database"] = str(other)
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        board_before = board_path.read_bytes()
        denied = self.replay([*open_board, tap(2.4, refresh)], until=4.6, size="960x640")
        self.expect_rendered(denied, key=f'dashboard-exact-query-refresh-error-{capture["widgetId"]}')
        self.expect_rendered(denied, text="fresh customer", within="dashboard-exact-query-chart")
        self.assertTrue(any(node.get("key") == refresh and node.get("focused")
                            for node in denied["elements"]))
        self.assertEqual(board_path.read_bytes(), board_before)
        self.assertEqual(workflow_path.read_bytes(), recipes)
        self.assertEqual(history_path.read_bytes(), recorded)

        self.store.write_bytes(profile_before)
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("DELETE FROM customers")
        empty = self.replay([*open_board, tap(2.4, refresh)], until=5.7, size="960x640")
        self.expect_rendered(empty, key="chart-empty-state", within="dashboard-exact-query-chart")
        self.assertFalse(visible(empty, text="fresh customer", within="dashboard-exact-query-chart"))
        empty_document = json.loads(board_path.read_text(encoding="utf-8"))
        (empty_capture,) = empty_document["query_captures"]
        self.assertEqual(empty_capture["source"], capture["source"])
        self.assertEqual(empty_capture["refreshedSource"]["rowCount"], 0)
        self.assertEqual(empty_document["widgets"], updated_document["widgets"])
        self.assertEqual(workflow_path.read_bytes(), recipes)
        self.assertEqual(history_path.read_bytes(), recorded)

        # Change only this disposable SQLite fixture, then observe the real
        # read-only refresh fail and the earlier result remain browsable.
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("ALTER TABLE customers RENAME TO customers_missing")
        failed = self.replay([*open_board, tap(2.4, refresh)], until=5.7, size="960x640")
        self.expect_rendered(failed, key=f'dashboard-exact-query-refresh-error-{capture["widgetId"]}')
        check_failed_history(self, open_board, capture["widgetId"], updated["runs"][-1]["execution"],
                             [board_path, workflow_path, history_path, self.db])

    def test_pinned_query_split_resizes_real_result_grid_and_survives_restart(self):
        fixture(self.store, self.db)
        with closing(sqlite3.connect(self.db)) as db, db:
            db.executemany("INSERT INTO customers VALUES (?, ?)", [
                (i, f"split-row-{i:02}") for i in range(3, 97)
            ])
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        self.store.chmod(0o600)
        self.addCleanup(self.db.chmod, 0o600)
        self.db.chmod(0o400)
        original = self.db.read_bytes()
        settings = self.root / "settings.json"
        settings.write_text(json.dumps({"ui": {"language": "en", "themeMode": THEME_MODE}}), encoding="utf-8")
        settings.chmod(0o600)

        sql = "SELECT id, customer_name FROM customers ORDER BY id;"
        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
            rows = db.execute(sql).fetchall()
        self.assertEqual(len(rows), 96)
        execute = query_steps(sql)

        def sizes(tree):
            editor = self._settled_rect(tree, "query-editor-pane")
            main = self._settled_rect(tree, "query-main")
            host = self._settled_rect(tree, "result-workspace")
            panel, frame = self._result_grid_frame(tree)
            viewport = self._settled_rect(tree, "result-data-grid-scroll")
            sticky = self._settled_rect(tree, "result-data-grid-header")
            divider = self._settled_rect(tree, "splitter:query-editor-height")
            self.assertEqual(divider[3], 6)
            self.assertAlmostEqual(divider[1], editor[1] + editor[3], delta=.25)
            self.assertGreaterEqual(editor[3], 100)
            self.assertAlmostEqual(sticky[1], viewport[1], delta=.25)
            self.assertGreaterEqual(viewport[3], sticky[3] + 32)
            # The compact status places the label on a separate line.
            row_labels = [
                node.get("text", "") for node in tree["elements"]
                if node.get("key") == "result-status-text" and not node.get("exiting")
            ]
            self.assertTrue(any(
                " ".join(label.split()) == "96 rows"
                and visible(tree, key="result-status-text", text=label)
                for label in row_labels
            ), row_labels)
            return editor, host, panel, frame, main

        def fits(tree):
            editor, host, panel, frame, main = sizes(tree)
            self.assertAlmostEqual(host[1] + host[3], main[1] + main[3], delta=.25)
            self.assertAlmostEqual(panel[1] + panel[3], host[1] + host[3], delta=.25)
            status = self._settled_rect(tree, "content-status-bar")
            self.assertAlmostEqual(status[1], main[1] + main[3], delta=.25)
            return editor, frame

        def drag(dy):
            return {"t": 10.65, "type": "drag", "key": "splitter:query-editor-height",
                    "dy": dy, "dur": .45}

        def saved_height():
            return json.loads(settings.read_bytes())["ui"].get("layout", {}).get("query-editor-height")

        idle = self.replay(execute[:-1], until=8.35)
        self.assertFalse(any(n.get("key") == "splitter:query-editor-height" for n in idle["elements"]))
        before = self.replay(execute, until=10.4)
        previous_editor, previous_frame = fits(before)
        auto_host = self._settled_rect(before, "query-results-host")
        self.assertAlmostEqual(auto_host[3], self._settled_rect(before, "query-main")[3] / 2, delta=.25)
        self.assertIsNone(saved_height())

        tall = self.replay([*execute, tap(10.35, "result-cell-1-1"), drag(-80)], until=12.0)
        editor, frame = fits(tall)
        self.assertAlmostEqual(editor[3], previous_editor[3] - 80, delta=1)
        self.assertAlmostEqual(frame[3], previous_frame[3] + 80, delta=1)
        self.expect_rendered(tall, key="result-status-text", text="96 rows")
        self.assertAlmostEqual(saved_height(), editor[3], delta=1)
        self.expect_rendered(tall, text=rows[1][1], within="result-cell-1-1")
        self.assertEqual(fits(self.replay(execute, until=10.4)), (editor, frame))

        cramped = self.replay([*execute, drag(150)], until=12.0, size="1440x640")
        small_editor, minimum_frame = fits(cramped)
        self.assertGreater(saved_height(), small_editor[3], "min-height layout constrained the preference")
        self.assertLess(minimum_frame[3], frame[3])

        reopened = self.replay([*execute, drag(-24)], until=12.0, size="1440x640")
        editor_again, frame_again = fits(reopened)
        self.assertAlmostEqual(small_editor[3] - editor_again[3], 24, delta=1)
        self.assertAlmostEqual(frame_again[3] - minimum_frame[3], 24, delta=1)
        self.assertAlmostEqual(saved_height(), editor_again[3], delta=1)

        found = self.replay([
            *execute, tap(10.55, "result-find-toggle"),
            {"t": 11.25, "type": "paste", "text": rows[-1][1]},
        ], until=12.5, size="1440x640")
        fits(found)
        key = "result-cell-0-1"
        self.expect_rendered(found, text=rows[-1][1], within=key)
        self.expect_rendered(found, key="result-find-count", text="1 of 96 rows")
        cell = self._settled_rect(found, key)
        viewport = self._settled_rect(found, "result-data-grid-scroll")
        header = self._settled_rect(found, "result-data-grid-header")
        self.assertGreaterEqual(cell[1] + .25, viewport[1] + header[3])
        self.assertLessEqual(cell[1] + cell[3], viewport[1] + viewport[3] + .25)

        settings.write_text(json.dumps({"ui": {"language": "en", "themeMode": THEME_MODE}}), encoding="utf8")
        narrow = self.replay(execute, until=10.4, size="960x640")
        self.assertAlmostEqual(fits(narrow)[0][3], 190, delta=1)
        self.assertAlmostEqual(self._settled_rect(narrow, "query-results-host")[3], 232, delta=1)

        narrow_resized = self.replay([*execute, drag(-80)], until=12.0, size="960x640")
        self.assertAlmostEqual(fits(narrow_resized)[0][3], 110, delta=1)
        self.assertAlmostEqual(self._settled_rect(narrow_resized, "query-results-host")[3], 312, delta=1)
        self.assertAlmostEqual(saved_height(), 110, delta=1)
        self.expect_rendered(narrow_resized, text=rows[1][1], within="result-cell-1-1")
        self.assertEqual(self.db.read_bytes(), original)
        for suffix in ("-wal", "-shm", "-journal"):
            self.assertFalse(self.db.with_name(self.db.name + suffix).exists())


    def test_automatic_query_result_fits_active_real_rows_unless_it_reaches_half(self):
        fixture(self.store, self.db)
        with closing(sqlite3.connect(self.db)) as db, db:
            db.executemany("INSERT INTO customers VALUES (?, ?)", [
                (i, f"auto-row-{i:02}") for i in range(3, 97)
            ])
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        self.store.chmod(0o600)
        self.addCleanup(self.db.chmod, 0o600)
        self.db.chmod(0o400)
        original = self.db.read_bytes()
        settings = self.root / "settings.json"
        settings.write_text(json.dumps({"ui": {"language": "en", "themeMode": THEME_MODE}}), encoding="utf-8")
        settings.chmod(0o600)
        original_settings = settings.read_bytes()

        def sql(n):
            return f"SELECT id, customer_name FROM customers WHERE id <= {n} ORDER BY id;"

        def geometry(tree, count, *, visible_count=None):
            visible_count = count if visible_count is None else visible_count
            main = self._settled_rect(tree, "query-main")
            editor = self._settled_rect(tree, "query-editor-pane")
            divider = self._settled_rect(tree, "splitter:query-editor-height")
            pane = self._settled_rect(tree, "query-results-host")
            toolbar = self._settled_rect(tree, "result-workspace-toolbar")
            published_export = ([node["rect"] for node in tree["elements"]
                                 if node.get("key") == "query-artifact-export"
                                 and not node.get("exiting")] or [None])[0]
            tabs = ([node["rect"] for node in tree["elements"] if node.get("key") == "query-result-tabs"
                     and not node.get("exiting")] or [None])[0]
            panel, frame = self._result_grid_frame(tree)
            result_table = self._settled_rect(tree, "result-table-view")
            result_viewport = self._settled_rect(tree, "result-grid-scroll")
            find_bar = ([node["rect"] for node in tree["elements"]
                         if node.get("key") == "result-find-bar" and not node.get("exiting")]
                        or [None])[0]
            header = self._settled_rect(tree, "result-data-grid-header")
            status = self._settled_rect(tree, "content-status-bar")
            end = lambda rect: rect[1] + rect[3]
            self.assertGreater(result_viewport[3], 0)
            self.assertGreaterEqual(editor[3], 120)
            self.assertEqual(divider[3], 6)
            self.assertAlmostEqual(end(editor), divider[1], delta=.25)
            self.assertAlmostEqual(end(divider), pane[1], delta=.25)
            first = tabs if tabs is not None else (
                published_export if published_export is not None else toolbar
            )
            self.assertAlmostEqual(pane[1], first[1], delta=.25)
            self.assertAlmostEqual(end(result_viewport), end(result_table), delta=.25)
            self.assertAlmostEqual(end(result_table), end(pane), delta=.25)
            self.assertAlmostEqual(end(pane), end(main), delta=.25)
            self.assertAlmostEqual(end(main), status[1], delta=.25)
            chrome = max(65.0, pane[3] - panel[3], panel[1] - pane[1])
            half = main[3] / 2
            # The automatic host keeps React's reference height for the empty
            # state and uses a 70pt header/status reference for real rows.
            # The measured chrome above its grid can include the published
            # result export strip in this fixture.
            sizing_rows = visible_count
            row_height = (self._settled_rect(tree, "result-cell-0-0")[3]
                          if sizing_rows else 32.0)
            estimated_grid = header[3] + (
                112.0 if sizing_rows == 0 else max(32.0 * sizing_rows, row_height)
            ) + 1.0
            viewport_floor = header[3] + row_height + 9.0 + 1.0
            reference = (226.0 if sizing_rows == 0
                         else max(70.0 + 32.0 * sizing_rows, 140.0))
            essential = chrome + (
                estimated_grid if sizing_rows == 0
                else min(viewport_floor, estimated_grid)
            )
            expected_height = min(
                half,
                max(reference + chrome - 65.0, essential),
            )
            self.assertLessEqual(pane[3], half + .25)
            self.assertAlmostEqual(pane[3], expected_height, delta=.25)
            # SQLite's prepared statement exposes projection metadata even
            # when the result has no rows, so the two headers remain mounted.
            self.expect_result_grid_shape(
                tree,
                count,
                2,
                status_visible=(
                    result_table[3] - (find_bar[3] if find_bar else 0.0)
                    >= viewport_floor + 32.0
                ),
            )
            self.assertEqual(visible(tree, key="result-grid-empty"), count == 0)
            return pane[3], half

        results = {}
        for size in ("1440x900", "1440x640"):
            heights = {}
            for count in (0, 1, 3, 96):
                with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
                    expected = db.execute(sql(count)).fetchall()
                self.assertEqual(len(expected), count)
                tree = self.replay(query_steps(sql(count)), until=10.4, size=size)
                heights[count], half = geometry(tree, count)
                if count:
                    self.expect_rendered(tree, text=expected[0][1], within="result-cell-0-1")
                elif tree["viewport"][1] == 900:
                    self.expect_rendered(tree, text="No result rows", within="result-grid-empty")
                self.assertEqual(settings.read_bytes(), original_settings, "automatic sizing is not a saved split")
            self.assertLess(heights[1], heights[3])
            self.assertLess(heights[1], heights[0])
            self.assertEqual(heights[96], half)
            results[size] = heights
        self.assertEqual(results["1440x900"][1], results["1440x640"][1])
        self.assertEqual(results["1440x900"][96] - results["1440x640"][96], 130)

        # Both statements remain in the Result tabs. The active small result
        # must reclaim space, not size from the largest/last delivered grid.
        second = [
            *query_steps(sql(1)), tap(10.5, "sql-editor-scroll"),
            {"t": 10.7, "type": "key", "name": "a", "cmd": True},
            type_text(10.9, sql(96)), tap(13.0, "sql-run"),
        ]
        switching = self.replay([*second, tap(15.5, "query-result-tab-1")], until=16.2)
        one, _ = geometry(switching, 1)
        tabs = self._settled_rect(switching, "query-result-tabs")
        self.assertEqual(one, results["1440x900"][1] + tabs[3])
        self.expect_rendered(switching, key="query-result-tab-2")

        # Find retains the original statement count and sizes the grid to the
        # matching rows, including the last row of an otherwise capped result.
        find_screenshot = (
            self.artifacts / "query-results-find-960x640-native.png"
            if self.artifacts else None
        )
        found = self.replay([
            *query_steps(sql(96)), tap(10.55, "result-find-toggle"),
            {"t": 11.25, "type": "paste", "text": "auto-row-96"},
            ], until=12.5, size="960x640", theme=THEME_MODE, snap=find_screenshot)
        found_height, _ = geometry(found, 96, visible_count=1)
        self.assertLessEqual(
            found_height,
            results["1440x640"][96] + .25,
            "Find may keep the pane at its height cap in a narrow viewport",
        )
        key = "result-cell-0-1"
        self.expect_rendered(found, key="result-find-count", text="1 of 96 rows")
        self.expect_rendered(found, text="auto-row-96", within=key)
        cell = self._settled_rect(found, key)
        viewport = self._settled_rect(found, "result-data-grid-scroll")
        header = self._settled_rect(found, "result-data-grid-header")
        self.assertGreaterEqual(cell[1] + .25, viewport[1] + header[3])
        self.assertLessEqual(cell[1] + cell[3], viewport[1] + viewport[3] + .25)
        self.assertEqual(settings.read_bytes(), original_settings)
        self.assertEqual(self.db.read_bytes(), original)
        for suffix in ("-wal", "-shm", "-journal"):
            self.assertFalse(self.db.with_name(self.db.name + suffix).exists())
