"""Service-free migration of workflow editor and execution journeys."""
import json
import re
import sqlite3
from datetime import datetime, timedelta, timezone

from offline import key
from scenarios import fixture, tap, type_text, visible


class WorkflowJourney:
    def test_settings_behavior_finite_workflow_retention_requires_consent(self):
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        history = self.root / "workflow-run-history.json"
        sql_history = self.root / "query-history.json"
        definitions = self.root / "workflows.json"
        now = datetime.now(timezone(timedelta(hours=5, minutes=30)))
        rows = [
            {"id": f"run-{age}", "workflowId": "retention-fixture", "workflowName": "Retention fixture",
             "variables": {}, "result": {"success": True, "finalOutput": "", "steps": [], "totalTimeMs": 6},
             "createdAt": (now - timedelta(days=age)).isoformat()}
            for age in (100, 45, 10, 1)
        ]
        fixture_bytes = json.dumps(rows, indent=2).encode()
        decoy = b" [ ] \n"
        sql_history.write_bytes(decoy)
        definitions.write_bytes(decoy)
        history.write_bytes(fixture_bytes)
        start = [tap(.5, "rail-settings"), tap(1.4, "settings-nav-behavior")]
        ask = [*start, tap(2.3, "data-cleanup-workflow-run")]
        pending = self.replay(ask, until=3.2)
        self.expect_rendered(pending, key="data-cleanup-workflow-scope")
        self.expect_rendered(pending, key="data-cleanup-workflow-confirm")
        for unavailable in ("data-cleanup-scope-query", "settings-safe-mode"):
            self.assertFalse(visible(pending, key=unavailable))
        self.assertTrue(any("UTC" in e.get("text", "") and "Query history and workflow definitions" in e.get("text", "")
                            for e in pending["elements"] if e.get("key") == "data-cleanup-workflow-confirm-message"))
        self.assertEqual(history.read_bytes(), fixture_bytes)
        for dismiss in (tap(3.55, "data-cleanup-workflow-cancel"), key(3.55, "Escape")):
            canceled = self.replay([*ask, dismiss], until=4.55)
            self.assertFalse(visible(canceled, key="data-cleanup-workflow-confirm"))
            self.assertEqual(history.read_bytes(), fixture_bytes)

        for days, kept in ((7, ["run-1"]), (30, ["run-10", "run-1"]), (90, ["run-45", "run-10", "run-1"])):
            with self.subTest(preset=days):
                history.write_bytes(fixture_bytes)
                retained = self.replay([
                    *start, tap(2.3, f"data-cleanup-preset-{days}"),
                    tap(3.05, "data-cleanup-workflow-run"),
                    tap(4.0, "data-cleanup-workflow-accept"),
                ], until=5.05)
                self.expect_rendered(retained, key="data-cleanup-workflow-success")
                self.assertEqual([e["id"] for e in json.loads(history.read_bytes())], kept)
                self.assertEqual(sql_history.read_bytes(), decoy)
                self.assertEqual(definitions.read_bytes(), decoy)

        reopened = self.replay(
            [tap(.5, "rail-workflows"), tap(2, "workflow-side-tab-history")], until=3.3)
        self.expect_rendered(reopened, key="workflow-history-list-item-run-45")
        self.assertFalse(visible(reopened, key="workflow-history-list-item-run-100"))

        # New modes use the same real adapter but cannot bypass consent,
        # broaden a malformed finite draft, or touch any other store.
        for target in ("data-cleanup-scope-workflow", "data-cleanup-custom-days", "data-cleanup-clear-all"):
            self.expect_rendered(pending, key=target)
        history.write_bytes(fixture_bytes)
        no_scope = self.replay([*start, tap(2.3, "data-cleanup-scope-workflow"),
            tap(3.05, "data-cleanup-workflow-run")], until=4.0)
        self.expect_rendered(no_scope, key="data-cleanup-workflow-error")
        self.assertFalse(visible(no_scope, key="data-cleanup-workflow-confirm"))
        self.assertEqual(history.read_bytes(), fixture_bytes)

        def custom(value):
            return [*start, tap(2.3, "data-cleanup-custom-days"), key(2.6, "a", cmd=True),
                    type_text(2.9, value), tap(3.65, "data-cleanup-workflow-run")]

        invalid = self.replay(custom("3"), until=4.5)
        self.expect_rendered(invalid, key="data-cleanup-workflow-error")
        self.assertFalse(visible(invalid, key="data-cleanup-workflow-confirm"))
        self.assertEqual(history.read_bytes(), fixture_bytes)
        changed = self.replay([*custom("12"), tap(4.45, "data-cleanup-workflow-accept")], until=5.4)
        self.expect_rendered(changed, key="data-cleanup-workflow-success")
        self.assertEqual([e["id"] for e in json.loads(history.read_bytes())], ["run-10", "run-1"])

        history.write_bytes(fixture_bytes)
        clear = [*start, tap(2.3, "data-cleanup-clear-all"), tap(3.05, "data-cleanup-workflow-run")]
        clear_dialog = self.replay(clear, until=3.8)
        self.assertTrue(any("all local workflow runs" in e.get("text", "")
                            for e in clear_dialog["elements"]
                            if e.get("key") == "data-cleanup-workflow-confirm-message"))
        self.assertEqual(history.read_bytes(), fixture_bytes)
        canceled = self.replay([*clear, key(4.0, "Escape")], until=4.9)
        self.assertFalse(visible(canceled, key="data-cleanup-workflow-confirm"))
        self.assertEqual(history.read_bytes(), fixture_bytes)
        cleared = self.replay([*clear, tap(4.0, "data-cleanup-workflow-accept")], until=4.9)
        self.expect_rendered(cleared, key="data-cleanup-workflow-success")
        self.assertEqual(json.loads(history.read_bytes()), [])
        self.assertEqual(sql_history.read_bytes(), decoy)
        self.assertEqual(definitions.read_bytes(), decoy)

    def test_settings_behavior_light_numeric_arrows_only_change_the_confirmed_draft(self):
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8")
        history = self.root / "workflow-run-history.json"
        query = self.root / "query-history.json"
        now = datetime.now(timezone.utc)
        rows = [
            {"id": f"run-{age}", "workflowId": "numeric-flow", "workflowName": "Numeric fixture",
             "variables": {}, "result": {"success": True, "finalOutput": "", "steps": [], "totalTimeMs": 1},
             "createdAt": (now - timedelta(days=age)).isoformat()}
            for age in (20, 11.5, 1)
        ]
        initial = json.dumps(rows, indent=2).encode()
        sentinel = b" [ ] \n"
        history.write_bytes(initial)
        query.write_bytes(sentinel)
        draft = [tap(.5, "rail-settings"), tap(1.4, "settings-nav-behavior"),
                 tap(2.3, "data-cleanup-custom-days"), key(2.6, "a", cmd=True),
                 type_text(2.9, "11"), key(3.35, "Up"), key(3.65, "Up"), key(3.95, "Down")]
        confirmation = [*draft, tap(4.6, "data-cleanup-workflow-run")]
        canceled = self.replay([*confirmation, key(5.4, "Escape")], until=6.1)
        self.expect_rendered(canceled, within="data-cleanup-custom-days", text="12")
        self.assertFalse(visible(canceled, key="data-cleanup-workflow-confirm"))
        self.assertEqual(history.read_bytes(), initial)
        self.assertEqual(query.read_bytes(), sentinel)

        accepted = self.replay(
            [*confirmation, tap(5.4, "data-cleanup-workflow-accept")], until=6.1)
        self.expect_rendered(accepted, key="data-cleanup-workflow-success")
        self.assertEqual([entry["id"] for entry in json.loads(history.read_bytes())],
                         ["run-11.5", "run-1"])
        self.assertEqual(query.read_bytes(), sentinel)

    def test_workflow_inline_visual_form_fills_pane_and_scrolls_above_fixed_footer(self):
        settings = self.root / "settings.json"
        registry = self.root / "workflows.json"
        self.store.write_text(json.dumps({"connections": []}), encoding="utf-8")
        store_before = self.store.read_bytes()
        workflow_id = "layout-fixture"
        workflow_name = "Layout fixture"
        # The native workflow list keys its physical row actions by name.
        workflow_row = f"workflow-{workflow_name}"
        definition = (
            f"id: {workflow_id}\nname: {workflow_name}\ndescription: \"\"\nsteps:\n" +
            "".join(f"  - type: query\n    id: step-{i}\n    sql: SELECT {i}\n"
                    for i in range(1, 13))
        )
        registry.write_text(json.dumps([{
            "id": workflow_id, "name": workflow_name, "description": "",
            "visibility": "user", "definitionYaml": definition,
            "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-01T00:00:00Z",
        }]), encoding="utf-8")
        registry_before = registry.read_bytes()

        def rect(tree, key, *, optional=False):
            nodes = [node for node in tree["elements"]
                     if node.get("key") == key and not node.get("exiting")
                     and node.get("opacity", 0) > 0]
            if optional and not nodes:
                return None
            self.assertEqual(len(nodes), 1, key)
            return nodes[0]["rect"]

        def inside(child, container):
            if child is None:
                return False
            x, y, w, h = child
            xx, yy, ww, hh = container
            return (w > 0 and h > 0 and x >= xx - 0.25 and y >= yy - 0.25
                    and x + w <= xx + ww + 0.25 and y + h <= yy + hh + 0.25)

        def geometry(tree, viewport, sidebar, middle):
            self.assertEqual(tree["viewport"], viewport)
            self.assertAlmostEqual(rect(tree, "workflow-sidebar")[2], sidebar, delta=0.25)
            pane = rect(tree, "workflow-edit-panel")
            main = rect(tree, "workflow-main")
            tabs = rect(tree, "workflow-editor-mode-tabs")
            body = rect(tree, middle)
            footer = rect(tree, "workflow-editor-action-bar")
            self.assertTrue(inside(pane, (0, 0, *viewport)), pane)
            for child in (tabs, body, footer):
                self.assertTrue(inside(child, pane), (child, pane))
            self.assertAlmostEqual(tabs[1], pane[1], delta=0.25)
            self.assertAlmostEqual(tabs[1] + tabs[3], body[1], delta=0.25)
            self.assertAlmostEqual(body[1] + body[3], footer[1], delta=0.25)
            self.assertAlmostEqual(footer[1] + footer[3], pane[1] + pane[3], delta=0.25)
            self.assertAlmostEqual(footer[1] + footer[3], main[1] + main[3], delta=0.25)
            self.assertAlmostEqual(footer[1] + footer[3], viewport[1], delta=0.25)
            for key in ("workflow-editor-cancel", "workflow-yaml-save"):
                self.assertTrue(inside(rect(tree, key), footer), key)
            return tabs, body, footer

        landing = [tap(.5, "rail-workflows")]
        create = [*landing, tap(1.8, "workflow-create")]
        edit_long = [*landing, tap(1.8, f"{workflow_row}-edit")]
        scroll_long = [*edit_long, {"t": 3.0, "type": "wheel",
                                  "key": "workflow-edit-visual", "dy": -10000}]
        tail = "workflow-form-step-11-id"
        for width, height, sidebar in [(1440, 900, 256), (960, 640, 320)]:
            with self.subTest(width=width, height=height, sidebar=sidebar):
                size = f"{width}x{height}"
                viewport = [width, height]
                settings.write_text(json.dumps({"ui": {"language": "en", "layout": {
                    "workflow-sidebar-width": sidebar,
                }}}), encoding="utf-8")
                settings_before = settings.read_bytes()

                initial = self.replay(create, until=2.8, size=size)
                self.expect_rendered(initial, key=workflow_row)
                self.expect_rendered(initial, key=f"{workflow_row}-edit",
                                     within=workflow_row)
                self.expect_rendered(initial, key="workflow-tab-edit-1", within="workflow-workspace")
                _, _, create_footer = geometry(initial, viewport, sidebar, "workflow-edit-visual")
                yaml = self.replay([*create, tap(3.0, "workflow-mode-yaml")], until=4.2, size=size)
                self.expect_rendered(yaml, key="workflow-yaml-editor")
                self.assertFalse(visible(yaml, key="workflow-edit-visual"))
                _, _, yaml_footer = geometry(yaml, viewport, sidebar, "workflow-edit-yaml")
                self.assertEqual(create_footer, yaml_footer)

                long = self.replay(edit_long, until=2.8, size=size)
                top_geometry = geometry(long, viewport, sidebar, "workflow-edit-visual")
                self.assertFalse(inside(rect(long, tail, optional=True), top_geometry[1]))
                bottom = self.replay(scroll_long, until=4.2, size=size)
                bottom_geometry = geometry(bottom, viewport, sidebar, "workflow-edit-visual")
                self.assertEqual(top_geometry, bottom_geometry, "scroll must not move the footer")
                self.assertTrue(inside(rect(bottom, tail), bottom_geometry[1]),
                                "the wheel must reveal the real last editable step")

                # The page owns this anchored overlay, not the clipped form.
                # Open it on the real last editable row after the wheel.
                select = "workflow-form-step-11-type"
                trigger = f"{select}-trigger"
                popup = f"{select}-content"
                open_select = [*scroll_long, tap(4.35, trigger)]
                opened = self.replay(open_select, until=5.5, size=size)
                trigger_rect = rect(opened, trigger)
                popup_rect = rect(opened, popup)
                self.assertTrue(inside(trigger_rect, bottom_geometry[1]), trigger_rect)
                self.assertTrue(inside(popup_rect, (0, 0, *viewport)), popup_rect)
                self.assertFalse(visible(opened, key=popup, within="workflow-edit-visual"))
                self.expect_rendered(opened, key="listbox", within=popup)
                self.expect_rendered(opened, text="Command", within=popup)
                self.expect_rendered(opened, text="Query (legacy)", within=trigger)
                # The Select uses BottomEnd placement, including when vertically flipped.
                self.assertAlmostEqual(popup_rect[0] + popup_rect[2],
                                       trigger_rect[0] + trigger_rect[2], delta=1.0)
                vertical_gaps = (popup_rect[1] - (trigger_rect[1] + trigger_rect[3]),
                                 trigger_rect[1] - (popup_rect[1] + popup_rect[3]))
                self.assertTrue(any(abs(gap - 2.0) <= 1.0 for gap in vertical_gaps),
                                (trigger_rect, popup_rect))

                close_select = [*open_select, key(5.65, "Escape")]
                dismissed = self.replay(close_select, until=6.8, size=size)
                self.assertFalse(visible(dismissed, key=popup))
                self.expect_rendered(dismissed, text="Query (legacy)", within=trigger)
                self.assertEqual(geometry(dismissed, viewport, sidebar, "workflow-edit-visual"),
                                 bottom_geometry)

                canceled = self.replay([*close_select, tap(6.95, "workflow-editor-cancel")],
                                       until=8.1, size=size)
                self.expect_rendered(canceled, key="workflow-empty-hint")
                self.expect_rendered(canceled, key=workflow_row)
                self.assertFalse(visible(canceled, key="workflow-edit-panel"))
                self.assertAlmostEqual(rect(canceled, "workflow-sidebar")[2], sidebar, delta=0.25)
                self.assertEqual(registry.read_bytes(), registry_before)
                self.assertEqual(self.store.read_bytes(), store_before)
                self.assertEqual(settings.read_bytes(), settings_before)

    def test_workflow_yaml_validation_save_and_execute_after_relaunch(self):
        fixture(self.store, self.db)
        name = "e2e-workflow"
        sql = "UPDATE customers SET customer_name='workflow-wrote' WHERE id=1"
        start = [tap(.5, "rail-workflows"), tap(1.8, "workflow-create"),
                 tap(3, "workflow-mode-yaml")]
        invalid = self.replay([*start, tap(4, "workflow-yaml-save")], until=5.2)
        self.expect_rendered(invalid, key="workflow-feedback")
        self.expect_rendered(invalid, key="workflow-yaml-editor")
        self.assertFalse((self.root / "workflows.json").exists())

        document = f"name: {name}\nsteps:\n  - {sql}\n"
        saved = self.replay([
            *start, tap(3.8, "yaml-editor-scroll"), key(4.1, "a", cmd=True),
            type_text(4.4, document), tap(7.8, "workflow-yaml-save"),
        ], until=9.1)
        self.expect_rendered(saved, key=f"workflow-{name}")
        self.assertFalse(visible(saved, key="workflow-yaml-editor"))
        stored = json.loads((self.root / "workflows.json").read_text())
        self.assertIn(sql, json.dumps(stored))
        with sqlite3.connect(self.db) as database:
            self.assertEqual(database.execute(
                "SELECT customer_name FROM customers WHERE id=1").fetchone(), ("fixture-ada",))

        ran = self.replay([
            tap(.5, "conn-open-e2e-sqlite"), tap(3, "rail-workflows"),
            tap(4.5, f"workflow-{name}"), tap(6, "workflow-execute-button"),
        ], until=9)
        self.expect_rendered(ran, key="workflow-run-status")
        self.assertTrue(any(node.get("text", "").startswith("✓")
                            for node in ran["elements"] if node.get("key") == "workflow-run-status"))
        with sqlite3.connect(self.db) as database:
            values = database.execute("SELECT customer_name FROM customers ORDER BY id").fetchall()
            self.assertEqual(values, [("workflow-wrote",), ("fixture-lin",)])

    def test_workflow_step_failure_stops_later_sql_and_retains_prior_commits(self):
        fixture(self.store, self.db)
        name = "e2e-failed-workflow"
        document = """name: e2e-failed-workflow
steps:
  - UPDATE customers SET customer_name='first-step-committed' WHERE id=1
  - SELECT * FROM fixture_missing_table
  - UPDATE customers SET customer_name='third-step-must-not-run' WHERE id=2
"""
        saved = self.replay([
            tap(.5, "rail-workflows"), tap(1.8, "workflow-create"),
            tap(3, "workflow-mode-yaml"), tap(3.8, "yaml-editor-scroll"),
            key(4.1, "a", cmd=True), type_text(4.4, document),
            tap(12.0, "workflow-yaml-save"),
        ], until=13.4)
        self.expect_rendered(saved, key=f"workflow-{name}")
        with sqlite3.connect(self.db) as database:
            before = database.execute("SELECT * FROM customers ORDER BY id").fetchall()
        self.assertEqual(before, [(1, "fixture-ada"), (2, "fixture-lin")])

        result = self.replay([
            tap(.5, "conn-open-e2e-sqlite"), tap(3, "rail-workflows"),
            tap(4.5, f"workflow-{name}"), tap(6, "workflow-execute-button"),
        ], until=9.7)
        self.assertTrue(any(node.get("text", "").startswith("✗")
                            for node in result["elements"] if node.get("key") == "workflow-run-status"))
        # SW-06: the shared engine's failed step and concrete SQLite error.
        self.expect_rendered(result, key="workflow-step-detail-id", text="s2")
        self.expect_rendered(result, key="workflow-step-s2-status", text="✗")
        self.expect_rendered(result, key="workflow-step-error-text",
                             within="workflow-step-error")
        error = next(node.get("text", "") for node in result["elements"]
                     if node.get("key") == "workflow-step-error-text")
        self.assertIn("fixture_missing_table", error)
        self.assertFalse(visible(result, key="workflow-step-s3-status", text="✓"))
        with sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True) as database:
            after = database.execute("SELECT * FROM customers ORDER BY id").fetchall()
        self.assertEqual(after, [(1, "first-step-committed"), (2, "fixture-lin")])


    def test_legacy_workflow_passes_live_query_fields_to_next_step(self):
        """Migrate the live rows[0].field reference from SW-04b and SW-04c."""
        fixture(self.store, self.db)
        name = "e2e-workflow-step-values"
        upstream = "SELECT customer_name AS label, score + 7 AS points FROM customers WHERE id=1"
        label = "{{steps.s1.rows[0].label}}"
        points = "{{steps.s1.rows[0].points}}"
        downstream = (f"UPDATE customers SET customer_name='{label}', score={points} "
                      f"WHERE id=2 AND typeof({points})='integer'")
        document = f"name: {name}\nsteps:\n  - {upstream}\n  - {downstream}\n"
        with sqlite3.connect(self.db) as database:
            database.executescript(
                "ALTER TABLE customers ADD COLUMN score INTEGER NOT NULL DEFAULT 0;"
                "UPDATE customers SET score=11 WHERE id=1;"
                "INSERT INTO customers VALUES (3, 'fixture-decoy', 99);")

        saved = self.replay([
            tap(.5, "rail-workflows"), tap(1.8, "workflow-create"),
            tap(3, "workflow-mode-yaml"), tap(3.8, "yaml-editor-scroll"),
            key(4.1, "a", cmd=True), type_text(4.4, document),
            tap(4.4 + len(document) * .027 + 2, "workflow-yaml-save"),
        ], until=4.4 + len(document) * .027 + 3.6)
        self.expect_rendered(saved, key=f"workflow-{name}")
        self.assertFalse(visible(saved, key="workflow-yaml-editor"))
        stored = json.loads((self.root / "workflows.json").read_text(encoding="utf-8"))
        self.assertEqual(len(stored), 1)
        self.assertEqual(stored[0]["name"], name)
        definition = stored[0]["definitionYaml"]
        self.assertEqual(re.findall(r"^[ \t]*id: (s[0-9]+)[ \t]*$", definition, re.MULTILINE),
                         ["s1", "s2"])
        self.assertIn(label, definition)
        self.assertIn(points, definition)

        # Change the source after saving to prove execution uses live rows,
        # not values captured by the editor or a fixture precomputed at save.
        rows_sql = "SELECT id, customer_name, score, typeof(score) FROM customers ORDER BY id"
        with sqlite3.connect(self.db) as database:
            self.assertEqual(database.execute(rows_sql).fetchall(),
                             [(1, "fixture-ada", 11, "integer"),
                              (2, "fixture-lin", 0, "integer"),
                              (3, "fixture-decoy", 99, "integer")])
            database.execute("UPDATE customers SET customer_name=?, score=? WHERE id=1",
                             ("夜班 O'Neil", 35))
            expected = database.execute(upstream).fetchone()
        self.assertEqual(expected, ("夜班 O'Neil", 42))

        ran = self.replay([
            tap(.5, "conn-open-e2e-sqlite"), tap(3, "rail-workflows"),
            tap(4.5, f"workflow-{name}"), tap(6, "workflow-execute-button"),
        ], until=10.4)
        self.expect_rendered(ran, key="workflow-run-status")
        self.assertTrue(any(node.get("text", "").startswith("✓")
                            for node in ran["elements"] if node.get("key") == "workflow-run-status"))
        with sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True) as database:
            self.assertEqual(database.execute(rows_sql).fetchall(),
                             [(1, "夜班 O'Neil", 35, "integer"),
                              (2, expected[0], expected[1], "integer"),
                              (3, "fixture-decoy", 99, "integer")])


    def test_workflow_visual_query_edit_saves_reopens_and_runs_the_edited_sql(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8"
        )
        name = "e2e-workflow-visual-query-edit"
        old_sql = "SELECT customer_name AS visual_edit FROM customers WHERE id=1"
        new_sql = old_sql[:-1] + "2"
        document = f"name: {name}\nsteps:\n  - {old_sql}\n"
        store = self.root / "workflows.json"
        seed_at = 4.4 + .027 * len(document) + 1.2
        seeded = self.replay([
            tap(.5, "rail-workflows"), tap(1.8, "workflow-create"),
            tap(3, "workflow-mode-yaml"), tap(3.8, "yaml-editor-scroll"),
            key(4.1, "a", cmd=True), type_text(4.4, document),
            tap(seed_at, "workflow-yaml-save"),
        ], until=seed_at + 1.5)
        self.expect_rendered(seeded, key=f"workflow-{name}")
        self.assertIn(old_sql, store.read_text(encoding="utf-8"))

        edit = [tap(.5, "rail-workflows"), tap(1.8, f"workflow-{name}-edit")]
        editor = "workflow-form-step-0-sql-input"
        # The empty seed and stored value use the same addressable edit control.
        initial = self.replay(edit, until=3.2)
        self.expect_rendered(initial, key="input", within=editor, text=old_sql)
        before_edit = store.read_bytes()
        wheel = {"t": 3.3, "type": "wheel", "key": "workflow-edit-visual", "dy": -480}
        typing = [
            *edit, wheel, tap(4.2, f"{editor}/input"), key(4.4, "a", cmd=True),
            type_text(4.55, new_sql),
        ]
        typed = self.replay(typing, until=7.25)
        self.expect_rendered(typed, key="input", within=editor, text=new_sql)
        landed = [node for node in typed["elements"]
                  if node.get("path", "").endswith(f"/{editor}/input") and not node.get("exiting")]
        self.assertEqual(len(landed), 1)
        self.assertTrue(landed[0].get("focused"), "actual edit field owns focus before Save")
        self.assertEqual(store.read_bytes(), before_edit)
        saved = self.replay([*typing, tap(7.5, "workflow-yaml-save")], until=8.8)
        self.expect_rendered(saved, key=f"workflow-{name}")
        self.assertFalse(visible(saved, key=editor))
        rows = [row for row in json.loads(store.read_text(encoding="utf-8")) if row["name"] == name]
        self.assertEqual(len(rows), 1)
        self.assertIn(new_sql, rows[0]["definitionYaml"])
        self.assertNotIn(old_sql, rows[0]["definitionYaml"])

        reopened = self.replay(edit, until=3.2)
        self.expect_rendered(reopened, key="input", within=editor, text=new_sql)
        run = self.replay([
            tap(.5, "conn-open-e2e-sqlite"), tap(3, "rail-workflows"),
            tap(4.5, f"workflow-{name}"), tap(6, "workflow-execute-button"),
        ], until=9.5)
        self.expect_rendered(run, key="workflow-step-sql-text", text=new_sql)
        self.expect_rendered(run, key="workflow-step-table-cell-0-0", text="fixture-lin")
        self.assertFalse(visible(run, key="workflow-step-table-cell-0-0", text="fixture-ada"))

    def test_workflow_edit_tabs_keep_own_drafts_and_modes_until_save(self):
        """Switch two saved editor tabs; write only the intended definition."""
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8"
        )
        alpha, beta = "e2e-workflow-edit-alpha", "e2e-workflow-edit-beta"
        first_sql = "SELECT customer_name AS alpha FROM customers WHERE id=1"
        edited_sql = first_sql[:-1] + "2"
        second_sql = "SELECT customer_name AS beta FROM customers WHERE id=1"
        store = self.root / "workflows.json"
        records = [{
            "id": name, "name": name, "description": "", "visibility": "user",
            "definitionYaml": (f'id: {name}\nname: {name}\ndescription: ""\nsteps:\n'
                               f'  - type: query\n    id: read_customer\n    sql: {sql}\n'),
            "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-01T00:00:00Z",
        } for name, sql in ((alpha, first_sql), (beta, second_sql))]
        store.write_text(json.dumps(records), encoding="utf-8")
        original = store.read_bytes()
        editor = "workflow-form-step-0-sql-input"
        typing = [
            tap(.5, "rail-workflows"), tap(1.8, f"workflow-{alpha}-edit"),
            {"t": 3.3, "type": "wheel", "key": "workflow-edit-visual", "dy": -480},
            tap(4.2, f"{editor}/input"), key(4.4, "a", cmd=True), type_text(4.55, edited_sql),
        ]
        opened_beta = [*typing, tap(7.5, f"workflow-{beta}-edit")]
        second = self.replay(opened_beta, until=8.8)
        self.expect_rendered(second, key="input", within=editor, text=second_sql)
        self.expect_rendered(second, key="workflow-tab-edit-1-label", text=alpha)
        self.expect_rendered(second, key="workflow-tab-edit-2-label", text=beta)
        self.assertEqual(store.read_bytes(), original)

        back = [*opened_beta, tap(9.0, "workflow-mode-yaml"), tap(10.2, "workflow-tab-edit-1")]
        first = self.replay(back, until=11.4)
        self.expect_rendered(first, key="input", within=editor, text=edited_sql)
        self.assertFalse(visible(first, key="workflow-yaml-editor"))
        self.assertEqual(store.read_bytes(), original)
        revisit = [*back, tap(11.6, "workflow-tab-edit-2")]
        second_yaml = self.replay(revisit, until=12.5)
        self.expect_rendered(second_yaml, key="workflow-yaml-editor")
        self.assertFalse(visible(second_yaml, key=editor))

        canceled = [*revisit, tap(12.8, "workflow-editor-cancel")]
        restored = self.replay(canceled, until=13.7)
        self.expect_rendered(restored, key="input", within=editor, text=edited_sql)
        self.assertFalse(visible(restored, key="workflow-tab-edit-2"))
        self.assertEqual(store.read_bytes(), original)
        saved = self.replay([*canceled, tap(14, "workflow-yaml-save")], until=15.2)
        self.assertFalse(visible(saved, key="workflow-tab-edit-1"))
        final = {record["name"]: record for record in json.loads(store.read_bytes())}
        self.assertEqual(set(final), {alpha, beta})
        self.assertEqual(final[beta], records[1])
        self.assertIn(edited_sql, final[alpha]["definitionYaml"])
        self.assertNotIn(first_sql, final[alpha]["definitionYaml"])

    def test_legacy_workflow_confirmed_delete_preserves_unrelated_definition(self):
        """The save/list/delete slice of SW-01 through the real native host."""
        target = "e2e-workflow-delete-target"
        decoy = "e2e-workflow-delete-keep"
        store = self.root / "workflows.json"

        def create(name, marker):
            document = f"name: {name}\nsteps:\n  - SELECT {marker} AS saved_marker\n"
            return self.replay([
                tap(.5, "rail-workflows"), tap(1.8, "workflow-create"),
                tap(3, "workflow-mode-yaml"), tap(3.8, "yaml-editor-scroll"),
                key(4.1, "a", cmd=True), type_text(4.4, document),
                tap(7.8, "workflow-yaml-save"),
            ], until=9.1)

        self.expect_rendered(create(target, 32), key=f"workflow-{target}")
        with_both = create(decoy, 81)
        self.expect_rendered(with_both, key=f"workflow-{target}")
        self.expect_rendered(with_both, key=f"workflow-{decoy}")
        records = {row["name"]: row for row in json.loads(store.read_text(encoding="utf-8"))}
        self.assertEqual(set(records), {target, decoy})
        self.assertIn("SELECT 32 AS saved_marker", records[target]["definitionYaml"])
        self.assertIn("SELECT 81 AS saved_marker", records[decoy]["definitionYaml"])
        original = store.read_bytes()

        ask = [tap(.5, "rail-workflows"), tap(2.3, f"workflow-{target}-delete")]
        confirm_panel = self.replay(ask, until=3.8)
        self.expect_rendered(confirm_panel, key="workflow-confirm-dialog")
        self.expect_rendered(confirm_panel, key="workflow-confirm-dialog-confirm")
        self.assertEqual(store.read_bytes(), original)

        canceled = self.replay([*ask, tap(4, "workflow-confirm-dialog-cancel")], until=5.3)
        self.assertFalse(visible(canceled, key="workflow-confirm-dialog"))
        self.expect_rendered(canceled, key=f"workflow-{target}")
        self.assertEqual(store.read_bytes(), original)

        deleted = self.replay([*ask, tap(4, "workflow-confirm-dialog-confirm")], until=5.8)
        self.assertFalse(visible(deleted, key=f"workflow-{target}"))
        self.assertFalse(visible(deleted, key="workflow-operation-error"))
        self.expect_rendered(deleted, key=f"workflow-{decoy}")
        self.assertEqual(json.loads(store.read_text(encoding="utf-8")), [records[decoy]])

        reopened = self.replay([tap(.5, "rail-workflows")], until=2.5)
        self.assertFalse(visible(reopened, key=f"workflow-{target}"))
        self.expect_rendered(reopened, key=f"workflow-{decoy}")
        self.assertEqual(json.loads(store.read_text(encoding="utf-8")), [records[decoy]])


    def test_workflow_context_menu_uses_saved_id_and_existing_confirmation(self):
        workflows = self.root / "workflows.json"

        def record(stable_id, title):
            return {
                "id": stable_id, "name": title, "description": "", "visibility": "user",
                "definitionYaml": f"id: {stable_id}\nname: {title}\ndescription: Menu fixture\n"
                                  "steps:\n  - type: query\n    id: preview\n    sql: SELECT 1\n",
                "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-01T00:00:00Z",
            }

        target = record("real-stable-id", "display-target")
        decoy = record("display-target", "Distinct title")
        workflows.write_text(json.dumps([target, decoy]), encoding="utf-8")
        before = workflows.read_bytes()
        enter = [tap(.5, "rail-workflows")]
        context = dict(tap(1.7, "workflow-display-target"), button="secondary")
        menu = [*enter, context]
        shown = self.replay(menu, until=2.7)
        self.expect_rendered(shown, key="workflow-context-display-target-menu")
        self.assertFalse(visible(shown, key="workflow-confirm-dialog"))
        self.assertEqual(workflows.read_bytes(), before)

        dismissed = self.replay([*menu, key(2.8, "Escape")], until=3.8)
        self.assertFalse(visible(dismissed, key="workflow-context-display-target-menu"))
        self.assertEqual(workflows.read_bytes(), before)

        opened = self.replay([*menu, tap(2.8, "workflow-context-display-target-item0")], until=3.8)
        self.expect_rendered(opened, key="workflow-tab-wf-1")
        self.assertEqual(workflows.read_bytes(), before)
        self.assertFalse((self.root / "workflow-run-history.json").exists())

        ask = [*menu, tap(2.8, "workflow-context-display-target-item1")]
        asked = self.replay(ask, until=3.8)
        self.expect_rendered(asked, key="workflow-confirm-dialog-confirm")
        self.assertEqual(workflows.read_bytes(), before)
        canceled = self.replay([*ask, key(3.9, "Escape")], until=4.9)
        self.assertFalse(visible(canceled, key="workflow-confirm-dialog-confirm"))
        self.assertEqual(workflows.read_bytes(), before)

        deleted = self.replay([*ask, tap(3.9, "workflow-confirm-dialog-confirm")], until=5.0)
        self.assertFalse(visible(deleted, key="workflow-display-target"))
        self.assertEqual([row["id"] for row in json.loads(workflows.read_bytes())], [decoy["id"]])
        self.assertFalse((self.root / "workflow-run-history.json").exists())

        workflows.write_text(json.dumps([target, decoy, record("another-id", target["name"])]),
                             encoding="utf-8")
        duplicate_before = workflows.read_bytes()
        ambiguous = self.replay(menu, until=3.0)
        self.assertFalse(visible(ambiguous, key="workflow-context-display-target-menu"))
        self.assertEqual(workflows.read_bytes(), duplicate_before)

    def test_workflow_inline_delete_uses_saved_id_and_rejects_an_ambiguous_title(self):
        workflows = self.root / "workflows.json"

        def record(stable_id, title):
            return {
                "id": stable_id, "name": title, "description": "", "visibility": "user",
                "definitionYaml": f"id: {stable_id}\nname: {title}\ndescription: Inline fixture\n"
                                  "steps:\n  - type: query\n    id: preview\n    sql: SELECT 1\n",
                "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-01T00:00:00Z",
            }

        target = record("real-stable-id", "display-target")
        decoy = record("display-target", "Unrelated workflow")
        workflows.write_text(json.dumps([target, decoy]), encoding="utf-8")
        before = workflows.read_bytes()
        ask = [tap(.5, "rail-workflows"), tap(2.3, "workflow-display-target-delete")]
        canceled = self.replay([*ask, tap(4, "workflow-confirm-dialog-cancel")], until=5.3)
        self.assertFalse(visible(canceled, key="workflow-confirm-dialog"))
        self.expect_rendered(canceled, key="workflow-display-target")
        self.assertEqual(workflows.read_bytes(), before)

        deleted = self.replay([*ask, tap(4, "workflow-confirm-dialog-confirm")], until=5.8)
        self.assertFalse(visible(deleted, key="workflow-display-target"))
        self.assertEqual(json.loads(workflows.read_bytes()), [decoy])
        self.assertFalse((self.root / "workflow-run-history.json").exists())

        workflows.write_text(json.dumps([target, decoy, record("another-id", target["name"])]),
                             encoding="utf-8")
        duplicate_before = workflows.read_bytes()
        ambiguous = self.replay(ask, until=3.8)
        self.assertFalse(visible(ambiguous, key="workflow-confirm-dialog"))
        self.expect_rendered(ambiguous, key="workflow-operation-error")
        self.assertEqual(workflows.read_bytes(), duplicate_before)

    def test_add_saved_workflow_to_real_nondefault_and_new_dashboard(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        boards = self.root / "dashboards.json"
        workflows = self.root / "workflows.json"
        history = self.root / "workflow-run-history.json"
        name = "Typed_Workflow_E2E"

        self.replay([tap(.5, "rail-dashboards"), tap(1.8, "dashboard-create-first")], until=3.0)
        actual = json.loads(boards.read_bytes())
        (default,) = actual["dashboards"]
        # Exact store shape from real creation; duplicate title tests identity.
        actual["dashboards"].append(dict(default, id="ops"))
        boards.write_text(json.dumps(actual), encoding="utf-8")
        before = boards.read_bytes()
        sql = ("SELECT customer_name AS person, -id AS loss, id + 0.25 AS fraction, "
               "NULL AS optional FROM customers ORDER BY id")
        document = f"name: {name}\nsteps:\n  - SELECT 1 AS prior\n  - {sql}\n"
        save_at = 4.4 + .027 * len(document) + 2
        saved = self.replay([
            tap(.5, "rail-workflows"), tap(1.8, "workflow-create"),
            tap(3, "workflow-mode-yaml"), tap(3.8, "yaml-editor-scroll"),
            key(4.1, "a", cmd=True), type_text(4.4, document),
            tap(save_at, "workflow-yaml-save"),
        ], until=save_at + 1.6)
        self.expect_rendered(saved, key=f"workflow-{name}")
        (original,) = json.loads(workflows.read_bytes())
        self.assertEqual(original["name"], name)
        self.assertNotEqual(original["id"], name, "real native save must distinguish ID and display name")
        # A valid stable ID matching the other workflow's displayed row key
        # must not redirect execution, report provenance, or Dashboard binding.
        decoy = dict(original, id=name, name="Different visible workflow",
                     definitionYaml=f"id: {name}\nname: Different visible workflow\ndescription: Decoy\n"
                                    "steps:\n  - type: query\n    id: decoy\n    sql: SELECT 777 AS wrong\n")
        workflows.write_text(json.dumps([original, decoy]), encoding="utf-8")
        persisted = workflows.read_bytes()
        self.assertFalse(history.exists())

        mount = [
            tap(.5, "conn-open-e2e-sqlite"), tap(3, "rail-workflows"),
            tap(4.5, f"workflow-{name}"), tap(6, "workflow-execute-button"),
            tap(9.1, "workflow-add-to-dashboard"),
        ]
        canceled = self.replay([*mount, tap(10.7, "workflow-add-dashboard-dialog-cancel")], until=11.7)
        self.assertFalse(visible(canceled, key="workflow-add-dashboard-dialog"))
        self.assertFalse(visible(canceled, key="dashboards-page"))
        self.assertEqual(boards.read_bytes(), before)
        self.assertEqual(len(json.loads(history.read_bytes())), 1)

        attached = self.replay([
            *mount, tap(10.5, "dashboard-target-select-trigger"), tap(11.4, "option1"),
            tap(12.3, "add-to-dashboard-confirm"),
        ], until=14.0)
        self.expect_rendered(attached, key="dashboard-exact-board-ops")
        self.expect_rendered(attached, key="dashboard-exact-output-captured")
        for ordinal, value in enumerate(("fixture-ada", "-1", "1.25", "NULL")):
            self.expect_rendered(attached, key=f"dashboard-exact-cell-0-{ordinal}", text=value)
        attached_data = json.loads(boards.read_bytes())
        (widget,) = attached_data["widgets"]
        (capture,) = attached_data["workflow_captures"]
        self.assertEqual(set(capture), {"boardId", "widgetId", "workflowId", "runId"})
        self.assertEqual((capture["boardId"], capture["widgetId"], capture["workflowId"]),
                         ("ops", widget["id"], original["id"]))
        self.assertEqual(capture["runId"], json.loads(history.read_bytes())[-1]["id"])
        self.assertEqual((widget["dashboardId"], widget["workflowId"]), ("ops", original["id"]))
        self.assertEqual((widget["viewMode"], widget["refreshMode"]), ("table", "manual"))
        self.assertEqual(workflows.read_bytes(), persisted)
        recorded = json.loads(history.read_bytes())
        self.assertEqual(len(recorded), 2, "attach must not run workflow")
        self.assertEqual({item["workflowId"] for item in recorded}, {original["id"]})
        self.assertFalse(visible(attached, text="777"))

        after_attach, after_runs = boards.read_bytes(), history.read_bytes()
        restored = self.replay([tap(.55, "rail-dashboards"), tap(2.0, "dashboard-exact-board-ops")], until=3.4)
        self.expect_rendered(restored, key=f"dashboard-exact-widget-{widget['id']}")
        self.expect_rendered(restored, key="dashboard-exact-output-captured")
        for ordinal, value in enumerate(("fixture-ada", "-1", "1.25", "NULL")):
            self.expect_rendered(restored, key=f"dashboard-exact-cell-0-{ordinal}", text=value)
        self.assertEqual(boards.read_bytes(), after_attach)
        self.assertEqual(history.read_bytes(), after_runs)

        created = self.replay([
            *mount, tap(10.5, "dashboard-target-new"), tap(12.0, "add-to-dashboard-confirm"),
        ], until=14.0)
        doc = json.loads(boards.read_bytes())
        self.assertEqual(len(doc["dashboards"]), 3)
        (new_id,) = [board["id"] for board in doc["dashboards"] if board["id"] not in ("default", "ops")]
        self.expect_rendered(created, key=f"dashboard-exact-board-{new_id}")
        self.expect_rendered(created, key="dashboard-exact-output-captured")
        self.assertEqual({item["dashboardId"] for item in doc["widgets"]}, {"ops", new_id})
        self.assertEqual({item["workflowId"] for item in doc["widgets"]}, {original["id"]})
        self.assertEqual(workflows.read_bytes(), persisted)
        self.assertEqual(len(json.loads(history.read_bytes())), 3)

        history_rows = json.loads(history.read_bytes())
        # The newer, same-Workflow record must never supply a stale widget
        # when its referenced original run no longer exists.
        retained = [run for run in history_rows if run["id"] != capture["runId"]]
        history.write_text(json.dumps(retained), encoding="utf-8")
        final_boards, final_history = boards.read_bytes(), history.read_bytes()
        retired = self.replay([tap(.55, "rail-dashboards"), tap(2.0, "dashboard-exact-board-ops")], until=3.4)
        self.expect_rendered(retired, key="dashboard-exact-output-no-longer-retained")
        self.assertFalse(visible(retired, key="dashboard-exact-workflow-table"))
        self.assertEqual(history.read_bytes(), final_history)
        self.assertEqual(boards.read_bytes(), final_boards)

    def test_legacy_workflow_window_switches_live_steps_and_closes_run_tab(self):
        """Migrate the original workflow run-tab and step-navigation journey."""
        fixture(self.store, self.db)
        name = "e2e-workflow-run-tabs"
        first = "SELECT customer_name AS person, id AS customer_id FROM customers ORDER BY id"
        second = "SELECT id AS chosen FROM customers WHERE id=2"
        document = f"name: {name}\nsteps:\n  - {first}\n  - {second}\n"
        save_at = 4.4 + .027 * len(document) + 2
        saved = self.replay([
            tap(.5, "rail-workflows"), tap(1.8, "workflow-create"),
            tap(3, "workflow-mode-yaml"), tap(3.8, "yaml-editor-scroll"),
            key(4.1, "a", cmd=True), type_text(4.4, document),
            tap(save_at, "workflow-yaml-save"),
        ], until=save_at + 1.6)
        self.expect_rendered(saved, key=f"workflow-{name}")
        fixture_uri = f"{self.db.as_uri()}?mode=ro"
        with sqlite3.connect(fixture_uri, uri=True) as db:
            self.assertEqual(db.execute(first).fetchall(), [("fixture-ada", 1), ("fixture-lin", 2)])
            self.assertEqual(db.execute(second).fetchall(), [(2,)])

        opened = [
            tap(.5, "conn-open-e2e-sqlite"), tap(3, "rail-workflows"),
            tap(4.5, f"workflow-{name}"), tap(6, "workflow-execute-button"),
        ]
        result = self.replay(opened, until=9)
        self.expect_rendered(result, key="workflow-tab-wf-1")
        self.expect_rendered(result, key="workflow-tab-wf-1-close")
        self.expect_rendered(result, key="workflow-steps")
        # The successful-run actions are compact neighbors, not a full-width
        # Execute followed by a second action band. Both are real controls.
        band = self._settled_rect(result, "workflow-run-actions")
        execute = self._settled_rect(result, "workflow-execute-button")
        dashboard = self._settled_rect(result, "workflow-add-to-dashboard")
        panel_tabs = self._settled_rect(result, "workflow-panel-tabs")
        variables = self._settled_rect(result, "workflow-variables")
        self.assertAlmostEqual(panel_tabs[3], 33, delta=1)
        self.assertAlmostEqual(panel_tabs[1] + panel_tabs[3], variables[1], delta=1)
        self.assertAlmostEqual(execute[1] - variables[1], 12, delta=1)
        status = self._settled_rect(result, "workflow-run-status-row")
        order = self._settled_rect(result, "workflow-step-order-toggle")
        steps_band = self._settled_rect(result, "workflow-steps")
        self.assertAlmostEqual(status[3], 30, delta=1)
        self.assertAlmostEqual(order[3], 20.5, delta=1)
        self.assertAlmostEqual(status[1], variables[1] + variables[3], delta=1)
        self.assertAlmostEqual(steps_band[1], status[1] + status[3], delta=1)
        self.assertAlmostEqual(execute[0], band[0], delta=1)
        self.assertAlmostEqual(execute[1], dashboard[1], delta=1)
        self.assertAlmostEqual(execute[3], 32, delta=1)
        self.assertAlmostEqual(dashboard[3], 32, delta=1)
        self.assertAlmostEqual(dashboard[0] - execute[0] - execute[2], 8, delta=1)
        self.assertLess(execute[2], band[2] / 2)
        # Default descending order means the first displayed step (s2) is
        # already selected; the Run control is above the step navigation.
        self.expect_rendered(result, key="workflow-step-detail-id", text="s2")
        positions = {node["key"]: node["rect"] for node in result["elements"]
             if node.get("key") in {"workflow-step-s1", "workflow-step-s2",
                                    "workflow-execute-button"}}
        self.assertLess(positions["workflow-execute-button"][1], positions["workflow-step-s2"][1])
        self.assertLess(positions["workflow-step-s2"][0], positions["workflow-step-s1"][0])
        for step in ("s1", "s2"):
            self.expect_rendered(result, key=f"workflow-step-{step}")
            self.expect_rendered(result, key=f"workflow-step-{step}-status", text="✓")
        self.assertFalse(visible(result, key="workflow-empty-hint"))

        from_second = self.replay([*opened, tap(8.7, "workflow-step-s2")], until=10.0)
        self.expect_rendered(from_second, key="workflow-step-detail-id", text="s2")
        self.expect_rendered(from_second, key="workflow-step-sql-text", text=second)
        self.expect_rendered(from_second, key="workflow-step-table-index-header", text="#")
        self.expect_rendered(from_second, key="workflow-step-table-row-index-0", text="1")
        head = self._settled_rect(from_second, "workflow-step-table-head")
        first_row = self._settled_rect(from_second, "workflow-step-table-row-0")
        chosen = self._settled_rect(from_second, "workflow-step-table-col-0")
        self.assertAlmostEqual(head[3], 40, delta=1)
        self.assertAlmostEqual(first_row[3], 32, delta=1)
        self.assertAlmostEqual(first_row[1], head[1] + head[3], delta=1)
        chosen_value = self._settled_rect(from_second, "workflow-step-table-cell-0-0")
        self.assertAlmostEqual(chosen[0] - head[0], 52, delta=2)
        self.assertAlmostEqual(chosen[0], chosen_value[0], delta=1)
        self.expect_rendered(from_second, key="workflow-step-table-col-0", text="chosen")
        self.expect_rendered(from_second, key="workflow-step-table-cell-0-0", text="2")
        self.assertFalse(visible(from_second, key="workflow-step-table-row-1"))
        switched = self.replay([
            *opened, tap(8.7, "workflow-step-s2"), tap(10.3, "workflow-step-s1"),
        ], until=11.5)
        self.expect_rendered(switched, key="workflow-step-detail-id", text="s1")
        self.expect_rendered(switched, key="workflow-step-sql-text", text=first)
        self.expect_rendered(switched, key="workflow-step-table-col-0", text="person")
        self.expect_rendered(switched, key="workflow-step-table-cell-0-0", text="fixture-ada")
        self.expect_rendered(switched, key="workflow-step-table-row-index-1", text="2")
        self.expect_rendered(switched, key="workflow-step-table-cell-1-0", text="fixture-lin")

        self.expect_rendered(switched, key="workflow-step-table-col-1", text="customer_id")
        self.expect_rendered(switched, key="workflow-step-table-cell-1-1", text="2")
        grid = self._settled_rect(switched, "workflow-step-table")
        first_col = self._settled_rect(switched, "workflow-step-table-col-slot-0")
        second_col = self._settled_rect(switched, "workflow-step-table-col-slot-1")
        second_label = self._settled_rect(switched, "workflow-step-table-col-1")
        second_value = self._settled_rect(switched, "workflow-step-table-cell-1-1")
        self.assertAlmostEqual(first_col[2], 150, delta=1)
        self.assertAlmostEqual(second_col[0], first_col[0] + first_col[2], delta=1)
        self.assertAlmostEqual(second_label[0], second_value[0], delta=1)
        self.assertLess(second_col[0] + second_col[2], grid[0] + grid[2] - 40)

        # React mounts one selected-step detail, not the aggregate history
        # report. Check the actual tree, not just visibility below the fold.
        for snapshot in (result, from_second, switched):
            keys = [node.get("key") for node in snapshot["elements"]]
            self.assertEqual(keys.count("workflow-step-detail"), 1)
            self.assertNotIn("workflow-execution-result", keys)
            self.assertNotIn("workflow-panel-content-scroll", keys)

        closed = self.replay([*opened, tap(9, "workflow-tab-wf-1-close")], until=10.8)
        self.expect_rendered(closed, key="workflow-empty-hint")
        self.expect_rendered(closed, key=f"workflow-{name}")
        for gone in ("workflow-tab-wf-1", "workflow-steps", "workflow-step-detail"):
            self.assertFalse(visible(closed, key=gone))
        with sqlite3.connect(fixture_uri, uri=True) as db:
            self.assertEqual(db.execute(first).fetchall(), [("fixture-ada", 1), ("fixture-lin", 2)])

    def test_legacy_workflow_binds_required_values_per_run_tab(self):
        """Migrate SW-04: run the native registry's declared variable against real SQLite."""
        fixture(self.store, self.db)
        first, other = "e2e-variable-main", "e2e-variable-default"
        with sqlite3.connect(self.db) as database:
            database.executescript(
                "ALTER TABLE customers ADD COLUMN score INTEGER NOT NULL DEFAULT 0;"
                "INSERT INTO customers VALUES (3, 'fixture-decoy', 99);")

        def record(name, row, default):
            default_line = f"\n    default: {json.dumps(default)}" if default else ""
            definition = (
                f"id: {name}\nname: {name}\ndescription: Native run bindings\n"
                "variables:\n"
                "  - name: val\n    type: string\n    description: Customer name\n"
                f"    required: true{default_line}\n"
                "  - name: score\n    type: number\n    description: Numeric score\n"
                "    required: true\n    default: 14\n"
                "steps:\n  - type: query\n    id: update\n    sql: >-\n"
                "      UPDATE customers SET customer_name='{{val}}', score={{score}}\n"
                f"      WHERE id={row} AND typeof({{{{score}}}})='integer'"
            )
            return {"id": name, "name": name, "description": "Native run bindings",
                    "visibility": "user", "definitionYaml": definition,
                    "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-01T00:00:00Z"}

        # The prior suite seeded the definition through workflow_save IPC.
        # Here the native production registry loads equivalent records from its
        # real store. This does not assert unsupported visual authoring.
        registry = self.root / "workflows.json"
        registry.write_text(json.dumps([record(first, 1, None),
                                        record(other, 2, "default-lin")]), encoding="utf-8")
        start = [tap(.5, "conn-open-e2e-sqlite"), tap(3, "rail-workflows"),
                 tap(4.5, f"workflow-{first}")]
        missing = self.replay([*start, tap(6, "workflow-execute-button")], until=9)
        self.expect_rendered(missing, key="workflow-variable-val-required")
        self.expect_rendered(missing, key="workflow-operation-error-text")
        text = next(node.get("text", "") for node in missing["elements"]
                    if node.get("key") == "workflow-operation-error-text")
        self.assertIn("val", text)
        self.assertFalse(visible(missing, key="workflow-run-status"))
        select = "SELECT id, customer_name, score, typeof(score) FROM customers ORDER BY id"
        with sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True) as database:
            self.assertEqual(database.execute(select).fetchall(),
                             [(1, "fixture-ada", 0, "integer"),
                              (2, "fixture-lin", 0, "integer"),
                              (3, "fixture-decoy", 99, "integer")])

        label = "夜班 O'Neil"
        run = self.replay([
            *start, tap(6, "workflow-variable-val"), type_text(6.4, label),
            tap(7.9, "workflow-variable-score"), key(8.2, "a", cmd=True), type_text(8.5, "42"),
            tap(10, f"workflow-{other}"), tap(11.5, "workflow-execute-button"),
            tap(15, f"workflow-{first}"), tap(16.5, "workflow-execute-button"),
        ], until=20.5)
        self.expect_rendered(run, key="workflow-run-status")
        self.expect_rendered(run, key="workflow-step-detail-id", text="update")
        self.expect_rendered(run, key="workflow-step-sql-text")
        executed = next(node.get("text", "") for node in run["elements"]
                        if node.get("key") == "workflow-step-sql-text")
        self.assertIn("O''Neil", executed)
        self.assertFalse(visible(run, key="workflow-operation-error-text"))
        with sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True) as database:
            self.assertEqual(database.execute(select).fetchall(),
                             [(1, label, 42, "integer"),
                              (2, "default-lin", 14, "integer"),
                              (3, "fixture-decoy", 99, "integer")])

    def test_legacy_workflow_condition_routes_on_live_sqlite_rows(self):
        """Migrate SW-05 using both determinate branches and a real query result."""
        fixture(self.store, self.db)
        name = "e2e-native-condition"
        definition = f"""id: {name}
name: {name}
description: Run a branch from a live SQL count
steps:
  - type: query
    id: count_check
    sql: SELECT id FROM customers WHERE id=1 AND customer_name='choose-then'
  - type: condition
    id: branch
    if: steps.count_check.rows_count > 0
    then_steps:
      - type: query
        id: when_true
        sql: UPDATE customers SET customer_name='then-committed' WHERE id=2
    else_steps:
      - type: query
        id: when_false
        sql: UPDATE customers SET customer_name='else-committed' WHERE id=2
"""
        registry = self.root / "workflows.json"
        registry.write_text(json.dumps([{
            "id": name, "name": name, "description": "Run a branch from a live SQL count",
            "visibility": "user", "definitionYaml": definition,
            "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-01T00:00:00Z",
        }]), encoding="utf-8")
        select = "SELECT id, customer_name FROM customers ORDER BY id"
        source = "SELECT id FROM customers WHERE id=1 AND customer_name='choose-then'"
        fixture_uri = f"{self.db.as_uri()}?mode=ro"
        with sqlite3.connect(self.db) as database:
            database.execute("UPDATE customers SET customer_name='choose-then' WHERE id=1")
            database.execute("INSERT INTO customers VALUES (3, 'fixture-decoy')")
            self.assertEqual(database.execute(source).fetchall(), [(1,)])

        def run_branch(wanted, not_wanted):
            tree = self.replay([
                tap(.5, "conn-open-e2e-sqlite"), tap(3, "rail-workflows"),
                tap(4.5, f"workflow-{name}"), tap(6, "workflow-execute-button"),
            ], until=9.5)
            self.expect_rendered(tree, key="workflow-step-count_check-status", text="✓")
            self.expect_rendered(tree, key=f"workflow-step-{wanted}-status", text="✓")
            self.assertFalse(visible(tree, key=f"workflow-step-{not_wanted}"))

        run_branch("when_true", "when_false")
        with sqlite3.connect(fixture_uri, uri=True) as database:
            self.assertEqual(database.execute(select).fetchall(),
                             [(1, "choose-then"), (2, "then-committed"), (3, "fixture-decoy")])

        with sqlite3.connect(self.db) as database:
            database.execute("UPDATE customers SET customer_name='choose-else' WHERE id=1")
            self.assertEqual(database.execute(source).fetchall(), [])
        run_branch("when_false", "when_true")
        with sqlite3.connect(fixture_uri, uri=True) as database:
            self.assertEqual(database.execute(select).fetchall(),
                             [(1, "choose-else"), (2, "else-committed"), (3, "fixture-decoy")])

    def test_workflow_long_executed_sql_scrolls_without_displacing_live_results(self):
        """Match the original independent overflow-auto preview above the data grid."""
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8"
        )
        name = "e2e-workflow-sql-overflow"
        lines = ["SELECT customer_name AS observed", "FROM customers",
                 *[f"-- scroll witness {i}" for i in range(14)], "WHERE id=2"]
        sql_yaml = "\n".join("      " + line for line in lines)
        definition = (f"id: {name}\nname: {name}\ndescription: ''\nsteps:\n"
                      f'  - type: query\n    id: read_customer\n    sql: |-\n{sql_yaml}\n')
        (self.root / "workflows.json").write_text(json.dumps([{
            "id": name, "name": name, "description": "", "visibility": "user",
            "definitionYaml": definition, "createdAt": "2026-01-01T00:00:00Z",
            "updatedAt": "2026-01-01T00:00:00Z",
        }]), encoding="utf-8")
        start = [tap(.5, "conn-open-e2e-sqlite"), tap(3, "rail-workflows"),
                 tap(4.5, f"workflow-{name}"), tap(6, "workflow-execute-button")]
        wheel = {"t": 8.7, "type": "wheel", "key": "workflow-step-sql-scroll", "dy": -600}
        for size in ("1440x900", "960x640"):
            with self.subTest(size=size):
                top = self.replay(start, until=8, size=size)
                bottom = self.replay([*start, wheel], until=10.2, size=size)
                for tree in (top, bottom):
                    self.expect_rendered(tree, key="workflow-step-table-cell-0-0", text="fixture-lin")
                rect = self._settled_rect
                viewport = rect(top, "workflow-step-sql-scroll")
                self.assertAlmostEqual(viewport[3], 80, delta=1)
                self.assertEqual(viewport, rect(bottom, "workflow-step-sql-scroll"))
                self.assertEqual(rect(top, "workflow-step-table"), rect(bottom, "workflow-step-table"))
                top_text = rect(top, "workflow-step-sql-text")
                bottom_text = rect(bottom, "workflow-step-sql-text")
                self.assertGreater(top_text[3], viewport[3] + 80)
                self.assertLess(bottom_text[1], top_text[1] - 80)
                self.assertAlmostEqual(bottom_text[1] + bottom_text[3],
                                       viewport[1] + viewport[3], delta=2)

    def test_workflow_history_panel_tabs_scroll_and_remain_actionable_at_narrow_width(self):
        """The original panel strip keeps its trailing saved-run tabs reachable."""
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8"
        )
        history = self.root / "workflow-run-history.json"
        entries = [{
            "id": f"overflow-{index}", "workflowId": "overflow-fixture",
            "workflowName": f"Long Workflow History Entry {index}",
            "variables": {}, "createdAt": f"2026-01-01T00:00:0{index}Z",
            "result": {"success": True, "finalOutput": "", "steps": [], "totalTimeMs": index},
        } for index in range(1, 7)]
        history.write_text(json.dumps(entries), encoding="utf-8")
        original = history.read_bytes()
        actions = [tap(.5, "rail-workflows"), tap(1.8, "workflow-side-tab-history")]
        actions.extend(tap(3 + index * .55, f"workflow-history-list-item-overflow-{index}")
                       for index in range(1, 7))
        size = "960x640"
        before = self.replay(actions, until=7, size=size)
        rect = self._settled_rect
        strip = rect(before, "workflow-panel-tabs-scroll")
        first = rect(before, "workflow-tab-hist-1")
        self.assertGreaterEqual(first[0], strip[0] - 1)
        self.assertAlmostEqual(rect(before, "workflow-panel-tabs")[3], 33, delta=1)
        self.expect_rendered(before, key="workflow-run-status", text="✓ 6ms")

        scrolled = [*actions, {"t": 7.1, "type": "wheel",
                               "key": "workflow-panel-tabs-scroll", "dx": -2500}]
        tail = self.replay([*scrolled, tap(7.8, "workflow-tab-hist-5")], until=8.5, size=size)
        last = rect(tail, "workflow-tab-hist-6-close")
        self.assertEqual(rect(tail, "workflow-panel-tabs-scroll"), strip)
        self.assertGreaterEqual(last[0], strip[0] - 1)
        self.assertLessEqual(last[0] + last[2], strip[0] + strip[2] + 1)
        self.expect_rendered(tail, key="workflow-run-status", text="✓ 5ms")

        closed = self.replay([*scrolled, tap(7.8, "workflow-tab-hist-6-close")],
                             until=8.5, size=size)
        self.assertFalse(visible(closed, key="workflow-tab-hist-6"))
        self.expect_rendered(closed, key="workflow-run-status", text="✓ 5ms")
        self.expect_rendered(closed, key="workflow-history-list-item-overflow-6")
        self.assertEqual(history.read_bytes(), original)

    def test_workflow_saved_steps_scroll_independently_from_history_panel_tabs(self):
        """Use the saved result only; do not reconnect, run SQL or mutate history."""
        fixture(self.store, self.db)
        saved_db = self.db.read_bytes()
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8"
        )
        step_id = lambda index: f"customer_snapshot_step_{index:02}"
        steps = [{
            "stepId": step_id(index), "stepType": "query", "status": "success",
            "executionTimeMs": 1, "connectionName": "Rune SQLite E2E",
            "sqlExecuted": f"SELECT customer_name AS person FROM customers WHERE id={customer}",
            "result": {"columns": [{"name": "person", "dataType": "TEXT"}],
                       "rows": [[label]], "rows_count": 1},
        } for index in range(1, 9)
          for customer, label in [(1, "fixture-ada") if index == 1 else (2, "fixture-lin")]]
        history = self.root / "workflow-run-history.json"
        records = [{
            "id": f"wide-report-{index}", "workflowId": "saved-sqlite-history",
            "workflowName": f"Saved SQLite Customer Report {index}", "variables": {},
            "createdAt": f"2026-01-01T00:00:0{index}Z",
            "result": {"success": True, "finalOutput": "", "totalTimeMs": index,
                       "steps": steps if index == 6 else []},
        } for index in range(1, 7)]
        history.write_text(json.dumps(records), encoding="utf-8")
        saved_history = history.read_bytes()
        actions = [tap(.5, "rail-workflows"), tap(1.8, "workflow-side-tab-history")]
        actions.extend(tap(3 + index * .55, f"workflow-history-list-item-wide-report-{index}")
                       for index in range(1, 7))
        panels = "workflow-panel-tabs-scroll"
        substeps = "workflow-steps-scroll"
        size = "960x640"
        panel_scroll = {"t": 7.1, "type": "wheel", "key": panels, "dx": -2500}
        top = self.replay([*actions, panel_scroll], until=7.8, size=size)
        rect = self._settled_rect
        outer = rect(top, panels)
        inner = rect(top, substeps)
        self.assertLess(outer[1] + outer[3], inner[1])
        outer_tail = rect(top, "workflow-tab-hist-6-close")
        self.assertLessEqual(outer_tail[0] + outer_tail[2], outer[0] + outer[2] + 1)
        self.expect_rendered(top, key="workflow-step-detail-id", text=step_id(8))
        self.expect_rendered(top, key="workflow-step-table-cell-0-0", text="fixture-lin")
        grid = rect(top, "workflow-step-table")

        trailing = f"workflow-step-{step_id(1)}"
        step_scroll = {"t": 8.0, "type": "wheel", "key": substeps, "dx": -2500}
        bottom = self.replay([*actions, panel_scroll, step_scroll, tap(8.7, trailing)],
                             until=9.7, size=size)
        trailing_rect = rect(bottom, trailing)
        self.assertGreaterEqual(trailing_rect[0], inner[0] - 1)
        self.assertLessEqual(trailing_rect[0] + trailing_rect[2], inner[0] + inner[2] + 1)
        self.assertEqual(rect(bottom, panels), outer)
        self.assertEqual(rect(bottom, substeps), inner)
        self.assertEqual(rect(bottom, "workflow-tab-hist-6-close"), outer_tail)
        self.assertEqual(rect(bottom, "workflow-step-table"), grid)
        self.expect_rendered(bottom, key="workflow-step-detail-id", text=step_id(1))
        self.expect_rendered(bottom, key="workflow-step-table-col-type-0", text="TEXT")
        self.expect_rendered(bottom, key="workflow-step-table-cell-0-0", text="fixture-ada")
        self.assertEqual(history.read_bytes(), saved_history)
        self.assertEqual(self.db.read_bytes(), saved_db)

    def test_workflow_saved_empty_query_distinguishes_blank_from_real_error(self):
        """Open stored reports without reconnecting or executing their SQL."""
        fixture(self.store, self.db)
        saved_db = self.db.read_bytes()
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8"
        )
        history = self.root / "workflow-run-history.json"
        statement = "SELECT customer_name FROM customers WHERE id=-1"
        def record(label, success, error, steps=True):
            return {
                "id": label, "workflowId": "saved-empty-query", "workflowName": label,
                "variables": {}, "createdAt": "2026-01-01T00:00:01Z",
                "result": {"success": success, "finalOutput": "", "totalTimeMs": 1,
                           "steps": [{
                               "stepId": label, "stepType": "query",
                               "status": "success" if success else "failed",
                               "executionTimeMs": 1, "connectionName": "Rune SQLite E2E",
                               "sqlExecuted": statement, "error": error,
                               "result": {"columns": [{"name": "customer_name", "dataType": "TEXT"}],
                                          "rows": [], "rows_count": 0} if success else None,
                           }] if steps else []},
            }
        history.write_text(json.dumps([
            record("no-steps", True, None, steps=False),
            record("empty-query", True, ""),
            record("failed-query", False, "Stored SQLite query failed"),
        ]), encoding="utf-8")
        saved_history = history.read_bytes()
        start = [tap(.5, "rail-workflows"), tap(1.8, "workflow-side-tab-history")]
        no_steps = self.replay([*start, tap(3.4, "workflow-history-list-item-no-steps")], until=4.4)
        self.expect_rendered(no_steps, key="workflow-select-step")
        self.assertFalse(visible(no_steps, key="workflow-step-detail"))

        empty = [*start, tap(3.4, "workflow-history-list-item-empty-query")]
        zero_rows = self.replay(empty, until=4.4)
        self.expect_rendered(zero_rows, key="workflow-step-detail-id", text="empty-query")
        self.expect_rendered(zero_rows, key="workflow-step-sql-text", text=statement)
        self.expect_rendered(zero_rows, key="workflow-step-no-result-text",
                             text="This step returned no query result")
        self.assertFalse(visible(zero_rows, key="workflow-step-error"))
        self.assertFalse(visible(zero_rows, key="workflow-step-table"))

        failure = self.replay([*empty, tap(4.7, "workflow-history-list-item-failed-query")], until=5.8)
        self.expect_rendered(failure, key="workflow-run-status", text="✗ 1ms")
        self.expect_rendered(failure, key="workflow-step-detail-id", text="failed-query")
        self.expect_rendered(failure, key="workflow-step-error-text", text="Stored SQLite query failed")
        self.assertFalse(visible(failure, key="workflow-step-no-result"))
        self.assertFalse(visible(failure, key="workflow-step-table"))
        self.assertEqual(history.read_bytes(), saved_history)
        self.assertEqual(self.db.read_bytes(), saved_db)

    def test_legacy_workflow_history_survives_restart_and_requires_confirmation_to_clear(self):
        """Migrate SW-03 and history tab reuse using actual SQLite and native storage."""
        fixture(self.store, self.db)
        name = "e2e-native-workflow-history"
        query = "SELECT customer_name AS observed FROM customers WHERE id=2"
        definition = (f'id: {name}\nname: {name}\ndescription: ""\nsteps:\n'
                      f'  - type: query\n    id: read_customer\n    sql: {query}\n')
        registry = self.root / "workflows.json"
        registry.write_text(json.dumps([{
            "id": name, "name": name, "description": "", "visibility": "user",
            "definitionYaml": definition, "createdAt": "2026-01-01T00:00:00Z",
            "updatedAt": "2026-01-01T00:00:00Z",
        }]), encoding="utf-8")
        history = self.root / "workflow-run-history.json"
        self.assertFalse(history.exists())

        live = self.replay([
            tap(.5, "conn-open-e2e-sqlite"), tap(3, "rail-workflows"),
            tap(4.5, f"workflow-{name}"), tap(6, "workflow-execute-button"),
        ], until=9.5)
        self.expect_rendered(live, key="workflow-step-read_customer-status", text="✓")
        self.expect_rendered(live, key="workflow-step-table-cell-0-0", text="fixture-lin")
        original_history = history.read_bytes()
        (record,) = json.loads(original_history)
        self.assertEqual(record["workflowId"], name)
        self.assertEqual(record["workflowName"], name)
        self.assertTrue(record["result"]["success"])
        self.assertGreaterEqual(record["result"]["totalTimeMs"], 0)
        (step,) = record["result"]["steps"]
        self.assertEqual(step["stepId"], "read_customer")
        self.assertEqual(step["sqlExecuted"], query)

        with sqlite3.connect(self.db) as database:
            database.execute("UPDATE customers SET customer_name='edited-after-run' WHERE id=2")
            self.assertEqual(database.execute(query).fetchone(), ("edited-after-run",))

        # No connection is opened in the restarted app: history must render the
        # saved result, not rerun the SQL or reuse an in-memory result.
        row = f"workflow-history-list-item-{record['id']}"
        start = [tap(.5, "rail-workflows"), tap(2.5, "workflow-side-tab-history")]
        opened = self.replay([*start, tap(4, row), tap(5.4, row)], until=6.6)
        self.expect_rendered(opened, key=row)
        self.expect_rendered(opened, key="workflow-tab-hist-1")
        self.assertFalse(visible(opened, key="workflow-tab-hist-2"))
        self.expect_rendered(opened, key="workflow-step-detail-id", text="read_customer")
        self.expect_rendered(opened, key="workflow-step-table-cell-0-0", text="fixture-lin")
        self.assertEqual(history.read_bytes(), original_history)

        ask = [*start, tap(4, "workflow-history-list-clear")]
        canceled = self.replay([*ask, tap(5.4, "workflow-confirm-dialog-cancel")], until=6.7)
        self.expect_rendered(canceled, key=row)
        self.assertEqual(history.read_bytes(), original_history)
        cleared = self.replay([*ask, tap(5.4, "workflow-confirm-dialog-confirm")], until=6.7)
        self.expect_rendered(cleared, key="workflow-history-list-empty")
        self.assertFalse(visible(cleared, key=row))
        self.assertEqual(json.loads(history.read_bytes()), [])
        restarted = self.replay(start, until=4)
        self.expect_rendered(restarted, key="workflow-history-list-empty")
        self.assertFalse(visible(restarted, key=row))
        self.assertEqual(json.loads(registry.read_text())[0]["id"], name)
        with sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True) as database:
            self.assertEqual(database.execute(query).fetchone(), ("edited-after-run",))

    def test_native_compact_workflow_clear_uses_encrypted_model_settings_and_real_history(self):
        """Configure a model through the AI aside and exercise the saved history."""
        from offline import fill

        fixture(self.store, self.db)
        settings = self.root / "settings.json"
        history = self.root / "workflow-run-history.json"
        profiles = self.root / "ai" / "profiles.enc"
        profile_key = profiles.with_name(".key")
        workflow = "Synthetic Workflow"
        run_id = "compact-fixture"
        row = f"workflow-history-tab-item-{run_id}"
        clear = "workflow-history-tab-clear"
        history_tab = "ai-workflow-history-tab"
        modal = "workflow-confirm-dialog"
        history.write_text(json.dumps([{
            "id": run_id,
            "workflowId": "r57-workflow",
            "workflowName": workflow,
            "variables": {},
            "createdAt": "2026-12-02T00:00:00Z",
            "result": {"success": True, "finalOutput": "", "steps": [], "totalTimeMs": 12},
        }]), encoding="utf-8")
        saved_history = history.read_bytes()
        settings.write_text(json.dumps({"ui": {"language": "en", "themeMode": "light"}}),
                            encoding="utf-8")

        aside = [tap(.5, "conn-open-e2e-sqlite"), tap(2.6, "conn-toolbar-ai")]
        unconfigured = self.replay(aside, until=3.6)
        self.expect_rendered(unconfigured, key="ai-not-configured-settings")
        self.assertFalse(visible(unconfigured, key="ai-tab-workflows"))
        self.assertFalse(profiles.exists())

        # The form is the actual Settings surface, reached from the empty AI
        # aside. The fixture makes no remote model request.
        name = "Fixture R57 provider"
        secret = "generated-offline-r57-value"
        configure = [*aside, tap(3.8, "ai-not-configured-settings"),
                     tap(5.0, "add-ai-model-button"),
                     *fill(6.0, "ai-profile-form-name", name),
                     *fill(7.4, "ai-profile-form-api-key", secret),
                     *fill(8.8, "ai-profile-form-model", "fixture-model"),
                     tap(10.3, "ai-profile-save")]
        configured = self.replay(configure, until=11.6, size="960x640")
        self.assertFalse(visible(configured, key="model-profile-dialog"))
        self.expect_rendered(configured, text=name, within="settings-native-ai")
        ciphertext = profiles.read_bytes()
        self.assertNotIn(secret.encode(), ciphertext)
        self.assertNotIn(name.encode(), ciphertext)
        self.assertTrue(profile_key.is_file())

        protected = {path: path.read_bytes() for path in (self.db, self.store, profiles, profile_key)}
        compact = [*aside, tap(3.7, "ai-tab-workflows"), tap(4.8, history_tab)]
        ask = [*compact, key(5.45, "Tab"),
               {"t": 6.1, "type": "key", "name": " ", "code": "Space"}]

        def expect_focus(tree, target):
            self.assertTrue(any(node.get("key") == target and node.get("focused")
                                for node in tree["elements"]), f"Expected focus on {target}")

        for theme, size in (("light", "1440x900"), ("dark", "960x640")):
            with self.subTest(theme=theme, size=size):
                settings.write_text(json.dumps({"ui": {"language": "en", "themeMode": theme}}),
                                    encoding="utf-8")
                review = self.replay(ask, until=7.1, size=size)
                self.expect_rendered(review, key=row)
                self.expect_rendered(review, key=f"{modal}-title", text="Clear history")
                self.expect_rendered(review, key=f"{modal}-message", text="Clear all execution history?")
                expect_focus(review, f"{modal}-close")
                self.assertEqual(self._settled_rect(review, modal)[2], 512)

                dismissed = self.replay([*ask, key(7.3, "Escape")], until=8.4, size=size)
                self.assertFalse(visible(dismissed, key=modal))
                self.expect_rendered(dismissed, key=row)
                expect_focus(dismissed, clear)
                self.assertEqual(history.read_bytes(), saved_history)

        submitted = self.replay([*ask, key(7.3, "Tab"), key(7.9, "Tab"), key(8.5, "Enter")],
                                until=9.6, size="960x640")
        self.expect_rendered(submitted, key="workflow-history-tab-empty")
        self.assertFalse(visible(submitted, key=modal))
        self.assertFalse(visible(submitted, key=row))
        expect_focus(submitted, history_tab)
        self.assertEqual(json.loads(history.read_bytes()), [])

        reopened = self.replay(compact, until=5.7, size="960x640")
        self.expect_rendered(reopened, key="workflow-history-tab-empty")
        self.assertFalse(visible(reopened, key=clear))
        for path, expected in protected.items():
            self.assertEqual(path.read_bytes(), expected, str(path.name))

        # A damaged history stays visible as a read failure and never
        # exposes a destructive action against an unreadable store.
        invalid_history = b'{'
        history.write_bytes(invalid_history)
        unreadable = self.replay(compact, until=5.7, size="960x640")
        self.expect_rendered(unreadable, key="ai-workflow-history-error")
        self.assertFalse(visible(unreadable, key=clear))
        self.assertEqual(history.read_bytes(), invalid_history)

    def test_live_sqlite_workflow_can_plot_and_return_to_its_result_table(self):
        """Use the native connection and execution worker, not a seeded report."""
        fixture(self.store, self.db)
        name = "e2e-native-chart"
        query = "SELECT customer_name, id FROM customers ORDER BY id"
        definition = (f"id: {name}\nname: {name}\ndescription: ''\nsteps:\n"
                      f"  - type: query\n    id: read_customers\n    sql: {query}\n")
        (self.root / "workflows.json").write_text(json.dumps([{
            "id": name, "name": name, "description": "", "visibility": "user",
            "definitionYaml": definition, "createdAt": "2026-01-01T00:00:00Z",
            "updatedAt": "2026-01-01T00:00:00Z",
        }]), encoding="utf-8")
        history = self.root / "workflow-run-history.json"
        self.assertFalse(history.exists())
        with sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True) as database:
            expected = database.execute(query).fetchall()
        self.assertEqual(expected, [("fixture-ada", 1), ("fixture-lin", 2)])

        run = [tap(.5, "conn-open-e2e-sqlite"), tap(3, "rail-workflows"),
               tap(4.5, f"workflow-{name}"), tap(6, "workflow-execute-button")]

        def expect_table(tree):
            self.expect_rendered(tree, key="workflow-step-read_customers-status", text="✓")
            for row, values in enumerate(expected):
                for column, value in enumerate(values):
                    self.expect_rendered(tree, key=f"workflow-step-table-cell-{row}-{column}",
                                         text=str(value))
            self.assertFalse(visible(tree, key="chart-view"))

        expect_table(self.replay(run, until=9.5))
        (record,) = json.loads(history.read_text(encoding="utf-8"))
        self.assertEqual(record["workflowId"], name)
        self.assertTrue(record["result"]["success"])
        (step,) = record["result"]["steps"]
        self.assertEqual(step["sqlExecuted"], query)

        # Each replay restarts the app and actually runs the read-only query again.
        chart = [*run, tap(9.7, "workflow-view-chart"), tap(10.8, "chart-toolbar-values")]
        plotted = self.replay(chart, until=12)
        self.expect_rendered(plotted, key="bar-chart-series-id", within="chart-view")
        self.assertFalse(visible(plotted, key="chart-renderer-note-bar"))
        self.assertFalse(visible(plotted, key="workflow-step-table"))
        for row, (label, value) in enumerate(expected):
            self.expect_rendered(plotted, key=f"bar-chart-xaxis-tick-{row}", text=label,
                                 within="chart-view")
            self.expect_rendered(plotted, text=str(value), within=f"bar-chart-values-band-{row}")
        self.expect_rendered(plotted, key="bar-chart-hit-1", within="chart-view")
        expect_table(self.replay([*chart, tap(12.2, "bar-chart-hit-1")], until=13.5))

        with sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True) as database:
            self.assertEqual(database.execute(query).fetchall(), expected)
