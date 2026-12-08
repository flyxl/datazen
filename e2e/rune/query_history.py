"""SQLite migration of the native query-history journey."""
import json
import sqlite3

from offline import fill, key
from scenarios import fixture, query_steps, tap, visible


class QueryHistoryJourney:
    def test_select_snippet_typed_prefix_and_placeholder_navigation(self):
        """Public Query canvas: typed SELECT fragment, editing, backward stops."""
        fixture(self.store, self.db)
        # This fixture pins the legacy selection keys. The formal Linux
        # package companion directly tests both wrap settings and paints.
        (self.root / "settings.json").write_text(json.dumps({"editorSoftWrap": False}))
        start = query_steps("sel*")[:-1]
        tab = lambda at, shift=False: {**key(at, "Tab"), "shift": shift}
        opened = [*start, tab(5.6)]
        first = self.replay(opened, until=6.2)
        self.expect_rendered(first, text="table_name")
        self.expect_rendered(first, key="sql-selected-1-5", text="table_name")

        edited = [*opened, {"t": 6.4, "type": "type", "text": "orders", "every": .06},
                  tab(7.1)]
        second = self.replay(edited, until=7.6)
        self.expect_rendered(second, key="sql-selected-2-6", text="condition")

        back = [*edited, tab(7.9, shift=True)]
        self.expect_rendered(self.replay(back, until=8.6), key="sql-selected-1-5", text="orders")

        reverted = [*opened, key(6.6, "z", cmd=True)]
        self.expect_rendered(self.replay(reverted, until=7.3), text="sel*")

    def test_connections_home_global_history_is_read_only_and_searches_saved_rows(self):
        """Follow the real Connections Home entry without opening or running SQL."""
        fixture(self.store, self.db)
        other = self.root / "global-other.sqlite"
        other_store = self.root / "global-other-connections.json"
        fixture(other_store, other)
        saved = json.loads(self.store.read_text())
        saved["connections"].append({
            **json.loads(other_store.read_text())["connections"][0],
            "id": "global-other", "name": "Other history fixture",
        })
        self.store.write_text(json.dumps(saved), encoding="utf-8")
        history = self.root / "query-history.json"
        a = "SELECT 'global-marker-one';"
        b = "SELECT 'global-marker-two';"
        seed = {
            "database": "main", "schema": None, "success": True,
            "executionTimeMs": 5, "rowsAffected": 1, "errorMessage": None,
        }
        history.write_text(json.dumps([
            {**seed, "id": "global-one", "connectionId": "e2e-sqlite",
             "sql": a, "executedAt": "2026-11-29T08:00:00Z"},
            {**seed, "id": "global-two", "connectionId": "global-other",
             "sql": b, "executedAt": "2026-11-29T08:01:00Z"},
        ]), encoding="utf-8")
        protected = (history, self.store, self.db, other)
        before = [file.read_bytes() for file in protected]

        opening = [tap(.6, "connections-recent-view-all")]
        view = self.replay(opening, until=2.8)
        self.expect_rendered(view, key="global-query-history")
        expect_card = lambda snapshot, ident, sql: self.expect_rendered(
            snapshot, key=f"history-entry-card-{ident}-sql", text=sql
        )
        expect_card(view, "global-one", a)
        expect_card(view, "global-two", b)
        for control in ("global-query-history-clear", "global-query-history-export",
                        "global-query-history-select-all", "history-entry-card-global-two-select"):
            self.expect_rendered(view, key=control)
        for action in ("copy", "favorite", "open", "delete"):
            self.expect_rendered(view, key=f"history-entry-card-global-one-action-{action}")

        filtering = [*opening, *fill(3, "history-filter-bar-search-field", "global-marker-two")]
        filtered = self.replay(filtering, until=5.0)
        expect_card(filtered, "global-two", b)
        self.assertFalse(visible(filtered, key="history-entry-card-global-one"))
        dismissing = [*filtering, key(5.25, "Escape")]
        dismissed = self.replay(dismissing, until=6.1)
        self.assertFalse(visible(dismissed, key="global-query-history"))
        self.expect_rendered(dismissed, key="connections-recent-view-all")
        self.assertFalse(visible(dismissed, key="sql-editor-scroll"))
        reopened = self.replay([*dismissing, tap(6.4, "connections-recent-view-all")], until=8.1)
        expect_card(reopened, "global-one", a)
        expect_card(reopened, "global-two", b)
        self.assertEqual([file.read_bytes() for file in protected], before)
        for database in (self.db, other):
            for suffix in ("-journal", "-wal", "-shm"):
                self.assertFalse(database.with_name(database.name + suffix).exists())

    def test_history_exports_only_visible_checked_rows_and_rejects_stale_picker(self):
        fixture(self.store, self.db)
        history = self.root / "query-history.json"
        seed = {"connectionId": "e2e-sqlite", "schema": None, "executionTimeMs": 5,
                "errorMessage": None, "database": "main", "rowsAffected": 1, "success": True}
        history.write_text(json.dumps([
            {**seed, "id": "hidden", "sql": "SELECT 'hidden';", "executedAt": "2026-01-03T00:00:00Z"},
            {**seed, "id": "first", "sql": "  SELECT 'group-中文'   ", "executedAt": "2026-01-02T00:00:00Z"},
            {**seed, "id": "second", "sql": "SELECT group_error;  ", "rowsAffected": None,
             "success": False, "executedAt": "2026-01-01T00:00:00Z"},
        ]), encoding="utf-8")
        before = [p.read_bytes() for p in (history, self.store, self.db)]
        select = [tap(.6, "connections-recent-view-all"), tap(2.8, "history-entry-card-hidden-select"),
                  *fill(3.4, "history-filter-bar-search-field", "group"),
                  tap(5.3, "global-query-history-select-all")]
        pick = [*select, tap(6.5, "global-query-history-export")]
        pick_path = self.root / "所选"
        output = pick_path.with_suffix(".sql")
        cancel = self.replay([*pick, {"t": 7.4, "type": "file-dialog-cancel"}], until=8.6)
        self.expect_rendered(cancel, key="global-query-history-export")
        self.assertFalse(output.exists())
        stale = self.replay([*pick, key(7.3, "Escape"), tap(8.3, "connections-recent-view-all"),
                             {"t": 9.9, "type": "file-dialog", "path": str(pick_path)}], until=11)
        self.expect_rendered(stale, key="global-query-history")
        self.assertFalse(output.exists(), "old picker must not save for a reopened dialog")
        choose = [*pick, {"t": 7.4, "type": "file-dialog", "path": str(pick_path)}]
        self.expect_rendered(self.replay(choose, until=9.3), key="global-query-history-notice")
        self.assertEqual(output.read_bytes(), (
            "-- 2026-01-02T00:00:00Z · main · 5ms · ok, 1 rows\n"
            "  SELECT 'group-中文';\n\n"
            "-- 2026-01-01T00:00:00Z · main · 5ms · FAILED\n"
            "SELECT group_error;\n").encode())
        output.write_bytes(b"existing user-owned destination")
        self.expect_rendered(self.replay(choose, until=9.3), key="global-query-history-notice")
        self.assertEqual(output.read_bytes(), b"existing user-owned destination")
        self.assertEqual([p.read_bytes() for p in (history, self.store, self.db)], before)

    def test_connections_home_history_row_actions_use_current_owner(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8"
        )
        history = self.root / "query-history.json"
        sql = "  SELECT '行操作' AS synthetic_marker;  "
        seed = {"connectionId": "e2e-sqlite", "schema": None, "executionTimeMs": 5,
                "errorMessage": None, "database": "main", "rowsAffected": 1, "success": True}
        history.write_text(json.dumps([
            {**seed, "id": "keep", "sql": "SELECT 'preserve';", "executedAt": "2026-01-01T00:00:00Z"},
            {**seed, "id": "row-action", "sql": sql, "executedAt": "2026-01-02T00:00:00Z"},
        ]), encoding="utf-8")
        before = history.read_bytes()
        def sqlite_contents():
            # Opening the connection can switch the SQLite journal mode
            # (database header); it must not change schema or data.
            db = sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)
            try:
                return list(db.iterdump())
            finally:
                db.close()

        contents = sqlite_contents()
        prefix = [tap(.6, "connections-recent-view-all")]
        button = lambda action: f"history-entry-card-row-action-action-{action}"

        copied = self.replay([*prefix, tap(3, button("copy"))], until=3.6)
        self.expect_rendered(copied, within=button("copy"), text="Copied")
        opened = self.replay([*prefix, tap(3, button("open"))], until=6)
        self.expect_rendered(opened, key="sql-editor-scroll")
        self.assertFalse(visible(opened, key="global-query-history"))
        def rendered_draft(tree):
            editors = [n["path"] for n in tree["elements"]
                       if n.get("key") == "query-code-editor" and not n.get("exiting")]
            self.assertEqual(len(editors), 1, "exactly one mounted CodeEditor is expected")
            fields = [n["text"] for n in tree["elements"] if n.get("key") == "input"
                      and not n.get("exiting") and n["path"].startswith(editors[0] + "/")]
            self.assertEqual(len(fields), 1, "exactly one mounted CodeEditor input is expected")
            return fields[0]

        self.assertEqual(rendered_draft(opened), sql)
        connected = self.replay([tap(.6, "conn-open-e2e-sqlite"), tap(3.4, "rail-connections"),
                                 tap(4.9, "connections-recent-view-all"),
                                 tap(7.3, button("open"))], until=9.5)
        self.assertEqual(rendered_draft(connected), sql)
        self.assertFalse(visible(connected, key="global-query-history"))
        self.assertEqual(history.read_bytes(), before, "opening a row must not execute its SQL")
        self.assertEqual(sqlite_contents(), contents)
        database = self.db.read_bytes()
        favorite = self.replay([*prefix, tap(3, button("favorite")),
                                tap(4, button("favorite"))], until=5)
        self.expect_rendered(favorite, key="global-query-history-notice")
        paths = list((self.root / "favorites").glob("*.sql"))
        self.assertEqual(len(paths), 1)
        self.assertIn("SELECT '行操作' AS synthetic_marker;", paths[0].read_text())
        self.assertEqual(history.read_bytes(), before)

        deleted = self.replay([*prefix, tap(3, button("delete"))], until=5)
        self.expect_rendered(deleted, key="history-entry-card-keep")
        self.assertFalse(visible(deleted, key="history-entry-card-row-action"))
        self.assertEqual([row["id"] for row in json.loads(history.read_text())], ["keep"])
        self.assertEqual(self.db.read_bytes(), database)

    def test_history_open_rejects_unavailable_targets_before_leaving_history(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8"
        )
        history = self.root / "query-history.json"
        seed = {"connectionId": "e2e-sqlite", "database": "main", "executionTimeMs": 5,
                "errorMessage": None, "rowsAffected": 0, "success": True,
                "executedAt": "2026-01-02T00:00:00Z"}
        history.write_text(json.dumps([
            {**seed, "id": "orphan", "connectionId": "removed-profile", "schema": None,
             "sql": "SELECT 'orphan';"},
            {**seed, "id": "unsupported", "schema": "archive",
             "sql": "SELECT 'unsupported';"},
            {**seed, "id": "wrong-database", "database": "archive", "schema": None,
             "sql": "SELECT 'wrong database';"},
            {**seed, "id": "valid", "schema": "main", "sql": "SELECT 'valid main';"},
        ]), encoding="utf-8")
        protected = (history, self.store)
        before = [p.read_bytes() for p in protected]
        open_button = lambda ident: f"history-entry-card-{ident}-action-open"
        offline = [tap(.6, "connections-recent-view-all")]
        connected = [tap(.6, "conn-open-e2e-sqlite"), tap(3.4, "rail-connections"),
                     tap(4.9, "connections-recent-view-all")]
        unavailable = "This query’s saved connection is no longer available."
        unsupported = "This query’s saved database or schema cannot be opened here."
        for prefix, ident, at, message in [
            (offline, "orphan", 3, unavailable),
            (offline, "unsupported", 3, unsupported),
            (offline, "wrong-database", 3, unsupported),
            (connected, "unsupported", 7.3, unsupported),
        ]:
            with self.subTest(row=ident, connected=prefix is connected):
                needle = "wrong database" if ident == "wrong-database" else ident
                tree = self.replay([*prefix, *fill(at, "history-filter-bar-search-field", needle),
                                    tap(at + 1.5, open_button(ident))], until=at + 3)
                self.expect_rendered(tree, key="global-query-history")
                self.expect_rendered(tree, key=f"history-entry-card-{ident}")
                self.expect_rendered(tree, within="global-query-history-notice", text=message)
                self.assertFalse(visible(tree, key="sql-editor-scroll"))
                self.assertEqual([p.read_bytes() for p in protected], before)

        control = self.replay([*offline, *fill(3, "history-filter-bar-search-field", "valid main"),
                               tap(4.5, open_button("valid"))], until=7.5)
        self.assertFalse(visible(control, key="global-query-history"))
        self.expect_rendered(control, key="sql-editor-scroll")
        self.expect_rendered(control, within="sql-editor-scroll", text="SELECT 'valid main';")
        self.assertEqual([p.read_bytes() for p in protected], before)

    def test_history_rows_support_keyboard_and_escape_returns_to_view_all(self):
        self._verify_history_row_keyboard_activation(key(5.2, "Enter"))

    def test_history_rows_preserve_space_activation(self):
        self._verify_history_row_keyboard_activation(
            {"t": 5.2, "type": "key", "name": " ", "code": "Space"})

    def _verify_history_row_keyboard_activation(self, activation):
        fixture(self.store, self.db)
        # The Copy feedback below is the English localization of the action.
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8"
        )
        history = self.root / "query-history.json"
        seed = {"connectionId": "e2e-sqlite", "schema": None, "executionTimeMs": 5,
                "errorMessage": None, "database": "main", "rowsAffected": 1, "success": True}
        history.write_text(json.dumps([
            {**seed, "id": "keyboard", "sql": "SELECT '键盘';", "executedAt": "2026-01-02T00:00:00Z"},
        ]), encoding="utf-8")
        prefix = [tap(.6, "connections-recent-view-all")]
        focused = lambda tree: [n.get("key") for n in tree["elements"] if n.get("focused")]
        dismissed = self.replay([*prefix, key(3, "Escape")], until=3.6)
        self.assertEqual(focused(dismissed), ["connections-recent-view-all"])
        for action, count in (("copy", 9), ("favorite", 10), ("open", 11), ("delete", 12)):
            action_key = f"history-entry-card-keyboard-action-{action}"
            route = [*prefix, *[key(2.9 + i * .17, "Tab") for i in range(count)]]
            self.assertEqual(focused(self.replay(route, until=5.1)), [action_key])
            invoked = self.replay([*route, activation], until=6.9)
            if action == "copy":
                self.expect_rendered(invoked, text="Copied", within=action_key)
            elif action == "favorite":
                self.expect_rendered(invoked, key="global-query-history-notice")
            elif action == "open":
                self.expect_rendered(invoked, key="sql-editor-scroll")
            else:
                self.assertFalse(visible(invoked, key="history-entry-card-keyboard"))
                self.assertEqual(json.loads(history.read_text()), [])
        restarted = self.replay(prefix, until=3)
        self.assertFalse(visible(restarted, key="history-entry-card-keyboard"))
        self.assertEqual(len(list((self.root / "favorites").glob("*.sql"))), 1)

    def test_sql_history_tracks_success_failure_and_connection_across_restart(self):
        fixture(self.store, self.db)
        other = self.root / "other.sqlite"
        other_store = self.root / "other-connections.json"
        fixture(other_store, other)
        profile = json.loads(self.store.read_text())
        profile["connections"].append({
            **json.loads(other_store.read_text())["connections"][0],
            "id": "e2e-other",
            "name": "Other SQLite fixture",
        })
        self.store.write_text(json.dumps(profile), encoding="utf-8")

        successful = "SELECT 'history-success' AS note;"
        failing = "SELECT * FROM missing_history_table;"
        to_history = tap(6.4, "query-library-history-toggle")
        run_twice = [
            *query_steps(successful)[:-1], to_history, tap(8.5, "sql-run"),
            *fill(10.2, "sql-editor-scroll", failing), tap(13.7, "sql-run"),
        ]
        first = self.replay(run_twice, until=15.5)
        self.expect_rendered(first, key="query-history-list")
        self.expect_rendered(first, text=failing.rstrip(";"), within="query-history-entry-0")
        self.expect_rendered(first, key="query-history-failure", within="query-history-entry-0")
        self.expect_rendered(first, key="query-history-entry-error", within="query-history-entry-0")
        self.expect_rendered(first, text=successful.rstrip(";"), within="query-history-entry-1")
        self.expect_rendered(first, key="query-history-success", within="query-history-entry-1")

        history_path = self.root / "query-history.json"
        saved_history = json.loads(history_path.read_text())
        self.assertEqual(
            [(entry["connectionId"], entry["sql"].rstrip(";"), entry["success"])
             for entry in saved_history],
            [("e2e-sqlite", successful.rstrip(";"), True),
             ("e2e-sqlite", failing.rstrip(";"), False)],
        )
        self.assertTrue(saved_history[1]["errorMessage"])

        inspect_history = [
            tap(.5, "conn-open-e2e-sqlite"), tap(3, "conn-toolbar-new-query"),
            tap(4, "query-library-history-toggle"),
        ]
        reopened = self.replay(inspect_history, until=6)
        self.expect_rendered(reopened, text=failing.rstrip(";"), within="query-history-entry-0")
        self.expect_rendered(reopened, text=successful.rstrip(";"), within="query-history-entry-1")

        restore = [*inspect_history, tap(6.2, "query-history-entry-1")]
        restored = self.replay(restore, until=8)
        self.assertFalse(visible(restored, text="history-success", within="result-workspace"))
        self.assertEqual(json.loads(history_path.read_text()), saved_history)
        rerun = self.replay([*restore, tap(8.1, "sql-run")], until=10.5)
        self.expect_rendered(rerun, text="history-success", within="result-workspace")
        self.assertEqual(len(json.loads(history_path.read_text())), 3)

        empty = self.replay([
            tap(.5, "conn-open-e2e-other"), tap(3, "conn-toolbar-new-query"),
            tap(4, "query-library-history-toggle"),
        ], until=6)
        self.expect_rendered(empty, key="query-history-empty")
        self.assertFalse(visible(empty, key="query-history-list"))


    def test_legacy_query_history_collapses_consecutive_execution_only(self):
        """Migrate SQ-021 without confusing a collapsed card with a skipped execution."""
        fixture(self.store, self.db)
        with sqlite3.connect(self.db) as db:
            db.executescript("CREATE TABLE counter (n INTEGER NOT NULL); INSERT INTO counter VALUES (0);")
        repeated = "UPDATE counter SET n = n + 1;"
        separator = "SELECT n FROM counter;"
        open_history = [
            tap(.5, "conn-open-e2e-sqlite"),
            tap(3, "conn-toolbar-new-query"),
            tap(4.5, "query-library-history-toggle"),
        ]
        history_file = self.root / "query-history.json"

        first = self.replay([
            *open_history, *fill(5.2, "sql-editor-scroll", repeated),
            tap(8, "sql-run"), tap(10.5, "sql-run"), tap(13, "sql-run"),
        ], until=15.5)
        self.expect_rendered(first, text=repeated.rstrip(";"), within="query-history-entry-0")
        self.expect_rendered(first, key="query-history-success", within="query-history-entry-0")
        self.assertFalse(visible(first, key="query-history-entry-1"))
        with sqlite3.connect(self.db) as db:
            self.assertEqual(db.execute(separator).fetchone(), (3,))
        saved = json.loads(history_file.read_text(encoding="utf-8"))
        self.assertEqual([(r["sql"].rstrip(";"), r["success"]) for r in saved],
                         [(repeated.rstrip(";"), True)])

        second = self.replay([
            *open_history, *fill(5.2, "sql-editor-scroll", separator), tap(8, "sql-run"),
            *fill(10, "sql-editor-scroll", repeated), tap(13, "sql-run"),
        ], until=15.5)
        for index, sql in enumerate((repeated, separator, repeated)):
            self.expect_rendered(second, text=sql.rstrip(";"), within=f"query-history-entry-{index}")
        self.assertFalse(visible(second, key="query-history-entry-3"))
        with sqlite3.connect(self.db) as db:
            self.assertEqual(db.execute(separator).fetchone(), (4,))
        stored = json.loads(history_file.read_text(encoding="utf-8"))
        self.assertEqual(stored[0]["id"], saved[0]["id"])
        self.assertEqual(len({r["id"] for r in stored}), 3)


    def test_legacy_query_library_switches_panels_without_losing_result(self):
        """Exercise SQ-005 and SQ-015/017/018 with Rune's query-library tabs."""
        fixture(self.store, self.db)
        sql = "SELECT customer_name FROM customers WHERE id=2;"
        with sqlite3.connect(self.db) as db:
            expected = db.execute(sql).fetchone()[0]
        execute = query_steps(sql)
        to_history = tap(10.3, "query-library-history-toggle")
        to_favorites = tap(12, "query-sidebar-tab-favorites")
        to_snippets = tap(14, "query-sidebar-tab-snippets")
        back_to_history = tap(16, "query-sidebar-tab-history")

        def check(tree, panel):
            for kind in ("favorites", "history", "snippets"):
                key = f"query-{kind}-panel"
                if kind == panel:
                    self.expect_rendered(tree, key=key)
                else:
                    self.assertFalse(visible(tree, key=key))
            self.expect_rendered(tree, text=expected, within="result-cell-0-0")
            self.expect_rendered(tree, key="query-sidebar-tab-favorites")

        favorites = self.replay([*execute, to_history, to_favorites], until=13.2)
        check(favorites, "favorites")
        snippets = self.replay([*execute, to_history, to_favorites, to_snippets], until=15.3)
        check(snippets, "snippets")
        history = self.replay([
            *execute, to_history, to_favorites, to_snippets, back_to_history,
        ], until=18)
        check(history, "history")
        self.expect_rendered(history, text=sql.rstrip(";"), within="query-history-entry-0")

        concealed = self.replay(execute, until=10)
        self.assertFalse(visible(concealed, key="query-sidebar-pane"))
        self.assertFalse(visible(concealed, key="splitter:query-sidebar-width"))
        self.expect_rendered(concealed, text=expected, within="result-cell-0-0")
        for kind in ("favorites", "history", "snippets"):
            self.expect_rendered(concealed, key=f"query-library-{kind}-toggle")
        closed = self.replay([*execute, to_history, tap(12, "query-library-history-toggle")], until=13.2)
        self.assertFalse(visible(closed, key="query-sidebar-pane"))
        self.assertFalse(visible(closed, key="query-history-panel"))
        self.expect_rendered(closed, text=expected, within="result-cell-0-0")
