"""SQLite migration of the native query-history journey."""
import json
import os
import sqlite3
import sys
from datetime import datetime, timedelta, timezone
from contextlib import closing

from offline import fill, key
from query_editor_assertions import sql_document, sql_selection
from scenarios import fixture, query_steps, tap, visible

THEME_MODE = os.environ.get("DATAZEN_NATIVE_THEME")
if THEME_MODE not in ("light", "dark"):
    THEME_MODE = "light"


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
        self.assertEqual(sql_document(first), "SELECT *\nFROM table_name\nWHERE condition;")
        self.assertEqual(sql_selection(first), [(1, "table_name")])

        edited = [*opened, {"t": 6.4, "type": "type", "text": "orders", "every": .06},
                  tab(7.1)]
        second = self.replay(edited, until=7.6)
        self.assertEqual(sql_document(second), "SELECT *\nFROM orders\nWHERE condition;")
        self.assertEqual(sql_selection(second), [(2, "condition")])

        back = [*edited, tab(7.9, shift=True)]
        returned = self.replay(back, until=8.6)
        self.assertEqual(sql_document(returned), "SELECT *\nFROM orders\nWHERE condition;")
        self.assertEqual(sql_selection(returned), [(1, "orders")])

        reverted = [*opened, key(6.6, "z", cmd=True)]
        self.assertEqual(sql_document(self.replay(reverted, until=7.3)), "sel*")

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
        controls = ["global-query-history-export", "global-query-history-select-all",
                    "history-entry-card-global-two-select"]
        if sys.platform in ("linux", "darwin"):
            controls.append("global-query-history-clear")
        else:
            self.assertFalse(visible(view, key="global-query-history-clear"))
        for control in controls:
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

    def test_connected_home_recent_preview_is_bounded_to_its_real_history_owner(self):
        """The actual connected Home previews only three local records; View All remains scoped."""
        fixture(self.store, self.db)
        other = self.root / "recent-other.sqlite"
        other_store = self.root / "recent-other-connections.json"
        fixture(other_store, other)
        saved = json.loads(self.store.read_text())
        saved["connections"][0]["readOnly"] = True
        saved["connections"].append({
            **json.loads(other_store.read_text())["connections"][0],
            "id": "recent-other", "name": "Other recent fixture", "readOnly": True,
        })
        self.store.write_text(json.dumps(saved), encoding="utf-8")
        settings = self.root / "settings.json"
        settings.write_text(json.dumps({"ui": {"language": "en", "themeMode": "light"}}), encoding="utf-8")
        history = self.root / "query-history.json"
        seed = {"database": "main", "schema": None, "success": True,
                "executionTimeMs": 5, "rowsAffected": 1, "errorMessage": None}
        rows = []
        for owner, count, prefix in (("e2e-sqlite", 5, "recent-a"), ("recent-other", 2, "recent-b")):
            for i in range(count):
                rows.append({**seed, "id": f"{prefix}-{i}", "connectionId": owner,
                             "sql": f"SELECT '{prefix}-{i}';",
                             "executedAt": f"2026-11-29T08:0{i}:00Z"})
        history.write_text(json.dumps(rows), encoding="utf-8")
        protected = (history, self.store, self.db, other, settings)
        before = tuple(p.read_bytes() for p in protected)

        for owner, prefix, count, expected in (
            ("e2e-sqlite", "recent-a", 5, (4, 3, 2)),
            ("recent-other", "recent-b", 2, (1, 0)),
        ):
            entry = [tap(.6, f"conn-open-{owner}")]
            preview = self.replay(entry, until=5.8, size="1440x900", theme="light", timeout=120)
            self.expect_rendered(preview, key="connection-workspace-home")
            self.expect_rendered(preview, key="home-recent-preview-rows")
            self.expect_rendered(preview, key="connections-recent-view-all")
            for position, index in enumerate(expected):
                self.expect_rendered(preview, key=f"home-recent-preview-sql-{position}",
                                     text=f"SELECT '{prefix}-{index}';")
                self.assertFalse(visible(preview, key=f"home-query-copy-{prefix}-{index}"))
                self.assertFalse(visible(preview, key=f"home-query-rerun-{prefix}-{index}"))
            self.assertFalse(visible(preview, key=f"home-recent-preview-row-{len(expected)}"))
            foreign = "recent-b" if prefix == "recent-a" else "recent-a"
            for i in range(5 if foreign == "recent-a" else 2):
                self.assertFalse(visible(preview, text=f"SELECT '{foreign}-{i}';"))
            self.assertFalse(visible(preview, key="sql-editor-scroll"))

            opened = self.replay([*entry, tap(6.2, "connections-recent-view-all")],
                                 until=8.1, size="1440x900", theme="light", timeout=120)
            self.expect_rendered(opened, key="global-query-history")
            for i in range(count):
                self.expect_rendered(opened, key=f"history-entry-card-{prefix}-{i}-sql",
                                     text=f"SELECT '{prefix}-{i}';")
            for i in range(5 if foreign == "recent-a" else 2):
                self.assertFalse(visible(opened, key=f"history-entry-card-{foreign}-{i}"))
            self.assertFalse(visible(opened, key="result-workspace"))

        self.assertEqual(tuple(p.read_bytes() for p in protected), before)
        for database in (self.db, other):
            for suffix in ("-journal", "-wal", "-shm"):
                self.assertFalse(database.with_name(database.name + suffix).exists())

    def test_global_history_clear_requires_confirmation_and_cancel_is_read_only(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME_MODE}}), encoding="utf-8"
        )
        history = self.root / "query-history.json"
        seed = {"connectionId": "e2e-sqlite", "database": "main", "schema": None,
                "executionTimeMs": 5, "rowsAffected": 1, "success": True,
                "errorMessage": None}
        history.write_text(json.dumps([
            {**seed, "id": "clear-one", "sql": "SELECT 'keep before confirm';",
             "executedAt": "2026-01-02T00:00:00Z"},
            {**seed, "id": "clear-two", "sql": "SELECT 'second row';",
             "executedAt": "2026-01-01T00:00:00Z"},
        ]), encoding="utf-8")
        before = history.read_bytes()
        database_before = self.db.read_bytes()
        opening = [tap(.6, "connections-recent-view-all")]
        clear = tap(3.0, "global-query-history-clear")
        review = self.replay([*opening, clear], until=4.5)
        self.expect_rendered(review, key="global-query-history-clear-confirm")
        self.expect_rendered(review, key="global-query-history-clear-confirm-text")
        self.assertEqual(history.read_bytes(), before, "review must not mutate history")

        cancelled = self.replay([
            *opening, clear, tap(4.8, "global-query-history-clear-cancel"),
        ], until=6.2)
        self.expect_rendered(cancelled, key="global-query-history")
        self.expect_rendered(cancelled, key="history-entry-card-clear-one")
        self.assertEqual(history.read_bytes(), before, "cancel must preserve exact history bytes")

        confirmed = self.replay([
            *opening, clear, tap(4.8, "global-query-history-clear-confirm"),
        ], until=6.5)
        self.expect_rendered(confirmed, key="global-query-history")
        self.assertFalse(visible(confirmed, key="history-entry-card-clear-one"))
        self.assertFalse(visible(confirmed, key="history-entry-card-clear-two"))
        self.assertEqual(json.loads(history.read_text(encoding="utf-8")), [])
        self.assertEqual(self.db.read_bytes(), database_before)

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
            json.dumps({"ui": {"language": "en", "themeMode": THEME_MODE}}), encoding="utf-8"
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
            json.dumps({"ui": {"language": "en", "themeMode": THEME_MODE}}), encoding="utf-8"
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
            json.dumps({"ui": {"language": "en", "themeMode": THEME_MODE}}), encoding="utf-8"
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
        # The row selection checkbox is keyboard focusable before the row actions.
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

    def test_confirmed_empty_toolbar_history_hides_scope_not_other_connection_rows(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME_MODE}}),
            encoding="utf-8",
        )
        history = self.root / "query-history.json"
        foreign = {
            "id": "foreign-fixture-keep", "connectionId": "other-connection",
            "database": "main", "schema": None, "sql": "SELECT 'foreign never shown';",
            "executedAt": "2026-01-01T00:00:00Z", "executionTimeMs": 1,
            "rowsAffected": 1, "success": True, "errorMessage": None,
        }
        history.write_text(json.dumps([foreign]), encoding="utf-8")
        before = history.read_bytes()
        # The real writable SQLite session initializes WAL. Record the empty
        # history read's witness after the fixture's expected journal setup.
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute("PRAGMA journal_mode=WAL").fetchone(), ("wal",))
        db_before = self.db.read_bytes()
        opened = [
            tap(.5, "conn-open-e2e-sqlite"),
            tap(3, "home-quick-new-query"),
            tap(4.3, "query-library-history-toggle"),
        ]
        empty = self.replay(opened, until=6.5, theme=THEME_MODE)
        self.expect_rendered(empty, key="query-history-empty")
        for key_name in ("query-history-search", "history-scope-current", "history-scope-all", "toolbar-history-clear"):
            self.assertFalse(visible(empty, key=key_name), f"confirmed empty connection: {key_name}")
        self.assertFalse(any(
            "foreign never shown" in (node.get("text") or "")
            for node in empty["elements"] if not node.get("exiting")
        ))
        self.assertEqual(history.read_bytes(), before)
        self.assertEqual(self.db.read_bytes(), db_before)

        # React still offers the header context command. Opening that menu and
        # dismissing it must not begin the reviewed clear or delete anything.
        context = self.replay([*opened, {"t": 6.8, "type": "secondary-click", "key": "query-history-header"},
                               key(7.7, "Escape")], until=8.5, theme=THEME_MODE, checkpoints=(7.4,))
        menu = json.loads((self.root / "tree.0.json").read_bytes())
        if self.artifacts:
            (self.artifacts / f"{self._testMethodName}-empty-header-context.tree.json").write_bytes(
                (self.root / "tree.0.json").read_bytes())
        self.expect_rendered(menu, key="history-header-context-menu-item0")
        self.expect_rendered(menu, within="history-header-context-menu-item0", text="Clear History")
        self.assertFalse(visible(menu, key="toolbar-history-clear-dialog"))
        self.assertFalse(visible(context, key="history-header-context-menu-item0"))
        self.assertFalse(visible(context, key="toolbar-history-clear-dialog"))
        self.assertEqual(history.read_bytes(), before)
        self.assertEqual(self.db.read_bytes(), db_before)

        # A first genuine query restores the actionable search/scope controls.
        query = "SELECT 'a real first history entry' AS marker"
        run = self.replay([
            *query_steps(query), tap(10.2, "query-library-history-toggle"),
            tap(12.4, "query-library-history-toggle"),
        ], until=13.8, theme=THEME_MODE, checkpoints=(9.9, 12.0))
        before_history, with_history = [json.loads((self.root / f"tree.{i}.json").read_bytes())
                                        for i in range(2)]
        if self.artifacts:
            for i, label in enumerate(("result-before-history", "history-after-first-query")):
                (self.artifacts / f"{self._testMethodName}-{label}.tree.json").write_bytes(
                    (self.root / f"tree.{i}.json").read_bytes())
        # The standalone bottom History deliberately takes the result area.
        # Require the same real query result both before opening it and after
        # closing it; the history itself must show the successful statement.
        for tree in (before_history, run):
            self.expect_rendered(tree, text="a real first history entry", within="result-workspace")
        self.assertFalse(visible(run, key="query-history-panel"))
        for key_name in ("query-history-search", "history-scope-current", "history-scope-all", "toolbar-history-clear"):
            self.expect_rendered(with_history, key=key_name)
        self.expect_rendered(with_history, text=query, within="query-history-entry-0")
        self.expect_rendered(with_history, text="Success", within="query-history-entry-0")
        self.assertFalse(any(
            "foreign never shown" in (node.get("text") or "")
            for node in with_history["elements"] if not node.get("exiting")
        ))
        stored = json.loads(history.read_text(encoding="utf-8"))
        self.assertIn(foreign, stored)
        self.assertEqual(
            [row["sql"] for row in stored if row["connectionId"] == "e2e-sqlite"],
            [query],
        )
        self.assertEqual(self.db.read_bytes(), db_before)

    def test_history_header_context_clear_requires_existing_review_and_cancel_preserves_store(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME_MODE}}),
            encoding="utf-8",
        )
        history = self.root / "query-history.json"
        statement = "SELECT 731 AS header_clear_fixture;"
        seeded = self.replay(query_steps(statement), until=10.0, theme=THEME_MODE)
        self.expect_rendered(seeded, text="731", within="result-cell-0-0")
        original = history.read_bytes()
        self.assertEqual(len(json.loads(original)), 1)
        db_before = self.db.read_bytes()
        opened = [
            tap(.5, "conn-open-e2e-sqlite"),
            tap(3, "home-quick-new-query"),
            tap(4.3, "query-library-history-toggle"),
            tap(5.0, "history-scope-all"),
            {"t": 6.0, "type": "secondary-click", "key": "query-history-header"},
        ]
        menu = self.replay(opened, until=6.7, size="1280x900", theme=THEME_MODE)
        self.expect_rendered(menu, key="history-header-context-menu-item0")
        self.expect_rendered(menu, within="history-header-context-menu-item0", text="Clear History")
        self.assertFalse(visible(menu, key="toolbar-history-clear-dialog"))
        self.assertEqual(history.read_bytes(), original)
        dismissed = self.replay([*opened, key(6.8, "Escape")], until=7.5,
                                size="1280x900", theme=THEME_MODE)
        self.assertFalse(visible(dismissed, key="history-header-context-menu-item0"))
        self.assertFalse(visible(dismissed, key="toolbar-history-clear-dialog"))
        self.assertEqual(history.read_bytes(), original)

        select = [*opened, tap(6.8, "history-header-context-menu-item0")]
        reviewed = self.replay(select, until=8.0, size="1280x900", theme=THEME_MODE)
        self.expect_rendered(reviewed, key="toolbar-history-clear-dialog")
        self.expect_rendered(reviewed,
            text="Delete 1 history entries across all databases on this connection?",
            within="toolbar-history-clear-dialog")
        self.assertEqual(history.read_bytes(), original)
        cancelled = self.replay([*select, tap(8.2, "toolbar-history-clear-cancel")], until=9.5,
                                size="1280x900", theme=THEME_MODE)
        self.assertFalse(visible(cancelled, key="toolbar-history-clear-dialog"))
        self.assertFalse(visible(cancelled, key="history-header-context-menu-item0"))
        self.assertEqual(history.read_bytes(), original)
        self.assertEqual(self.db.read_bytes(), db_before)

    def test_native_toolbar_history_clear_is_scoped_confirmed_and_returns_focus(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME_MODE}}), encoding="utf-8"
        )
        history = self.root / "query-history.json"
        other = {
            "id": "other-connection-keep",
            "connectionId": "other-connection",
            "database": "main",
            "schema": None,
            "sql": "SELECT 'preserve other connection';",
            "executedAt": "2026-01-01T00:00:00Z",
            "executionTimeMs": 1,
            "rowsAffected": 1,
            "success": True,
            "errorMessage": None,
        }
        history.write_text(json.dumps([other]), encoding="utf-8")

        first_sql = "SELECT 111 AS clear_history_seed;"
        second_sql = "SELECT 222 AS clear_history_seed;"
        seeded = self.replay([
            *query_steps(first_sql),
            *fill(10.2, "sql-editor-scroll", second_sql),
            tap(13.7, "sql-run"),
        ], until=16)
        self.expect_rendered(seeded, text="222", within="result-cell-0-0")
        rows = json.loads(history.read_text(encoding="utf-8"))
        self.assertEqual(sum(row["connectionId"] == "e2e-sqlite" for row in rows), 2)
        self.assertEqual([row for row in rows if row["id"] == other["id"]], [other])

        def open_history_without_query():
            return [
                tap(.5, "conn-open-e2e-sqlite"),
                tap(3, "home-quick-new-query"),
                tap(4.3, "query-library-history-toggle"),
                tap(5, "history-scope-all"),
                tap(5.8, "toolbar-history-clear"),
            ]

        def focused(tree):
            return [node.get("key") for node in tree["elements"] if node.get("focused")]

        review = self.replay([
            *query_steps("SELECT 999 AS fav_test;"),
            tap(10.2, "query-library-history-toggle"),
            tap(10.8, "history-scope-all"),
            tap(11.6, "toolbar-history-clear"),
        ], until=13.6, size="1280x900", theme=THEME_MODE)
        self.expect_rendered(review, key="toolbar-history-clear-dialog")
        rows_before_cancel = json.loads(history.read_text(encoding="utf-8"))
        scoped_count = sum(row["connectionId"] == "e2e-sqlite" for row in rows_before_cancel)
        self.assertEqual(scoped_count, 3)
        self.expect_rendered(
            review,
            text=f"Delete {scoped_count} history entries across all databases on this connection?",
            within="toolbar-history-clear-dialog",
        )
        self.assertEqual(focused(review), ["toolbar-history-clear-cancel"])
        before_cancel = history.read_bytes()

        cancelled = self.replay([
            *open_history_without_query(),
            tap(6.5, "toolbar-history-clear-cancel"),
        ], until=7.5, size="1280x900", theme=THEME_MODE)
        self.assertFalse(visible(cancelled, key="toolbar-history-clear-dialog"))
        self.assertEqual(focused(cancelled), ["toolbar-history-clear"])
        self.assertEqual(history.read_bytes(), before_cancel)

        escaped = self.replay([
            *open_history_without_query(),
            key(6.5, "Escape"),
        ], until=7.5, size="1280x900", theme=THEME_MODE)
        self.assertFalse(visible(escaped, key="toolbar-history-clear-dialog"))
        self.assertEqual(focused(escaped), ["toolbar-history-clear"])
        self.assertEqual(history.read_bytes(), before_cancel)

        confirmed = self.replay([
            *query_steps("SELECT 888 AS fav_test;"),
            tap(10.2, "query-library-history-toggle"),
            tap(10.8, "history-scope-all"),
            tap(11.6, "toolbar-history-clear"),
            tap(14, "toolbar-history-clear-accept"),
            tap(16.2, "query-library-history-toggle"),
        ], until=17.5, size="1280x900", theme=THEME_MODE, checkpoints=(9.9, 15.5))
        before, reviewed_open = [
            json.loads((self.root / f"tree.{i}.json").read_bytes()) for i in range(2)
        ]
        if self.artifacts:
            for i, label in enumerate(("result-before-clear", "history-confirmed")):
                (self.artifacts / f"{self._testMethodName}-{label}.tree.json").write_bytes(
                    (self.root / f"tree.{i}.json").read_bytes())
        # The actual standalone bottom History replaces the result area while
        # open. Check the same real result before opening and after closing;
        # retain the successful Clear's notice and exact returned focus in the
        # actual History checkpoint, before the user closes the panel.
        for tree in (before, confirmed):
            self.expect_rendered(tree, text="888", within="result-cell-0-0")
        self.assertFalse(visible(confirmed, key="query-history-panel"))
        self.assertFalse(visible(reviewed_open, key="toolbar-history-clear-dialog"))
        self.expect_rendered(reviewed_open, key="query-history-empty")
        self.expect_rendered(
            reviewed_open, key="toolbar-history-clear-notice", text="Deleted 4 history entries."
        )
        self.assertEqual(focused(reviewed_open), ["toolbar-history-clear"])
        kept = json.loads(history.read_text(encoding="utf-8"))
        self.assertEqual(kept, [other], "confirmation only clears this connection's history")

    def test_query_library_history_long_list_scrolls_in_light_viewports(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "zh-CN", "themeMode": THEME_MODE}}),
            encoding="utf-8",
        )
        history = self.root / "query-history.json"
        rows = []
        newest = datetime.now(timezone.utc)
        for index in range(40):
            rows.append({
                "id": f"scroll-{index:02d}",
                "connectionId": "e2e-sqlite",
                "database": "main",
                "schema": None,
                "sql": f"SELECT {index} AS qh_scroll_marker;",
                "executedAt": (
                    newest - timedelta(seconds=39 - index)
                ).isoformat(timespec="seconds").replace("+00:00", "Z"),
                "executionTimeMs": 1,
                "rowsAffected": 1,
                "success": True,
                "errorMessage": None,
            })
        history.write_text(json.dumps(rows), encoding="utf-8")
        before = history.read_bytes()
        open_history = [
            tap(.5, "conn-open-e2e-sqlite"),
            tap(3, "home-quick-new-query"),
            {"t": 4.3, "type": "wheel", "key": "query-toolbar-scroll", "dx": -1200},
            tap(4.5, "query-library-history-toggle"),
        ]

        def rect(tree, key):
            matches = [
                node["rect"] for node in tree["elements"]
                if node.get("key") == key and not node.get("exiting")
                and node.get("opacity", 0) > .95 and min(node["rect"][2:]) > 0
            ]
            self.assertEqual(len(matches), 1, key)
            return matches[0]

        for size in ("960x640", "760x640"):
            with self.subTest(viewport=size):
                base = self.replay(
                    open_history, until=6, size=size, theme=THEME_MODE,
                    snap=(self.artifacts / f"history-long-list-top-{size}.png")
                    if self.artifacts else None,
                )
                self.expect_rendered(base, key="query-history-panel")
                self.expect_rendered(base, key="query-history-list")
                entry_keys = {
                    node.get("key") for node in base["elements"]
                    if node.get("key", "").startswith("query-history-entry-")
                    and not node.get("exiting")
                }
                self.assertEqual(len(entry_keys), 40)
                list_rect = rect(base, "query-history-list")
                sidebar_rect = rect(base, "query-sidebar")
                search_rect = rect(base, "query-history-search-row")
                scope_rect = rect(base, "query-history-scope-row")
                first_rect = rect(base, "query-history-entry-0")
                last_rect = rect(base, "query-history-entry-39")
                self.assertAlmostEqual(list_rect[0], sidebar_rect[0], delta=1)
                self.assertAlmostEqual(list_rect[2], 246, delta=1)
                self.assertAlmostEqual(search_rect[2], 246, delta=1)
                self.assertAlmostEqual(scope_rect[2], 246, delta=1)
                self.assertAlmostEqual(search_rect[1], 173, delta=1)
                self.assertAlmostEqual(search_rect[3], 42, delta=1)
                self.assertAlmostEqual(scope_rect[1], 215, delta=1)
                self.assertAlmostEqual(scope_rect[3], 35, delta=1)
                self.assertAlmostEqual(first_rect[1], 279, delta=1)
                self.assertAlmostEqual(first_rect[3], 53, delta=1)
                self.assertGreater(last_rect[1], sidebar_rect[1] + sidebar_rect[3])

                bottom = self.replay(
                    [*open_history, {
                        "t": 6.2,
                        "type": "wheel",
                        "key": "query-sidebar",
                        "dy": -4000,
                    }],
                    until=7.5,
                    size=size,
                    theme=THEME_MODE,
                    snap=(self.artifacts / f"history-long-list-bottom-{size}.png")
                    if self.artifacts else None,
                )
                scrolled_sidebar = rect(bottom, "query-sidebar")
                scrolled_first = rect(bottom, "query-history-entry-0")
                scrolled_last = rect(bottom, "query-history-entry-39")
                self.assertLess(scrolled_first[1], scrolled_sidebar[1])
                self.assertGreaterEqual(scrolled_last[1], scrolled_sidebar[1])
                self.assertLessEqual(
                    scrolled_last[1] + scrolled_last[3],
                    scrolled_sidebar[1] + scrolled_sidebar[3],
                )
                self.assertLess(rect(bottom, "query-history-search-row")[1], search_rect[1])
                self.assertLess(rect(bottom, "query-history-scope-row")[1], scope_rect[1])
                self.assertLess(rect(bottom, "query-history-search-row")[1], sidebar_rect[1])
                self.assertLess(rect(bottom, "query-history-scope-row")[1], sidebar_rect[1])
                self.assertEqual(history.read_bytes(), before)
                print(f"QH Native {THEME_MODE.title()} long-list geometry", json.dumps({
                    "viewport": size,
                    "panelWidth": list_rect[2],
                    "sidebar": sidebar_rect,
                    "list": list_rect,
                    "rowHeight": first_rect[3],
                    "topRow": first_rect,
                    "bottomRowAtTop": last_rect,
                    "bottomRowAfterScroll": scrolled_last,
                    "search": search_rect,
                    "scope": scope_rect,
                }))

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
        self.expect_rendered(first, key="history-status-0-0", within="query-history-entry-0")
        self.expect_rendered(first, text=successful.rstrip(";"), within="query-history-entry-1")
        self.expect_rendered(first, key="history-status-1-1", within="query-history-entry-1")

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
            tap(.5, "conn-open-e2e-sqlite"), tap(3, "home-quick-new-query"),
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
            tap(.5, "conn-open-e2e-other"), tap(3, "home-quick-new-query"),
            tap(4, "query-library-history-toggle"),
        ], until=6)
        self.expect_rendered(empty, key="query-history-empty")
        self.assertFalse(visible(empty, key="query-history-list"))


    def test_legacy_query_history_collapses_consecutive_execution_only(self):
        """Migrate SQ-021 without confusing a collapsed card with a skipped execution."""
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(json.dumps({
            "ui": {"language": "en", "themeMode": THEME_MODE},
            "safeMode": False,
            "confirmDangerousExecution": True,
        }), encoding="utf-8")
        with sqlite3.connect(self.db) as db:
            db.executescript("CREATE TABLE counter (n INTEGER NOT NULL); INSERT INTO counter VALUES (0);")
        repeated = "UPDATE counter SET n = n + 1;"
        separator = "SELECT n FROM counter;"
        open_history = [
            tap(.5, "conn-open-e2e-sqlite"),
            tap(3, "home-quick-new-query"),
            tap(4.5, "query-library-history-toggle"),
        ]
        history_file = self.root / "query-history.json"

        first = self.replay([
            *open_history, *fill(5.2, "sql-editor-scroll", repeated),
            tap(8, "sql-run"), tap(8.3, "query-dangerous-review-confirm"),
            tap(10.5, "sql-run"), tap(10.8, "query-dangerous-review-confirm"),
            tap(13, "sql-run"), tap(13.3, "query-dangerous-review-confirm"),
        ], until=15.5)
        self.expect_rendered(first, text=repeated, within="query-history-entry-0")
        self.expect_rendered(first, key="history-status-0-0", within="query-history-entry-0")
        self.assertFalse(visible(first, key="query-history-entry-1"))
        with sqlite3.connect(self.db) as db:
            self.assertEqual(db.execute(separator).fetchone(), (3,))
        saved = json.loads(history_file.read_text(encoding="utf-8"))
        self.assertEqual([(r["sql"], r["success"]) for r in saved], [(repeated, True)])

        second = self.replay([
            *open_history, *fill(5.2, "sql-editor-scroll", separator), tap(8, "sql-run"),
            *fill(10, "sql-editor-scroll", repeated), tap(13, "sql-run"),
            tap(13.3, "query-dangerous-review-confirm"),
        ], until=15.5)
        for index, sql in enumerate((repeated, separator.rstrip(";"), repeated)):
            self.expect_rendered(second, text=sql, within=f"query-history-entry-{index}")
        self.assertFalse(visible(second, key="query-history-entry-3"))
        with sqlite3.connect(self.db) as db:
            self.assertEqual(db.execute(separator).fetchone(), (4,))
        stored = json.loads(history_file.read_text(encoding="utf-8"))
        self.assertEqual(stored[0]["id"], saved[0]["id"])
        self.assertEqual(len({r["id"] for r in stored}), 3)


    def test_current_bottom_history_responsive_scroll_and_search_preserve_archive(self):
        """Exercise the actual full-width bottom History owner, not the legacy side dock."""
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME_MODE}}), encoding="utf-8")
        # Opening the writable fixture may initialize WAL, so seal its bytes
        # after that expected local setup instead of mistaking setup for SQL.
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute("PRAGMA journal_mode=WAL").fetchone(), ("wal",))
        database_before = self.db.read_bytes()
        history = self.root / "query-history.json"
        now = datetime.now(timezone.utc)
        def row(index, connection, sql):
            return {
                "id": f"bottom-history-{index}", "connectionId": connection,
                "database": "main", "schema": None, "sql": sql,
                "executedAt": (now - timedelta(seconds=39 - index)).isoformat(
                    timespec="seconds").replace("+00:00", "Z"),
                "executionTimeMs": 1, "rowsAffected": 1, "success": True, "errorMessage": None,
            }
        history.write_text(json.dumps([
            *(row(i, "e2e-sqlite", f"SELECT {i} AS qh_bottom_marker;") for i in range(40)),
            row(40, "foreign-connection", "SELECT 'foreign history must stay absent';"),
        ]), encoding="utf-8")
        bytes_before = history.read_bytes()
        opened = [
            tap(.5, "conn-open-e2e-sqlite"), tap(3, "home-quick-new-query"),
            {"t": 4.3, "type": "wheel", "key": "query-toolbar-scroll", "dx": -1200},
            tap(4.5, "query-library-history-toggle"),
        ]

        def element(tree, key_name):
            nodes = [e for e in tree["elements"] if e.get("key") == key_name
                     and not e.get("exiting") and e.get("opacity", 0) > .95]
            self.assertEqual(len(nodes), 1, key_name)
            return nodes[0]

        def rect(tree, key_name):
            return element(tree, key_name)["rect"]

        def row_count(tree, count):
            entries = [e for e in tree["elements"]
                       if (e.get("key") or "").startswith("query-history-entry-")
                       and not e.get("exiting")]
            self.assertEqual(len(entries), count)
            self.assertEqual(len({e["key"] for e in entries}), count)
            self.assertFalse(any("foreign history must stay absent" in (e.get("text") or "")
                                 for e in tree["elements"] if not e.get("exiting")))

        def sql_at(tree, index, expected):
            root = element(tree, f"query-history-entry-{index}")
            descendants = [e.get("text") for e in tree["elements"]
                           if e.get("path", "").startswith(root["path"] + "/")
                           and not e.get("exiting") and (e.get("key") or "").startswith("history-sql-")]
            self.assertEqual(descendants, [expected])

        widths = []
        for width in (960, 760):
            size = f"{width}x640"
            with self.subTest(size=size):
                top = self.replay(opened, until=6.2, size=size, theme=THEME_MODE,
                                  snap=(self.artifacts / f"bottom-history-top-{size}.png")
                                  if self.artifacts else None)
                row_count(top, 40)
                sql_at(top, 0, "SELECT 39 AS qh_bottom_marker;")
                sql_at(top, 39, "SELECT 0 AS qh_bottom_marker;")
                dock, editor, listing = [rect(top, k) for k in
                                        ("query-sidebar", "sql-editor-scroll", "query-history-list")]
                search, scope = [rect(top, k) for k in
                                 ("query-history-search-row", "query-history-scope-row")]
                newest, oldest = [rect(top, f"query-history-entry-{i}") for i in (0, 39)]
                # Full-width bottom dock fits the actual window and follows the
                # editor; its one scroll gutter accounts for the measured 10pt.
                self.assertGreaterEqual(dock[0], 0)
                self.assertLessEqual(dock[0] + dock[2], width + .5)
                self.assertLessEqual(dock[1] + dock[3], 640.5)
                self.assertGreaterEqual(dock[1], editor[1] + editor[3] - .5)
                self.assertAlmostEqual(listing[0], dock[0], delta=1)
                self.assertAlmostEqual(listing[2], dock[2] - 10, delta=1)
                self.assertAlmostEqual(search[2], listing[2], delta=1)
                self.assertAlmostEqual(scope[2], listing[2], delta=1)
                self.assertAlmostEqual(scope[1], search[1] + search[3], delta=1)
                self.assertGreaterEqual(newest[1], scope[1] + scope[3])
                self.assertLessEqual(newest[1] + newest[3], dock[1] + dock[3])
                self.assertGreater(oldest[1], dock[1] + dock[3])
                widths.append(listing[2])

                bottom = self.replay([*opened, {"t": 6.4, "type": "wheel",
                                      "key": "query-sidebar", "dy": -4000}],
                                     until=8.0, size=size, theme=THEME_MODE,
                                     snap=(self.artifacts / f"bottom-history-bottom-{size}.png")
                                     if self.artifacts else None)
                row_count(bottom, 40)
                sql_at(bottom, 39, "SELECT 0 AS qh_bottom_marker;")
                bottom_dock = rect(bottom, "query-sidebar")
                first_after, last_after = [rect(bottom, f"query-history-entry-{i}") for i in (0, 39)]
                self.assertEqual(bottom_dock, dock)
                self.assertLess(first_after[1], dock[1])
                self.assertGreaterEqual(last_after[1], dock[1])
                self.assertLessEqual(last_after[1] + last_after[3], dock[1] + dock[3] + 1)
                self.assertLess(rect(bottom, "query-history-search-row")[1], search[1])
                self.assertLess(rect(bottom, "query-history-scope-row")[1], scope[1])
                self.assertEqual(history.read_bytes(), bytes_before)
                self.assertEqual(self.db.read_bytes(), database_before)
        self.assertEqual(len(widths), 2)
        self.assertAlmostEqual(widths[0] - widths[1], 200, delta=1)

        # Query the actual native scoped history from the current bottom dock,
        # then clear the search. Casefold, whitespace and exact membership
        # must remain correct after borrowing the original typed rows.
        matched = [*opened, *fill(6.5, "query-history-search", "  SELECT 17 AS QH_BOTTOM_MARKER  ")]
        one = self.replay(matched, until=9, size="960x640", theme=THEME_MODE)
        row_count(one, 1)
        self.expect_rendered(one, text="SELECT 17 AS qh_bottom_marker;", within="query-history-list")
        restored = self.replay([*matched, tap(9.2, "query-history-search"),
                                key(9.5, "a", cmd=True), key(9.8, "Backspace")],
                               until=11.5, size="960x640", theme=THEME_MODE)
        row_count(restored, 40)
        sql_at(restored, 0, "SELECT 39 AS qh_bottom_marker;")
        sql_at(restored, 39, "SELECT 0 AS qh_bottom_marker;")
        self.assertEqual(history.read_bytes(), bytes_before)
        self.assertEqual(self.db.read_bytes(), database_before)

    def test_legacy_query_library_switches_panels_without_losing_result(self):
        """Exercise SQ-005 and SQ-015/017/018 with Rune's query-library tabs."""
        fixture(self.store, self.db)
        favorites_dir = self.root / "favorites"
        favorites_dir.mkdir()
        (favorites_dir / "test-favorite.sql").write_text(
            "-- title: 我的测试收藏\n-- connectionId: e2e-sqlite\nSELECT 999 AS fav_test",
            encoding="utf-8",
        )
        favorite_sql = "SELECT 999 AS fav_test"
        favorite_expected = "999"
        favorite_run = query_steps(favorite_sql)
        to_favorites = tap(10.3, "query-library-favorites-toggle")
        to_snippets = tap(12, "query-sidebar-tab-snippets")

        def check(tree, panels, expected):
            for kind in ("favorites", "history", "snippets"):
                key = f"query-{kind}-panel"
                if kind in panels:
                    self.expect_rendered(tree, key=key)
                else:
                    self.assertFalse(visible(tree, key=key))
            if expected is not None:
                self.expect_rendered(tree, text=expected, within="result-cell-0-0")
            self.expect_rendered(tree, key="query-library-favorites-toggle")

        favorites_snap = (
            self.artifacts / "query-library-favorites-1280x900-native.png"
            if self.artifacts else None
        )
        favorites = self.replay(
            [*favorite_run, to_favorites], until=11.7,
            size="1280x900", theme=THEME_MODE, snap=favorites_snap,
        )
        check(favorites, {"favorites"}, favorite_expected)
        self.expect_rendered(favorites, text="我的测试收藏", within="query-favorites-panel")
        self.expect_rendered(
            favorites,
            key="query-favorites-root-path",
            within="query-favorites-panel",
        )
        self.expect_rendered(
            favorites,
            key="favorite-sql-0",
            text="SELECT 999 AS fav_test",
            within="query-favorites-panel",
        )
        if sys.platform.startswith("linux"):
            # The stock Linux host now exposes the scoped read-only Favorites
            # snapshot. Its opaque version cannot authorize deleting a mutable
            # file. Keep the actual panel/result behavior without pretending the
            # legacy hover-delete action is supported on this path.
            self.assertFalse(any(node.get("key") == "favorite-delete-0"
                                 for node in favorites["elements"]))
            hovered_favorite = self.replay(
                [*favorite_run, to_favorites,
                 {"t": 10.8, "type": "move", "key": "favorite-row-0"}],
                until=11.1, size="1280x900", theme=THEME_MODE,
            )
            check(hovered_favorite, {"favorites"}, favorite_expected)
            self.assertFalse(any(node.get("key") == "favorite-delete-0"
                                 for node in hovered_favorite["elements"]))
            self.assertEqual((favorites_dir / "test-favorite.sql").read_text(encoding="utf-8"),
                             "-- title: 我的测试收藏\n-- connectionId: e2e-sqlite\n"
                             "SELECT 999 AS fav_test")
            self.assertFalse((favorites_dir / ".trash").exists())
        else:
            delete_button = next(
                node for node in favorites["elements"] if node.get("key") == "favorite-delete-0"
            )
            self.assertEqual(delete_button["opacity"], 0.0)
            hovered_favorite = self.replay(
                [*favorite_run, to_favorites,
                 {"t": 10.8, "type": "move", "key": "query-favorite-test-favorite"}],
                until=11.1,
                size="1280x900",
                theme=THEME_MODE,
            )
            self.expect_rendered(
                hovered_favorite,
                key="favorite-delete-0",
                within="query-favorites-panel",
            )
            deleted_favorite = self.replay(
                [*favorite_run, to_favorites,
                 {"t": 10.8, "type": "move", "key": "query-favorite-test-favorite"},
                 tap(11.1, "favorite-delete-0")],
                until=12.3,
                size="1280x900",
                theme=THEME_MODE,
            )
            self.expect_rendered(deleted_favorite, text=favorite_expected, within="result-cell-0-0")
            self.assertFalse(visible(deleted_favorite, key="favorite-title-0"))
            trashed = list((favorites_dir / ".trash").glob("*__test-favorite.sql"))
            self.assertEqual(len(trashed), 1)
            self.assertEqual(trashed[0].read_text(encoding="utf-8"),
                             "-- title: 我的测试收藏\n-- connectionId: e2e-sqlite\n"
                             "SELECT 999 AS fav_test")
        snippets_snap = (
            self.artifacts / "query-library-snippets-1280x900-native.png"
            if self.artifacts else None
        )
        snippets = self.replay(
            [*favorite_run, to_favorites, to_snippets], until=13.5,
            size="1280x900", theme=THEME_MODE, snap=snippets_snap,
        )
        check(snippets, {"snippets"}, favorite_expected)
        self.expect_rendered(snippets, key="query-snippets-empty")
        snippet_menu_snap = (
            self.artifacts / "query-snippet-menu-1280x900-native.png"
            if self.artifacts else None
        )
        snippet_menu = self.replay(
            [*favorite_run, tap(10.3, "editor-snippets-button")], until=11.7,
            size="1280x900", theme=THEME_MODE, snap=snippet_menu_snap,
        )
        self.expect_rendered(snippet_menu, key="snippet-menu")
        self.expect_rendered(snippet_menu, key="snippet-select-all")

        history_sql = "SELECT 456 AS qh_marker_b;"
        history_expected = "456"
        history_steps = [
            *query_steps("SELECT 'main' AS current_database;"),
            *fill(10.2, "sql-editor-scroll", "SELECT 123 AS qh_marker_a;"),
            tap(13.7, "sql-run"),
            *fill(15.2, "sql-editor-scroll", history_sql),
            tap(18.7, "sql-run"),
            tap(21, "query-library-history-toggle"),
        ]
        history_snap = (
            self.artifacts / "query-library-history-1280x900-native.png"
            if self.artifacts else None
        )
        history = self.replay(
            history_steps, until=22.4, size="1280x900", theme=THEME_MODE, snap=history_snap,
            checkpoints=(20.8,),
        )
        before_history = json.loads((self.root / "tree.0.json").read_bytes())
        check(before_history, set(), history_expected)
        # Standalone History occupies the bottom result area. It must show the
        # actual statements, not an independently painted result surface.
        check(history, {"history"}, None)
        self.assertFalse(visible(history, key="result-cell-0-0"))
        self.expect_rendered(history, key="query-history-list")
        for sql in ("SELECT 456 AS qh_marker_b", "SELECT 123 AS qh_marker_a",
                    "SELECT 'main' AS current_database"):
            self.expect_rendered(history, text=sql, within="query-history-list")

        concealed = self.replay(favorite_run, until=10)
        self.assertFalse(visible(concealed, key="query-sidebar-pane"))
        self.assertFalse(visible(concealed, key="splitter:query-sidebar-width"))
        self.expect_rendered(concealed, text=favorite_expected, within="result-cell-0-0")
        for key in (
            "query-library-favorites-toggle",
            "query-library-history-toggle",
            "editor-snippets-button",
        ):
            self.expect_rendered(concealed, key=key)
        closed = self.replay([
            *history_steps, tap(22.8, "query-library-history-toggle"),
        ], until=24.1, size="1280x900", theme=THEME_MODE, checkpoints=(20.8, 22.4))
        before_close, open_history = [
            json.loads((self.root / f"tree.{i}.json").read_bytes()) for i in range(2)
        ]
        if self.artifacts:
            for i, label in enumerate(("result-before-history", "open-history-before-close")):
                (self.artifacts / f"{self._testMethodName}-{label}.tree.json").write_bytes(
                    (self.root / f"tree.{i}.json").read_bytes())
        check(before_close, set(), history_expected)
        check(open_history, {"history"}, None)
        for sql in ("SELECT 456 AS qh_marker_b", "SELECT 123 AS qh_marker_a",
                    "SELECT 'main' AS current_database"):
            self.expect_rendered(open_history, text=sql, within="query-history-list")
        check(closed, set(), history_expected)
        self.assertFalse(visible(closed, key="query-sidebar-pane"))
        self.assertFalse(visible(closed, key="query-history-panel"))
