"""Migrate the SQL-backed dashboard journey using an isolated SQLite file."""
import json
import sqlite3

from offline import fill
from scenarios import fixture, tap, visible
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
        self.assertAlmostEqual(aw, width, delta=1)
        self.assertEqual(ah, 320)
        if first_report is None:
            self.assertAlmostEqual(ax, gx, delta=1)
            self.assertAlmostEqual(ay, gy, delta=1)
            return
        # One real report. Add follows it in the same row or the next
        # according to real track capacity, not a duplicate toolbar button.
        rx, ry, rw, rh = self._settled_rect(tree, f"widget-{first_report}")
        for actual, expected in zip([rx, ry, rw, rh], [gx, gy, width, 320]):
            self.assertAlmostEqual(actual, expected, delta=1)
        self.assertAlmostEqual(ax, rx + (width + 12 if tracks > 1 else 0), delta=1)
        self.assertAlmostEqual(ay, ry + (0 if tracks > 1 else 332), delta=1)
        self.assertFalse(visible(tree, key="dashboard-add-widget", within="dashboard-report-actions"))

    def _create_local_dashboard_fixture(self):
        created = self.replay([
            tap(.55, "rail-dashboards"), tap(2.05, "dashboard-create-first"),
        ], until=3.4)
        self.expect_rendered(created, key="dashboard-selected-board-title")
        self.expect_rendered(created, key="dashboard-empty")
        self._expect_selected_dashboard_chrome(created, 0, empty_add=True)
        self.assertFalse(visible(created, key="widget-form"))
        return (self.root / "dashboards.json").read_bytes()

    def test_create_first_dashboard_without_database_then_restore_exact_board(self):
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en"}}), encoding="utf-8",
        )
        path = self.root / "dashboards.json"
        workflows = self.root / "workflows.json"
        enter = [tap(.55, "rail-dashboards")]
        empty = self.replay(enter, until=1.8)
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
        self.expect_rendered(restored, key="dashboard-selected-board-title", text="New Dashboard")
        self.expect_rendered(restored, key="dashboard-empty")
        self._expect_selected_dashboard_chrome(restored, 0, empty_add=True)
        self.assertFalse(visible(restored, key="widget-form"))
        self.assertFalse(visible(restored, key="dashboard-create-first"))
        self.assertEqual(path.read_bytes(), before)

        back = self.replay([
            *enter, tap(2.0, "rail-settings"), tap(3.5, "settings-back"), tap(4.9, "widget-refresh"),
        ], until=6.0)
        self.expect_rendered(back, key="dashboard-selected-board-title", text="New Dashboard")
        self.expect_rendered(back, key="dashboard-empty")
        self._expect_selected_dashboard_chrome(back, 0, empty_add=True)
        self.assertFalse(visible(back, key="widget-form"))
        self.assertEqual(path.read_bytes(), before)
        self.assertFalse(workflows.exists())

    def test_dashboard_add_report_cancel_is_unsaved_without_database(self):
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en"}}), encoding="utf-8",
        )
        before = self._create_local_dashboard_fixture()
        path = self.root / "dashboards.json"
        open_report = [tap(.55, "rail-dashboards"), tap(2.05, "dashboard-add-widget")]
        title = "Discard draft title"
        sql = "SELECT 42"
        typed = [*open_report, *fill(3.25, "widget-title-input", title),
                 *fill(4.8, "widget-query-input", sql)]
        back = [*typed, tap(6.5, "rail-settings"), tap(8.0, "settings-back")]
        open_draft = self.replay([*back, tap(9.5, "widget-save")], until=10.8)
        self.expect_rendered(open_draft, key="dashboard-selected-board-title", text="New Dashboard")
        self.expect_rendered(open_draft, key="widget-form")
        self._expect_selected_dashboard_chrome(open_draft, 0)
        self.expect_rendered(open_draft, key="dashboard-report-needs-connection",
                             text="Open a database connection before saving this report.")
        self.expect_rendered(open_draft, key="input", text=title, within="widget-title-input")
        self.expect_rendered(open_draft, key="input", text=sql, within="widget-query-input")
        self.expect_rendered(open_draft, key="widget-cancel")
        self.assertFalse(visible(open_draft, key="dashboard-add-widget"))
        self.assertEqual(path.read_bytes(), before)
        self.assertFalse((self.root / "workflows.json").exists())

        cancelled = self.replay([*back, tap(9.5, "widget-cancel")], until=10.8)
        self.expect_rendered(cancelled, key="dashboard-add-widget", within="dashboard-empty")
        self.assertFalse(visible(cancelled, key="widget-form"))
        self.assertFalse(visible(cancelled, key="widget-form-error"))
        self.assertEqual(path.read_bytes(), before)

        reopened = self.replay(
            [*back, tap(9.5, "widget-cancel"), tap(11, "dashboard-add-widget")], until=12.4,
        )
        self.expect_rendered(reopened, key="widget-form")
        self.expect_rendered(reopened, key="input", text="", within="widget-title-input")
        self.expect_rendered(reopened, key="input", text="", within="widget-query-input")
        self.assertEqual(path.read_bytes(), before)
        self.assertFalse((self.root / "workflows.json").exists())
        self.assertFalse(self.store.exists())
        self.assertFalse(self.db.exists())

    def test_dashboard_does_not_present_unknown_record_as_create_first(self):
        path = self.root / "dashboards.json"
        before = json.dumps({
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
        fixture(self.store, self.db)
        title = "SQLite E2E Bars"
        sql = "SELECT customer_name, id FROM customers ORDER BY id"
        empty_board = self._create_local_dashboard_fixture()
        start = [tap(.5, "conn-open-e2e-sqlite"), tap(3, "rail-dashboards")]
        open_report = [*start, tap(4.2, "dashboard-add-widget")]
        invalid = self.replay([*open_report, tap(5.6, "widget-save")], until=6.9)
        self.expect_rendered(invalid, key="widget-form-error", text="a widget needs a title")
        self.expect_rendered(invalid, key="widget-form")
        self.expect_rendered(invalid, key="widget-cancel")
        self.expect_rendered(invalid, key="dashboard-empty")
        self.assertFalse(visible(invalid, key="dashboard-add-widget"))
        self.assertFalse(visible(invalid, key="dashboard-report-needs-connection"))
        self.assertEqual((self.root / "dashboards.json").read_bytes(), empty_board)
        self.assertFalse((self.root / "workflows.json").exists())

        created = self.replay([
            *open_report, *fill(5.5, "widget-title-input", title),
            *fill(7, "widget-query-input", sql), tap(9.6, "widget-save"),
        ], until=11.6)
        widgets = json.loads((self.root / "dashboards.json").read_text())["widgets"]
        self.assertEqual(len(widgets), 1)
        self.assertEqual(widgets[0]["title"], title)
        workflow_file = json.loads((self.root / "workflows.json").read_text())
        self.assertEqual(len(workflow_file), 1)
        self.assertIn(sql, json.dumps(workflow_file))
        self.expect_rendered(created, text="fixture-ada 1", within="dashboards-page")
        self.expect_rendered(created, text="fixture-lin 2", within="dashboards-page")
        self.assertFalse(visible(created, key="widget-form-error"))
        self.assertFalse(visible(created, key="dashboard-empty"))
        self.assertFalse(visible(created, key="widget-form"))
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
        self.expect_rendered(draft, key="widget-form")
        self.assertFalse(visible(draft, key="dashboard-add-widget"))
        self.assertEqual((self.root / "dashboards.json").read_bytes(), board_bytes)
        self.assertEqual((self.root / "workflows.json").read_bytes(), workflow_bytes)

        with sqlite3.connect(self.db) as connection:
            connection.execute("UPDATE customers SET customer_name='dashboard-fresh' WHERE id=2")
        refreshed = self.replay([*start, tap(4.5, "widget-refresh")], until=6.5)
        self.expect_rendered(refreshed, text="fixture-ada 1", within="dashboards-page")
        self.expect_rendered(refreshed, text="dashboard-fresh 2", within="dashboards-page")
        self._expect_selected_dashboard_chrome(refreshed, 1)
        self.assertFalse(visible(refreshed, text="fixture-lin 2", within="dashboards-page"))
        self.assertEqual(json.loads((self.root / "dashboards.json").read_text())["widgets"], widgets)
        workflow = self.replay([tap(.5, "rail-workflows")], until=2.5)
        self.expect_rendered(workflow, key="workflow-list-empty")

    def test_legacy_dashboard_reference_prevents_deleting_shared_workflow(self):
        """Migrate UJ-10 against an actual persisted dashboard and workflow registry."""
        fixture(self.store, self.db)
        sql = "SELECT customer_name, id FROM customers ORDER BY id"
        title, shared = "Referenced Widget", "shared-e2e-workflow"
        self._create_local_dashboard_fixture()
        dashboard_start = [tap(.5, "conn-open-e2e-sqlite"), tap(3, "rail-dashboards"),
                           tap(4.2, "dashboard-add-widget")]
        created = self.replay([
            *dashboard_start, *fill(5.5, "widget-title-input", title),
            *fill(7, "widget-query-input", sql), tap(9.6, "widget-save"),
        ], until=11.6)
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

        for theme, size in (("light", "1440x900"), ("dark", "960x640"), ("light", "480x480")):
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
        for theme, size in (("light", "1440x900"), ("dark", "960x640")):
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
