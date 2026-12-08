"""Checks for retained Query history and fullscreen through the mounted Dashboard."""
from datetime import datetime

from scenarios import tap, visible


def check_query_overlays(self, open_board, widget, observed_at_ms, guarded_files):
    # Open the two read-only presentations against the real retained run.
    # A fresh process for each replay keeps prior UI state out of the result.
    before = {path: path.read_bytes() for path in guarded_files}
    for size in ("960x640", "1440x900"):
        for opener, close, content in [
            (f"dashboard-query-history-open-{widget}", "dashboard-query-history-close",
             "dashboard-query-history-detail"),
            (f"dashboard-exact-retained-expand-{widget}", "dashboard-exact-retained-collapse",
             "dashboard-exact-retained-expanded-content"),
        ]:
            with self.subTest(opener=opener, viewport=size):
                actions = [*open_board, tap(2.4, opener)]
                screenshot = self.artifacts / f"{close}-dark-{size}.png" if self.artifacts else None
                opened_overlay = self.replay(actions, until=3.4, size=size, theme="dark",
                                             snap=screenshot)
                self.expect_rendered(opened_overlay, key=close)
                self.assertTrue(any(node.get("key") == close and node.get("focused")
                                    for node in opened_overlay["elements"]))
                page_x, page_y, page_w, page_h = self._settled_rect(opened_overlay, "dashboards-page")
                if close == "dashboard-query-history-close":
                    button, = [node for node in opened_overlay["elements"]
                               if node.get("key") == close and not node.get("exiting")]
                    self.assertEqual((button["role"], button["label"]), ("button", "Close"))
                    self.assertEqual(button["rect"][2:], [28, 28])
                    displayed_time = datetime.fromtimestamp(observed_at_ms // 1000).strftime("%Y-%m-%d %H:%M:%S")
                    self.expect_rendered(opened_overlay, text=displayed_time, within="dashboard-query-history-index")
                    panel_w = min(768, page_w)
                    self.assertEqual(self._settled_rect(opened_overlay, "dashboard-query-history-panel"),
                                     [page_x + page_w - panel_w, page_y, panel_w, page_h])
                else:
                    dialogs = [node for node in opened_overlay["elements"] if
                               (node.get("key") or "").startswith("dashboard-exact-retained-expanded-")
                               and node.get("role") == "dialog" and not node.get("exiting")]
                    self.assertEqual([node["rect"] for node in dialogs],
                                     [[0, page_y, opened_overlay["viewport"][0], page_h]])
                self.expect_rendered(opened_overlay, text="fresh customer", within=content)
                if close == "dashboard-query-history-close":
                    changed = [*actions, tap(3.6, "dashboard-query-history-show-table")]
                    table_snap = self.artifacts / f"dashboard-history-table-dark-{size}.png" if self.artifacts else None
                    table = self.replay(changed, until=4.5, size=size, theme="dark", snap=table_snap)
                    self.expect_rendered(table, key="dashboard-query-history-table")
                    self.expect_rendered(table, text="fresh customer", within="dashboard-query-history-table")
                    self.assertFalse(visible(table, key="dashboard-query-history-chart"))
                    dismiss_at = 4.75
                else:
                    collapsed = [*actions, tap(3.6, "chart-axis-config-collapse")]
                    axes_snap = self.artifacts / f"dashboard-expanded-axes-collapsed-dark-{size}.png" if self.artifacts else None
                    rail = self.replay(collapsed, until=4.5, size=size, theme="dark", snap=axes_snap)
                    self.expect_rendered(rail, key="chart-axis-config-toggle")
                    self.assertFalse(visible(rail, key="chart-axis-config-collapse"))
                    changed = [*collapsed, tap(4.75, "chart-axis-config-toggle")]
                    restored = self.replay(changed, until=5.65, size=size, theme="dark")
                    self.expect_rendered(restored, key="chart-axis-config-collapse")
                    self.assertFalse(visible(restored, key="chart-axis-config-toggle"))
                    dismiss_at = 5.9
                returned = self.replay([*changed, {"t": dismiss_at, "type": "key", "name": "Escape"}],
                                       until=dismiss_at + .9, size=size, theme="dark")
                self.assertFalse(visible(returned, key=close))
                self.assertTrue(any(node.get("key") == opener and node.get("focused")
                                    for node in returned["elements"]))
                self.assertEqual({path: path.read_bytes() for path in guarded_files}, before)


def check_failed_history(self, open_board, widget, good_run, guarded_files):
    before = {path: path.read_bytes() for path in guarded_files}
    history = [*open_board, tap(2.4, f"dashboard-query-history-open-{widget}")]
    failed = self.replay(history, until=3.4, size="960x640", theme="dark")
    self.expect_rendered(failed, key="dashboard-query-history-sql-error",
                         within="dashboard-query-history-detail")
    previous = self.replay([*history, tap(3.5, f"dashboard-query-history-entry-{good_run}")],
                           until=4.4, size="960x640", theme="dark")
    self.expect_rendered(previous, text="fresh customer", within="dashboard-query-history-detail")
    self.assertEqual({path: path.read_bytes() for path in guarded_files}, before)
