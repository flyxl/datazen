"""Shell dialogs through the stock Native application and a disposable SQLite file."""

import json
import sqlite3
from contextlib import closing

from offline import key
from scenarios import fixture, query_steps, tap, visible


class ShellDialogJourneys:
    def set_shell_fixture(self, theme):
        fixture(self.store, self.db)
        # The live SQLite driver puts writable profiles in WAL mode at open.
        # Capture the physical baseline after this one-time header change.
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute("PRAGMA journal_mode=WAL").fetchone(), ("wal",))
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": theme}}), encoding="utf-8",
        )
        return self.store.read_bytes(), self.db.read_bytes()

    def assert_shell_focused(self, tree, expected):
        self.assertTrue(any(
            node.get("key") == expected and node.get("focused") and not node.get("exiting")
            for node in tree["elements"]
        ), expected)

    def assert_query_editor_focused(self, tree):
        self.assertTrue(any(
            node.get("focused") and "/query-code-editor/" in node["path"]
            and not node.get("exiting")
            for node in tree["elements"]
        ), "focus returned inside the query editor")

    def test_collapsed_rail_tooltip_is_hidden_when_the_window_loses_focus(self):
        hint = "rail-workflows-hint-tooltip"
        hover = {"t": 1.2, "type": "move", "key": "rail-workflows"}
        for theme in ("light", "dark"):
            with self.subTest(theme=theme):
                (self.root / "settings.json").write_text(json.dumps({
                    "ui": {"language": "en", "themeMode": theme},
                }), encoding="utf-8")
                hint_image = self.artifacts / f"native-{theme}-rail-hint.png" if self.artifacts else None
                shown = self.replay([hover], until=2.0, size="960x640", snap=hint_image)
                self.expect_rendered(shown, key=hint)
                button = next(node for node in shown["elements"] if node.get("key") == "rail-workflows")
                tooltip = next(node for node in shown["elements"] if node.get("key") == hint)
                self.assertGreaterEqual(tooltip["rect"][0], sum(button["rect"][::2]))
                self.assertFalse(button.get("help"), "collapsed rail must show only the app hint")
                hidden = self.replay([
                    hover, {"t": 1.8, "focus": False},
                ], until=2.4, size="960x640")
                self.assertFalse(visible(hidden, key=hint))
                self.expect_rendered(hidden, key="rail-workflows")

    def test_close_window_shortcut_keeps_a_query_that_cannot_stop(self):
        self.assert_running_window_close({
            **key(10.2, "w", cmd=True), "shift": True,
        })

    def test_system_close_request_keeps_a_query_that_cannot_stop(self):
        self.assert_running_window_close({"t": 10.2, "close_request": True})

    def assert_running_window_close(self, close_request):
        original = self.set_shell_fixture("dark")
        sql = (
            "WITH RECURSIVE work(n) AS (VALUES(0) UNION ALL "
            "SELECT n+1 FROM work WHERE n<200000000) SELECT SUM(n) FROM work;"
        )
        editor = "sql-editor-scroll"
        query = query_steps(sql)
        query[-2] = {"t": 5.1, "type": "paste", "text": sql}
        opened = [
            *query, tap(9.7, editor), close_request,
        ]
        dialog = "running-close-dialog"
        shown = self.replay(opened, until=11.1, size="960x640")
        self.expect_rendered(shown, text="Close the window with a running query?", within=dialog)
        self.expect_rendered(shown, key="query-loading")
        self.assertFalse(visible(shown, text="A query is still running."))
        self.assert_shell_focused(shown, f"{dialog}-close")

        refused = self.replay([
            *opened, tap(11.6, "confirm-dialog-ok"),
        ], until=13.3, size="960x640")
        self.assertFalse(visible(refused, key=dialog))
        self.expect_rendered(refused, key="query-loading")
        self.expect_rendered(refused, text="The query could not be stopped.")
        self.assert_query_editor_focused(refused)
        self.assertEqual((self.store.read_bytes(), self.db.read_bytes()), original)

    def test_query_result_dialog_contains_error_and_blocks_workspace_shortcuts(self):
        self.run_query_result_dialog("dark", "960x640")

    def test_light_wide_query_result_dialog_returns_focus(self):
        self.run_query_result_dialog("light", "1440x900")

    def run_query_result_dialog(self, theme, size):
        original = self.set_shell_fixture(theme)
        sql = "SELECT 'unfinished"
        dialog = "result-message-dialog"
        query = query_steps(sql)[:-2]
        opened = [
            *query,
            {"t": 5.1, "type": "paste", "text": sql},
            key(6, "Enter", cmd=True),
            key(7, "n", cmd=True),
        ]
        snapshot = self.artifacts / f"result-query-error-{theme}.png" if self.artifacts else None
        shown = self.replay(opened, until=8, size=size, theme=theme, snap=snapshot)
        self.expect_rendered(shown, key=dialog)
        self.expect_rendered(shown, key="result-message-text", within=dialog)
        rects = {node.get("key"): node["rect"] for node in shown["elements"] if not node.get("exiting")}
        x, y, width, height = rects[dialog]
        view_width, view_height = shown["viewport"]
        self.assertAlmostEqual(x + width / 2, view_width / 2, delta=2)
        self.assertAlmostEqual(y + height / 2, view_height / 2, delta=2)
        self.assertLess(rects["result-message-copy"][0], rects["result-message-ok"][0])
        self.assertFalse(visible(shown, key="query-loading"))
        self.assertFalse(visible(shown, key="tab-2"), "Mod-N is held by the modal")
        self.assert_shell_focused(shown, f"{dialog}-close")
        message = next(n["text"] for n in shown["elements"] if n.get("key") == "result-message-text")
        self.assertIn("The SQLite statement is not complete.", message)

        copied = self.replay([
            *opened, key(8.15, "Tab"), key(8.6, "Enter"),
        ], until=9.25, size=size, theme=theme)
        self.expect_rendered(copied, key="result-message-copy")
        self.expect_rendered(copied, text="Copied", within=dialog)

        dismissed = self.replay([
            *opened, key(8.2, "Escape"),
        ], until=9.1, size=size, theme=theme)
        self.assertFalse(visible(dismissed, key=dialog))
        self.assert_query_editor_focused(dismissed)
        self.assertEqual((self.store.read_bytes(), self.db.read_bytes()), original)

    def test_sqlite_running_close_decline_and_unsupported_stop_keep_the_query(self):
        original = self.set_shell_fixture("light")
        sql = (
            "WITH RECURSIVE work(n) AS (VALUES(0) UNION ALL "
            "SELECT n+1 FROM work WHERE n<200000000) SELECT SUM(n) FROM work;"
        )
        editor = "sql-editor-scroll"
        query = query_steps(sql)
        query[-2] = {"t": 5.1, "type": "paste", "text": sql}
        opened = [*query, tap(9.45, editor), key(10.2, "w", cmd=True)]
        dialog = "running-close-dialog"

        shown = self.replay(opened, until=11.1, size="960x640")
        self.expect_rendered(shown, key=dialog)
        self.expect_rendered(shown, key="running-close-dialog-code-text", text=sql.removesuffix(";"), within=dialog)
        self.expect_rendered(shown, key="confirm-dialog-cancel", within=dialog)
        self.expect_rendered(shown, key="confirm-dialog-ok", within=dialog)
        self.assert_shell_focused(shown, f"{dialog}-close")

        declined = self.replay([
            *opened, key(11.3, "n", cmd=True), key(11.75, "Escape"),
        ], until=12.6, size="960x640")
        self.assertFalse(visible(declined, key=dialog))
        self.assertFalse(visible(declined, key="tab-2"), "the covered worksheet ignored Mod-N")
        self.expect_rendered(declined, key="query-loading")
        self.assert_query_editor_focused(declined)

        refused = self.replay([
            *opened, tap(11.6, "confirm-dialog-ok"),
        ], until=13.3, size="960x640")
        self.assertFalse(visible(refused, key=dialog))
        self.expect_rendered(refused, key=editor)
        self.expect_rendered(refused, key="query-loading")
        self.expect_rendered(refused, text="The database did not accept the query stop.")
        self.assertEqual((self.store.read_bytes(), self.db.read_bytes()), original)
