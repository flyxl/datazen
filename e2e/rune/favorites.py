"""Native replacement for the current Query Library favorite journey."""

import json
import os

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
