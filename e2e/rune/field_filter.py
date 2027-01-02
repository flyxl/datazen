"""Physical SQLite Table Data Field Filter journey; no server or user data."""
import json
import sqlite3

from offline import OPEN, fill, key
from scenarios import fixture, tap, type_text, visible


class TableFieldFilterJourney:
    def test_database_value_search_hits_zero_hits_modes_and_locate_filter(self):
        """Real SQLite value scan: hit rows, zero-hit answer, mode switch, locate."""
        fixture(self.store, self.db)
        with sqlite3.connect(self.db) as seed:
            seed.executescript("""
                CREATE TABLE orders (id INTEGER PRIMARY KEY, status TEXT NOT NULL);
                INSERT INTO orders VALUES (1, 'needle'), (2, 'other'), (3, 'nothing');
                CREATE TABLE logs (id INTEGER PRIMARY KEY, note TEXT);
                INSERT INTO logs VALUES (1, 'plain'), (2, 'plain');
            """)
        (self.root / "settings.json").write_text(json.dumps({
            "ui": {"language": "en"}, "rowCountMode": "exact",
            "defaultTableSort": "primaryKeyAsc",
        }), encoding="utf-8")
        def snapshot():
            connection = sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)
            try:
                rows = [connection.execute(f"SELECT * FROM {table} ORDER BY 1").fetchall()
                        for table in ("customers", "orders", "logs")]
                schema = connection.execute(
                    "SELECT name, sql FROM sqlite_schema ORDER BY name").fetchall()
                return rows, schema
            finally:
                connection.close()

        before = snapshot()

        def oracle(sql):
            connection = sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)
            try:
                return connection.execute(sql).fetchone()[0]
            finally:
                connection.close()

        self.assertEqual(oracle("SELECT COUNT(*) FROM orders WHERE status LIKE '%needle%'"), 1)
        self.assertEqual(oracle("SELECT COUNT(*) FROM orders WHERE status NOT LIKE '%needle%'"), 2)
        self.assertEqual(oracle("SELECT COUNT(*) FROM customers WHERE customer_name LIKE '%needle%'"), 0)
        self.assertEqual(oracle("SELECT COUNT(*) FROM logs WHERE note LIKE '%needle%'"), 0)

        def accessible(tree, key):
            def walk(node):
                if isinstance(node, dict):
                    if node.get("key") == key:
                        yield node
                    for child in node.get("children", ()):
                        yield from walk(child)
            return list(walk(tree["accessibility"]))

        def texts(tree):
            return [node.get("text") or "" for node in tree["elements"]
                    if not node.get("exiting") and node.get("opacity", 0) > 0
                    and min(node["rect"][2:]) > 0]

        def row_texts(tree, key):
            roots = [node["path"] for node in tree["elements"] if node.get("key") == key]
            self.assertEqual(len(roots), 1, key)
            return [node.get("text") or "" for node in tree["elements"]
                    if node.get("path", "").startswith(roots[0] + "/")
                    and not node.get("exiting") and node.get("opacity", 0) > 0
                    and min(node["rect"][2:]) > 0]

        dialog = [tap(.5, "conn-open-e2e-sqlite"), tap(2.5, "navigator-search-values")]
        found = self.replay([*dialog, *fill(3.4, "value-search-input", "needle"),
                             tap(4.6, "value-search-start")], until=7.4)
        self.expect_rendered(found, key="database-value-search-dialog")
        self.expect_rendered(found, key="value-search-results")
        self.expect_rendered(found, key="value-search-result-main.orders")
        self.expect_rendered(found, key="value-search-locate-main.orders")
        self.assertFalse(visible(found, key="value-search-result-main.customers"))
        self.assertFalse(visible(found, key="value-search-result-main.logs"))
        self.expect_rendered(found, key="value-search-progress-count", text="3 / 3")
        self.assertTrue(any(text.startswith("Scanned 3 table(s) in") for text in texts(found)),
                        "the scan reports every table it visited")
        name = accessible(found, "value-search-name-main.orders")
        self.assertEqual([(node.get("role"), node.get("name")) for node in name],
                         [("button", "orders")])
        locate = accessible(found, "value-search-locate-main.orders")
        self.assertEqual([(node.get("role"), node.get("name")) for node in locate],
                         [("button", "Open and locate")])
        # The one hit on orders is the only row the database reports.
        self.assertIn("1", row_texts(found, "value-search-result-main.orders"))
        summary = accessible(found, "value-search-zero-hits-summary")
        self.assertEqual([(node.get("role"), node.get("name")) for node in summary],
                         [("button", "2 table(s) without a hit")])
        expanded = self.replay([*dialog, *fill(3.4, "value-search-input", "needle"),
                                tap(4.6, "value-search-start"),
                                tap(7.6, "value-search-zero-hits-summary")], until=8.6)
        for table in ("main.customers", "main.logs"):
            self.assertIn(table, texts(expanded), "each zero-hit table is named")

        # Switching the match mode changes the answer set the same SQL decides.
        inverted = self.replay([
            *dialog, tap(3.2, "value-search-mode-picker-trigger"), tap(3.8, "option1"),
            *fill(4.4, "value-search-input", "needle"), tap(5.6, "value-search-start"),
        ], until=8.6)
        mode = accessible(inverted, "value-search-mode-picker-trigger")
        self.assertEqual([node.get("value") for node in mode], ["Does not contain"])
        self.assertIn("Does not contain", texts(inverted))
        self.assertFalse(visible(inverted, key="value-search-zero-hits-summary"))
        for table in ("customers", "logs", "orders"):
            self.expect_rendered(inverted, key=f"value-search-result-main.{table}")
        self.assertIn("2", row_texts(inverted, "value-search-result-main.orders"))
        self.assertEqual(snapshot(), before, "a scan never writes")

        # Locate opens the matched table with the scan's own filter applied.
        located = self.replay([*dialog, *fill(3.4, "value-search-input", "needle"),
                               tap(4.6, "value-search-start"),
                               tap(7.6, "value-search-locate-main.orders")], until=11.4)
        self.assertFalse(visible(located, key="database-value-search-dialog"))
        self.expect_rendered(located, key="value-search-clear-locate")
        self.expect_rendered(located, key="filter-input")
        # Locating opens the matched table as a bound (non-live) tab, where the
        # filter bar still owns the count.
        self.expect_rendered(located, key="grid-filter-count", text="1 rows")
        self.expect_rendered(located, text="needle", within="cell-0-1")
        # The bound table status includes a selection/edit/dirty suffix only when present.
        self.expect_rendered(located, key="data-grid-status", text="1 rows · 2 columns")
        self.expect_rendered(located, key="status-context",
                             text="SQLite · Rune SQLite E2E · main · orders · 2 Columns · 1 rows")
        grid = accessible(located, "data-grid-scroll")
        self.assertEqual([(node.get("name"), node.get("value"), node.get("scroll")) for node in grid],
                         [("orders", "1 rows × 2 columns", [0.0, 0.0, 0.0])])
        selected = accessible(located, "table-data-select-all")
        self.assertEqual([(node.get("role"), node.get("states")) for node in selected],
                         [("check-box", ["unchecked"])])
        self.expect_rendered(located, text="1", within="cell-0-0")
        self.assertFalse(visible(located, key="grid-row-1"))
        self.assertFalse(visible(located, key="pending-changes-bar"))
        cleared = self.replay([*dialog, *fill(3.4, "value-search-input", "needle"),
                               tap(4.6, "value-search-start"),
                               tap(7.6, "value-search-locate-main.orders"),
                               tap(9.7, "value-search-clear-locate")], until=13.0)
        self.assertFalse(visible(cleared, key="value-search-clear-locate"))
        self.expect_rendered(cleared, key="grid-filter-count", text="3 rows")
        self.expect_rendered(cleared, text="other", within="cell-1-1")
        self.expect_rendered(cleared, text="nothing", within="cell-2-1")
        self.assertEqual(snapshot(), before)

    def test_sqlite_table_field_filter_projects_raw_cells_and_preserves_tab_scope(self):
        fixture(self.store, self.db)
        with sqlite3.connect(self.db) as seed:
            seed.execute("ALTER TABLE customers ADD COLUMN city TEXT DEFAULT 'Zürich'")
            for at in range(14):
                seed.execute(f"ALTER TABLE customers ADD COLUMN metric_{at} INTEGER DEFAULT {at}")
            seed.execute("CREATE TABLE orders AS SELECT * FROM customers")
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        settings = self.root / "settings.json"
        settings.write_text(json.dumps({"ui": {"language": "en"}, "rowCountMode": "exact",
                                        "defaultTableSort": "primaryKeyAsc"}), encoding="utf-8")
        before = [path.read_bytes() for path in (self.db, self.store, settings)]

        trigger = "table-column-filter-toggle"
        popup = "table-column-filter-popover"
        search = "table-column-filter-search"
        count = "column-filter-count-badge"
        hide_name = "column-filter-checkbox-customer_name"

        searching = [*OPEN, tap(4.8, "cell-0-1"), tap(5.3, trigger), type_text(5.9, "TEXT")]
        search_tree = self.replay(searching, until=6.5)
        self.expect_rendered(search_tree, key=popup)
        self.expect_rendered(search_tree, key=search)
        self.expect_rendered(search_tree, key=hide_name)
        self.expect_rendered(search_tree, key="column-filter-checkbox-city")
        self.assertFalse(visible(search_tree, key="column-filter-checkbox-id"))
        pop = self._settled_rect(search_tree, popup)
        anchor = self._settled_rect(search_tree, trigger)
        self.assertGreaterEqual(pop[1], anchor[1] + anchor[3])
        self.assertAlmostEqual(pop[0] + pop[2], anchor[0] + anchor[2], delta=12)

        hidden = [*searching, tap(6.7, hide_name), key(7.3, "Escape")]
        hidden_tree = self.replay(hidden, until=7.95)
        self.expect_rendered(hidden_tree, key=count, text="16/17")
        self.assertFalse(visible(hidden_tree, key=popup))
        self.assertFalse(visible(hidden_tree, key="head-1"))
        self.assertFalse(visible(hidden_tree, key="cell-0-1"))
        self.expect_rendered(hidden_tree, text="Zürich", within="cell-0-2")
        self.expect_rendered(hidden_tree, key="grid-page-range", text="1–2 / 2")
        self.expect_rendered(hidden_tree, key="grid-page-label", text="Page 1 / 1")
        self.expect_rendered(hidden_tree, key="data-grid-status", text="2 rows · 16 columns")
        first, city = (self._settled_rect(hidden_tree, f"head-{i}") for i in (0, 2))
        self.assertAlmostEqual(first[0] + first[2], city[0], delta=.25)

        selected = [*hidden, tap(8.2, "cell-0-0"), key(8.65, "Right")]
        navigated = self.replay(selected, until=9.25)
        # Status uses displayed coordinates: raw column 2 is now visible column 2.
        self.expect_rendered(navigated, key="data-grid-status",
                             text="2 rows · 16 columns · R1C2")
        self.assertFalse(visible(navigated, key="grid-editor"))
        clear = [*selected, tap(9.55, "rownum-1"), tap(10.0, trigger)]
        open_all = self.replay(clear, until=10.55)
        self.expect_rendered(open_all, key="column-filter-pk-id", text="PK")
        self.expect_rendered(open_all, key="column-filter-checkbox-metric_0")
        zero = [*clear, tap(10.75, "table-column-filter-clear-all"), key(11.25, "Escape")]
        empty = self.replay(zero, until=11.8)
        self.expect_rendered(empty, key="all-columns-hidden-state")
        self.expect_rendered(empty, key=count, text="0/17")
        self.expect_rendered(empty, key="grid-page-range", text="1–2 / 2")
        self.assertFalse(visible(empty, key="data-grid-scroll"))
        reset = self.replay([*zero, tap(12.0, "table-reset-hidden-columns")], until=12.75)
        self.expect_rendered(reset, text="fixture-ada", within="cell-0-1")
        # A row selection replaces the status line with the live selection bar
        # (React's `DataTableSelectionBar`), so the same facts are the selected
        # row paint, the summary text, the 17th header and the pager total.
        self.expect_rendered(reset, text="1/2 selected", within="table-grid-selection-bar")
        self.assertFalse(visible(reset, key="data-grid-status"))
        # The 17th header is mounted beyond the horizontally scrolled viewport.
        self.assertTrue(any(node.get("key") == "head-16" and not node.get("exiting")
                            for node in reset["elements"]))
        self.assertTrue(any("17 Columns" in (node.get("text") or "")
                            for node in reset["elements"] if node.get("key") == "status-context"))
        self.expect_rendered(reset, key="grid-page-range", text="1–2 / 2")

        def row_fill(tree, key):
            return next(node["fill"] for node in tree["elements"]
                        if node.get("key") == key and not node.get("exiting"))

        # The gutter and the data cell have distinct selected palette roles.
        # Check each against its own unselected paint, not against each other.
        self.assertEqual(row_fill(reset, "rownum-0"), row_fill(search_tree, "rownum-0"))
        self.assertNotEqual(row_fill(reset, "rownum-1"), row_fill(search_tree, "rownum-1"))
        self.assertNotEqual(row_fill(reset, "cell-1-1"), row_fill(search_tree, "cell-1-1"))
        self.assertFalse(visible(reset, key=count))

        select_all = self.replay([
            *zero, tap(12.0, trigger), tap(12.55, "table-column-filter-select-all"),
            tap(13.1, "grid-page-range"),  # outside pointer closes the anchored popup
        ], until=13.8)
        self.expect_rendered(select_all, text="fixture-ada", within="cell-0-1")
        self.assertFalse(visible(select_all, key=count))
        self.assertFalse(visible(select_all, key=popup))

        other = [*hidden, tap(8.2, "tree-table-orders")]
        other_tree = self.replay(other, until=9.3)
        self.expect_rendered(other_tree, text="orders", within="tab-2")
        self.expect_rendered(other_tree, key="head-1")
        self.assertFalse(visible(other_tree, key=count))
        back = self.replay([*other, tap(9.6, "tab-1")], until=10.65)
        self.expect_rendered(back, key=count, text="16/17")
        self.assertFalse(visible(back, key="head-1"))

        # Existing Freeze-through keeps the first N displayed, not hidden raw
        # columns. Test real scrolling, with ID hidden and the next raw key held.
        frozen = self.replay([
            *OPEN,
            {"t": 4.8, "type": "secondary-click", "key": "head-1"},
            tap(5.4, "table-column-freeze-item0"),
            tap(5.95, trigger), tap(6.55, "column-filter-checkbox-id"),
            key(7.05, "Escape"),
            # The wide metric_* columns (108pt) need a little more travel than
            # the old layout before the third data column clears the frozen lane.
            {"t": 7.5, "type": "drag", "key": "horizontal-scrollbar/thumb", "dx": 280, "dur": .35},
        ], until=8.5)
        viewport = self._settled_rect(frozen, "data-grid-scroll")
        left = viewport[0] + 40
        self.assertFalse(visible(frozen, key="head-0"))
        for raw in (1, 2):
            header = self._settled_rect(frozen, f"head-{raw}")
            cell = self._settled_rect(frozen, f"cell-0-{raw}")
            self.assertAlmostEqual(header[0], left, delta=.25)
            self.assertAlmostEqual(cell[0], left, delta=.25)
            left += header[2]
        self.assertFalse(visible(frozen, key="head-3"), "the real scrollbar moved")
        self.assertEqual([path.read_bytes() for path in (self.db, self.store, settings)], before)
