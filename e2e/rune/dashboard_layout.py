"""Headless Native Dashboard layout editing against isolated SQLite files."""

import json

from offline import fill
from scenarios import fixture, tap
from dashboard_theme import expect_native_dashboard_theme, native_dashboard_theme


class DashboardLayoutJourney:
    def test_native_dashboard_layout_drag_resize_and_reopen(self):
        theme = native_dashboard_theme()
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": theme}}),
            encoding="utf-8",
        )
        self._create_local_dashboard_fixture()

        def create_report(title, sql):
            return self.replay([
                tap(.5, "conn-open-e2e-sqlite"),
                tap(3, "rail-dashboards"),
                tap(4.2, "dashboard-add-widget"),
                *fill(5.5, "widget-editor-title-field", title),
                tap(7, "dashboard-stock-sql-code-editor"),
                {"t": 7.45, "type": "paste", "text": sql},
                tap(9.6, "widget-editor-save"),
            ], until=10.7, theme=theme)

        created = create_report("Layout first", "SELECT 1 AS value")
        expect_native_dashboard_theme(self, created, theme)
        self.expect_rendered(created, text="Layout first", within="dashboards-page")
        created = create_report("Layout second", "SELECT 2 AS value")
        expect_native_dashboard_theme(self, created, theme)
        self.expect_rendered(created, text="Layout second", within="dashboards-page")

        path = self.root / "dashboards.json"
        widgets = json.loads(path.read_text(encoding="utf-8"))["widgets"]
        self.assertEqual(len(widgets), 2)
        ordered = sorted(widgets, key=lambda widget: widget["sortOrder"])
        first_id, second_id = (widget["id"] for widget in ordered)

        moved = self.replay([
            tap(.55, "rail-dashboards"),
            {"t": 2.4, "type": "drag", "key": f"dashboard-layout-drag-{first_id}",
             "dy": 160, "dur": .35},
        ], until=3.7, theme=theme)
        expect_native_dashboard_theme(self, moved, theme)
        self.expect_rendered(moved, key=f"dashboard-layout-drag-{first_id}")
        widgets = json.loads(path.read_text(encoding="utf-8"))["widgets"]
        ordered = sorted(widgets, key=lambda widget: widget["sortOrder"])
        self.assertEqual([widget["id"] for widget in ordered], [second_id, first_id])
        self.assertEqual(
            (ordered[0]["layoutX"], ordered[0]["layoutY"], ordered[0]["layoutW"]),
            (0, 0, 6),
        )
        self.assertEqual(
            (ordered[1]["layoutX"], ordered[1]["layoutY"], ordered[1]["layoutW"]),
            (6, 0, 6),
        )

        resized = self.replay([
            tap(.55, "rail-dashboards"),
            {"t": 2.4, "type": "drag", "key": f"dashboard-layout-resize-{second_id}",
             "dx": 0, "dy": 80, "dur": .35},
            tap(3.05, f"dashboard-layout-resize-{second_id}"),
            {"t": 3.25, "type": "key", "name": "Right"},
        ], until=4.0, theme=theme)
        expect_native_dashboard_theme(self, resized, theme)
        self.expect_rendered(resized, key=f"dashboard-layout-resize-{second_id}")
        widgets = json.loads(path.read_text(encoding="utf-8"))["widgets"]
        ordered = sorted(widgets, key=lambda widget: widget["sortOrder"])
        self.assertEqual([widget["id"] for widget in ordered], [second_id, first_id])
        self.assertEqual(
            (ordered[0]["layoutX"], ordered[0]["layoutY"],
             ordered[0]["layoutW"], ordered[0]["layoutH"]),
            (0, 0, 8, 5),
        )
        self.assertEqual(
            (ordered[1]["layoutX"], ordered[1]["layoutY"],
             ordered[1]["layoutW"], ordered[1]["layoutH"]),
            (0, 5, 6, 4),
        )

        reopened = self.replay([tap(.55, "rail-dashboards")], until=2.2, theme=theme)
        expect_native_dashboard_theme(self, reopened, theme)
        self.expect_rendered(reopened, key=f"dashboard-layout-drag-{first_id}")
        grid_x, grid_y, grid_width, _ = self._settled_rect(reopened, "dashboard-report-grid")
        second_native_id = int(second_id.replace("-", "")[:16], 16)
        first_native_id = int(first_id.replace("-", "")[:16], 16)
        second_tile = self._settled_rect(reopened, f"widget-{second_native_id}")
        first_tile = self._settled_rect(reopened, f"widget-{first_native_id}")
        expected_second_width = (grid_width - 132) * 8 / 12 + 84
        expected_first_width = (grid_width - 132) * 6 / 12 + 60
        self.assertAlmostEqual(second_tile[0], grid_x, delta=1)
        self.assertAlmostEqual(second_tile[1], grid_y, delta=1)
        self.assertAlmostEqual(second_tile[2], expected_second_width, delta=1)
        self.assertAlmostEqual(second_tile[3], 400, delta=1)
        self.assertAlmostEqual(first_tile[0], grid_x, delta=1)
        self.assertAlmostEqual(first_tile[1], grid_y + 412, delta=1)
        self.assertAlmostEqual(first_tile[2], expected_first_width, delta=1)
        self.assertAlmostEqual(first_tile[3], 320, delta=1)
