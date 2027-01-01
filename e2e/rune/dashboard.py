"""Migrate the SQL-backed dashboard journey using an isolated SQLite file."""
import json
import os
import sqlite3

from offline import fill
from scenarios import fixture, tap, visible
from dashboard_theme import expect_native_dashboard_theme, native_dashboard_theme
from workflow import saved_workflow_key


class DashboardJourney:
    def _expect_selected_dashboard_chrome(self, tree, report_count, *, empty_add=False):
        keys = ("dashboards-page", "dashboard-selected-board", "dashboard-selected-board-default",
                "dashboard-selected-board-indicator", "dashboard-report-actions",
                "dashboard-report-count", "widget-refresh")
        nodes = {}
        for key in keys:
            self.expect_rendered(tree, key=key)
            (nodes[key],) = [n for n in tree["elements"] if n.get("key") == key and not n.get("exiting")]
        x, y, width, _ = nodes["dashboards-page"]["rect"]
        self.assertEqual(nodes["dashboard-selected-board"]["rect"], [x, y, width, 33])
        self.assertEqual(nodes["dashboard-report-actions"]["rect"], [x, y + 33, width, 41])
        marker = nodes["dashboard-selected-board-default"]
        self.assertEqual(marker["rect"][:2], [x, y])
        self.assertEqual(marker["rect"][3], 32)
        self.assertGreater(marker["rect"][2], 0)
        self.assertLess(marker["rect"][2], width)
        self.assertFalse(marker["focusable"], "one persisted board, not a fake switch")
        self.assertNotIn(marker["role"], ("button", "tab"))
        self.assertEqual(nodes["dashboard-selected-board-indicator"]["rect"][1::2], [y + 30, 2])
        self.assertTrue(any(visible(tree, key="dashboard-report-count", text=label)
                            for label in (f"{report_count} report(s)", f"{report_count} 个报表")))
        self.assertEqual(nodes["widget-refresh"]["focusable"], report_count > 0)
        self.expect_rendered(tree, key="dashboard-delete-panel", within="dashboard-report-actions")
        for key in ("dashboard-tab-add", "dashboard-import", "dashboard-rename",
                    "dashboard-pause-toggle", "dashboard-export"):
            self.assertFalse(visible(tree, key=key), f"unsupported native control {key}")
        if empty_add:
            self.expect_rendered(tree, key="dashboard-add-widget", within="dashboard-empty")
            (add,) = [n for n in tree["elements"] if n.get("key") == "dashboard-add-widget"
                      and not n.get("exiting")]
            self.assertEqual(add["rect"][:2], [x + 16, y + 33 + 41 + 16])
            self.assertEqual(add["rect"][3], 320)
            self._expect_dashboard_tracks(tree)

    def _expect_dashboard_tracks(self, tree, *, first_report=None, columns=None):
        # Measure from the page independently, not the production helper.
        x, _, page_width, _ = self._settled_rect(tree, "dashboards-page")
        gx, gy, gw, _ = self._settled_rect(tree, "dashboard-report-grid")
        self.assertAlmostEqual(gx, x + 16, delta=1)
        self.assertAlmostEqual(gw, page_width - 32, delta=1)
        tracks = max(1, int((gw + 12) // 432))
        if columns is not None:
            self.assertEqual(tracks, columns)
        width = (max(420, gw) - (tracks - 1) * 12) / tracks
        ax, ay, aw, ah = self._settled_rect(tree, "dashboard-add-widget")
        self.assertEqual(ah, 320)
        if first_report is None:
            self.assertAlmostEqual(aw, width, delta=1)
            self.assertAlmostEqual(ax, gx, delta=1)
            self.assertAlmostEqual(ay, gy, delta=1)
            return
        # One real report. React's DashboardLayoutGrid keeps the add card in
        # its own full-width row after the saved widget row. In wide mode, the
        # default persisted widget width is six of twelve columns; narrow mode
        # stacks it at the available grid width.
        rx, ry, rw, rh = self._settled_rect(tree, f"widget-{first_report}")
        if gw >= 852:
            column = (gw - 132) / 12
            widget_width = column * 6 + 60
        else:
            widget_width = gw
        for actual, expected in zip([rx, ry, rw, rh], [gx, gy, widget_width, 320]):
            self.assertAlmostEqual(actual, expected, delta=1)
        self.assertAlmostEqual(ax, gx, delta=1)
        self.assertAlmostEqual(aw, gw, delta=1)
        self.assertAlmostEqual(ay, ry + rh + 12, delta=1)
        self.assertFalse(visible(tree, key="dashboard-add-widget", within="dashboard-report-actions"))

    def _create_local_dashboard_fixture(self):
        created = self.replay([
            tap(.55, "rail-dashboards"), tap(2.05, "dashboard-create-first"),
        ], until=3.4)
        self.expect_rendered(created, key="dashboard-selected-board-title")
        self.expect_rendered(created, key="dashboard-empty")
        self._expect_selected_dashboard_chrome(created, 0, empty_add=True)
        self.assertFalse(visible(created, key="widget-editor-drawer"))
        return (self.root / "dashboards.json").read_bytes()

    def test_create_first_dashboard_without_database_then_restore_exact_board(self):
        theme = native_dashboard_theme()
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": theme}}), encoding="utf-8",
        )
        path = self.root / "dashboards.json"
        workflows = self.root / "workflows.json"
        enter = [tap(.55, "rail-dashboards")]
        empty = self.replay(enter, until=1.8)
        expect_native_dashboard_theme(self, empty, theme)
        self.expect_rendered(empty, key="dashboard-empty-boards")
        self.expect_rendered(empty, key="dashboard-create-first", within="dashboard-empty-boards")
        self.assertFalse(visible(empty, key="widget-save"))
        self.assertFalse(visible(empty, key="dashboard-report-actions"))
        self.assertFalse(path.exists())
        self.assertFalse(workflows.exists())
        self.assertFalse(self.store.exists())

        before = self._create_local_dashboard_fixture()
        data = json.loads(before)
        (created,) = data["dashboards"]
        self.assertEqual((created["id"], created["name"]), ("default", "New Dashboard"))
        self.assertTrue(created["enabled"])
        self.assertEqual(data["widgets"], [])
        self.assertFalse(workflows.exists())
        self.assertFalse(self.store.exists())
        self.assertFalse(self.db.exists())

        restored = self.replay(enter, until=1.8)
        expect_native_dashboard_theme(self, restored, theme)
        self.expect_rendered(restored, key="dashboard-selected-board-title", text="New Dashboard")
        self.expect_rendered(restored, key="dashboard-empty")
        self._expect_selected_dashboard_chrome(restored, 0, empty_add=True)
        self.assertFalse(visible(restored, key="widget-form"))
        self.assertFalse(visible(restored, key="dashboard-create-first"))
        self.assertEqual(path.read_bytes(), before)

        back = self.replay([
            *enter, tap(2.0, "rail-settings"), tap(3.5, "settings-back"), tap(4.9, "widget-refresh"),
        ], until=6.0)
        expect_native_dashboard_theme(self, back, theme)
        self.expect_rendered(back, key="dashboard-selected-board-title", text="New Dashboard")
        self.expect_rendered(back, key="dashboard-empty")
        self._expect_selected_dashboard_chrome(back, 0, empty_add=True)
        self.assertFalse(visible(back, key="widget-form"))
        self.assertEqual(path.read_bytes(), before)
        self.assertFalse(workflows.exists())

    def test_native_new_panel_from_singleton_can_select_and_delete_exact_board(self):
        theme = native_dashboard_theme()
        settings = self.root / "settings.json"
        settings.write_text(json.dumps({"ui": {"language": "en", "themeMode": theme}}),
                            encoding="utf-8")
        self._create_local_dashboard_fixture()
        path = self.root / "dashboards.json"
        created = self.replay([
            tap(.55, "rail-dashboards"),
            tap(2.0, "dashboard-exact-new-panel"),
        ], until=3.5)
        expect_native_dashboard_theme(self, created, theme)
        self.expect_rendered(created, key="dashboard-exact-empty")
        self.expect_rendered(created, key="dashboard-exact-new-panel")
        document = json.loads(path.read_text(encoding="utf-8"))
        self.assertEqual(len(document["dashboards"]), 2)
        self.assertEqual(document["dashboards"][0]["id"], "default")
        self.assertEqual(document["dashboards"][0]["name"], "New Dashboard")
        new_board = document["dashboards"][1]
        self.assertNotEqual(new_board["id"], "default")
        self.assertEqual(new_board["name"], "New dashboard")
        self.assertEqual(document["widgets"], [])
        self.assertFalse(document.get("workflow_captures", []))
        self.expect_rendered(created, key=f"dashboard-exact-board-{new_board['id']}")

        # Select the original tab, then delete that exact board. The new panel
        # must remain selected and persisted with no widget or workflow writes.
        deleted = self.replay([
            tap(.55, "rail-dashboards"),
            tap(1.6, "dashboard-exact-board-default"),
            tap(2.7, "dashboard-delete-panel"),
            tap(3.6, "dashboard-delete-confirm"),
        ], until=4.7)
        expect_native_dashboard_theme(self, deleted, theme)
        self.assertFalse(visible(deleted, key="dashboard-panel-delete-dialog"))
        self.assertFalse(visible(deleted, key="dashboard-exact-board-default"))
        self.expect_rendered(deleted, key=f"dashboard-exact-board-{new_board['id']}")
        self.expect_rendered(deleted, key="dashboard-exact-empty")
        persisted = json.loads(path.read_text(encoding="utf-8"))
        self.assertEqual(persisted["dashboards"], [new_board])
        self.assertEqual(persisted["widgets"], [])
        self.assertFalse(persisted.get("workflow_captures", []))
        self.assertFalse((self.root / "workflows.json").exists())
        self.assertFalse(self.store.exists())
        self.assertFalse(self.db.exists())

    def test_dashboard_add_report_cancel_is_unsaved_without_database(self):
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": "light"}}), encoding="utf-8",
        )
        before = self._create_local_dashboard_fixture()
        path = self.root / "dashboards.json"
        open_report = [tap(.55, "rail-dashboards"), tap(2.05, "dashboard-add-widget")]
        open_draft = self.replay(open_report, until=3.5)
        self.expect_rendered(open_draft, key="dashboard-selected-board-title", text="New Dashboard")
        self._expect_selected_dashboard_chrome(open_draft, 0)
        self.expect_rendered(open_draft, key="widget-form-error",
                             text="Open a database connection before saving this report.")
        self.expect_rendered(open_draft, key="dashboard-report-prepare-cancel")
        self.assertFalse(visible(open_draft, key="widget-editor-save"))
        self.assertFalse(visible(open_draft, key="dashboard-add-widget"))
        self.assertEqual(path.read_bytes(), before)
        self.assertFalse((self.root / "workflows.json").exists())

        cancelled = self.replay([*open_report, tap(3.55, "dashboard-report-prepare-cancel")], until=4.8)
        self.expect_rendered(cancelled, key="dashboard-add-widget", within="dashboard-empty")
        self.assertFalse(visible(cancelled, key="widget-editor-drawer"))
        self.assertFalse(visible(cancelled, key="widget-form-error"))
        self.assertEqual(path.read_bytes(), before)

        reopened = self.replay([
            *open_report, tap(3.55, "dashboard-report-prepare-cancel"), tap(4.95, "dashboard-add-widget"),
        ], until=6.3)
        self.expect_rendered(reopened, key="dashboard-report-prepare-cancel")
        self.assertFalse(visible(reopened, key="widget-editor-save"))
        self.assertEqual(path.read_bytes(), before)
        self.assertFalse((self.root / "workflows.json").exists())
        self.assertFalse(self.store.exists())
        self.assertFalse(self.db.exists())

    def test_dashboard_does_not_present_unknown_record_as_create_first(self):
        path = self.root / "dashboards.json"
        before = json.dumps({
            "unsupportedHostField": {"retained": True},
            "dashboards": [{
                "id": "existing-unsupported",
                "name": "Keep this board",
                "createdAt": "2026-01-01T00:00:00Z",
                "updatedAt": "2026-01-01T00:00:00Z",
                "layoutCols": 12,
                "layoutRowHeight": 4,
                "enabled": True,
                "refreshPaused": False,
            }],
            "widgets": [],
        }).encode()
        path.write_bytes(before)
        tree = self.replay([tap(.55, "rail-dashboards")], until=2.1)
        self.expect_rendered(tree, key="dashboard-board-error")
        self.assertFalse(visible(tree, key="dashboard-create-first"))
        self.assertFalse(visible(tree, key="dashboard-empty-boards"))
        self.assertFalse(visible(tree, key="dashboard-add-widget"))
        self.assertFalse(visible(tree, key="dashboard-report-actions"))
        self.assertFalse(visible(tree, key="widget-save"))
        self.assertEqual(path.read_bytes(), before)
        self.assertFalse((self.root / "workflows.json").exists())

    def test_dashboard_sql_widget_persists_and_refreshes_live_sqlite(self):
        theme = native_dashboard_theme()
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": theme}}), encoding="utf-8",
        )
        fixture(self.store, self.db)
        title = "SQLite E2E Bars"
        sql = "SELECT customer_name, id FROM customers ORDER BY id"
        empty_board = self._create_local_dashboard_fixture()
        start = [tap(.5, "conn-open-e2e-sqlite"), tap(3, "rail-dashboards")]
        open_report = [*start, tap(4.2, "dashboard-add-widget")]
        invalid = self.replay([*open_report, tap(5.6, "widget-editor-save")], until=6.9)
        self.expect_rendered(invalid, key="widget-editor-drawer")
        self.expect_rendered(invalid, key="widget-editor-database-select-trigger", within="widget-editor-drawer")
        self.expect_rendered(invalid, text="main", within="widget-editor-database-select-trigger")
        self.expect_rendered(invalid, key="widget-editor-cancel")
        self.expect_rendered(invalid, key="dashboard-empty")
        self.assertFalse(visible(invalid, key="dashboard-add-widget"))
        self.assertFalse(visible(invalid, key="dashboard-report-needs-connection"))
        self.assertEqual((self.root / "dashboards.json").read_bytes(), empty_board)
        self.assertFalse((self.root / "workflows.json").exists())

        created = self.replay([
            *open_report, *fill(5.5, "widget-editor-title-field", title),
            tap(7, "dashboard-stock-sql-code-editor"), {"t": 7.45, "type": "paste", "text": sql},
            tap(9.6, "widget-editor-save"), tap(10.8, "widget-refresh"),
        ], until=12.6)
        expect_native_dashboard_theme(self, created, theme)
        widgets = json.loads((self.root / "dashboards.json").read_text())["widgets"]
        self.assertEqual(len(widgets), 1)
        self.assertEqual(widgets[0]["title"], title)
        workflow_file = json.loads((self.root / "workflows.json").read_text())
        self.assertEqual(len(workflow_file), 1)
        self.assertIn(sql, json.dumps(workflow_file))
        self.assertIn("database: main", workflow_file[0]["definitionYaml"])
        self.expect_rendered(created, text="fixture-ada 1", within="dashboards-page")
        self.expect_rendered(created, text="fixture-lin 2", within="dashboards-page")
        self.assertFalse(visible(created, key="widget-form-error"))
        self.assertFalse(visible(created, key="dashboard-empty"))
        self.assertFalse(visible(created, key="widget-editor-drawer"))
        self.expect_rendered(created, key="dashboard-widget-list")
        self.expect_rendered(created, key="dashboard-add-widget", within="dashboard-report-grid")
        native_id = int(widgets[0]["id"].replace("-", "")[:16], 16)
        self._expect_dashboard_tracks(created, first_report=native_id, columns=3)
        self.expect_rendered(created, key="widget-refresh", within="dashboard-report-actions")
        self._expect_selected_dashboard_chrome(created, 1)

        board_bytes = (self.root / "dashboards.json").read_bytes()
        workflow_bytes = (self.root / "workflows.json").read_bytes()
        for size, columns in [("1000x900", 2), ("800x900", 1)]:
            with self.subTest(size=size):
                resized = self.replay(start, until=4.5, size=size)
                self._expect_dashboard_tracks(resized, first_report=native_id, columns=columns)
        draft = self.replay([*start, tap(4.5, "dashboard-add-widget")], until=5.9)
        self.expect_rendered(draft, key="widget-editor-drawer")
        self.assertFalse(visible(draft, key="dashboard-add-widget"))
        self.assertEqual((self.root / "dashboards.json").read_bytes(), board_bytes)
        self.assertEqual((self.root / "workflows.json").read_bytes(), workflow_bytes)

        with sqlite3.connect(self.db) as connection:
            connection.execute("UPDATE customers SET customer_name='dashboard-fresh' WHERE id=2")
        refreshed = self.replay([*start, tap(4.5, "widget-refresh")], until=6.5)
        expect_native_dashboard_theme(self, refreshed, theme)
        self.expect_rendered(refreshed, text="fixture-ada 1", within="dashboards-page")
        self.expect_rendered(refreshed, text="dashboard-fresh 2", within="dashboards-page")
        self._expect_selected_dashboard_chrome(refreshed, 1)
        self.assertFalse(visible(refreshed, text="fixture-lin 2", within="dashboards-page"))
        self.assertEqual(json.loads((self.root / "dashboards.json").read_text())["widgets"], widgets)
        workflow = self.replay([tap(.5, "rail-workflows")], until=2.5)
        self.expect_rendered(workflow, key="workflow-list-empty")

    def test_dashboard_sql_widget_renders_real_chart_bars_in_its_tile(self):
        """UJ-13: a refreshed SQL widget draws painted bars, not only text."""
        theme = native_dashboard_theme()
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": theme}}), encoding="utf-8",
        )
        fixture(self.store, self.db)
        sql = "SELECT customer_name, id FROM customers ORDER BY id"
        with sqlite3.connect(self.db) as connection:
            connection.execute("UPDATE customers SET customer_name='Same'")
            self.assertEqual(connection.execute(sql).fetchall(), [("Same", 1), ("Same", 2)])
        self._create_local_dashboard_fixture()
        title = "SQLite E2E Chart Tile"
        start = [tap(.5, "conn-open-e2e-sqlite"), tap(3, "rail-dashboards")]
        created = self.replay([
            *start, tap(4.2, "dashboard-add-widget"),
            *fill(5.5, "widget-editor-title-field", title),
            tap(7, "dashboard-stock-sql-code-editor"),
            {"t": 7.45, "type": "paste", "text": sql},
            tap(9.6, "widget-editor-save"), tap(10.8, "widget-refresh"),
        ], until=12.6)
        expect_native_dashboard_theme(self, created, theme)
        boards = self.root / "dashboards.json"
        widgets = json.loads(boards.read_text(encoding="utf-8"))["widgets"]
        self.assertEqual([widget["title"] for widget in widgets], [title])
        native_id = int(widgets[0]["id"].replace("-", "")[:16], 16)
        tile = self._settled_rect(created, f"widget-{native_id}")
        chart = self._settled_rect(created, f"widget-chart-{native_id}")
        self.assertFalse(visible(created, key=f"widget-chart-notice-{native_id}"),
                         "a successful refresh must replace the loading notice")
        self.assertGreater(chart[2], 0)
        self.assertGreater(chart[3], 100)
        self.assertGreaterEqual(chart[0], tile[0])
        self.assertGreaterEqual(chart[1], tile[1])
        self.assertLessEqual(chart[0] + chart[2], tile[0] + tile[2] + 1)
        self.assertLessEqual(chart[1] + chart[3], tile[1] + tile[3] + 1)
        def expect_report_rows(tree, values):
            bars = [node["key"] for node in tree["elements"]
                    if (node.get("key") or "").startswith(f"widget-bar-{native_id}-manual-")
                    and not node.get("exiting")]
            self.assertEqual(len(bars), len(values))
            self.assertEqual(len({key.rsplit("-", 1)[0] for key in bars}), 1)
            self.assertEqual([key.rsplit("-", 1)[1] for key in bars],
                             [str(index) for index in range(len(values))])
            for key, value in zip(bars, values):
                body = key.replace("widget-bar-", "widget-block-", 1)
                (block,) = [node for node in tree["elements"]
                            if node.get("key") == body and not node.get("exiting")]
                self.assertEqual(block["rect"][2], 30)
                self.assertGreater(block["rect"][3], 0)
                self.assertNotEqual(block.get("fill"), "#00000000")
                self.expect_rendered(tree, text=value, within=key)

        expect_report_rows(created, ["Same 1", "Same 2"])
        boards_before = boards.read_bytes()

        with sqlite3.connect(self.db) as connection:
            connection.execute("UPDATE customers SET customer_name='chart-fresh' WHERE id=2")
        refreshed = self.replay([*start, tap(4.5, "widget-refresh")], until=6.5)
        expect_native_dashboard_theme(self, refreshed, theme)
        self.assertEqual(self._settled_rect(refreshed, f"widget-chart-{native_id}")[3],
                         chart[3])
        expect_report_rows(refreshed, ["Same 1", "chart-fresh 2"])
        self.assertFalse(visible(refreshed, text="Same 2", within="dashboards-page"))
        with sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True) as connection:
            self.assertEqual(connection.execute(sql).fetchall(), [("Same", 1), ("chart-fresh", 2)])
        self.assertEqual(boards.read_bytes(), boards_before)

    def test_dashboard_report_editor_saves_cancels_and_recovers_from_write_failure(self):
        fixture(self.store, self.db)
        self._create_local_dashboard_fixture()
        settings = self.root / "settings.json"
        settings.write_text(json.dumps({"ui": {"language": "en", "themeMode": "light"}}), encoding="utf-8")
        sql = "SELECT customer_name, id FROM customers ORDER BY id"
        self.replay([
            tap(.5, "conn-open-e2e-sqlite"), tap(3, "rail-dashboards"),
            tap(4.2, "dashboard-add-widget"), *fill(5.5, "widget-editor-title-field", "Original report"),
            tap(7, "dashboard-stock-sql-code-editor"), {"t": 7.45, "type": "paste", "text": sql},
            tap(9.6, "widget-editor-save"),
        ], until=10.7)
        boards = self.root / "dashboards.json"
        workflows = self.root / "workflows.json"
        original_board = boards.read_bytes()
        original_workflows = workflows.read_bytes()
        (widget,) = json.loads(original_board)["widgets"]
        opener = "dashboard-widget-title-edit-" + widget["id"]
        start = [tap(.65, "rail-dashboards"), tap(2.0, opener)]
        title = "dashboard-widget-title-input"
        cancel = "dashboard-widget-title-cancel"
        save = "dashboard-widget-title-save"
        panel = "dashboard-widget-title-panel"

        theme_mode = os.environ.get("DATAZEN_RUNE_THEME_MODE", "all")
        if theme_mode not in ("all", "light", "dark"):
            self.fail("DATAZEN_RUNE_THEME_MODE must be all, light, or dark")
        theme_cases = [
            ("light", "1440x900", tap(4.9, cancel)),
            ("dark", "960x640", {"t": 4.9, "type": "key", "name": "Escape"}),
        ]
        for theme, size, dismiss in (case for case in theme_cases if theme_mode in ("all", case[0])):
            settings.write_text(json.dumps({"ui": {"language": "en", "themeMode": theme}}), encoding="utf-8")
            with self.subTest(theme=theme):
                shot = self.artifacts / f"o01-widget-editor-{theme}.png" if self.artifacts else None
                opened = self.replay(start, until=3.0, size=size, theme=theme, snap=shot)
                bounds = self._settled_rect(opened, panel)
                page = self._settled_rect(opened, "dashboards-page")
                header = self._settled_rect(opened, "widget-editor-drawer-header")
                body = self._settled_rect(opened, "widget-editor-drawer-body")
                footer = self._settled_rect(opened, "widget-editor-drawer-footer")
                self.assertEqual(bounds, [opened["viewport"][0] - 448, page[1], 448, page[3]])
                self.assertAlmostEqual(header[1] + header[3], body[1], delta=1)
                self.assertAlmostEqual(body[1] + body[3], footer[1], delta=1)
                self.assertAlmostEqual(footer[1] + footer[3], bounds[1] + bounds[3], delta=1)
                self.assertLess(self._settled_rect(opened, cancel)[0], self._settled_rect(opened, save)[0])
                self.expect_rendered(opened, key=title)
                self.expect_rendered(opened, text="main", within=panel)
                edited = [*start, *fill(3.35, title, "Discard me"), dismiss]
                cancelled = self.replay(edited, until=5.9, size=size, theme=theme)
                self.assertFalse(visible(cancelled, key=panel))
                self.assertTrue(any(n.get("key") == opener and n.get("focused") for n in cancelled["elements"]))
                self.assertEqual(boards.read_bytes(), original_board)
                self.assertEqual(workflows.read_bytes(), original_workflows)

        attempt_theme = "dark" if theme_mode == "all" else theme_mode
        attempt_size = "960x640" if attempt_theme == "dark" else "1440x900"
        settings.write_text(json.dumps({"ui": {"language": "en", "themeMode": attempt_theme}}), encoding="utf-8")
        attempt = [*start, *fill(3.2, title, "Retained changed title"), tap(4.9, save)]
        def lock():
            boards.chmod(0o400)
        def unlock():
            boards.chmod(0o600)
        try:
            lock()
            failed = self.replay(attempt, until=5.9, size=attempt_size, theme=attempt_theme)
            self.expect_rendered(failed, key=panel)
            self.expect_rendered(failed, key="dashboard-widget-edit-error")
            self.expect_rendered(failed, text="Retained changed title", within=title)
            self.assertEqual(boards.read_bytes(), original_board)
            self.assertEqual(workflows.read_bytes(), original_workflows)
        finally:
            unlock()

        try:
            lock()
            saved = self.replay([
                *attempt, {"t": 6.05, "type": "mark", "name": "unlock-report-store"}, tap(6.6, save),
            ], until=7.6, size=attempt_size, theme=attempt_theme,
                marker_callbacks={"unlock-report-store": unlock})
        finally:
            unlock()
        self.assertFalse(visible(saved, key=panel))
        self.assertTrue(any(n.get("key") == opener and n.get("focused") for n in saved["elements"]))
        self.expect_rendered(saved, text="Retained changed title")
        (persisted,) = json.loads(boards.read_bytes())["widgets"]
        self.assertEqual(persisted["title"], "Retained changed title")
        self.assertEqual(persisted["workflowId"], widget["workflowId"])
        self.assertEqual(workflows.read_bytes(), original_workflows)

    def test_dashboard_report_editor_persists_source_refresh_enabled_and_alert(self):
        fixture(self.store, self.db)
        self._create_local_dashboard_fixture()
        theme_mode = os.environ.get("DATAZEN_RUNE_THEME_MODE", "all")
        if theme_mode not in ("all", "light", "dark"):
            self.fail("DATAZEN_RUNE_THEME_MODE must be all, light, or dark")
        edit_error_theme = "dark" if theme_mode == "all" else theme_mode
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": edit_error_theme}}), encoding="utf-8",
        )
        profiles = json.loads(self.store.read_text())
        second_db = self.root / "report-second.sqlite"
        with sqlite3.connect(second_db) as connection:
            connection.executescript("CREATE TABLE sample (label TEXT, value INTEGER); INSERT INTO sample VALUES ('new-source', 42)")
        profiles["connections"].append({
            **profiles["connections"][0], "id": "second-report-sqlite",
            "name": "Second SQLite", "database": str(second_db),
        })
        self.store.write_text(json.dumps(profiles))
        old_sql = "SELECT customer_name, id FROM customers ORDER BY id"
        new_sql = "SELECT 'Edited' AS category, 77 AS amount"
        self.replay([
            tap(.5, "conn-open-e2e-sqlite"), tap(3, "rail-dashboards"),
            tap(4.2, "dashboard-add-widget"), *fill(5.3, "widget-editor-title-field", "Editable report"),
            tap(7, "dashboard-stock-sql-code-editor"), {"t": 7.4, "type": "paste", "text": old_sql},
            tap(9.4, "widget-editor-save"),
        ], until=10.7)
        catalog = self.root / "dashboards.json"
        registry = self.root / "workflows.json"
        before = catalog.read_bytes()
        recipes_before = registry.read_bytes()
        widget = json.loads(before)["widgets"][0]
        opener = "dashboard-widget-title-edit-" + widget["id"]
        panel = "dashboard-widget-title-panel"
        save = "dashboard-widget-title-save"
        start = [tap(.75, "rail-dashboards"), tap(2.0, opener)]
        edits = [
            *start, tap(3, "widget-editor-connection-select-trigger"),
            tap(3.65, "option1"),
            tap(4.6, "dashboard-widget-edit-sql"),
            {"t": 4.85, "type": "key", "name": "a", "cmd": True},
            {"t": 5.15, "type": "paste", "text": new_sql},
            tap(6.1, "widget-editor-refresh-mode-select-trigger"),
            tap(6.75, "option3"),
            tap(7.5, "widget-editor-enabled"),
            tap(8.05, "widget-editor-alert-enabled"),
            *fill(9, "widget-editor-alert-column-field", "amount"),
            tap(10.5, "widget-editor-alert-operator-select-trigger"),
            tap(11.05, "option1"),
            *fill(12, "widget-editor-alert-threshold-field", "40"),
        ]
        cancelled = self.replay([*edits, tap(13.5, "dashboard-widget-title-cancel")],
                                until=14.4, size="1440x1150", theme="light")
        self.assertFalse(visible(cancelled, key=panel))
        self.assertTrue(any(n.get("key") == opener and n.get("focused") for n in cancelled["elements"]))
        self.assertEqual(catalog.read_bytes(), before)
        self.assertEqual(registry.read_bytes(), recipes_before)

        try:
            registry.chmod(0o400)
            failed = self.replay([*edits, tap(13.5, save)], until=14.4,
                                 size="1440x1150", theme=edit_error_theme)
            self.expect_rendered(failed, key=panel)
            self.expect_rendered(failed, key="dashboard-widget-edit-error")
            self.expect_rendered(failed, text="Second SQLite", within="widget-editor-connection-select-trigger")
            self.assertEqual(catalog.read_bytes(), before)
            self.assertEqual(registry.read_bytes(), recipes_before)
        finally:
            registry.chmod(0o600)

        saved = self.replay([*edits, tap(13.5, save)], until=14.4,
                            size="1440x1150", theme=edit_error_theme)
        self.assertFalse(visible(saved, key=panel))
        self.assertFalse(visible(saved, text="Edited 77", within="dashboards-page"))
        self.assertTrue(any(n.get("key") == opener and n.get("focused") for n in saved["elements"]))
        (persisted,) = json.loads(catalog.read_bytes())["widgets"]
        self.assertEqual(persisted["id"], widget["id"])
        self.assertNotEqual(persisted["workflowId"], widget["workflowId"])
        self.assertEqual((persisted["refreshMode"], persisted["refreshSec"], persisted["enabled"]),
                         ("interval", 3600, False))
        self.assertEqual(json.loads(persisted["alertJson"]), {
            "metric": {"kind": "column", "column": "amount"}, "op": ">=", "threshold": 40.0,
            "cooldownSec": 300, "channels": ["app"],
        })
        recipes = {recipe["id"]: recipe for recipe in json.loads(registry.read_bytes())}
        self.assertIn(old_sql, recipes[widget["workflowId"]]["definitionYaml"])
        new_recipe = recipes[persisted["workflowId"]]["definitionYaml"]
        self.assertIn(new_sql, new_recipe)
        self.assertIn("second-report-sqlite", new_recipe)
        self.assertIn("database: main", new_recipe)

        disabled_catalog = catalog.read_bytes()
        refused = self.replay([*start, tap(3.55, "monitor-schedule-authorize")],
                              until=4.9, size="1440x1150", theme="light")
        self.expect_rendered(refused, key="monitor-schedule-error")
        self.expect_rendered(refused, text="Enable this report and save an interval refresh policy first.")
        self.assertEqual(catalog.read_bytes(), disabled_catalog)
        edited_registry = registry.read_bytes()
        reenabled = self.replay([
            *start, tap(3, "widget-editor-refresh-mode-select-trigger"), tap(3.65, "option1"),
            tap(4.6, "widget-editor-enabled"), tap(5.5, save),
        ], until=8.0, size="1440x1150", theme="light")
        self.assertFalse(visible(reenabled, key=panel))
        self.expect_rendered(reenabled, text="Edited 77", within="dashboards-page")
        self.expect_rendered(reenabled, key="dashboard-report-alert-fired")
        self.assertEqual(registry.read_bytes(), edited_registry)
        self.assertEqual(json.loads(catalog.read_bytes())["widgets"][0]["refreshMode"], "onOpen")
        restarted = self.replay([tap(.75, "rail-dashboards")], until=3.5)
        self.expect_rendered(restarted, text="Edited 77", within="dashboards-page")
        self.expect_rendered(restarted, key="dashboard-report-alert-fired")

    def test_dashboard_interval_authorizes_delivers_and_revokes_on_macos(self):
        import queue
        import shutil
        import socket
        import subprocess
        import sys
        import threading
        from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

        if sys.platform != "darwin":
            self.skipTest("O01 is validated on macOS")
        pg = {name: shutil.which(name) for name in ("initdb", "pg_ctl", "psql")}
        if not all(pg.values()):
            self.skipTest("The macOS monitor journey requires local PostgreSQL tools")
        database = self.root / "monitor-pg"
        with socket.socket() as probe:
            probe.bind(("127.0.0.1", 0))
            pg_port = probe.getsockname()[1]
        subprocess.run([pg["initdb"], "-D", str(database), "-U", "monitor_test", "-A", "trust",
                        "--no-locale", "--encoding=UTF8"], check=True, capture_output=True)
        subprocess.run([pg["pg_ctl"], "-D", str(database), "-l", str(self.root / "monitor-pg.log"),
                        "-o", f"-h 127.0.0.1 -p {pg_port} -k {self.root}", "-w", "start"],
                       check=True, capture_output=True)
        self.addCleanup(subprocess.run, [pg["pg_ctl"], "-D", str(database), "-m", "fast", "-w", "stop"],
                        capture_output=True)

        def sql(statement):
            subprocess.run([pg["psql"], "-X", "-w", "-h", "127.0.0.1", "-p", str(pg_port),
                            "-U", "monitor_test", "-d", "postgres", "-v", "ON_ERROR_STOP=1", "-c", statement],
                           check=True, capture_output=True)

        sql("CREATE TABLE monitor_sample(label TEXT, value INTEGER); INSERT INTO monitor_sample VALUES ('monitor-result', 2)")
        self.write_tcp_profiles([{"id": "monitor-pg", "name": "Monitor PostgreSQL", "databaseType": "postgresql",
                                  "host": "127.0.0.1", "port": pg_port, "database": "postgres",
                                  "username": "monitor_test", "password": "isolated-monitor-test",
                                  "sslMode": "disable", "connectionTimeout": 5, "maxPoolSize": 2}])
        received = queue.Queue()

        class Receiver(BaseHTTPRequestHandler):
            def do_POST(self):
                received.put(json.loads(self.rfile.read(int(self.headers["Content-Length"]))))
                self.send_response(204)
                self.end_headers()

            def log_message(self, *_):
                pass

        webhook = ThreadingHTTPServer(("127.0.0.1", 0), Receiver)
        worker = threading.Thread(target=webhook.serve_forever, daemon=True)
        worker.start()
        self.addCleanup(webhook.server_close)
        self.addCleanup(webhook.shutdown)
        (self.root / "settings.json").write_text(json.dumps({
            "ui": {"language": "en", "themeMode": "dark"},
            "monitor": {"trayEnabled": True, "closeToTray": True,
                        "defaultWebhookUrl": f"http://127.0.0.1:{webhook.server_port}/alerts",
                        "maxConcurrentQueries": 2, "exportIncludeDashboardRuns": True,
                        "runRetentionCount": 200, "runRetentionDays": 30},
        }))
        self._create_local_dashboard_fixture()
        self.replay([
            tap(.6, "conn-open-monitor-pg"), tap(3, "rail-dashboards"),
            tap(4.2, "dashboard-add-widget"), *fill(5.0, "widget-editor-title-field", "Background report"),
            tap(7, "dashboard-stock-sql-code-editor"),
            {"t": 7.4, "type": "paste", "text": "SELECT label, value FROM monitor_sample"},
            tap(9.4, "widget-editor-save"),
        ], until=10.7)
        catalog = self.root / "dashboards.json"
        dashboard = json.loads(catalog.read_bytes())
        (report,) = dashboard["widgets"]
        report.update(refreshMode="interval", refreshSec=30, alertJson=json.dumps({
            "metric": {"kind": "column", "column": "value"}, "op": ">", "threshold": 10,
            "cooldownSec": 300, "channels": ["app", "webhook"],
        }))
        catalog.write_text(json.dumps(dashboard))
        opener = "dashboard-widget-title-edit-" + report["id"]
        start = [tap(.6, "rail-dashboards"), tap(2.0, opener)]
        store = self.root / "dashboard-monitor.sqlite3"

        def results():
            with sqlite3.connect(store) as db:
                return [json.loads(row[0]) for row in db.execute(
                    "SELECT result FROM occurrences WHERE result IS NOT NULL ORDER BY accepted, rowid"
                )]

        dirty = self.replay([*start, *fill(3.15, "dashboard-widget-title-input", "Unsaved title")],
                            until=4.9, size="1440x1150", theme="light",
                            snap=self.artifacts / "rune-monitor-dirty-light.png" if self.artifacts else None)
        self.expect_rendered(dirty, key="monitor-schedule-save-first")
        self.assertFalse(any(n.get("focusable") for n in dirty["elements"]
                             if n.get("key") == "monitor-schedule-authorize"))
        self.assertEqual(results(), [])

        def change_value():
            first = results()
            self.assertEqual(len(first), 1, "the authorized scheduler must run before the next interval")
            self.assertEqual(first[0]["rows"][0], ["monitor-result", 2])
            self.assertFalse(first[0]["alertFired"])
            sql("UPDATE monitor_sample SET value=42")

        notified = self.replay([
            *start, tap(3.2, "monitor-schedule-authorize"),
            tap(4.5, "dashboard-widget-title-cancel"),
            tap(5.5, "rail-workflows"),
            {"t": 9, "type": "mark", "name": "change-monitor-value"},
        ], until=42, timeout=65, size="1440x1150", theme="dark",
            marker_callbacks={"change-monitor-value": change_value})
        self.expect_rendered(notified, text="Alert: Background report", within="shell-feedback")
        payload = received.get_nowait()
        self.assertEqual((payload["widgetId"], payload["value"], payload["threshold"]),
                         (report["id"], 42.0, 10.0))
        self.assertTrue(received.empty())
        self.assertEqual([run["alertFired"] for run in results()], [False, True])

        reopened = self.replay([tap(.6, "rail-dashboards")], until=2.6, size="1440x1150")
        self.expect_rendered(reopened, text="monitor-result 42", within="dashboard-scheduled-result")
        self.expect_rendered(reopened, key="dashboard-report-alert-fired")
        history = self.replay([
            tap(.65, "rail-dashboards"), tap(2.1, "dashboard-query-history-open-" + report["id"]),
        ], until=3.4, size="1440x1150")
        self.expect_rendered(history, text="Run history")
        self.expect_rendered(history, text="monitor-result")

        baseline = []

        def after_revoke():
            baseline.extend(results())
            sql("UPDATE monitor_sample SET value=0")

        revoked = self.replay([
            *start, {"t": 2.9, "type": "wheel", "key": "widget-editor-connection", "dy": -460},
            tap(4.0, "monitor-schedule-revoke"),
            {"t": 5, "type": "mark", "name": "observe-revocation"},
        ], until=38, timeout=60, size="960x640", theme="dark",
            snap=self.artifacts / "rune-monitor-revoked-dark.png" if self.artifacts else None,
            marker_callbacks={"observe-revocation": after_revoke})
        self.expect_rendered(revoked, key="monitor-schedule-status")
        self.assertEqual(results(), baseline, "revocation must block the next background tick")
        self.assertTrue(received.empty())
        with sqlite3.connect(store) as db:
            (saved_grant,) = db.execute("SELECT approval FROM grants").fetchone()
        self.assertTrue(json.loads(saved_grant)["grant"]["revoked"])

    def test_legacy_dashboard_reference_prevents_deleting_shared_workflow(self):
        """Migrate UJ-10 against an actual persisted dashboard and workflow registry."""
        fixture(self.store, self.db)
        sql = "SELECT customer_name, id FROM customers ORDER BY id"
        title, shared = "Referenced Widget", "shared-e2e-workflow"
        self._create_local_dashboard_fixture()
        dashboard_start = [tap(.5, "conn-open-e2e-sqlite"), tap(3, "rail-dashboards"),
                           tap(4.2, "dashboard-add-widget")]
        created = self.replay([
            *dashboard_start, *fill(5.5, "widget-editor-title-field", title),
            tap(7, "dashboard-stock-sql-code-editor"), {"t": 7.45, "type": "paste", "text": sql},
            tap(9.6, "widget-editor-save"), tap(10.8, "widget-refresh"),
        ], until=12.6)
        self.expect_rendered(created, text="fixture-ada 1", within="dashboards-page")
        dashboard_file = self.root / "dashboards.json"
        registry = self.root / "workflows.json"
        dashboards = json.loads(dashboard_file.read_text(encoding="utf-8"))
        (widget,) = dashboards["widgets"]
        (hidden,) = json.loads(registry.read_text(encoding="utf-8"))
        self.assertEqual(widget["workflowId"], hidden["id"])
        self.assertEqual(widget["title"], title)

        # The original fixture creates a widget reference through the old
        # desktop IPC. Use the same persisted foreign key with the native
        # dashboard writer's actual record shape. This journey covers the
        # deletion guard, not the distinct create-from-workflow UI journey.
        def record(name):
            return {
                "id": name, "name": name, "description": "", "visibility": "user",
                "definitionYaml": f'id: {name}\nname: {name}\n'
                                  'description: Persisted dashboard reference fixture\n'
                                  'connection: e2e-sqlite\nsteps:\n'
                                  f'  - type: query\n    id: lookup\n    sql: {sql}\n',
                "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-01T00:00:00Z",
            }
        unrelated = "unreferenced-e2e-workflow"
        widget["workflowId"] = shared
        dashboards["dashboards"][0]["name"] = "Shared E2E Dashboard"
        dashboard_file.write_text(json.dumps(dashboards), encoding="utf-8")
        shared_record, unrelated_record = record(shared), record(unrelated)
        registry.write_text(json.dumps([hidden, shared_record, unrelated_record]), encoding="utf-8")
        shared_key = saved_workflow_key(shared_record["id"])
        unrelated_key = saved_workflow_key(unrelated_record["id"])
        initial_dashboard = dashboard_file.read_bytes()
        initial_workflows = registry.read_bytes()

        prefix = [tap(.5, "rail-workflows")]
        def deleting(row_key):
            return [*prefix, tap(2.5, row_key + "-delete"),
                    tap(4, "workflow-confirm-dialog-confirm")]

        refused = self.replay(deleting(shared_key), until=5.5)
        self.expect_rendered(refused, key=shared_key)
        self.expect_rendered(refused, key="workflow-operation-error")
        errors = [node.get("text", "") for node in refused["elements"]
                  if (node.get("key") or "").startswith("workflow-operation-error")]
        self.assertTrue(any(title in error and "Shared E2E Dashboard" in error for error in errors))
        self.assertEqual(registry.read_bytes(), initial_workflows)
        self.assertEqual(dashboard_file.read_bytes(), initial_dashboard)

        allowed = self.replay(deleting(unrelated_key), until=5.5)
        self.expect_rendered(allowed, key=shared_key)
        self.assertFalse(visible(allowed, key=unrelated_key))
        self.assertFalse(visible(allowed, key="workflow-operation-error"))
        self.assertEqual([item["id"] for item in json.loads(registry.read_bytes())],
                         [hidden["id"], shared])
        self.assertEqual(dashboard_file.read_bytes(), initial_dashboard)
        restored = self.replay([tap(.5, "rail-dashboards")], until=2.7)
        # This legacy chart points at a visible workflow. Retain the real
        # reference but do not pretend its first SQL is the widget result.
        scope = f"dashboard-exact-widget-{widget['id']}"
        self.expect_rendered(restored, text=title, within=scope)
        self.expect_rendered(restored, key="dashboard-exact-widget-unsupported", within=scope)
        self.assertFalse(visible(restored, key="widget-refresh"))
        self.assertFalse(visible(restored, text="fixture-lin 2"))
        with sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True) as database:
            self.assertEqual(database.execute(sql).fetchall(), [("fixture-ada", 1), ("fixture-lin", 2)])

    def test_dashboard_delete_exact_board_and_widget_from_workspace(self):
        document = delete_fixture(self.root)
        path = self.root / "dashboards.json"
        workflows = self.root / "workflows.json"
        original = path.read_bytes()
        definitions = workflows.read_bytes()
        enter = [tap(.55, "rail-dashboards"), tap(1.5, "dashboard-exact-board-ops")]
        open_board = tap(2.5, "dashboard-delete-panel")
        widget = "dashboard-tile-delete-review-report"
        open_widget = tap(2.5, widget)
        board_dialog = "dashboard-panel-delete-dialog"
        widget_dialog = "dashboard-panel-widget-delete-dialog"

        def key(t, name):
            return {"t": t, "type": "key", "name": name}

        def expect_focused(tree, target):
            self.assertTrue(any(node.get("key") == target and node.get("focused")
                                for node in tree["elements"]), f"Expected focus on {target}")

        theme_mode = os.environ.get("DATAZEN_RUNE_THEME_MODE", "all")
        if theme_mode not in ("all", "light", "dark"):
            self.fail("DATAZEN_RUNE_THEME_MODE must be all, light, or dark")
        theme_cases = (("light", "1440x900"), ("dark", "960x640"), ("light", "480x480"))
        for theme, size in (case for case in theme_cases if theme_mode in ("all", case[0])):
            with self.subTest(theme=theme, size=size):
                self._set_dashboard_delete_test_theme(theme)
                asked = self.replay([*enter, open_board], until=3.3, size=size)
                self.expect_rendered(asked, key=f"{board_dialog}-text",
                                     text="Delete this dashboard and all its reports?")
                expect_focused(asked, f"{board_dialog}-close")
                self.assertEqual(self._settled_rect(asked, board_dialog)[2],
                                 min(576, int(size.split("x")[0]) - 32))
                self.assertEqual(path.read_bytes(), original)
        cancel = self.replay([*enter, open_board, tap(3.4, f"{board_dialog}-cancel")], until=4.3)
        self.assertFalse(visible(cancel, key=board_dialog))
        expect_focused(cancel, "dashboard-delete-panel")
        self.assertEqual(path.read_bytes(), original)
        dismissed = self.replay([*enter, open_widget, key(3.4, "Escape")], until=4.3)
        self.assertFalse(visible(dismissed, key=widget_dialog))
        expect_focused(dismissed, widget)
        self.assertEqual(path.read_bytes(), original)

        submitted = self.replay([
            *enter, open_widget, key(3.4, "Tab"), key(4.0, "Tab"), key(4.6, "Enter"),
        ], until=5.5)
        self.assertFalse(visible(submitted, key=widget_dialog))
        self.assertFalse(visible(submitted, key=widget))
        self.expect_rendered(submitted, key="dashboard-tile-delete-keep-report")
        expect_focused(submitted, "dashboard-delete-panel")
        expected = {**document,
                    "widgets": document["widgets"][:1] + document["widgets"][2:],
                    "workflow_captures": document["workflow_captures"][1:]}
        self.assertEqual(json.loads(path.read_bytes()), expected)
        self.assertEqual(workflows.read_bytes(), definitions)
        restarted = self.replay(enter, until=2.3)
        self.assertFalse(visible(restarted, key=widget))
        self.expect_rendered(restarted, key="dashboard-tile-delete-keep-report")

        submitted = self.replay([*enter, open_board, tap(3.4, "dashboard-delete-confirm")], until=4.3)
        self.assertFalse(visible(submitted, key=board_dialog))
        self.assertFalse(visible(submitted, key="dashboard-exact-board-ops"))
        self.expect_rendered(submitted, key="dashboard-tile-delete-default-report")
        expect_focused(submitted, "dashboard-exact-board-default")
        self.assertEqual(json.loads(path.read_bytes()), {
            "dashboards": document["dashboards"][:1],
            "widgets": document["widgets"][:1],
        })
        self.assertEqual(workflows.read_bytes(), definitions)

        restarted = self.replay([tap(.55, "rail-dashboards"), open_board,
                                  tap(3.4, "dashboard-delete-confirm")], until=4.3)
        self.expect_rendered(restarted, key="dashboard-create-first")
        expect_focused(restarted, "dashboard-create-first")
        self.assertEqual(json.loads(path.read_bytes()), {"dashboards": [], "widgets": []})
        self.assertEqual(workflows.read_bytes(), definitions)

    def test_dashboard_retained_table_fullscreen_closes_without_writing(self):
        delete_fixture(self.root)
        history = self.root / "workflow-run-history.json"
        output = {"columns": [{"name": "amount", "dataType": "INTEGER", "nullable": False}],
                  "rows": [[42]], "rows_count": 1}
        history.write_text(json.dumps([{
            "id": "review-report-saved-run", "workflowId": "workflow",
            "workflowName": "Keep workflow", "createdAt": "2026-01-01T00:00:00Z",
            "variables": {}, "result": {"success": True, "steps": [], "totalTimeMs": 2,
                                        "finalOutput": json.dumps(output)},
        }]), encoding="utf-8")
        files = [self.root / name for name in ("dashboards.json", "workflows.json")] + [history]
        before = {path: path.read_bytes() for path in files}
        opener = "dashboard-exact-retained-expand-review-report"
        close = "dashboard-exact-retained-collapse"
        actions = [tap(.55, "rail-dashboards"), tap(1.5, "dashboard-exact-board-ops"),
                   tap(2.5, opener)]
        theme_mode = os.environ.get("DATAZEN_RUNE_THEME_MODE", "all")
        if theme_mode not in ("all", "light", "dark"):
            self.fail("DATAZEN_RUNE_THEME_MODE must be all, light, or dark")
        theme_cases = (("light", "1440x900"), ("dark", "960x640"))
        if theme_mode == "light":
            theme_cases = (("light", "960x640"), ("light", "1440x900"))
        elif theme_mode == "dark":
            theme_cases = (("dark", "960x640"),)
        for theme, size in (case for case in theme_cases if theme_mode in ("all", case[0])):
            with self.subTest(theme=theme, size=size):
                self._set_dashboard_delete_test_theme(theme)
                screenshot = self.artifacts / f"workflow-table-fullscreen-{theme}.png" if self.artifacts else None
                opened = self.replay(actions, until=3.4, size=size, theme=theme, snap=screenshot)
                self.expect_rendered(opened, key=close)
                self.expect_rendered(opened, key="dashboard-exact-cell-0-0", text="42",
                                     within="dashboard-exact-retained-expanded-content")
                for dismiss in [tap(3.5, close), {"t": 3.5, "type": "key", "name": "Escape"}]:
                    returned = self.replay([*actions, dismiss], until=4.4, size=size, theme=theme)
                    self.assertFalse(visible(returned, key=close))
                    self.assertTrue(any(node.get("key") == opener and node.get("focused")
                                        for node in returned["elements"]))
                self.assertEqual({path: path.read_bytes() for path in files}, before)
                self.assertFalse(self.store.exists())
                self.assertFalse(self.db.exists())

    def test_dashboard_delete_storage_permission_failure_preserves_reports(self):
        delete_fixture(self.root)
        self._set_dashboard_delete_test_theme("light")
        path = self.root / "dashboards.json"
        original = path.read_bytes()
        path.chmod(0o400)
        self.addCleanup(path.chmod, 0o600)
        enter = [tap(.55, "rail-dashboards"), tap(1.5, "dashboard-exact-board-ops")]
        submitted = self.replay([
            *enter, tap(2.5, "dashboard-tile-delete-review-report"),
            tap(3.4, "widget-delete-confirm"),
        ], until=4.3, size="480x480")
        self.expect_rendered(submitted, key="dashboard-panel-widget-delete-dialog")
        self.expect_rendered(submitted, key="dashboard-delete-error",
                             text="Could not save the deletion. Check storage permissions and try again.")
        self.assertEqual(path.read_bytes(), original)

    def _set_dashboard_delete_test_theme(self, theme):
        settings = self.root / "settings.json"
        settings.write_text(json.dumps({"ui": {"language": "en", "themeMode": theme}}),
                            encoding="utf-8")


def delete_fixture(root):
    """Two persisted boards with duplicate display names, exact IDs and capture refs."""
    stamp = "2026-01-01T00:00:00Z"
    board = {"name": "Review Board", "createdAt": stamp, "updatedAt": stamp,
             "layoutCols": 12, "layoutRowHeight": 4, "enabled": True, "refreshPaused": False}
    widget = {"title": "Review Report", "workflowId": "workflow", "viewMode": "table",
              "chartConfigJson": None, "layoutX": 0, "layoutY": 0, "layoutW": 6,
              "layoutH": 4, "refreshMode": "manual", "refreshSec": None,
              "alertJson": None, "enabled": True, "sortOrder": 0, "createdAt": stamp,
              "updatedAt": stamp}
    document = {
        "dashboards": [dict(board, id="default"), dict(board, id="ops")],
        "widgets": [dict(widget, id="default-report", dashboardId="default"),
                    dict(widget, id="review-report", dashboardId="ops"),
                    dict(widget, id="keep-report", dashboardId="ops", sortOrder=1)],
        "workflow_captures": [{"boardId": "ops", "widgetId": item, "workflowId": "workflow",
                               "runId": item + "-saved-run"}
                              for item in ("review-report", "keep-report")],
    }
    (root / "dashboards.json").write_text(json.dumps(document), encoding="utf-8")
    definitions = [{"id": "workflow", "name": "Keep workflow", "description": "",
                    "visibility": "user", "definitionYaml": "id: workflow\nname: Keep workflow\nsteps:\n  - type: query\n    id: q\n    sql: SELECT 1\n",
                    "createdAt": stamp, "updatedAt": stamp}]
    (root / "workflows.json").write_text(json.dumps(definitions), encoding="utf-8")
    return document
