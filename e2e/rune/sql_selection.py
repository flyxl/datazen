"""Native SQLite editor: selected/caret runs and explicit SELECT scripts."""
from contextlib import closing
import json
import sqlite3
import sys

from offline import fill, key
from query_editor_assertions import (
    expect_sql_document, sql_document, sql_selection, sql_textbox_focused,
)
from scenarios import fixture, query_steps, tap, type_text, visible


class SqlSelectionJourneys:
    def sql_customer_rows(self):
        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
            return db.execute(
                "SELECT id, customer_name FROM customers ORDER BY id",
            ).fetchall()

    def sql_fixture_before(self):
        fixture(self.store, self.db)
        original = self.sql_customer_rows()
        self.assertEqual(original, [(1, "fixture-ada"), (2, "fixture-lin")])
        return original

    def test_native_execute_shortcut_setting_runs_only_from_its_focused_editor_after_relaunch(self):
        original = self.sql_fixture_before()
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        settings = self.root / "settings.json"
        prefs = {"ui": {"language": "en"}, "keymapPreset": "default",
                 "customKeymap": {"saveQuery": "Mod-s", "future": ["preserve"]}, "unrelated": 17}
        settings.write_text(json.dumps(prefs), encoding="utf-8")
        initial = settings.read_bytes()
        db_bytes = self.db.read_bytes()
        field = "settings-keymap-input-execute"
        chip = "settings-keymap-kbd-execute"
        primary = "Cmd" if sys.platform == "darwin" else "Ctrl"
        route = [tap(.5, "rail-settings"), tap(1.4, "settings-nav-editor")]
        default = self.replay(route, until=2.5)
        self.expect_rendered(default, text=f"{primary}+Enter", within=chip)
        card = "settings-keymap-customize"
        self.expect_rendered(default, key=card, within="settings-section-editor")
        self.expect_rendered(default, text="CUSTOMIZE SHORTCUTS", within="settings-keymap-customize-header")
        row = "settings-keymap-row-execute"
        self.expect_rendered(default, key=row, within="settings-keymap-customize-rows")
        self.expect_rendered(default, key=field, within=card)
        self.expect_rendered(default, text="Execute Statement", within=row)
        self.expect_rendered(default, text=f"{primary}+Enter", within=chip)
        self.assertIn("Execute Statement", json.dumps(default["accessibility"]))
        rx, ry, rw, rh = self._settled_rect(default, row)
        fx, fy, fw, fh = self._settled_rect(default, field)
        cx, cy, cw, ch = self._settled_rect(default, chip)
        self.assertEqual((fw, fh, rh), (128.0, 28.0, 28.0))
        self.assertAlmostEqual(fx + fw + 8.0, cx, delta=.1)
        self.assertAlmostEqual(cx + cw, rx + rw, delta=.1)
        self.assertAlmostEqual(cy + ch / 2, ry + rh / 2, delta=.1)
        self.assertAlmostEqual(fy, ry, delta=.1)
        _, top, _, height = self._settled_rect(default, card)
        _, syntax_top, _, syntax_height = self._settled_rect(default, "settings-live-syntax-theme")
        self.assertLessEqual(syntax_top + syntax_height, top)
        self.assertGreater(height, rh)
        self.assertTrue(visible(default, key="settings-keymap-preset-trigger"))
        self.assertFalse(visible(default, key="settings-keymap-reset"))
        self.assertEqual(settings.read_bytes(), initial)

        # Fail a real atomic file-stage write; the UI must still show Mod+Enter.
        obstruction = settings.with_suffix(".json.tmp")
        obstruction.mkdir()
        change = [*route, tap(2.65, field), key(2.95, "a", cmd=True),
                  {"t": 3.25, "type": "paste", "text": "Mod-r"}, key(3.75, "Enter")]
        failed = self.replay([
            *change, {"t": 4.05, "type": "wheel", "key": "settings-content", "dy": -1200},
        ], until=4.65)
        self.expect_rendered(failed, key="settings-error")
        self.assertEqual(settings.read_bytes(), initial)
        obstruction.rmdir()
        saved = self.replay(change, until=4.65)
        self.expect_rendered(saved, text=f"{primary}+R", within=field)
        self.expect_rendered(saved, text=f"{primary}+R", within=chip)
        self.assertFalse(visible(saved, key="settings-error"))
        expected = {**prefs, "customKeymap": {**prefs["customKeymap"], "execute": "Mod-r"}}
        self.assertEqual(json.loads(settings.read_text(encoding="utf-8")), expected)

        # Each replay is a fresh binary. Confirm the old key, an extra
        # modifier and the real focused Find field execute nothing.
        picked = "SELECT 'shortcut-picked' AS value;"
        query = query_steps(picked + "\nSELECT 'not-selected' AS value;")[:-1]
        query[-1] = {"t": 4.8, "type": "paste", "text": picked + "\nSELECT 'not-selected' AS value;"}
        history = self.root / "query-history.json"
        blocked = self.replay([*query, key(6.1, "Enter", cmd=True),
                               {**key(6.45, "r", cmd=True), "shift": True},
                               {**key(6.8, "r", cmd=True), "repeat": True},
                               key(7.15, "f", cmd=True), key(7.65, "r", cmd=True)], until=8.5)
        self.expect_rendered(blocked, key="sql-find-input")
        self.expect_rendered(blocked, key="query-idle-hint", text="Press Mod+R in the SQL editor to execute")
        self.assertFalse(visible(blocked, text="Press ⌘+Enter to execute", within="query-main"))
        expect_sql_document(self, blocked, picked + "\nSELECT 'not-selected' AS value;")
        self.assertFalse(visible(blocked, key="result-workspace"))
        self.assertFalse(history.exists() and json.loads(history.read_text(encoding="utf-8")))

        selected = [*query, key(6.1, "Home"), key(6.45, "Up"), key(6.8, "End"),
                    {**key(7.15, "Home"), "shift": True}]
        ran = self.replay([*selected, key(7.8, "r", cmd=True)], until=10.1)
        expect_sql_document(self, ran, picked + "\nSELECT 'not-selected' AS value;")
        self.expect_rendered(ran, text="shortcut-picked", within="result-cell-0-0")
        self.assertFalse(visible(ran, text="not-selected", within="result-workspace"))
        self.assertEqual([item["sql"].rstrip(";") for item in json.loads(history.read_text(encoding="utf-8"))],
                         [picked.rstrip(";")])
        repeated = self.replay([
            *selected, key(7.8, "r", cmd=True),
            {**key(10.4, "r", cmd=True), "repeat": True},
        ], until=11.6)
        self.expect_rendered(repeated, text="shortcut-picked", within="result-cell-0-0")
        self.assertEqual(len({node["key"] for node in repeated["elements"]
                              if (node.get("key") or "").startswith("query-result-tab-")
                              and not node.get("exiting")}), 0)
        self.assertEqual(self.sql_customer_rows(), original)
        self.assertEqual(self.db.read_bytes(), db_bytes)
        self.assertEqual(json.loads(settings.read_text(encoding="utf-8")), expected)

    def test_native_execute_shortcut_keeps_legacy_run_from_results_when_default_or_restored(self):
        self.sql_fixture_before()
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        settings = self.root / "settings.json"
        prefs = {"ui": {"language": "en"}, "customKeymap": {"future": ["keep"]}}
        settings.write_text(json.dumps(prefs), encoding="utf-8")
        original = settings.read_bytes()
        before = self.db.read_bytes()

        def legacy_run(value):
            statement = f"SELECT '{value}';"
            query = query_steps(statement)
            query[-2] = {"t": 4.8, "type": "paste", "text": statement}
            # Native preserves its explicit Shift rerun extension; the plain
            # editor shortcut cannot rerun after Results receives focus.
            results = [*query[:-1], key(7.5, "r", cmd=True), query[-1],
                       tap(10.3, "result-cell-0-0")]
            blocked = self.replay([*results, key(10.9, "Enter", cmd=True)], until=12.9)
            self.expect_rendered(blocked, text=value, within="result-cell-0-0")
            self.assertEqual(len({node["key"] for node in blocked["elements"]
                                  if (node.get("key") or "").startswith("query-result-tab-")
                                  and not node.get("exiting")}), 0)
            ran = self.replay([*results, {**key(10.9, "Enter", cmd=True), "shift": True}], until=12.9)
            self.expect_rendered(ran, text=value, within="result-cell-0-0")
            self.assertEqual(len({node["key"] for node in ran["elements"]
                                  if (node.get("key") or "").startswith("query-result-tab-")
                                  and (node.get("key") or "").removeprefix("query-result-tab-").isdigit()
                                  and not node.get("exiting")}), 2)

        legacy_run("legacy-when-absent")
        self.assertEqual(settings.read_bytes(), original)

        settings.write_text(json.dumps({**prefs, "customKeymap": {
            **prefs["customKeymap"], "execute": "Mod-r",
        }}), encoding="utf-8")
        field = "settings-keymap-input-execute"
        restored = self.replay([
            tap(.5, "rail-settings"), tap(1.4, "settings-nav-editor"),
            tap(2.65, field), key(2.95, "a", cmd=True),
            {"t": 3.25, "type": "paste", "text": "Mod-Enter"}, key(3.75, "Enter"),
        ], until=4.65)
        primary = "Cmd" if sys.platform == "darwin" else "Ctrl"
        self.expect_rendered(restored, text=f"{primary}+Enter", within=field)
        self.assertFalse(visible(restored, key="settings-error"))
        self.assertEqual(json.loads(settings.read_text(encoding="utf-8")), {
            **prefs, "customKeymap": {**prefs["customKeymap"], "execute": "Mod-Enter"},
        })
        restored_bytes = settings.read_bytes()
        legacy_run("legacy-when-restored")
        self.assertEqual(settings.read_bytes(), restored_bytes)
        self.assertEqual(self.db.read_bytes(), before)

    def test_native_query_toolbar_snippets_preserve_literal_saved_sql_and_undo_without_execution(self):
        original = self.sql_fixture_before()
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        db_bytes = self.db.read_bytes()
        saved_name = "query_run"  # A valid prefix remains literal user content.
        saved_sql = "SELECT '${1:literal} 中文';"
        self.replay([
            tap(.5, "rail-settings"), tap(1.4, "settings-nav-editor"),
            {"t":1.65,"type":"wheel","key":"settings-content","dy":-1200},
            tap(1.95, "snippet-add"), *fill(2.65, "snippet-name-input", saved_name),
            tap(3.8, "snippet-sql-input"), key(4.05, "a", cmd=True),
            {"t":4.25,"type":"paste","text":saved_sql}, tap(5.4, "snippet-save"),
        ], until=6.6)
        saved_file = self.root / "snippets.json"
        saved_stamp = saved_file.read_bytes(), saved_file.stat().st_mtime_ns
        payload = json.loads(saved_stamp[0])
        self.assertTrue(any(item["name"] == saved_name and item["sql"] == saved_sql
                            for item in payload))

        def draft_line(tree, index):
            lines = sql_document(tree).splitlines()
            return lines[index] if index < len(lines) else ""

        def focused(tree, node):
            if node == "sql-editor-scroll":
                self.assertTrue(sql_textbox_focused(tree), node)
                return
            self.assertTrue(any(i.get("key") == node and i.get("focused") and not i.get("exiting")
                                for i in tree["elements"]), node)

        original_sql = "SELECT '原稿';"
        route = query_steps(original_sql)[:-1]
        route[-1] = {"t":4.8,"type":"paste","text":original_sql}
        route.extend([key(5.7, "a", cmd=True), tap(6.3, "query-library-history-toggle")])
        idle = self.replay(route, until=7.0)
        editor = self._settled_rect(idle, "sql-editor-scroll")
        self.assertFalse(visible(idle, key="query-snippets-popup"))
        opened = [*route, tap(7.15, "editor-snippets-button")]
        guarded = [*opened, key(7.7, "Enter", cmd=True), type_text(8.05, "q"),
                   {"t":8.5,"type":"paste","text":"must not enter the draft"}]
        menu = self.replay(guarded, until=9.15)
        self.expect_rendered(menu, key="snippet-menu")
        self.expect_rendered(menu, key="snippet-saved-0-label", text=saved_name)
        self.expect_rendered(menu, key="query-history-panel")
        self.assertEqual(self._settled_rect(menu, "sql-editor-scroll"), editor)
        self.assertEqual(draft_line(menu, 0), original_sql)
        focus_back = [*guarded, key(9.3, "Escape")]
        closed = self.replay(focus_back, until=9.9)
        self.assertFalse(visible(closed, key="query-snippets-popup"))
        focused(closed, "editor-snippets-button")
        activation = [*focus_back, {"t":10.1,"type":"key","name":" ","code":"Space"},
                      key(10.55, "Down"), key(11.0, "Enter")]
        builtin = self.replay(activation, until=11.8)
        self.assertEqual(draft_line(builtin, 0), "SELECT columns")
        self.assertEqual(draft_line(builtin, 1), "FROM table_name;")
        expect_sql_document(self, builtin, "SELECT columns\nFROM table_name;")
        self.assertFalse(visible(builtin, key="query-snippets-popup"))
        focused(builtin, "sql-editor-scroll")
        history_undo = [*activation, key(12.1, "z", cmd=True)]
        undone = self.replay(history_undo, until=12.85)
        self.assertEqual(draft_line(undone, 0), original_sql)
        expect_sql_document(self, undone, original_sql)
        literal = [*history_undo, tap(13.0, "editor-snippets-button"), tap(13.65, "snippet-saved-0")]
        saved = self.replay(literal, until=14.45)
        self.assertEqual(draft_line(saved, 0), saved_sql)
        focused(saved, "sql-editor-scroll")
        restored = self.replay([*literal, key(14.7, "z", cmd=True)], until=15.4)
        self.assertEqual(draft_line(restored, 0), original_sql)
        self.assertFalse(visible(restored, key="result-workspace"))
        history = self.root / "query-history.json"
        self.assertFalse(history.exists() and json.loads(history.read_text(encoding="utf-8")))
        self.assertEqual((saved_file.read_bytes(), saved_file.stat().st_mtime_ns), saved_stamp)
        self.assertEqual(self.sql_customer_rows(), original)
        self.assertEqual(self.db.read_bytes(), db_bytes)
        for suffix in ("-wal", "-shm", "-journal"):
            self.assertFalse(self.db.with_name(self.db.name+suffix).exists())

    def test_actual_hub_filter_selects_original_second_snippet_without_execution(self):
        original_rows = self.sql_fixture_before()
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        settings = self.root / "settings.json"
        settings.write_text(json.dumps({"ui": {"language": "en", "themeMode": "light"}}), encoding="utf-8")
        wanted = "SELECT '${1:literal} needle 中文';"
        first = {"name": "first_unrelated", "sql": "SELECT 'not the selection';"}
        second = {"name": "second_target", "sql": wanted}
        store = self.root / "snippets.json"
        store.write_text(json.dumps([first, second], ensure_ascii=False), encoding="utf-8")
        before = store.read_bytes(), store.stat().st_mtime_ns
        db_before = self.db.read_bytes()
        editor = "-- untouched draft\n"
        route = [tap(.5, "conn-open-e2e-sqlite"), tap(3.0, "home-quick-new-query"),
                 tap(4.0, "sql-editor-scroll"), key(4.25,"a",cmd=True),
                 {"t":4.55,"type":"paste","text":editor}, tap(5.35,"sql-search")]
        for source, choice in (("recent", "hub-snippet-0"), ("snippets", "snippet-insert-0")):
            start = [*route]
            if source == "snippets":
                start.append(tap(6.05,"library-snippets"))
            steps = [*start, *fill(7.2,"hub-search","not found 123"),
                     *fill(9.7,"hub-search","  NEEDLE  "), tap(12.2,choice)]
            final = self.replay(steps, until=13.5, timeout=120, theme="light", size="1440x900",
                                checkpoints=(9.3,11.8))
            absent, hit = [json.loads((self.root/f"tree.{i}.json").read_bytes()) for i in range(2)]
            if self.artifacts:
                for i, label in enumerate(("absent","hit")):
                    (self.artifacts/f"hub-snippet-{source}-{label}.tree.json").write_bytes(
                        (self.root/f"tree.{i}.json").read_bytes())
            self.assertFalse(visible(absent,key=choice), "no ghost row on a nonmatch")
            self.expect_rendered(hit,text=second["name"],within=choice)
            self.assertFalse(visible(hit,text=first["name"],within="navigator-sql-search"))
            self.assertFalse(visible(hit,key=choice[:-1]+"1"))
            self.assertFalse(visible(final,key="navigator-sql-search"))
            self.assertEqual(sql_document(final),editor+wanted)
            self.assertFalse(visible(final,key="result-workspace"))
            self.assertFalse((self.root/"query-history.json").exists())
            self.assertEqual((store.read_bytes(),store.stat().st_mtime_ns),before)
            self.assertEqual(self.sql_customer_rows(),original_rows)
            self.assertEqual(self.db.read_bytes(),db_before)
            for suffix in ("-wal","-shm","-journal"):
                self.assertFalse(self.db.with_name(self.db.name+suffix).exists())

    def test_native_sql_physically_typed_space_preserves_draft_and_read_history(self):
        original = self.sql_fixture_before()
        store = json.loads(self.store.read_text(encoding="utf-8"))
        store["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(store), encoding="utf-8")
        db_bytes = self.db.read_bytes()
        sql = "SELECT  '双 空格'  AS note;"
        route = [tap(.5, "conn-open-e2e-sqlite"), tap(3.0, "home-quick-new-query"),
                 tap(4.0, "sql-editor-scroll")]
        typed = [*route, type_text(4.45, "SELECT"),
                 {"t":4.95,"type":"key","name":" ","code":"Space"},
                 {"t":5.25,"type":"key","name":" ","code":"Space","shift":True},
                 type_text(5.65, "'双 空格'  AS note;")]

        def actual_draft(tree):
            return sql_document(tree)
        one_space = self.replay([
            *route,
            type_text(4.45, "SELECT"),
            {"t":4.95,"type":"key","name":" ","code":"Space"},
        ], until=5.2)
        self.assertEqual(actual_draft(one_space), "SELECT ")
        self.assertFalse(visible(one_space, key="content-view-detail"),
                         "typing in the query editor must not toggle the Details drawer")
        typed_tree = self.replay(typed, until=6.8)
        self.assertEqual(actual_draft(typed_tree), sql, "real typed spaces never reach the editor")
        self.assertFalse(visible(typed_tree, key="result-workspace"))
        # Independent stock clipboard-path control, never used by the typing
        # or execution witness; exact drafts must match.
        pasted = self.replay([*route, {"t":4.45,"type":"paste","text":sql}], until=5.55)
        self.assertEqual(actual_draft(pasted), sql)
        self.assertFalse(visible(pasted, key="result-workspace"))

        result = self.replay([*typed, tap(7.1, "query-library-history-toggle"),
                              tap(8.2, "sql-run")], until=10.2)
        self.expect_rendered(result, text="双 空格", within="result-cell-0-0")
        # The history card intentionally collapses whitespace for its preview;
        # the actual stored SQL and draft above must preserve every byte.
        preview = " ".join(sql.rstrip(";").split())
        self.expect_rendered(result, text=preview, within="query-history-entry-0")
        history = json.loads((self.root / "query-history.json").read_text(encoding="utf-8"))
        self.assertEqual([(r["sql"].rstrip(";"), r["success"]) for r in history],
                         [(sql.rstrip(";"), True)])
        self.assertEqual(self.sql_customer_rows(), original)
        self.assertEqual(self.db.read_bytes(), db_bytes)
        for suffix in ("-wal", "-shm", "-journal"):
            self.assertFalse(self.db.with_name(self.db.name+suffix).exists())

    def test_native_sql_editor_keyword_completion_undo_preserves_caret_run(self):
        """Tab accepts the highlighted keyword as one edit without running SQL."""
        original = self.sql_fixture_before()
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        db_bytes = self.db.read_bytes()
        prefix = "UPDATE customers SET customer_name='must-not-run' WHERE id=1;\n"
        steps = query_steps(prefix)[:-1]
        steps[-1] = {"t": 4.8, "type": "paste", "text": prefix}
        typed = [*steps, type_text(6.0, "s")]
        offered = self.replay(typed, until=7.0)
        for i, option in enumerate(("SELECT", "SET", "SUM")):
            self.expect_rendered(offered, text=option, within=f"sql-completion-item-{i}")

        selected = [*typed, key(7.1, "Down"), key(7.6, "Tab")]
        insertion = self.replay(selected, until=8.3)
        expect_sql_document(self, insertion, prefix + "SET")
        self.assertTrue(sql_textbox_focused(insertion),
                        "acceptance keeps the caret in the real Query canvas")
        self.assertFalse(visible(insertion, key="sql-completion"))
        self.assertFalse(visible(insertion, key="result-workspace"))

        undone = [*selected, key(8.6, "z", cmd=True)]
        restored = self.replay(undone, until=9.3)
        expect_sql_document(self, restored, prefix + "s")
        self.assertFalse(visible(restored, key="sql-completion"))

        narrowed = [*undone, type_text(9.5, "e"), type_text(9.8, "l"), key(10.1, "Escape")]
        closed = self.replay(narrowed, until=10.8)
        expect_sql_document(self, closed, prefix + "sel")
        self.assertFalse(visible(closed, key="sql-completion"))

        statement = "SELECT customer_name FROM customers WHERE id=2;"
        complete = [
            *narrowed, key(11.0, "Backspace"), type_text(11.3, "l"), key(11.7, "Enter"),
            {"t": 12.2, "type": "paste", "text": statement[len("SELECT"):]},
            key(13.2, "Enter", cmd=True),
        ]
        result = self.replay(complete, until=15.5)
        self.expect_rendered(result, text=original[1][1], within="result-cell-0-0")
        self.assertEqual(self.sql_customer_rows(), original)
        history = json.loads((self.root / "query-history.json").read_text(encoding="utf-8"))
        self.assertEqual([(item["success"], item["sql"].rstrip(";")) for item in history],
                         [(True, statement.rstrip(";"))])
        self.assertEqual(self.db.read_bytes(), db_bytes)

    def test_native_sql_editor_common_function_completion_undo_and_real_sqlite_run(self):
        """The live base source offers the label and inserts its distinct apply text."""
        original = self.sql_fixture_before()
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        db_bytes = self.db.read_bytes()
        history = self.root / "query-history.json"

        def draft(tree):
            return sql_document(tree)

        prefix = "SELECT "
        applied = "SELECT COALESCE("
        entry = [*query_steps("")[:4], {"t": 4.8, "type": "paste", "text": prefix}]
        typed = [*entry, type_text(5.6, "coa")]
        offered = self.replay(typed, until=6.6)
        self.assertEqual(draft(offered), prefix + "coa")
        self.expect_rendered(offered, text="COALESCE", within="sql-completion-item-0")
        self.assertFalse(visible(offered, text="COALESCE(", within="sql-completion"))

        accepted = [*typed, key(7.0, "Tab")]
        selected = self.replay(accepted, until=7.7)
        self.assertEqual(draft(selected), applied)
        self.assertFalse(visible(selected, key="sql-completion"))
        self.assertFalse(visible(selected, key="result-workspace"))

        undo = [*accepted, key(8.0, "z", cmd=True)]
        restored = self.replay(undo, until=8.7)
        self.assertEqual(draft(restored), prefix + "coa")
        self.assertFalse(visible(restored, key="sql-completion"))
        self.assertFalse(visible(restored, key="result-workspace"))
        self.assertFalse(history.exists() and json.loads(history.read_text(encoding="utf-8")))

        suffix = "NULL, customer_name) FROM customers ORDER BY id;"
        statement = applied + suffix
        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
            expected = db.execute(statement).fetchall()
        result = self.replay([
            *undo, {**key(9.1, "z", cmd=True), "shift": True},
            {"t": 9.9, "type": "paste", "text": suffix},
            tap(10.8, "sql-run"),
        ], until=12.9)
        self.assertEqual(draft(result), statement)
        self.assertFalse(visible(result, key="query-error-message"))
        for row, (name,) in enumerate(expected):
            self.expect_rendered(result, text=name, within=f"result-cell-{row}-0")
        self.assertEqual([(item["success"], item["sql"].rstrip(";"))
                          for item in json.loads(history.read_text(encoding="utf-8"))],
                         [(True, statement.rstrip(";"))])
        self.assertEqual(self.sql_customer_rows(), original)
        self.assertEqual(self.db.read_bytes(), db_bytes)

    def test_native_sql_editor_tab_accepts_real_sqlite_from_completion(self):
        self.sql_fixture_before()
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        db_bytes = self.db.read_bytes()
        prefix = "SELECT customer_name FROM "
        candidate = "main.customers"
        selected = prefix + candidate
        suffix = " ORDER BY id;"
        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
            expected = db.execute(selected + suffix).fetchall()
        typed = [*query_steps("")[:4], {"t": 4.8, "type": "paste", "text": prefix},
                 type_text(5.6, "cust")]
        offered = self.replay(typed, until=6.6)
        self.expect_rendered(offered, text=candidate, within="sql-completion-item-0")

        accepted = [*typed, key(7.0, "Tab")]
        result = self.replay([*accepted, {"t": 7.65, "type": "paste", "text": suffix},
                              tap(8.85, "sql-run")], until=10.8)
        self.assertFalse(visible(result, key="sql-completion"))
        self.assertFalse(visible(result, key="query-error-message"))
        for row, (name,) in enumerate(expected):
            self.expect_rendered(result, text=name, within=f"result-cell-{row}-0")
        history = json.loads((self.root / "query-history.json").read_text(encoding="utf-8"))
        self.assertEqual([(item["success"], item["sql"].rstrip(";")) for item in history],
                         [(True, (selected + suffix).rstrip(";"))])
        self.assertEqual(self.db.read_bytes(), db_bytes)

    def test_native_settings_quote_policy_controls_same_live_sqlite_worksheet(self):
        self.sql_fixture_before()
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        settings = self.root / "settings.json"
        settings.write_text(json.dumps({"ui": {"language": "en"}, "keep": 17}), encoding="utf-8")
        before = self.db.read_bytes()
        trigger = "settings-completion-quote-policy-trigger"
        sql = "SELECT customer_name FROM cust"
        ctrl_space = {"type": "key", "name": " ", "code": "Space", "base": " ", "ctrl": True}

        def assert_draft(tree):
            expect_sql_document(self, tree, sql)
            self.assertFalse(visible(tree, key="result-workspace"))

        route = [*query_steps("")[:4], {"t": 4.8, "type": "paste", "text": sql},
                 {"t": 5.45, **ctrl_space}]
        defaults = self.replay(route, until=6.0)
        assert_draft(defaults)
        self.expect_rendered(defaults, text="main.customers", within="sql-completion-item-0")
        self.assertNotIn("editorCompletionQuotePolicy", json.loads(settings.read_text()))

        def change(option):
            return [*route, key(6.1, "Escape"), tap(6.7, "rail-settings"),
                    tap(7.5, "settings-nav-editor"), tap(8.5, trigger),
                    key(8.75, "Escape"), key(9.0, "Enter"), tap(9.4, option),
                    tap(10.3, "settings-back"), tap(11.3, "sql-editor-scroll"),
                    key(11.8, "End"), {"t": 12.4, **ctrl_space}]

        for mode, index in [("always", "option2"), ("both", "option1")]:
            changed = self.replay(change(index), until=13.4)
            assert_draft(changed)
            self.expect_rendered(changed, text='"main"."customers"', within="sql-completion-item-0")
            self.assertEqual(visible(changed, text="main.customers", within="sql-completion-item-1"),
                             mode == "both")
            self.assertEqual(json.loads(settings.read_text()), {
                "ui": {"language": "en"}, "keep": 17, "editorCompletionQuotePolicy": mode,
            })
        reopened = self.replay(route, until=6.0)
        assert_draft(reopened)
        self.expect_rendered(reopened, text='"main"."customers"', within="sql-completion-item-0")
        self.expect_rendered(reopened, text="main.customers", within="sql-completion-item-1")
        self.assertEqual(self.db.read_bytes(), before)

    def test_real_native_query_secondary_menu_comment_format_and_favorite_review(self):
        """The actual menu, not the old callback port: edit, format and exact favorite."""
        original = self.sql_fixture_before()
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        settings = self.root / "settings.json"
        settings.write_text(json.dumps({"ui": {"language": "en", "themeMode": "light"}}), encoding="utf-8")
        before = tuple(p.read_bytes() for p in (self.db, self.store, settings))
        favorites = self.root / "favorites"
        menu = lambda at: {"t": at, "type": "secondary-click", "key": "sql-editor-scroll"}
        pick = lambda at, index: tap(at, f"query-document-context-item{index}")
        route = query_steps("")[:4]

        doc = "SELECT 1;\n\nSELECT 2;"
        edited = self.replay([*route, {"t": 4.8, "type": "paste", "text": doc},
                              menu(5.7), pick(6.5, 3), menu(7.3), pick(8.0, 8),
                              key(9.2, "z", cmd=True)], until=10.5,
                             checkpoints=(6.2, 8.8), timeout=120)
        opened, commented = [
            json.loads((self.root / f"tree.{i}.json").read_bytes()) for i in range(2)
        ]
        for index in (0, 1, 2, 3, 5, 6, 7, 8, 10):
            self.expect_rendered(opened, key=f"query-document-context-item{index}")
        expect_sql_document(self, commented, "-- SELECT 1;\n\n-- SELECT 2;")
        expect_sql_document(self, edited, doc)
        self.assertFalse(visible(edited, key="query-document-context-menu"))

        # Same exact formatting oracle as the existing keyboard journey.
        formatted = self.replay([*route, {"t": 4.8, "type": "paste", "text": "select  1;"},
                                 menu(5.7), pick(6.5, 7)], until=8.7, timeout=120)
        expect_sql_document(self, formatted, "SELECT\n  1;")

        sql = "  SELECT 2  "
        review = [*route, {"t": 4.8, "type": "paste", "text": sql},
                  menu(5.7), pick(6.5, 3), menu(7.3), pick(8.0, 10)]
        cancelled = self.replay([*review, key(9.4, "Escape")], until=10.4,
                                checkpoints=(9.0,), timeout=120)
        captured = json.loads((self.root / "tree.0.json").read_bytes())
        self.expect_rendered(captured, key="query-favorite-dialog")
        preview, = [n for n in captured["elements"]
                    if n.get("key") == "query-favorite-sql" and not n.get("exiting")]
        self.assertEqual(preview["label"], sql.strip())
        self.assertFalse(visible(cancelled, key="query-favorite-dialog"))
        expect_sql_document(self, cancelled, sql)
        self.assertFalse(list(favorites.glob("*.sql")), "cancel did not store SQL")

        title = "Context-owned SQLite selection"
        saved = self.replay([*review, {"t": 9.3, "type": "paste", "text": title},
                             tap(10.0, "query-favorite-save")], until=11.3, timeout=120)
        expect_sql_document(self, saved, sql)
        self.assertFalse(visible(saved, key="query-favorite-dialog"))
        paths = list(favorites.glob("*.sql"))
        self.assertEqual(len(paths), 1)
        text = paths[0].read_text(encoding="utf-8")
        self.assertIn(f"-- title: {title}\n", text)
        self.assertIn("-- connectionId: e2e-sqlite\n", text)
        self.assertTrue(text.endswith(sql.strip() + "\n"))

        for tree in (edited, formatted, cancelled, saved):
            self.assertFalse(visible(tree, key="result-workspace"))
        self.assertFalse((self.root / "query-history.json").exists())
        self.assertEqual(tuple(p.read_bytes() for p in (self.db, self.store, settings)), before)
        self.assertEqual(self.sql_customer_rows(), original)

    def test_real_native_query_secondary_menu_runs_only_the_reviewed_selection(self):
        original = self.sql_fixture_before()
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": "light"}}), encoding="utf-8")
        before = self.db.read_bytes()
        selected = "SELECT '选中;值' AS picked"
        sql = (selected + " UNION ALL SELECT 'unselected sibling';\n"
               "UPDATE customers SET customer_name='unselected-write' WHERE id=1;")
        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
            expected = db.execute(selected).fetchone()[0]
        actions = [*query_steps("")[:4], {"t": 4.8, "type": "paste", "text": sql},
                   tap(6.0, "sql-find-open"), *fill(6.5, "sql-find-input", selected),
                   tap(8.0, "sql-find-next"), key(8.5, "Escape"),
                   {"t": 9.2, "type": "secondary-click", "key": "sql-editor-scroll"},
                   tap(10.2, "query-document-context-item6")]
        tree = self.replay(actions, until=13.2, checkpoints=(9.9,), timeout=120)
        menu = json.loads((self.root / "tree.0.json").read_bytes())
        self.expect_rendered(menu, key="query-document-context-item6")
        self.assertFalse(visible(menu, key="result-workspace"))
        self.expect_rendered(tree, text=expected, within="result-workspace")
        self.expect_result_grid_shape(tree, 1, 1)
        self.assertFalse(visible(tree, text="unselected sibling", within="result-workspace"))
        expect_sql_document(self, tree, sql)
        history = json.loads((self.root / "query-history.json").read_text(encoding="utf-8"))
        self.assertEqual([(row["success"], row["sql"]) for row in history], [(True, selected)])
        self.assertEqual(self.sql_customer_rows(), original)
        self.assertEqual(self.db.read_bytes(), before)

    def test_native_sql_editor_executes_only_exact_selection_with_literal_semicolon(self):
        original = self.sql_fixture_before()
        selected = "SELECT '选中;值' AS picked"
        sql = (selected + " UNION ALL SELECT 'unselected sibling';\n"
               "UPDATE customers SET customer_name='unselected-write' WHERE id=1;")
        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
            expected = db.execute(selected).fetchone()[0]
        actions = [
            *query_steps(sql)[:-1],
            tap(9.0, "sql-find-open"), *fill(9.5, "sql-find-input", selected),
            tap(11.0, "sql-find-next"), key(11.5, "Escape"), tap(12.0, "sql-run"),
        ]
        tree = self.replay(actions, until=14.4)
        self.expect_rendered(tree, text=expected, within="result-workspace")
        self.expect_result_grid_shape(tree, 1, 1)
        self.assertFalse(visible(tree, text="unselected sibling", within="result-workspace"))
        self.assertEqual(self.sql_customer_rows(), original)

    def _expect_focused_find_textbox(self, tree, expected_text):
        # The Find field wrapper owns the scope, not the native text focus.
        self.expect_rendered(tree, key="sql-find-input", within="sql-find-bar")
        owner = [n for n in tree["elements"]
                 if n.get("key") == "sql-find-input" and not n.get("exiting")]
        self.assertEqual(len(owner), 1, "expected one live Find field owner")
        focus = [n for n in tree["elements"]
                 if n.get("role") == "textbox" and n.get("focused")]
        self.expect_rendered({**tree, "elements": [*owner, *focus]},
                             key="input", text=expected_text, within="sql-find-input")

    def test_editor_literal_find_passive_marks_preserve_shape_focus_and_original_selection(self):
        """Typing updates passive highlights; only Next changes the real selection."""
        self.sql_fixture_before()
        settings = self.root / "settings.json"
        settings.write_text('{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8")
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        self.store.chmod(0o600)
        self.addCleanup(self.db.chmod, 0o600)
        self.db.chmod(0o400)
        db_bytes = self.db.read_bytes()
        sql = "SELECT 'FI' AS upper_tag, 'ﬃ' AS lig_tag, 'first' AS long_tag;\nSELECT 'fi' AS exact_tag;"
        entry = [*query_steps("")[:4], {"t": 4.8, "type": "paste", "text": sql},
                 tap(7.3, "sql-find-open")]

        def editing_shape(tree):
            editor = next(node for node in tree["elements"]
                          if node.get("key") == "query-code-editor" and not node.get("exiting"))
            textbox = next(node for node in tree["elements"]
                           if node.get("label") == "SQL" and node.get("role") == "textbox"
                           and not node.get("exiting"))
            return editor["path"], editor["rect"], textbox.get("text")

        empty = self.replay(entry, until=8.0)
        expect_sql_document(self, empty, sql)
        typed = [*entry, type_text(8.25, "fi")]
        passive = self.replay(typed, until=9.1)
        expect_sql_document(self, passive, sql)
        self.assertEqual(editing_shape(passive), editing_shape(empty))
        self._expect_focused_find_textbox(passive, "fi")
        self.assertFalse(visible(passive, key="result-workspace"))

        toggles = [*typed, tap(9.4, "sql-find-match-case"), tap(9.95, "sql-find-whole-word")]
        narrowed = self.replay(toggles, until=10.55)
        expect_sql_document(self, narrowed, sql)
        self.assertEqual(editing_shape(narrowed), editing_shape(empty))

        next_hit = [*toggles, tap(10.85, "sql-find-next")]
        selected = self.replay(next_hit, until=11.55)
        expect_sql_document(self, selected, sql)
        self.assertEqual(editing_shape(selected), editing_shape(empty))

        dismissed = self.replay([*next_hit, key(11.8, "Escape")], until=12.5)
        expect_sql_document(self, dismissed, sql)
        self.assertTrue(sql_textbox_focused(dismissed))
        self.assertFalse(visible(dismissed, key="result-workspace"))
        history = self.root / "query-history.json"
        self.assertFalse(history.exists() and json.loads(history.read_text(encoding="utf-8")))
        self.assertEqual(self.db.read_bytes(), db_bytes)

    def test_editor_literal_find_passive_marks_follow_the_real_scroll_viewport(self):
        self.sql_fixture_before()
        (self.root / "settings.json").write_text(
            '{"editorFontSize":14,"editorFontFamily":"monospace",'
            '"ui":{"language":"en","themeMode":"light"}}',
            encoding="utf-8",
        )
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        self.addCleanup(self.db.chmod, 0o600)
        self.db.chmod(0o400)
        db_bytes = self.db.read_bytes()
        sql = ("SELECT 'needle' AS first_tag;\n" + "".join(f"-- gap line {i}\n" for i in range(90))
               + "SELECT 'needle' AS last_tag;")
        entry = [*query_steps("")[:4], {"t": 4.8, "type": "paste", "text": sql},
                 key(6.0, "Home", cmd=True), tap(7.0, "sql-find-open"), type_text(8.0, "needle")]
        artifact_dir = self.artifacts or self.root
        artifact_dir.mkdir(parents=True, exist_ok=True)
        before_snap = artifact_dir / "query-find-first-viewport.png"
        after_snap = artifact_dir / "query-find-scrolled-viewport.png"
        before = self.replay(entry, until=9.0, size="960x640", theme="light", snap=before_snap)
        expect_sql_document(self, before, sql)
        self.expect_rendered(before, key="query-code-editor")
        editor_input = next(
            node for node in before["elements"]
            if node.get("key") == "input" and node.get("text") == sql
            and not node.get("exiting")
        )
        self.assertEqual(editor_input["textStyle"]["size"], 14.0)
        self.assertAlmostEqual(editor_input["textStyle"]["lineHeight"], 19.6, delta=0.1)
        self._expect_focused_find_textbox(before, "needle")
        self.assertEqual(sql_selection(before), [])
        gutter_top = self._settled_rect(before, "gutter-numbers")[1]

        scroll = {
            "t": 9.2,
            "type": "wheel",
            "key": "query-editor-draft-1-scroll-anchor",
            "dy": -1600,
            "precise": False,
            "notch": True,
        }
        after = self.replay(
            [*entry, scroll],
            until=10.7,
            size="960x640",
            theme="light",
            snap=after_snap,
            trace=artifact_dir / "query-find-scroll-trace.jsonl",
        )
        expect_sql_document(self, after, sql)
        self.expect_rendered(after, key="query-code-editor")
        self.assertLess(self._settled_rect(after, "gutter-numbers")[1], gutter_top - 500)
        self._expect_focused_find_textbox(after, "needle")
        self.assertEqual(sql_selection(after), [])
        self.assertFalse(visible(after, key="result-workspace"))
        self.assertEqual(self.db.read_bytes(), db_bytes)

    def test_native_sql_editor_find_dock_is_opt_in_then_focuses_next_and_escapes(self):
        """The live Query dock is scoped and search never runs or edits a draft."""
        self.sql_fixture_before()
        # Writable SQLite connections initialize WAL when opened. This
        # no-execution Find journey must use the real read-only profile
        # before taking its exact database-byte witness.
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        db_bytes = self.db.read_bytes()
        sql = "SELECT '中文';\nSELECT '中文';"
        prefix = query_steps(sql)[:-1]
        prefix[-1] = {"t": 4.8, "type": "paste", "text": sql}
        prefix.extend([key(5.8, "Home", cmd=True), key(6.2, "Home")])
        idle = self.replay(prefix, until=6.7)
        self.expect_rendered(idle, key="sql-find-open")
        self.assertFalse(visible(idle, key="sql-find-bar"))
        idle_box = self._settled_rect(idle, "sql-editor-scroll")

        opened = [*prefix, key(6.8, "f", cmd=True),
                  type_text(7.4, "中文"), key(7.9, "Enter", cmd=True),
                  key(8.3, "Enter")]
        first = self.replay(opened, until=8.9)
        expect_sql_document(self, first, sql)
        self.assertFalse(visible(first, key="result-workspace"))
        self.assertEqual(self._settled_rect(first, "sql-editor-scroll")[1], idle_box[1])
        y, height = self._settled_rect(first, "sql-find-bar")[1::2]
        self.assertAlmostEqual(y+height, idle_box[1] + idle_box[3], delta=.1)
        self.assertAlmostEqual(height, 52.0, delta=.1)

        next_actions = [*opened, key(9.0, "F3")]
        second = self.replay(next_actions, until=9.55)
        expect_sql_document(self, second, sql)

        restored = self.replay([*next_actions, key(9.6, "Escape")], until=10.3)
        self.assertFalse(visible(restored, key="sql-find-bar"))
        self.assertEqual(self._settled_rect(restored, "sql-editor-scroll"), idle_box)
        self.assertTrue(sql_textbox_focused(restored))
        expect_sql_document(self, restored, sql)
        self.assertFalse(visible(restored, key="result-workspace"))
        history = self.root / "query-history.json"
        self.assertFalse(history.exists() and json.loads(history.read_text(encoding="utf-8")))
        self.assertEqual(self.db.read_bytes(), db_bytes)
        for suffix in ("-wal", "-shm", "-journal"):
            self.assertFalse(self.db.with_name(self.db.name + suffix).exists())

        replaced_second = self.replay([
            *next_actions, key(9.6, "Escape"),
            {"t": 10.0, "type": "paste", "text": "X"},
        ], until=10.7)
        expect_sql_document(self, replaced_second, "SELECT '中文';\nSELECT 'X';")

    def test_native_sql_editor_caret_keeps_literal_semicolon_and_ignores_other_write(self):
        original = self.sql_fixture_before()
        statement = "SELECT '保留;微笑' AS picked;"
        sql = ("UPDATE customers SET customer_name='unselected-write' WHERE id=2;\n"
               "/* ; not a separator */ " + statement)
        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
            expected = db.execute(statement).fetchone()[0]
        actions = [*query_steps(sql)[:-1], key(9.7, "Enter", cmd=True)]
        tree = self.replay(actions, until=12.3)
        self.expect_rendered(tree, text=expected, within="result-workspace")
        self.expect_result_grid_shape(tree, 1, 1)
        self.assertEqual(self.sql_customer_rows(), original)

    def test_native_sql_editor_key_navigation_selects_and_runs_only_visible_line(self):
        """Real Home/End/arrow/Shift and a painted selection, no Find injection."""
        original = self.sql_fixture_before()
        selected = "SELECT '键盘;👩‍👩‍👧‍👧' AS picked"
        sql = ("UPDATE customers SET customer_name='must-not-run-left' WHERE id=1;\n"
               + selected + "\n"
               "UPDATE customers SET customer_name='must-not-run-right' WHERE id=2;")
        prefix = query_steps(sql)[:-1]
        prefix[-1] = {"t": 4.8, "type": "paste", "text": sql}
        select = [
            *prefix, key(6.0, "Home"), key(6.4, "Up"),
            key(6.8, "Right"), key(7.2, "Left"), key(7.6, "End"),
            {"t": 8.1, "type": "key", "name": "Home", "shift": True},
        ]
        highlighted = self.replay(select, until=8.8)
        expect_sql_document(self, highlighted, sql)
        self.assertFalse(visible(highlighted, key="result-workspace"))

        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
            expected = db.execute(selected).fetchone()[0]
        result = self.replay([*select, key(9.1, "Enter", cmd=True)], until=11.7)
        self.expect_rendered(result, text=expected, within="result-cell-0-0")
        self.assertEqual(self.sql_customer_rows(), original)
        history = json.loads((self.root / "query-history.json").read_text(encoding="utf-8"))
        self.assertEqual([(item["success"], item["sql"].rstrip(";")) for item in history],
                         [(True, selected)])

    def test_native_sql_editor_refuses_a_multi_statement_selection_without_writing(self):
        original = self.sql_fixture_before()
        sql = "SELECT 1; UPDATE customers SET customer_name='must-not-run' WHERE id=1;"
        tree = self.replay([
            *query_steps(sql)[:-1], key(8.3, "a", cmd=True), tap(9.2, "sql-run"),
        ], until=10.8)
        self.expect_rendered(tree, key="result-message-text",
                             text="Select one SQL statement before running.")
        self.assertFalse(visible(tree, key="result-workspace"))
        self.assertEqual(self.sql_customer_rows(), original)

    def test_native_sql_editor_refuses_incomplete_input_without_executing_valid_prefix(self):
        original = self.sql_fixture_before()
        sql = ("UPDATE customers SET customer_name='must-not-run' WHERE id=1;\n"
               "SELECT 'unfinished;仍未关闭")
        tree = self.replay([*query_steps(sql)[:-1], tap(9.2, "sql-run")], until=11)
        self.expect_rendered(tree, key="result-message-text",
                             text="Query failed: The SQLite statement is not complete.")
        self.assertFalse(visible(tree, key="result-workspace"))
        self.assertEqual(self.sql_customer_rows(), original)


    def test_legacy_sqlite_script_shows_separate_result_sets(self):
        """Migrate sqlite.ts multiple statements and verify both result tabs."""
        fixture(self.store, self.db)
        with closing(sqlite3.connect(self.db)) as db:
            with db:
                db.executescript("CREATE TABLE users(name TEXT); "
                                 "CREATE TABLE posts(title TEXT); "
                                 "INSERT INTO users VALUES ('Ada'), ('Lin'); "
                                 "INSERT INTO posts VALUES ('One'), ('Two'), ('Three');")
        statements = ("SELECT COUNT(*) AS users_total FROM users",
                      "/* ; not a separator */ SELECT COUNT(*) AS posts_total FROM posts")

        def counts():
            with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
                return tuple(db.execute(sql).fetchone()[0] for sql in statements)

        expected = counts()
        self.assertNotEqual(*expected)
        script = ";\n".join(statements) + ";"

        def replay_into_editor(sql):
            steps = query_steps(sql)[:-1]
            steps[-1] = {"t": 5, "type": "paste", "text": sql}
            return steps

        actions = [*replay_into_editor(script), tap(7, "sql-run-script")]

        def expect_tab(tree, chosen):
            for ident in (1, 2):
                self.expect_rendered(tree, key=f"query-result-tab-{ident}")
            names = ("users_total", "posts_total")
            self.expect_rendered(tree, text=names[chosen], within="result-data-grid-header")
            self.assertFalse(visible(tree, text=names[1-chosen], within="result-data-grid-header"))
            self.expect_rendered(tree, text=str(expected[chosen]), within="result-cell-0-0")
            self.expect_result_grid_shape(tree, 1, 1)

        expect_tab(self.replay(actions, until=9.5), 0)
        second = [*actions, tap(9.8, "query-result-label-2")]
        expect_tab(self.replay(second, until=11), 1)
        expect_tab(self.replay([*second, tap(11.3, "query-result-label-1")], until=12.6), 0)

        mixed = statements[0] + "; DELETE FROM posts;"
        blocked = self.replay([*replay_into_editor(mixed), tap(7, "sql-run-script")], until=9.5)
        self.expect_rendered(blocked, text="The SQLite script may contain only SELECT statements.",
                             within="query-notice")
        self.assertFalse(visible(blocked, key="result-workspace"))
        self.assertEqual(counts(), expected)

    def test_editor_replace_first_seeks_then_only_plain_enter_replaces_the_current_match(self):
        original_rows = self.sql_fixture_before()
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        self.store.chmod(0o600)
        self.addCleanup(self.db.chmod, 0o600)
        self.db.chmod(0o400)
        original_bytes = self.db.read_bytes()
        sql = "SELECT 'cat' AS first_value, 'cat' AS second_value;"
        before = [
            *query_steps(sql)[:-1], tap(8.3, "sql-find-open"),
            *fill(8.9, "sql-find-input", "cat"),
            *fill(9.7, "sql-replace-input", "dog"),
            tap(10.8, "sql-replace-current"),
        ]
        selected = self.replay(before, until=11.4)
        expect_sql_document(self, selected, sql)
        self.assertFalse(visible(selected, key="result-workspace"))
        history_path = self.root / "query-history.json"
        self.assertEqual(json.loads(history_path.read_bytes()) if history_path.exists() else [],
                         [], "seeking never executes")
        replace = [
            *before, tap(11.4, "sql-replace-input"),
            key(11.8, "Enter", cmd=True),
            key(12.2, "Enter"),
        ]
        changed = self.replay(replace, until=12.8)
        expect_sql_document(self, changed, sql.replace("cat", "dog", 1))
        self.assertFalse(visible(changed, key="result-workspace"))

        run = self.replay([
            *replace, key(12.8, "Escape"), key(13.15, "Left"), tap(13.6, "sql-run"),
        ], until=15.5)
        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
            expected = db.execute(sql.replace("cat", "dog", 1)).fetchone()
        self.assertEqual(expected, ("dog", "cat"))
        for index, value in enumerate(expected):
            self.expect_rendered(run, text=value, within=f"result-cell-0-{index}")
        self.assertEqual(self.sql_customer_rows(), original_rows)
        self.assertEqual(self.db.read_bytes(), original_bytes)
        self.assertEqual(len(json.loads(history_path.read_bytes())), 1)

    def test_editor_find_buttons_wrap_sole_and_overlapping_matches_without_editing_sqlite(self):
        original_rows = self.sql_fixture_before()
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        self.store.chmod(0o600)
        self.addCleanup(self.db.chmod, 0o600)
        self.db.chmod(0o400)
        original_db = self.db.read_bytes()

        def editor(sql):
            events = query_steps(sql)[:-1]
            events[-1] = {"t": 4.8, "type": "paste", "text": sql}
            return events

        sole = "SELECT '猫';"
        selected = [
            *editor(sole), key(6.3, "End"), key(6.7, "Left"), key(7.1, "Left"),
            {**key(7.5, "Left"), "shift": True}, tap(8.1, "sql-find-open"),
        ]
        before = self.replay(selected, until=8.65)
        self.expect_rendered(before, text="猫", within="sql-find-input")
        expect_sql_document(self, before, sole)
        wrapped = self.replay([
            *selected, tap(8.9, "sql-find-next"), key(9.4, "Escape"),
            {**key(9.9, "Left"), "shift": True},
        ], until=10.45)
        # Find remounts the sole match as a forward range. Shift+Left now
        # collapses it rather than extending a backward range over the quote.
        expect_sql_document(self, wrapped, sole)
        self.assertTrue(sql_textbox_focused(wrapped))
        self.assertFalse(visible(wrapped, key="sql-find-bar"))

        overlap = "SELECT 'aabbbba' AS overlap;"
        find = [
            *editor(overlap), key(6.3, "End"), {**key(6.8, "Home"), "shift": True},
            tap(7.5, "sql-find-open"), *fill(8.15, "sql-find-input", "bb"),
        ]
        first = self.replay([*find, tap(9.2, "sql-find-next")], until=9.85)
        last = self.replay([*find, tap(9.2, "sql-find-prev")], until=9.85)
        for scene in (first, last):
            self.expect_rendered(scene, text="bb", within="sql-find-input")
            expect_sql_document(self, scene, overlap)
        for scene in (before, wrapped, first, last):
            self.assertFalse(visible(scene, key="result-workspace"))
        history = self.root / "query-history.json"
        self.assertFalse(history.exists() and json.loads(history.read_text(encoding="utf-8")))
        self.assertEqual(self.sql_customer_rows(), original_rows)
        self.assertEqual(self.db.read_bytes(), original_db)

    def test_editor_find_close_corner_stays_clickable_at_wide_and_narrow_width_in_both_themes(self):
        original_rows = self.sql_fixture_before()
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        self.store.chmod(0o600)
        self.addCleanup(self.db.chmod, 0o600)
        self.db.chmod(0o400)
        original_db = self.db.read_bytes()

        sql = "SELECT 'xcat' AS prefix, 'cat' AS standalone;"
        enter = query_steps(sql)[:-1]
        enter[-1] = {"t": 4.8, "type": "paste", "text": sql}
        find = [*enter, key(6.35, "f", cmd=True),
                {"t": 6.85, "type": "paste", "text": "cat"}]
        settings = self.root / "settings.json"
        dock_colors = {}
        for theme in ("light", "dark"):
            settings.write_text(json.dumps({"ui": {"language": "en", "themeMode": theme}}), encoding="utf-8")
            settings.chmod(0o600)
            for size in ("1440x900", "720x640"):
                with self.subTest(theme=theme, size=size):
                    opened = self.replay(find, until=7.4, size=size)
                    dock = self._settled_rect(opened, "sql-find-bar")
                    dock_colors[theme, size] = next(n["fill"] for n in opened["elements"]
                                                    if n.get("key") == "sql-find-bar" and not n.get("exiting"))
                    first = self._settled_rect(opened, "sql-find-conditions-scroll")
                    field = self._settled_rect(opened, "sql-find-input")
                    replace = self._settled_rect(opened, "sql-replace-input")
                    close = self._settled_rect(opened, "sql-find-close")
                    button = next(n for n in opened["elements"]
                                  if n.get("key") == "sql-find-close" and not n.get("exiting"))
                    self.assertEqual(button["role"], "button")
                    self.assertEqual(button["label"], "Close find")
                    self.assertTrue(button["focusable"])
                    self.expect_rendered(opened, text="×", within="sql-find-close")
                    self.expect_rendered(opened, text="cat", within="sql-find-input")
                    self.assertEqual(close[2:], [20.0, 20.0])
                    self.assertAlmostEqual(dock[0] + dock[2] - close[0] - close[2], 6.0, delta=.5)
                    self.assertGreaterEqual(close[0] - first[0] - first[2], 5.5)
                    self.assertAlmostEqual(close[1] + close[3] / 2, field[1] + field[3] / 2, delta=1.01)
                    self.assertLess(close[1] + close[3], replace[1])
                    self.assertFalse(visible(opened, key="result-workspace"))

                    if size == "720x640":
                        right = first[0] + first[2]
                        # Raw shape, since it is allowed to begin outside the
                        # visible scroll viewport before a wheel.
                        whole = next(n["rect"] for n in opened["elements"]
                                     if n.get("key") == "sql-find-whole-word" and not n.get("exiting"))
                        self.assertGreater(whole[0] + whole[2], right)
                        wheel = {"t": 7.65, "type": "wheel", "key": "sql-find-conditions-scroll", "dx": -500}
                        physical_close = {"t": 8.3, "type": "tap", "x": close[0] + close[2] / 2,
                                          "y": close[1] + close[3] / 2}
                        closed = self.replay([*find, wheel, physical_close], until=8.95, size=size)
                        self.assertFalse(visible(closed, key="sql-find-bar"))
                        self.assertFalse(visible(closed, key="result-workspace"))
                        self.assertTrue(sql_textbox_focused(closed))

        for size in ("1440x900", "720x640"):
            self.assertNotEqual(dock_colors["light", size], dock_colors["dark", size])
        history = self.root / "query-history.json"
        self.assertFalse(history.exists() and json.loads(history.read_bytes()))
        self.assertEqual(self.sql_customer_rows(), original_rows)
        self.assertEqual(self.db.read_bytes(), original_db)

    def test_editor_long_paste_and_find_input_preserve_document_and_undo_on_read_only_sqlite(self):
        original_rows = self.sql_fixture_before()
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        self.store.chmod(0o600)
        self.addCleanup(self.db.chmod, 0o600)
        self.db.chmod(0o400)
        before = self.db.read_bytes()

        prefix = "-- original draft"
        tail = "-- last pasted row 120: 猫"
        text = "".join(f"\n-- pasted row {i:03}" for i in range(2, 120)) + "\n" + tail
        route = [*query_steps("")[:4], {"t": 4.8, "type": "paste", "text": prefix}]
        pasted = [*route, {"t": 5.75, "type": "paste", "text": text}]
        revealed = self.replay(pasted, until=6.6)

        expected = prefix + text
        expect_sql_document(self, revealed, expected)
        self.assertTrue(sql_textbox_focused(revealed))
        self.expect_rendered(revealed, key="query-code-editor")

        # Paste into a real Find input. It must retain its own text without
        # changing the SQL document.
        field_text = "not-in-the-document"
        into_find = self.replay([
            *pasted, key(7.7, "f", cmd=True), {"t": 8.25, "type": "paste", "text": field_text},
        ], until=8.9)
        self.expect_rendered(into_find, text=field_text, within="sql-find-input")
        expect_sql_document(self, into_find, expected)

        undone = self.replay([*pasted, key(6.85, "z", cmd=True)], until=7.45)
        expect_sql_document(self, undone, prefix)
        for scene in (revealed, into_find, undone):
            self.assertFalse(visible(scene, key="result-workspace"))
        history = self.root / "query-history.json"
        self.assertFalse(history.exists() and json.loads(history.read_bytes()))
        self.assertEqual(self.sql_customer_rows(), original_rows)
        self.assertEqual(self.db.read_bytes(), before)

    def test_editor_literal_escape_search_selects_across_lines_and_replaces_real_sql(self):
        original_rows = self.sql_fixture_before()
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        self.store.chmod(0o600)
        self.addCleanup(self.db.chmod, 0o600)
        self.db.chmod(0o400)
        original_bytes = self.db.read_bytes()
        sql = "SELECT '猫' AS first_tag,\n\t'猫' AS second_tag;"
        enter = query_steps(sql)[:-1]
        enter[-1] = {"t": 4.8, "type": "paste", "text": sql}
        needle = r"猫' AS first_tag,\n\t'猫"
        find = [
            *enter, tap(8.3, "sql-find-open"),
            tap(8.9, "sql-find-input"), key(9.15, "a", cmd=True),
            {"t":9.4,"type":"paste","text":needle},
            tap(10.2, "sql-find-next"),
        ]
        selected = self.replay(find, until=10.6)
        # The Rune textbox tree exposes its rendered input glyph run and drops
        # horizontal spacing between adjacent runs; the following Replace
        # journey verifies the exact literal value through the resulting SQL.
        self.expect_rendered(selected, text=needle, within="sql-find-input")
        expect_sql_document(self, selected, sql)
        self.assertFalse(visible(selected, key="result-workspace"))

        run = self.replay([
            *find, tap(10.7, "sql-replace-input"), key(10.95, "a", cmd=True),
            {"t":11.2,"type":"paste","text":r"狗' AS first_tag,\r\n\t'猫"},
            tap(12.1, "sql-replace-current"),
            key(12.6, "Escape"), key(13.0, "Left"), tap(13.5, "sql-run"),
        ], until=15.4)
        expected_sql = sql.replace("猫", "狗", 1)
        expect_sql_document(self, run, expected_sql)
        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
            expected = db.execute(expected_sql).fetchone()
        self.assertEqual(expected, ("狗", "猫"))
        for index, value in enumerate(expected):
            self.expect_rendered(run, text=value, within=f"result-cell-0-{index}")
        self.assertEqual(self.sql_customer_rows(), original_rows)
        self.assertEqual(self.db.read_bytes(), original_bytes)
        history = json.loads((self.root / "query-history.json").read_bytes())
        self.assertEqual([row["sql"].rstrip(";") for row in history], [expected_sql.rstrip(";")])

    def test_editor_literal_match_case_replaces_the_original_ligature_only(self):
        original_rows = self.sql_fixture_before()
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        self.store.chmod(0o600)
        self.addCleanup(self.db.chmod, 0o600)
        self.db.chmod(0o400)
        original_bytes = self.db.read_bytes()
        sql = "SELECT 'FI' AS upper_tag, 'ﬃ' AS ligature_tag;"
        enter = query_steps(sql)[:-1]
        enter[-1] = {"t": 4.8, "type": "paste", "text": sql}
        find = [
            *enter, tap(8.3, "sql-find-open"), *fill(8.9, "sql-find-input", "fi"),
            tap(9.8, "sql-find-next"),
        ]
        folded = self.replay(find, until=10.4)
        self.expect_rendered(folded, key="sql-find-match-case")
        expect_sql_document(self, folded, sql)
        self.assertFalse(visible(folded, key="result-workspace"))

        exact = [*find, tap(10.8, "sql-find-match-case"), tap(11.3, "sql-find-next")]
        matched = self.replay(exact, until=11.9)
        expect_sql_document(self, matched, sql)

        run = self.replay([
            *exact, *fill(12.0, "sql-replace-input", "safe"),
            tap(13.2, "sql-replace-current"),
            key(13.8, "Escape"), key(14.2, "Left"), tap(14.6, "sql-run"),
        ], until=16.5)
        edited = sql.replace("ﬃ", "safe")
        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
            expected = db.execute(edited).fetchone()
        self.assertEqual(expected, ("FI", "safe"))
        for index, value in enumerate(expected):
            self.expect_rendered(run, text=value, within=f"result-cell-0-{index}")
        self.assertEqual(self.sql_customer_rows(), original_rows)
        self.assertEqual(self.db.read_bytes(), original_bytes)
        history = json.loads((self.root / "query-history.json").read_bytes())
        self.assertEqual([row["sql"].rstrip(";") for row in history], [edited.rstrip(";")])

    def test_editor_literal_whole_word_tabs_replace_all_and_undo_on_read_only_sqlite(self):
        original_rows = self.sql_fixture_before()
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        self.store.chmod(0o600)
        self.addCleanup(self.db.chmod, 0o600)
        self.db.chmod(0o400)
        original_db = self.db.read_bytes()
        sql = ("SELECT 'xcat' AS ascii_prefix, '猫cat' AS cjk_prefix, "
               "'cat_suffix' AS underline, 'cat' AS exact, 'cat-cat' AS punctuated, 'cat猫' AS cjk_suffix;")
        edited = sql.replace("'cat'", "'dog'").replace("'cat-cat'", "'dog-dog'")

        enter = query_steps(sql)[:-1]
        enter[-1] = {"t": 4.8, "type": "paste", "text": sql}
        find = [
            *enter, tap(8.3, "sql-find-open"), *fill(8.9, "sql-find-input", "cat"),
            tap(9.8, "sql-find-next"),
        ]
        substring = self.replay(find, until=10.4)
        self.expect_rendered(substring, key="sql-find-whole-word", within="sql-find-bar")
        expect_sql_document(self, substring, sql)
        checked = [*find, tap(10.8, "sql-find-whole-word"), tap(11.3, "sql-find-next")]
        first = self.replay(checked, until=12)
        expect_sql_document(self, first, sql)
        tabs = [n["key"] for n in first["elements"] if not n.get("exiting")
                and n.get("role") == "tab" and (n.get("key") or "").startswith("tab-")]
        self.assertEqual(len(tabs), 1)
        ax, ay, aw, ah = self._settled_rect(first, tabs[0])

        # Grow a second real Query draft while A's Find dock is open.
        other = [
            *checked, tap(12.4, "conn-toolbar-new-query"), tap(13.25, "sql-editor-scroll"),
            {"t": 13.7, "type": "paste", "text": sql}, tap(14.3, "sql-find-open"),
            *fill(14.9, "sql-find-input", "cat"), tap(15.8, "sql-find-next"),
        ]
        other_draft = self.replay(other, until=16.4)
        expect_sql_document(self, other_draft, sql)

        returned = [
            *other, {"t": 16.8, "type": "tap", "x": ax + min(8, aw/4), "y": ay+ah/2},
            tap(17.4, "sql-editor-scroll"), key(17.75, "Home"),
            tap(18.15, "sql-find-open"), tap(18.8, "sql-find-next"),
        ]
        return_a = self.replay(returned, until=19.3)
        expect_sql_document(self, return_a, sql)
        self.assertFalse(visible(return_a, key="result-workspace"))
        history_path = self.root / "query-history.json"
        self.assertFalse(history_path.exists() and json.loads(history_path.read_text(encoding="utf-8")))

        replace = [
            *checked, *fill(12.1, "sql-replace-input", "dog"),
            tap(13.2, "sql-replace-all"), key(13.8, "Escape"),
        ]
        changed = self.replay([*replace, key(14.25, "Left"), tap(14.7, "sql-run")], until=16.7)
        undone = self.replay([
            *replace, key(14.25, "z", cmd=True), key(14.65, "Left"), tap(15.1, "sql-run"),
        ], until=17.1)
        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as independent:
            expected_changed = independent.execute(edited).fetchone()
            expected_undone = independent.execute(sql).fetchone()
        self.assertEqual(expected_changed, ("xcat", "猫cat", "cat_suffix", "dog", "dog-dog", "cat猫"))
        self.assertEqual(expected_undone, ("xcat", "猫cat", "cat_suffix", "cat", "cat-cat", "cat猫"))
        for tree, expected in ((changed, expected_changed), (undone, expected_undone)):
            for col, text in enumerate(expected):
                self.expect_rendered(tree, text=text, within=f"result-cell-0-{col}")
        history = json.loads(history_path.read_text(encoding="utf-8"))
        self.assertCountEqual([item["sql"].rstrip(";") for item in history],
                              [edited.rstrip(";"), sql.rstrip(";")])
        self.assertTrue(all(item["success"] for item in history))
        self.assertEqual(self.db.read_bytes(), original_db)
        self.assertEqual(self.sql_customer_rows(), original_rows)
        for suffix in ("-wal", "-shm", "-journal"):
            self.assertFalse(self.db.with_name(self.db.name + suffix).exists())

    def test_native_sql_editor_manual_completion_from_empty_real_sqlite_prefix(self):
        original = self.sql_fixture_before()
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        before = self.db.read_bytes()
        # The actual window's named Space is text with Control. Preserve its
        # explicit physical code in the script; never synthesize text to open.
        ctrl_space = {"type": "key", "name": " ", "code": "Space", "base": " ", "ctrl": True}
        prefix = "SELECT customer_name FROM "
        candidate = "main.customers"
        route = [*query_steps("")[:4], {"t": 4.8, "type": "paste", "text": prefix.rstrip()},
                 {"t": 5.35, "type": "key", "name": " ", "code": "Space"}]

        def draft(tree, expected):
            expect_sql_document(self, tree, expected)
            self.assertFalse(visible(tree, key="result-workspace"))

        idle = self.replay(route, until=5.9)
        draft(idle, prefix)
        self.assertFalse(visible(idle, key="sql-completion"))

        offered = [*route, {"t": 6.05, **ctrl_space}]
        popup = self.replay(offered, until=6.65)
        draft(popup, prefix)
        self.expect_rendered(popup, text=candidate, within="sql-completion-item-0")
        accepted = [*offered, key(7.0, "Tab")]
        inserted = self.replay(accepted, until=7.65)
        draft(inserted, prefix + candidate)
        self.assertFalse(visible(inserted, key="sql-completion"))
        restored = self.replay([*accepted, key(7.85, "z", cmd=True)], until=8.45)
        draft(restored, prefix)
        self.assertFalse(visible(restored, key="sql-completion"))

        blocked = self.replay([*route, key(6.05, "f", cmd=True),
                               {"t": 6.65, **ctrl_space}], until=7.4)
        draft(blocked, prefix)
        self.expect_rendered(blocked, key="sql-find-input")
        self.assertFalse(visible(blocked, key="sql-completion"))

        self.assertEqual(self.sql_customer_rows(), original)
        self.assertEqual(self.db.read_bytes(), before)
        history = self.root / "query-history.json"
        self.assertFalse(history.exists() and json.loads(history.read_text(encoding="utf-8")))

    def test_editor_select_all_literal_matches_edits_only_selected_ranges_after_dock_close(self):
        rows = self.sql_fixture_before()
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        before = self.db.read_bytes()
        lines = ["SELECT 'cat' AS first_v,", "  'CAT' AS upper_v, 'xcat' AS embedded_v,", "  'cat' AS last_v;"]
        sql = "\n".join(lines)
        select_all = "sql-find-select-all-matches"
        def current_draft(tree):
            return sql_document(tree)

        opened = [*query_steps("")[:4], {"t": 4.8, "type": "paste", "text": sql},
                  tap(6.0, "sql-find-open"), *fill(6.65, "sql-find-input", "cat"),
                  tap(7.75, "sql-find-whole-word")]
        all_matches = [*opened, tap(8.4, select_all)]
        picked = self.replay(all_matches, until=9.1)
        self.assertEqual(current_draft(picked), sql)
        self.expect_rendered(picked, key="sql-add-cursor", within="sql-find-bar")
        self.assertAlmostEqual(self._settled_rect(picked, select_all)[1],
                               self._settled_rect(picked, "sql-find-prev")[1], delta=.2)
        self.assertEqual(current_draft(picked), sql)

        case_selected = [*all_matches, tap(9.3, "sql-find-match-case"), tap(9.8, select_all)]
        strict = self.replay(case_selected, until=10.5)
        self.assertEqual(current_draft(strict), sql)

        edited = [*case_selected, key(10.65, "Escape"),
                  {"t": 11.15, "type": "key", "name": "z", "code": "z"}]
        changed = self.replay(edited, until=11.8)
        self.assertEqual(current_draft(changed), sql.replace("'cat'", "'z'"))
        self.assertFalse(visible(changed, key="sql-find-bar"))
        undone = self.replay([*edited, key(11.95, "z", cmd=True)], until=12.6)
        self.assertEqual(current_draft(undone), sql)
        for tree in (picked, strict, changed, undone):
            self.assertFalse(visible(tree, key="result-workspace"))
        self.assertEqual(self.db.read_bytes(), before)
        self.assertEqual(self.sql_customer_rows(), rows)
        history = self.root / "query-history.json"
        self.assertFalse(history.exists() and json.loads(history.read_text(encoding="utf-8")))

    def test_editor_select_current_occurrences_uses_physical_mod_shift_l_and_current_selection(self):
        rows = self.sql_fixture_before()
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        before = self.db.read_bytes()
        lines = ["SELECT 'cat' AS first_v,", "  'cat' AS chosen,", "  'CAT' AS upper_v, 'xcat' AS embedded_v;"]
        sql = "\n".join(lines)
        toggle = {"type": "key", "name": "l", "code": "KeyL", "base": "l", "cmd": True, "shift": True}
        route = [
            *query_steps("")[:4], {"t": 4.8, "type": "paste", "text": sql},
            key(5.7, "Home", cmd=True),
            *(key(5.98 + i * .13, "Right") for i in range(11)),
            *({**key(7.55 + i * .16, "Left"), "shift": True} for i in range(3)),
        ]

        def draft(tree):
            return sql_document(tree)

        single = self.replay(route, until=8.2)
        self.assertEqual(draft(single), sql)

        expanded = [*route, {"t": 8.35, **toggle}]
        picked = self.replay(expanded, until=9.0)
        self.assertEqual(draft(picked), sql)
        self.assertFalse(visible(picked, key="sql-find-bar"))

        typed = [*expanded, {"t": 9.3, "type": "key", "name": "z", "code": "z"}]
        changed = self.replay(typed, until=9.95)
        self.assertEqual(draft(changed), sql.replace("cat", "z"))
        undone = self.replay([*typed, key(10.15, "z", cmd=True)], until=10.8)
        self.assertEqual(draft(undone), sql)

        find = self.replay([*route, key(8.35, "f", cmd=True), {"t": 8.9, **toggle}], until=9.55)
        self.expect_rendered(find, key="sql-find-input")
        self.assertEqual(draft(find), sql)
        for tree in (single, picked, changed, undone, find):
            self.assertFalse(visible(tree, key="result-workspace"))
        self.assertEqual(self.db.read_bytes(), before)
        self.assertEqual(self.sql_customer_rows(), rows)
        history = self.root / "query-history.json"
        self.assertFalse(history.exists() and json.loads(history.read_text(encoding="utf-8")))

    def test_editor_select_next_occurrence_uses_physical_mod_d_without_typing_or_running(self):
        rows = self.sql_fixture_before()
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        before = self.db.read_bytes()
        lines = ["SELECT 'cat' AS first_v,", " 'CAT' AS upper_v, 'xcat' AS embedded_v,",
                 " 'cat' AS middle_v,", " 'cat' AS last_v;"]
        sql = "\n".join(lines)
        mod_d = {"type": "key", "name": "d", "code": "KeyD", "base": "d", "cmd": True}
        route = [*query_steps("")[:4], {"t": 4.8, "type": "paste", "text": sql},
                 key(5.8, "Home"), *(key(6.05 + i * .14, "Right") for i in range(4))]

        def draft(tree):
            return sql_document(tree)

        expanded = [*route, {"t": 7.0, **mod_d}]
        word = self.replay(expanded, until=7.6)
        expect_sql_document(self, word, sql)

        wrapped = [*expanded, {"t": 7.8, **mod_d}]
        second = self.replay(wrapped, until=8.35)
        expect_sql_document(self, second, sql)

        all_equal = [*wrapped, {"t": 8.55, **mod_d}, {"t": 8.95, **mod_d}]
        third = self.replay(all_equal, until=9.5)
        expect_sql_document(self, third, sql)

        typed = [*all_equal, {"t": 9.7, "type": "key", "name": "z", "code": "z"}]
        changed = self.replay(typed, until=10.35)
        selected_replacement = sql.replace("'cat' AS first_v", "'z' AS first_v")
        selected_replacement = selected_replacement.replace("'cat' AS middle_v", "'z' AS middle_v")
        selected_replacement = selected_replacement.replace("'cat' AS last_v", "'z' AS last_v")
        self.assertEqual(draft(changed), selected_replacement)
        undone = self.replay([*typed, key(10.55, "z", cmd=True)], until=11.2)
        expect_sql_document(self, undone, sql)

        find = self.replay([*expanded, key(7.8, "f", cmd=True), {"t": 8.45, **mod_d}], until=9.15)
        self.expect_rendered(find, key="sql-find-input")
        goto = {"type": "key", "name": "g", "code": "KeyG", "base": "g", "cmd": True, "alt": True}
        go = self.replay([*expanded, {"t": 7.8, **goto}, {"t": 8.45, **mod_d}], until=9.15)
        self.expect_rendered(go, key="sql-goto-line-input")
        for tree in (find, go):
            expect_sql_document(self, tree, sql)
        for tree in (word, second, third, undone, find, go):
            self.assertEqual(draft(tree), sql)
        for tree in (word, second, third, changed, undone, find, go):
            self.assertFalse(visible(tree, key="result-workspace"))
        self.assertEqual(self.sql_customer_rows(), rows)
        self.assertEqual(self.db.read_bytes(), before)
        history = self.root / "query-history.json"
        self.assertFalse(history.exists() and json.loads(history.read_text(encoding="utf-8")))

    def test_editor_select_next_occurrence_reveals_secondary_caret_without_moving_main(self):
        rows = self.sql_fixture_before()
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        before = self.db.read_bytes()
        lines = ["SELECT 'cat' AS first_v,", *["-- filler, no matching word"] * 77, " 'cat' AS last_v;"]
        sql = "\n".join(lines)
        mod_d = {"type": "key", "name": "d", "code": "KeyD", "base": "d", "cmd": True}
        seeded = [*query_steps("")[:4], {"t": 4.8, "type": "paste", "text": sql},
                  key(5.8, "Home", cmd=True),
                  *(key(6.05 + i * .14, "Right") for i in range(9)),
                  {"t": 7.65, **mod_d}]
        word = self.replay(seeded, until=8.2)
        expect_sql_document(self, word, sql)
        self.assertTrue(sql_textbox_focused(word))

        added = self.replay([*seeded, {"t": 8.45, **mod_d}], until=9.45)
        expect_sql_document(self, added, sql)
        self.assertTrue(sql_textbox_focused(added))
        typed = self.replay([*seeded, {"t": 8.45, **mod_d},
                             {"t": 8.9, "type": "key", "name": "z", "code": "z"}], until=9.6)
        expected = sql.replace("'cat' AS first_v", "'z' AS first_v")
        expected = expected.replace("'cat' AS last_v", "'z' AS last_v")
        expect_sql_document(self, typed, expected)
        self.assertFalse(visible(added, key="result-workspace"))
        self.assertEqual(self.db.read_bytes(), before)
        self.assertEqual(self.sql_customer_rows(), rows)
        history = self.root / "query-history.json"
        self.assertFalse(history.exists() and json.loads(history.read_text(encoding="utf-8")))

    def test_native_safe_mode_blocks_delete_update_without_where_and_truncate(self):
        """SE-SAFETY-031/032/033: Safe Mode refuses each write before the host."""
        original = self.sql_fixture_before()
        (self.root / "settings.json").write_text(json.dumps({
            "ui": {"language": "en", "themeMode": "light"},
            "safeMode": True,
            "confirmDangerousExecution": True,
        }), encoding="utf-8")
        history = self.root / "query-history.json"
        statements = (
            ("SE-SAFETY-031", "DELETE FROM customers;"),
            ("SE-SAFETY-032", "UPDATE customers SET customer_name='safe-mode-write';"),
            ("SE-SAFETY-033", "TRUNCATE TABLE customers;"),
        )
        for case, statement in statements:
            with self.subTest(case=case):
                blocked = self.replay([
                    *query_steps("")[:4],
                    {"t": 4.8, "type": "paste", "text": statement},
                    tap(6.8, "sql-run"),
                ], until=8.8)
                self.expect_rendered(blocked, key="query-safe-mode-result-message")
                self.expect_rendered(
                    blocked, key="query-safe-mode-result-message-text",
                    text="Safe Mode blocked this statement. Disable Safe Mode or adjust the SQL "
                         "to continue.",
                )
                self.assertFalse(visible(blocked, key="query-dangerous-review"))
                self.assertFalse(visible(blocked, key="query-error-message"))
                self.assertFalse(visible(blocked, key="result-workspace"))
                self.assertEqual(self.sql_customer_rows(), original)
                self.assertFalse(history.exists() and json.loads(history.read_text(encoding="utf-8")),
                                 f"{case} must not reach the host or history")
        with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
            self.assertEqual(db.execute("SELECT COUNT(*) FROM customers").fetchone(), (2,))
            self.assertEqual(db.execute(
                "SELECT id, customer_name FROM customers ORDER BY id").fetchall(), original)

    def test_native_alias_column_completion_lists_real_sqlite_columns_without_running(self):
        """SE-INT-001: explicit completion after `c.` reads the live table columns."""
        self.sql_fixture_before()
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": "light"}}), encoding="utf-8")
        before = self.db.read_bytes()
        sql = "SELECT c. FROM customers c"
        ctrl_space = {"type": "key", "name": " ", "code": "Space", "base": " ", "ctrl": True}
        entry = [
            *query_steps("")[:4], {"t": 4.8, "type": "paste", "text": sql},
            key(5.8, "Home"), *(key(5.95 + i * .03, "Right") for i in range(9)),
        ]
        offered_steps = [*entry, {"t": 6.6, **ctrl_space}]
        offered = self.replay(offered_steps, until=7.8)
        expect_sql_document(self, offered, sql)
        self.expect_rendered(offered, key="sql-completion")
        self.expect_rendered(offered, text="customer_name", within="sql-completion-item-0")
        self.expect_rendered(offered, text="id", within="sql-completion-item-1")
        self.assertFalse(visible(offered, key="result-workspace"))
        history = self.root / "query-history.json"
        self.assertFalse(history.exists() and json.loads(history.read_text(encoding="utf-8")))

        accepted = [*offered_steps, key(8.0, "Tab")]
        tree = self.replay(accepted, until=8.8)
        expect_sql_document(self, tree, "SELECT c.customer_name FROM customers c")
        self.assertFalse(visible(tree, key="sql-completion"))
        self.assertFalse(visible(tree, key="result-workspace"))
        self.assertFalse(history.exists() and json.loads(history.read_text(encoding="utf-8")))
        self.assertEqual(self.db.read_bytes(), before)

    def test_native_large_real_sqlite_catalog_and_columns_rank_exactly_eight(self):
        """Real 200-table/200-column completion: quoted-first rank, no SQL execution."""
        original = self.sql_fixture_before()
        # Reverse physical creation order ensures the catalog's arrival order
        # cannot determine the top eight labels under either quote policy.
        with closing(sqlite3.connect(self.db)) as db:
            for i in reversed(range(200)):
                db.execute(f'CREATE TABLE "rank_{i:03}" (id INTEGER)')
            columns = ", ".join(f'"col_{i:03}" INTEGER' for i in reversed(range(200)))
            db.execute(f'CREATE TABLE "wide_payload" ({columns})')
            db.commit()
            self.assertEqual(db.execute("SELECT count(*) FROM sqlite_master WHERE name LIKE 'rank_%'").fetchone(), (200,))
            self.assertEqual(len(db.execute("PRAGMA table_info(wide_payload)").fetchall()), 200)
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        settings = self.root / "settings.json"
        settings.write_text(json.dumps({"ui": {"language": "en", "themeMode": "light"},
                                       "editorCompletionQuotePolicy": "both"}), encoding="utf-8")
        settings_before = settings.read_bytes(), settings.stat().st_mtime_ns
        db_before = self.db.read_bytes()
        route = [tap(.5, "conn-open-e2e-sqlite"), tap(6, "home-quick-new-query"),
                 tap(7, "sql-editor-scroll"), key(7.25, "a", cmd=True)]
        ctrl_space = {"type": "key", "name": " ", "code": "Space", "base": " ", "ctrl": True}
        table_sql = "SELECT * FROM rank_"
        col_prefix = "SELECT w.col_"
        column_sql = col_prefix + " FROM wide_payload w"
        cases = (
            ("tables", table_sql, [*route, {"t": 7.5, "type": "paste", "text": table_sql},
                                  {"t": 8.7, **ctrl_space}],
             [f'"main"."rank_{i:03}"' for i in range(8)],
             'SELECT * FROM "main"."rank_000"'),
            ("columns", column_sql, [*route, {"t": 7.5, "type": "paste", "text": column_sql},
                                    key(8.0, "Home"),
                                    *(key(8.1 + i * .03, "Right") for i in range(len(col_prefix))),
                                    {"t": 8.7, **ctrl_space}],
             [f'"col_{i:03}"' for i in range(8)],
             'SELECT w."col_000" FROM wide_payload w'),
        )
        for name, draft, offered_steps, expected, accepted in cases:
            final = self.replay([*offered_steps, key(10.9, "Tab")], until=12.0,
                                size="1440x900", theme="light", timeout=120, checkpoints=(10.5,))
            offered = json.loads((self.root / "tree.0.json").read_bytes())
            if self.artifacts:
                (self.artifacts / f"large-completion-{name}-offered.tree.json").write_bytes(
                    (self.root / "tree.0.json").read_bytes())
            expect_sql_document(self, offered, draft)
            for i, label in enumerate(expected):
                self.expect_rendered(offered, text=label, within=f"sql-completion-item-{i}")
            self.assertFalse(visible(offered, key="sql-completion-item-8"))
            self.assertTrue(visible(offered, key="sql-completion"))
            expect_sql_document(self, final, accepted)
            self.assertFalse(visible(final, key="sql-completion"))
            self.assertFalse(visible(final, key="result-workspace"))
            self.assertFalse((self.root / "query-history.json").exists())
            self.assertEqual(self.db.read_bytes(), db_before)
            self.assertEqual((settings.read_bytes(), settings.stat().st_mtime_ns), settings_before)
            self.assertEqual(self.sql_customer_rows(), original)
            for suffix in ("-wal", "-shm", "-journal"):
                self.assertFalse(self.db.with_name(self.db.name+suffix).exists())

    def test_native_sqlite_running_query_exposes_then_retires_sql_cancel(self):
        """SE-STMT-040/041: a real long SQLite run shows and then drops stop state."""
        original = self.sql_fixture_before()
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": "light"}}), encoding="utf-8")
        before = self.db.read_bytes()
        sql = ("WITH RECURSIVE work(n) AS (VALUES(0) UNION ALL "
               "SELECT n+1 FROM work WHERE n<40000000) SELECT SUM(n) FROM work;")
        steps = [*query_steps("")[:4], {"t": 4.8, "type": "paste", "text": sql},
                 tap(6.8, "sql-run")]
        finished = self.replay(steps, until=26, checkpoints=(10.5,))
        running = json.loads((self.root / "tree.0.json").read_bytes())
        self.expect_rendered(running, key="sql-cancel")
        self.expect_rendered(running, key="query-loading")
        self.expect_rendered(running, key="query-execution-status")
        self.expect_rendered(running, text="Running", within="query-execution-status")
        self.assertFalse(visible(running, key="result-workspace"))

        self.assertFalse(visible(finished, key="sql-cancel"))
        self.assertFalse(visible(finished, key="query-loading"))
        self.assertFalse(visible(finished, key="query-execution-status"))
        self.assertFalse(visible(finished, key="result-workspace-error"))
        self.expect_rendered(finished, key="result-cell-0-0")
        self.expect_result_grid_shape(finished, 1, 1)
        history = json.loads((self.root / "query-history.json").read_text(encoding="utf-8"))
        self.assertEqual([(item["success"], item["sql"].rstrip(";")) for item in history],
                         [(True, sql.rstrip(";"))])
        self.assertEqual(self.db.read_bytes(), before)
        self.assertEqual(self.sql_customer_rows(), original)
