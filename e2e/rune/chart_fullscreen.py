"""Fullscreen chart journeys backed by isolated read-only SQLite results."""
import json

from offline import key
from scenarios import fixture, query_steps, tap, visible
from workflow import saved_workflow_key


class ChartFullscreenJourney:
    def _prepare_chart_fixture(self):
        fixture(self.store, self.db)
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")

    def _check_fullscreen_chart(self, expanded, dismiss_at, label):
        overlay = "chart-view-expand"
        opener = "chart-toolbar-expand"
        db_before = self.db.read_bytes()
        for theme, width, height in (("light", 960, 640), ("dark", 1440, 900)):
            with self.subTest(theme=theme, width=width):
                (self.root / "settings.json").write_text(
                    json.dumps({"ui": {"language": "en", "themeMode": theme}}),
                    encoding="utf-8",
                )
                size = f"{width}x{height}"
                snap = self.artifacts / f"{label}-{theme}-{size}.png" if self.artifacts else None
                opened = self.replay(expanded, until=dismiss_at, size=size, theme=theme, snap=snap)
                self.assertEqual(self._settled_rect(opened, overlay), [0, 40, width, height - 40])
                self.expect_rendered(opened, key=f"{overlay}-close")
                self.expect_rendered(opened, key="chart-axis-configurator", within=overlay)
                self.expect_rendered(opened, key="chart-axis-recommendation", within=overlay)
                self.expect_rendered(opened, key="pie-chart-legend", within=overlay)
                self.expect_rendered(opened, text="fixture-ada", within=f"{overlay}-area")
                self.expect_rendered(opened, text="fixture-lin", within=f"{overlay}-area")
                for dismissal in (key(dismiss_at, "Escape"), tap(dismiss_at, f"{overlay}-close")):
                    dismissed = self.replay([*expanded, dismissal], until=dismiss_at + 1,
                                            size=size, theme=theme)
                    self.assertFalse(visible(dismissed, key=overlay))
                    self.expect_rendered(dismissed, text="fixture-ada", within="chart-view")
                    self.assertTrue(any(node.get("key") == opener and node.get("focused")
                                        for node in dismissed["elements"]))
                self.assertEqual(self.db.read_bytes(), db_before)

    def test_query_chart_fullscreen_uses_the_window_and_restores_focus(self):
        self._prepare_chart_fixture()
        sql = "SELECT customer_name, id FROM customers ORDER BY id;"
        self._check_fullscreen_chart([
            *query_steps(sql), tap(10.5, "result-workspace-view-chart"),
            tap(11.7, "chart-toolbar-expand"),
        ], 12.9, "query-chart-fullscreen")

    def _workflow_chart_fixture(self):
        self._prepare_chart_fixture()
        saved_id = "fullscreen-workflow"
        definition = (f"id: {saved_id}\nname: {saved_id}\ndescription: ''\nsteps:\n"
                      "  - type: query\n    id: read_customers\n"
                      "    sql: SELECT customer_name, id FROM customers ORDER BY id\n")
        workflows = self.root / "workflows.json"
        workflows.write_text(json.dumps([{
            "id": saved_id, "name": saved_id, "description": "", "visibility": "user",
            "definitionYaml": definition, "createdAt": "2026-01-01T00:00:00Z",
            "updatedAt": "2026-01-01T00:00:00Z",
        }]), encoding="utf-8")
        return workflows, [
            tap(.5, "conn-open-e2e-sqlite"), tap(3, "rail-workflows"),
            tap(4.5, saved_workflow_key(saved_id)), tap(6, "workflow-execute-button"),
            tap(9.7, "workflow-view-chart"), tap(10.8, "chart-toolbar-expand"),
        ]

    def test_workflow_chart_fullscreen_uses_the_window_and_restores_focus(self):
        workflows, expanded = self._workflow_chart_fixture()
        original = workflows.read_bytes()
        self._check_fullscreen_chart(expanded, 12, "workflow-chart-fullscreen")
        self.assertEqual(workflows.read_bytes(), original)

    def test_workflow_fullscreen_chart_exports_svg_and_png_without_overwriting(self):
        workflows, expanded = self._workflow_chart_fixture()
        original = workflows.read_bytes()
        db_before = self.db.read_bytes()
        svg = self.root / "chart.svg"
        png = self.root / "chart.png"
        open_svg = tap(12.1, "chart-view-expand-svg")

        cancelled = self.replay([
            *expanded, open_svg, {"t": 12.9, "type": "file-dialog-cancel"},
        ], until=14, size="960x640")
        self.expect_rendered(cancelled, key="chart-view-expand-close")
        self.assertFalse(visible(cancelled, key="chart-export-error"))
        self.assertFalse(svg.exists())

        saved = self.replay([
            *expanded, open_svg, {"t": 12.9, "type": "file-dialog", "path": str(svg)},
            tap(14.3, "chart-view-expand-png"), {"t": 15.1, "type": "file-dialog", "path": str(png)},
        ], until=16.5, size="960x640")
        self.expect_rendered(saved, key="chart-export-saved", within="chart-view-expand")
        svg_content = svg.read_bytes()
        self.assertIn(b"<svg", svg_content)
        self.assertIn(b"fixture-ada", svg_content)
        self.assertIn(b"fixture-lin", svg_content)
        self.assertTrue(png.read_bytes().startswith(b"\x89PNG\r\n\x1a\n"))

        refused = self.replay([
            *expanded, open_svg, {"t": 12.9, "type": "file-dialog", "path": str(svg)},
        ], until=14, size="960x640")
        self.expect_rendered(refused, key="chart-export-error", within="chart-view-expand")
        self.assertEqual(svg.read_bytes(), svg_content)
        self.assertEqual(workflows.read_bytes(), original)
        self.assertEqual(self.db.read_bytes(), db_before)
