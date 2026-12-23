"""Run against a packaged Native host; no separate build, server or external requests."""
import argparse
import json
from pathlib import Path
import sys
import unittest

import run
from offline import key
from scenarios import IN_WINDOW_TOOLS_MENU, fixture, open_tool_steps, query_steps, tap, visible


class ShellFooterJourneys(run.NativeJourneys):
    theme = "light"

    def test_query_footer_survives_a_route_round_trip(self):
        fixture(self.store, self.db)
        profile = json.loads(self.store.read_bytes())
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf8")
        original = self.db.read_bytes()
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": self.theme}}), encoding="utf8",
        )
        actions = [
            *query_steps("SELECT customer_name FROM customers ORDER BY id;"),
            tap(10.8, "rail-workflows"),
            tap(12, "rail-connections"),
        ]
        self.replay(actions, until=13.5, size="960x640", checkpoints=[10.5, 11.7, 13.1])
        frames = [json.loads((self.root / f"tree.{index}.json").read_bytes()) for index in range(3)]
        for frame in (frames[0], frames[2]):
            self.expect_rendered(frame, text="fixture-ada", within="result-workspace")
            self.expect_rendered(frame, key="status-connection-label", text="Connected")
            bar = self._settled_rect(frame, "content-status-bar")
            self.assertAlmostEqual(bar[3], 40, delta=.5)
            self.assertAlmostEqual(bar[1] + bar[3], frame["viewport"][1], delta=.5)
        self.assertFalse(visible(frames[1], key="content-status-bar"))
        self.assertEqual(self.db.read_bytes(), original)

    def test_main_frame_stays_aligned_through_scaled_workspace_routes(self):
        fixture(self.store, self.db)
        profile = json.loads(self.store.read_bytes())
        title = ("A very long isolated connection title " * 32).strip()
        profile["connections"][0].update(name=title, readOnly=True)
        self.store.write_text(json.dumps(profile), encoding="utf8")
        original = self.db.read_bytes()
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": self.theme}}), encoding="utf8",
        )
        routes = [
            ("rail-workflows", "workflow-workspace"),
            ("rail-dashboards", "dashboards-page"),
            ("rail-workspace", "workspace-view"),
            ("rail-wapps", "extension-management-page"),
        ]
        actions = [tap(.7, "conn-open-e2e-sqlite")]
        checkpoints = [3.6]
        for index, (button, _) in enumerate(routes):
            at = 4 + index * 2
            actions.extend([tap(at, button), tap(at + 1, "rail-connections")])
            checkpoints.extend([at + .8, at + 1.8])
        for size, scale in (("960x640", 2), ("1440x900", 1)):
            with self.subTest(size=size, scale=scale):
                self.replay(actions, until=12, size=size, scale=scale, checkpoints=checkpoints)
                for index in range(len(checkpoints)):
                    frame = json.loads((self.root / f"tree.{index}.json").read_bytes())
                    width, height = frame["viewport"]
                    self.assertEqual(self._settled_rect(frame, "datazen-titlebar"), [0, 0, width, 40])
                    x, _, w, _ = self._settled_rect(frame, "datazen-titlebar-label")
                    self.assertAlmostEqual(x + w / 2, width / 2, delta=1)
                    toggle = self._settled_rect(frame, "datazen-theme-toggle")
                    self.assertLessEqual(x + w, toggle[0] + 1)
                    if index % 2:
                        _, surface = routes[index // 2]
                        self.expect_rendered(frame, key=surface)
                        _, y, _, h = self._settled_rect(frame, surface)
                        top = y
                        if surface == "workspace-view" and visible(frame, key="workspace-pages-status"):
                            _, top, _, status_height = self._settled_rect(frame, "workspace-pages-status")
                            self.assertAlmostEqual(top + status_height, y, delta=1)
                        self.assertAlmostEqual(top, 40, delta=1, msg=surface)
                        self.assertAlmostEqual(y + h, height, delta=1, msg=surface)
                    else:
                        self.expect_rendered(frame, key="datazen-titlebar-label",
                                             text=f"{title} - SQLite - DataZen")
                        self.expect_rendered(frame, key="tree-table-customers")
                self.assertEqual(self.db.read_bytes(), original)

    def test_connection_landing_panel_and_other_routes_own_their_footer(self):
        fixture(self.store, self.db)
        profile = json.loads(self.store.read_bytes())
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf8")
        original = self.db.read_bytes()
        (self.root / "settings.json").write_text(json.dumps({
            "ui": {"language": "en", "themeMode": self.theme},
            "rowCountMode": "exact",
            "customKeymap": {"newQuery": "Mod-Shift-F9", "formatSql": "Mod-Alt-f"},
        }), encoding="utf8")

        def absent(tree, *keys):
            present = {n.get("key") for n in tree["elements"] if not n.get("exiting")}
            self.assertFalse(present.intersection(keys), present.intersection(keys))

        def check_rail(tree):
            absent(tree, "rail-tools", "rail-tools-label")

        home = self.replay([], until=1.8)
        check_rail(home)
        if IN_WINDOW_TOOLS_MENU:
            expanded = self.replay([tap(.5, "rail-toggle")], until=1.8)
            self.expect_rendered(expanded, key="rail-connections-label")
            check_rail(expanded)
        self.expect_rendered(home, key="home-mcp-promo-bar")
        self.expect_rendered(home, key="home-mcp-command-text", text="datazen --mcp")
        self.expect_rendered(home, key="home-mcp-desc-i18n")
        self.expect_rendered(home, key="home-mcp-copy-button")
        self.expect_rendered(home, key="db.sqlite", within="conn-chip-e2e-sqlite")
        self.expect_rendered(home, key="db.sqlite", within="conn-badge-sqlite")
        absent(home, "connection-rename-e2e-sqlite")
        primary = "Cmd" if sys.platform == "darwin" else "Ctrl"
        self.expect_rendered(home, key="connections-shortcut-key-kbd", text=f"{primary}+Shift+F9")
        self.expect_rendered(home, key="connections-shortcut-save-kbd", text=f"{primary}+S")
        self.expect_rendered(home, key="connections-shortcut-format-label", text="Format SQL")
        self.expect_rendered(home, key="connections-shortcut-format-kbd",
                             text="Cmd+Option+F" if sys.platform == "darwin" else "Ctrl+Alt+F")
        absent(home, "content-status-bar", "status-connection-dot", "status-shortcuts")
        x, y, w, h = self._settled_rect(home, "connections-shortcut-footer")
        mx, my, mw, mh = self._settled_rect(home, "home-mcp-promo-bar")
        chips = [n["rect"] for n in home["elements"] if n.get("key") in (
            "connections-shortcut-format", "connections-shortcut-save", "connections-shortcut-key")
            and not n.get("exiting")]
        self.assertTrue(chips)
        left, right = min(c[0] for c in chips), max(c[0] + c[2] for c in chips)
        self.assertGreaterEqual(y, my + mh)
        self.assertAlmostEqual((left + right) / 2, x + w / 2, delta=1)
        self.assertAlmostEqual(x + w / 2, mx + mw / 2, delta=1)

        opened = [tap(.5, "conn-open-e2e-sqlite"), tap(3, "tree-table-customers")]
        def active_mode(tree, active, inactive):
            modes = {n.get("key"): n.get("itemSelected", False) for n in tree["elements"]
                     if not n.get("exiting")}
            self.assertTrue(modes[active])
            self.assertFalse(modes[inactive])

        def panel(tree):
            check_rail(tree)
            active_mode(tree, "rail-connections", "rail-workspace")
            self.expect_rendered(tree, within="cell-0-1", text="fixture-ada")
            self.expect_rendered(tree, key="status-connection-label", text="Connected")
            context = next(n["text"] for n in tree["elements"]
                           if n.get("key") == "status-context" and not n.get("exiting"))
            for s in ["SQLite", "Rune SQLite E2E", "customers", "2 rows"]:
                self.assertIn(s, context)
            absent(tree, "connections-shortcut-footer", "content-toolbar-title", "workspace-view")
            bar = self._settled_rect(tree, "content-status-bar")
            self.assertAlmostEqual(bar[3], 40, delta=.5)
            self.assertAlmostEqual(bar[1] + bar[3], tree["viewport"][1], delta=.5)
            label = self._settled_rect(tree, "status-connection-label")
            ctx = self._settled_rect(tree, "status-context")
            hint = self._settled_rect(tree, "status-shortcuts")
            self.assertLessEqual(label[0] + label[2], ctx[0] + 1)
            self.assertLessEqual(ctx[0] + ctx[2], hint[0] + 1)
        panel(self.replay(opened, until=5.1))
        narrow = self.replay(opened, until=5.1, size="700x560")
        context = self._settled_rect(narrow, "status-context")
        hint = self._settled_rect(narrow, "status-shortcuts")
        self.assertGreater(context[2], 0)
        self.assertLessEqual(context[0] + context[2], hint[0] + 1)
        workspace = [*opened, tap(5.4, "rail-dashboards"), key(5.85, "Tab"), key(6.3, "Enter")]
        snap = self.replay(workspace, until=7.3)
        active_mode(snap, "rail-workspace", "rail-connections")
        self.expect_rendered(snap, key="workspace-view")
        self.expect_rendered(snap, key="workspace-open-extensions")
        absent(snap, "datazen-navigator", "tab-strip", "content-status-bar", "data-grid")
        from_workspace = [*workspace, tap(7.6, "rail-connections")]
        panel(self.replay(from_workspace, until=8.5))

        path = list(opened)
        for i, (route, surface) in enumerate([
            ("rail-workflows", "workflow-workspace"), ("rail-dashboards", "dashboards-page"),
            ("rail-wapps", "extension-management-page"),
        ]):
            at = 5.4 + 1.15 * i
            path.append(tap(at, route))
            snap = self.replay(path, until=at + .95)
            check_rail(snap)
            absent(snap, "content-status-bar", "datazen-navigator", "connections-shortcut-footer")
            sx, sy, sw, sh = self._settled_rect(snap, surface)
            self.assertAlmostEqual(sy + sh, snap["viewport"][1], delta=1)
        tools = open_tool_steps(8.85, 9.45, "data-sync")
        if IN_WINDOW_TOOLS_MENU:
            menu = self.replay([*path, tools[0]], until=9.35)
            self.expect_rendered(menu, key="menu-bar-tools-menu")
            self.expect_rendered(menu, within=tools[1]["key"], text="Data Sync")
            check_rail(menu)
        path.extend(tools)
        snap = self.replay(path, until=10.4)
        self.expect_rendered(snap, key="native-sync-compare")
        check_rail(snap)
        absent(snap, "content-status-bar", "datazen-navigator", "connections-shortcut-footer",
               "content-view", "content-toolbar", "content-view-drawers", "menu-bar-tools-menu")
        sx, sy, sw, sh = self._settled_rect(snap, "native-transfer")
        self.assertAlmostEqual(sy + sh, snap["viewport"][1], delta=1)

        path.append(tap(10.8, "rail-settings"))
        settings = self.replay(path, until=11.6)
        check_rail(settings)
        absent(settings, "content-status-bar", "datazen-navigator", "connections-shortcut-footer")
        sx, sy, sw, sh = self._settled_rect(settings, "settings-page")
        self.assertAlmostEqual(sy + sh, settings["viewport"][1], delta=1)
        back = [*path, tap(11.7, "settings-back"), tap(12.9, "rail-connections")]
        panel(self.replay(back, until=14.1))
        self.assertEqual(self.db.read_bytes(), original)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--artifacts", type=Path)
    parser.add_argument("--theme", choices=("light", "dark"), default="light")
    args = parser.parse_args()
    ShellFooterJourneys.theme = args.theme
    run.BINARY = args.binary.resolve(strict=True)
    run.ARTIFACTS = args.artifacts
    if run.ARTIFACTS:
        run.ARTIFACTS.mkdir(parents=True, exist_ok=True)
    cases = (
        "test_connection_landing_panel_and_other_routes_own_their_footer",
        "test_main_frame_stays_aligned_through_scaled_workspace_routes",
        "test_query_footer_survives_a_route_round_trip",
    )
    result = unittest.TextTestRunner(verbosity=2).run(
        unittest.TestSuite(ShellFooterJourneys(name) for name in cases)
    )
    raise SystemExit(0 if result.wasSuccessful() else 1)
