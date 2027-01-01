"""Open a real retained Workflow result in the AI sidebar chart."""
from contextlib import closing
import json
import sqlite3

from offline import fill
from scenarios import fixture, tap, visible


class WorkflowCompactChartJourney:
    def test_native_compact_workflow_plots_the_saved_report_without_rerunning_sql(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8",
        )
        name = "compact-chart-actual"
        sql = "SELECT customer_name AS customer, id * 10 AS amount FROM customers ORDER BY id"
        definition = (f"id: {name}\nname: {name}\ndescription: ''\nsteps:\n"
                      f"  - type: query\n    id: read_customer\n    sql: {sql}\n")
        (self.root / "workflows.json").write_text(json.dumps([{
            "id": name, "name": name, "description": "", "visibility": "user",
            "definitionYaml": definition, "createdAt": "2026-01-01T00:00:00Z",
            "updatedAt": "2026-01-01T00:00:00Z",
        }]), encoding="utf-8")
        history = self.root / "workflow-run-history.json"
        self.assertFalse(history.exists())
        expected = [("fixture-ada", 10), ("fixture-lin", 20)]
        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as database:
            self.assertEqual(database.execute(sql).fetchall(), expected)

        run = self.replay([
            tap(.5, "conn-open-e2e-sqlite"), tap(3, "rail-workflows"),
            tap(4.5, self._persisted_workflow_key(name)), tap(6, "workflow-execute-button"),
        ], until=9.5, theme="light")
        self.expect_rendered(run, key="workflow-step-read_customer-status", text="✓")
        recorded = history.read_bytes()
        (entry,) = json.loads(recorded)
        self.assertEqual(entry["workflowId"], name)
        self.assertTrue(entry["result"]["success"])
        (step,) = entry["result"]["steps"]
        self.assertEqual(step["sqlExecuted"], sql)

        # If opening history executes the SQL again, the chart and table would
        # now contain this replacement instead of the saved result.
        current = [expected[0], ("updated-after-save", 20)]
        with closing(sqlite3.connect(self.db)) as database, database:
            database.execute("UPDATE customers SET customer_name = ? WHERE id = 2", (current[1][0],))
            self.assertEqual(database.execute(sql).fetchall(), current)

        # Save an isolated profile through the real Settings form. The test
        # never calls the selected model and uses only a synthetic credential.
        aside = [tap(.5, "conn-open-e2e-sqlite"), tap(2.2, "home-quick-new-query"),
                 tap(2.6, "conn-toolbar-ai")]
        profile_name = "Unused offline fixture"
        placeholder = "no-network-compact-chart-fixture"
        configured = self.replay([
            *aside, tap(3.8, "ai-not-configured-settings"),
            {"t": 4.6, "type": "wheel", "key": "settings-content", "dy": -1600},
            tap(5.3, "add-ai-model-button"),
            *fill(6.3, "ai-profile-form-name", profile_name),
            *fill(7.7, "ai-profile-form-api-key", placeholder),
            *fill(9.1, "ai-profile-form-model", "fixture-model"),
            tap(10.6, "ai-profile-save"),
        ], until=11.9, size="960x640", theme="light")
        self.expect_rendered(configured, text=profile_name, within="settings-native-ai")
        profiles = self.root / "ai" / "profiles.enc"
        ciphertext = profiles.read_bytes()
        self.assertNotIn(placeholder.encode(), ciphertext)

        prefix = "workflow-execution-result-step-0"
        result = self.replay([
            *aside, tap(3.7, "ai-tab-workflows"), tap(4.8, "ai-workflow-history-tab"),
            tap(5.9, f"workflow-history-tab-item-{entry['id']}"),
            tap(6.8, f"{prefix}-row"), tap(7.6, f"{prefix}-view-chart"),
            tap(8.3, "chart-type-bar"), tap(9.1, "bar-chart-hit-0"),
        ], until=10.2, size="1440x900", theme="light", checkpoints=(8.8,))
        plotted = json.loads((self.root / "tree.0.json").read_bytes())
        self.expect_rendered(plotted, key=f"{prefix}-chart")
        self.expect_rendered(plotted, key="bar-chart-hit-0", within=f"{prefix}-chart")
        self.assertFalse(visible(plotted, key=f"{prefix}-chart-pending"))
        self.assertFalse(visible(plotted, key=f"{prefix}-table"))
        self.expect_rendered(result, key=f"{prefix}-table")
        for row, values in enumerate(expected):
            for column, value in enumerate(values):
                self.expect_rendered(result, key=f"{prefix}-table-cell-{row}-{column}",
                                     text=str(value), within=f"{prefix}-table")
        self.assertFalse(visible(result, text=current[1][0], within=f"{prefix}-table"))
        self.assertEqual(history.read_bytes(), recorded)
        self.assertEqual(profiles.read_bytes(), ciphertext)
        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as database:
            self.assertEqual(database.execute(sql).fetchall(), current)
