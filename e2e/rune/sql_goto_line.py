"""Scoped Go to Line input, live native SQLite editor and centered caret."""
import json

from offline import key
from query_editor_assertions import expect_sql_document, sql_document, sql_textbox_focused
from scenarios import fixture, tap, visible


def _node(tree, name):
    return next(x for x in tree["elements"] if x.get("key") == name and not x.get("exiting"))


class SqlGoToLineJourney:
    def test_native_query_goto_line_center_focus_and_no_sql_execution(self):
        fixture(self.store, self.db)
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        self.store.chmod(0o600)
        self.addCleanup(self.db.chmod, 0o600)
        self.db.chmod(0o400)
        before = self.db.read_bytes()
        sql = "\n".join(f"-- row {n:03d}" for n in range(1, 121))
        def paste(at, text):
            return {"t": at, "type": "paste", "text": text}
        def go(at):
            return {"t": at, "type": "key", "name": "g", "code": "KeyG",
                    "base": "g", "cmd": True, "alt": True}
        route = [tap(.5, "conn-open-e2e-sqlite"), tap(3.0, "home-quick-new-query"),
                 tap(4.0, "sql-editor-scroll"), paste(4.5, sql)]
        opened = [*route, go(5.0)]
        dialog = self.replay(opened, until=5.5)
        self.expect_rendered(dialog, text="120", within="sql-goto-line-input")
        submitted = [*opened, paste(5.6, "60:3"), key(6.1, "Enter")]
        jumped = self.replay(submitted, until=6.6)
        self.assertFalse(visible(jumped, key="sql-goto-line-panel"))
        self.assertTrue(sql_textbox_focused(jumped))
        expect_sql_document(self, jumped, sql)
        marked = self.replay([*submitted, paste(6.8, "X")], until=7.4)
        marked_lines = sql_document(marked).splitlines()
        self.assertEqual(marked_lines[59], "-- Xrow 060")
        self.assertEqual(len(marked_lines), 120)
        # Cancel preserves the current viewport rather than revealing the
        # caret. Physically scroll to the document end before opening this
        # separate dialog, so we can witness preservation on-screen.
        x, y, w, h = _node(jumped, "sql-editor-scroll")["rect"]
        wheel = {"t": 5.0, "type": "wheel", "x": x + w / 2, "y": y + h / 2, "dy": -3600}
        end_route = [*route, wheel]
        end = self.replay(end_route, until=5.85)
        expect_sql_document(self, end, sql)
        self.assertTrue(sql_textbox_focused(end))

        cancelled = self.replay([*end_route, go(6.0), paste(6.55, "60"),
                                 key(6.95, "Escape"), paste(7.45, "X")], until=8.05)
        self.assertFalse(visible(cancelled, key="sql-goto-line-panel"))
        self.assertTrue(sql_textbox_focused(cancelled))
        cancelled_lines = sql_document(cancelled).splitlines()
        self.assertEqual(cancelled_lines[-1], "-- row 120X")
        self.assertEqual(cancelled_lines[:-1], sql.splitlines()[:-1])
        find = self.replay([*route, key(4.9, "f", cmd=True), go(5.4)], until=5.9)
        self.assertTrue(visible(find, key="sql-find-input"))
        self.assertFalse(visible(find, key="sql-goto-line-panel"))
        for scene in (dialog, jumped, marked, end, cancelled, find):
            self.assertFalse(visible(scene, key="result-workspace"))
        history = self.root / "query-history.json"
        self.assertFalse(history.exists() and json.loads(history.read_bytes()))
        self.assertEqual(self.db.read_bytes(), before)
