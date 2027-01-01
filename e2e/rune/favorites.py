"""Native replacement for the current Query Library favorite journey."""

import json
import os
import sqlite3
from contextlib import closing
import sys
import unittest

from offline import fill
from query_editor_assertions import sql_document
from scenarios import fixture, query_steps, tap, visible

THEME_MODE = os.environ.get("DATAZEN_NATIVE_THEME")
if THEME_MODE not in ("light", "dark"):
    THEME_MODE = "light"


class FavoritesJourney:
    def test_query_favorite_real_file_restart_restore_and_execute(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME_MODE}}),
            encoding="utf-8",
        )
        statement = "SELECT customer_name FROM customers WHERE id=2;"
        title = "SQLite favorite"
        favorites = self.root / "favorites"
        editor = [*query_steps(statement)[:-1], tap(8.5, "editor-favorite-button")]

        dialog = self.replay(editor, until=9.6)
        self.expect_rendered(dialog, key="query-favorite-dialog")
        self.expect_rendered(dialog, key="query-favorite-sql", text=statement)
        self.assertFalse(list(favorites.glob("*.sql")))
        self.assertFalse((self.root / "query-history.json").exists())

        saved = self.replay([
            *editor,
            *fill(9.0, "query-favorite-title-input", title),
            tap(10.5, "query-favorite-save"),
        ], until=11.7)
        self.assertFalse(visible(saved, key="query-favorite-dialog"))
        paths = list(favorites.glob("*.sql"))
        self.assertEqual(len(paths), 1)
        path = paths[0]
        content = path.read_text(encoding="utf-8")
        self.assertIn(f"-- title: {title}\n", content)
        self.assertIn("-- connectionId: e2e-sqlite\n", content)
        self.assertTrue(content.endswith(f"{statement}\n"))

        restore = [
            tap(.5, "conn-open-e2e-sqlite"),
            tap(3, "home-quick-new-query"),
            tap(4.3, "query-library-favorites-toggle"),
            tap(5.1, "favorite-row-0"),
        ]
        reopened = self.replay(restore, until=6.3)
        self.expect_rendered(reopened, text=title, within="query-favorites-panel")
        self.assertEqual(sql_document(reopened), statement + "\n")
        self.assertFalse(visible(reopened, text="fixture-lin", within="result-workspace"))
        self.assertFalse((self.root / "query-history.json").exists())
        self.assertEqual(path.read_text(encoding="utf-8"), content)
        result = self.replay([*restore, tap(6.4, "sql-run")], until=8.8)
        self.expect_rendered(result, text="fixture-lin", within="result-workspace")
        self.assertEqual(path.read_text(encoding="utf-8"), content)

    @unittest.skipUnless(sys.platform.startswith("linux"), "scoped Native Favorites are available on Linux")
    def test_scoped_favorites_refresh_and_read_only_context_menu(self):
        """The actual file-backed sidebar refreshes, never executes or deletes SQL."""
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME_MODE}}),
            encoding="utf-8",
        )
        directory = self.root / "favorites"
        directory.mkdir()
        other = directory / "foreign.sql"
        other.write_text("-- title: Foreign favorite sentinel\n-- connectionId: other\n"
                         "SELECT 'foreign'\n", encoding="utf-8")
        saved = directory / "owned.sql"
        statement = "SELECT 'owned favorite';\n"
        saved_bytes = ("-- title: Owned favorite\n-- connectionId: e2e-sqlite\n" + statement).encode()
        foreign_bytes = other.read_bytes()
        # Opening a normal writable Native SQLite session initializes WAL.
        # Set that fixture mode before measuring untouched source bytes, so
        # neither permission narrowing nor connection initialization is mistaken
        # for evidence that the Favorites actions did not execute SQL.
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute("PRAGMA journal_mode=WAL").fetchone(), ("wal",))

        def database_snapshot():
            with closing(sqlite3.connect(self.db.as_uri() + "?mode=ro", uri=True)) as db:
                return (db.execute("SELECT type,name,tbl_name,sql FROM sqlite_master ORDER BY name").fetchall(),
                        db.execute("SELECT id,customer_name FROM customers ORDER BY id").fetchall())

        db_rows_before = database_snapshot()
        db_before = self.db.read_bytes()
        draft = "SELECT 'origin draft';"

        def add_saved():
            self.assertFalse(saved.exists())
            saved.write_bytes(saved_bytes)

        def secondary(at):
            return {"t": at, "type": "secondary-click", "key": "favorite-row-0"}

        def press(at, name, **mods):
            return {"t": at, "type": "key", "name": name, **mods}

        menu = "query-favorites-row-menu"
        actions = [
            *query_steps(draft)[:-1],
            tap(8.1, "query-library-favorites-toggle"),
            {"t": 9.4, "type": "mark", "name": "external-favorite-added"},
            tap(10.3, "query-favorites-refresh"),
            secondary(11.8),
            press(12.7, "Escape"),
            secondary(13.9), tap(14.7, f"{menu}-item2"),
            tap(15.5, "sql-editor-scroll"), press(15.8, "a", cmd=True),
            press(16.1, "v", cmd=True),
            *fill(17.2, "sql-editor-scroll", draft),
            secondary(19.6), tap(20.3, f"{menu}-item1"),
            *fill(21.7, "sql-editor-scroll", draft),
            secondary(24.1), tap(24.8, f"{menu}-item0"),
            tap(26.3, "tab-1"),
        ]
        tree = self.replay(actions, until=27.5, timeout=180,
                           checkpoints=(9.0, 9.9, 11.4, 12.3, 13.4, 16.7, 21.1, 25.8),
                           theme=THEME_MODE, marker_callbacks={"external-favorite-added": add_saved})
        checks = [json.loads((self.root / f"tree.{i}.json").read_bytes()) for i in range(8)]
        if self.artifacts:
            for i in range(len(checks)):
                (self.artifacts / f"{self._testMethodName}-{i:02d}-checkpoint.tree.json").write_bytes(
                    (self.root / f"tree.{i}.json").read_bytes())
        empty, unchanged, refreshed, opened, dismissed, copied, applied, new_tab = checks
        for state in (empty, unchanged):
            self.expect_rendered(state, key="query-favorites-empty")
            self.expect_rendered(state, key="query-favorites-refresh")
            self.assertFalse(visible(state, text="Owned favorite", within="query-favorites-panel"))
        self.expect_rendered(refreshed, key="query-favorites-root-path", within="query-favorites-panel")
        self.expect_rendered(refreshed, text="Owned favorite", within="query-favorites-panel")
        self.expect_rendered(refreshed, text=statement, within="favorite-row-0")
        self.assertFalse(visible(refreshed, key="query-favorites-empty"))
        for i, label in enumerate(("Open in New Tab", "Apply SQL", "Copy SQL")):
            self.expect_rendered(opened, key=f"{menu}-item{i}")
            self.expect_rendered(opened, within=f"{menu}-item{i}", text=label)
        # A scoped file can be externally replaced; no unguarded delete action
        # exists. Do not infer the old legacy delete action from this menu.
        self.assertFalse(visible(opened, key=f"{menu}-item3"))
        self.assertFalse(visible(opened, key="favorite-delete-0"))
        self.assertFalse(visible(dismissed, key=f"{menu}-item0"))
        self.assertEqual(sql_document(dismissed), draft)
        self.assertEqual(sql_document(copied), statement)
        self.assertEqual(sql_document(applied), statement)
        self.assertFalse(visible(applied, key="tab-2"), "Apply must reuse the current query tab")
        self.expect_rendered(new_tab, text="Owned favorite", within="tab-2")
        self.assertEqual(sql_document(new_tab), statement)
        self.assertEqual(sql_document(tree), draft, "Open in New Tab must preserve the originating draft")
        self.expect_rendered(tree, key="tab-2")
        for state in (*checks, tree):
            self.assertFalse(visible(state, text="Foreign favorite sentinel", within="query-favorites-panel"))
        self.assertFalse((self.root / "query-history.json").exists())
        self.assertFalse((directory / ".trash").exists())
        self.assertEqual(saved.read_bytes(), saved_bytes)
        self.assertEqual(other.read_bytes(), foreign_bytes)
        self.assertEqual(self.db.read_bytes(), db_before)
        self.assertEqual(database_snapshot(), db_rows_before)

    @unittest.skipUnless(sys.platform.startswith("linux"), "scoped Native Favorites are available on Linux")
    def test_scoped_hub_favorites_search_selects_the_actual_owned_sql_without_execution(self):
        """Navigator's real SQL library consumes the same scoped snapshot as the dock."""
        fixture(self.store, self.db)
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute("PRAGMA journal_mode=WAL").fetchone(), ("wal",))
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME_MODE}}), encoding="utf-8")
        directory = self.root / "favorites"
        directory.mkdir()
        wanted = "SELECT 'needle.one';\n"
        originals = {}
        for name, title, owner, sql in (
            ("a.sql", "Owned alpha", "e2e-sqlite", "SELECT 'unrelated';\n"),
            ("b.sql", "Owned beta", "e2e-sqlite", wanted),
            ("foreign.sql", "Foreign Hub sentinel", "other", wanted),
        ):
            path = directory / name
            payload = (f"-- title: {title}\n-- connectionId: {owner}\n" + sql).encode()
            path.write_bytes(payload)
            originals[path] = payload
        db_before = self.db.read_bytes()
        prefix = [tap(.5, "conn-open-e2e-sqlite"), tap(3, "home-quick-new-query"),
                  tap(4, "sql-editor-scroll"), {"t": 4.25, "type": "key", "name": "a", "cmd": True},
                  {"t": 4.5, "type": "key", "name": "Backspace"}, tap(5.2, "sql-favorites")]
        actions = [*prefix, *fill(7.2, "hub-search", "  NEEDLE.ONE  "),
                   *fill(9.6, "hub-search", "absent"),
                   *fill(12.2, "hub-search", "needle.one"), tap(14.8, "hub-favorite-0")]
        final = self.replay(actions, until=16.4, timeout=120, theme=THEME_MODE,
                            checkpoints=(6.8, 9.2, 11.8, 14.4))
        initial, hit, absent, repeated = [json.loads((self.root / f"tree.{i}.json").read_bytes())
                                          for i in range(4)]
        if self.artifacts:
            for i in range(4):
                (self.artifacts / f"{self._testMethodName}-{i:02d}-checkpoint.tree.json").write_bytes(
                    (self.root / f"tree.{i}.json").read_bytes())
        self.expect_rendered(initial, text="Owned alpha", within="navigator-sql-search")
        self.expect_rendered(initial, text="Owned beta", within="navigator-sql-search")
        for tree in (hit, repeated):
            self.expect_rendered(tree, text="Owned beta", within="hub-favorite-0")
            self.assertFalse(visible(tree, text="Owned alpha", within="navigator-sql-search"))
            self.assertFalse(visible(tree, key="hub-favorite-1"))
        self.assertFalse(visible(absent, key="hub-favorite-0"))
        self.expect_rendered(absent, key="hub-search")
        for tree in (initial, hit, absent, repeated, final):
            self.assertFalse(visible(tree, text="Foreign Hub sentinel", within="navigator-sql-search"))
        self.assertFalse(visible(final, key="navigator-sql-search"))
        self.assertEqual(sql_document(final), wanted)
        self.assertFalse(visible(final, key="tab-2"), "the selected editor keeps its owner")
        self.assertFalse((self.root / "query-history.json").exists())
        self.assertEqual({path: path.read_bytes() for path in originals}, originals)
        self.assertEqual(self.db.read_bytes(), db_before)
