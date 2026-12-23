"""Headless PostgreSQL resource-loss journey for the native Dashboard."""

import json
import shutil
import socket
import subprocess
import sys

from offline import fill
from scenarios import tap, visible


class DashboardResourceLossJourney:
    def test_dashboard_resource_loss_replaces_stale_success_and_recovers(self):
        if sys.platform != "darwin":
            self.skipTest("the local isolated PostgreSQL dashboard journey is macOS-only")
        pg = {name: shutil.which(name) for name in ("initdb", "pg_ctl", "psql")}
        if not all(pg.values()):
            self.skipTest("the dashboard resource-loss journey requires local PostgreSQL tools")

        database = self.root / "dashboard-resource-pg"
        with socket.socket() as probe:
            probe.bind(("127.0.0.1", 0))
            port = probe.getsockname()[1]
        subprocess.run(
            [pg["initdb"], "-D", str(database), "-U", "dashboard_test", "-A", "trust",
             "--no-locale", "--encoding=UTF8"], check=True, capture_output=True,
        )
        control = [pg["pg_ctl"], "-D", str(database)]

        def start():
            subprocess.run(
                [*control, "-l", str(self.root / "dashboard-resource-pg.log"),
                 "-o", f"-h 127.0.0.1 -p {port} -k {self.root}", "-w", "start"],
                check=True, capture_output=True,
            )

        def stop():
            subprocess.run([*control, "-m", "fast", "-w", "stop"], capture_output=True)

        start()
        self.addCleanup(stop)
        subprocess.run(
            [pg["psql"], "-X", "-w", "-h", "127.0.0.1", "-p", str(port),
             "-U", "dashboard_test", "-d", "postgres", "-v", "ON_ERROR_STOP=1",
             "-c", "SELECT 1"], check=True, capture_output=True,
        )
        self.write_tcp_profiles([{
            "id": "dashboard-resource-pg", "name": "Dashboard Resource PostgreSQL",
            "databaseType": "postgresql", "host": "127.0.0.1", "port": port,
            "database": "postgres", "username": "dashboard_test", "sslMode": "disable",
            "connectionTimeout": 1, "maxPoolSize": 2,
        }])
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": "light"}}), encoding="utf-8",
        )
        self._create_local_dashboard_fixture()
        sql = "SELECT 'dashboard-resource-online' AS label, 42 AS value"
        start_actions = [tap(.55, "rail-dashboards")]
        created = self.replay([
            tap(.6, "conn-open-dashboard-resource-pg"), tap(3, "rail-dashboards"),
            tap(4.2, "dashboard-add-widget"),
            *fill(5.2, "widget-editor-title-field", "Resource loss report"),
            tap(7, "dashboard-stock-sql-code-editor"),
            {"t": 7.4, "type": "paste", "text": sql},
            tap(9.6, "widget-editor-save"), tap(10.8, "widget-refresh"),
        ], until=12.6, theme="light")
        self.expect_rendered(created, text="dashboard-resource-online 42", within="dashboards-page")

        stop()
        failed = self.replay([*start_actions, tap(4.1, "widget-refresh")], until=12.0, theme="light")
        notices = [node for node in failed["elements"]
                   if str(node.get("key", "")).startswith("widget-chart-notice-")]
        self.assertEqual(len(notices), 1, "the disconnected source should replace the chart with one error notice")
        self.assertNotIn("reading the widget", notices[0].get("text", ""))
        self.assertFalse(visible(failed, text="dashboard-resource-online", within="dashboards-page"))

        start()
        recovered = self.replay([*start_actions, tap(4.1, "widget-refresh")], until=10.0, theme="light")
        self.expect_rendered(recovered, text="dashboard-resource-online 42", within="dashboards-page")

        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": "dark"}}), encoding="utf-8",
        )
        stop()
        failed_dark_snap = (
            self.artifacts / "dashboard-resource-loss-dark-960x640.png" if self.artifacts else None
        )
        failed_dark = self.replay(
            [*start_actions, tap(4.1, "widget-refresh")], until=12.0,
            size="960x640", theme="dark", snap=failed_dark_snap,
        )
        dark_notices = [node for node in failed_dark["elements"]
                        if str(node.get("key", "")).startswith("widget-chart-notice-")]
        self.assertEqual(len(dark_notices), 1,
                         "the disconnected source should show one Dark error notice")
        self.assertNotIn("reading the widget", dark_notices[0].get("text", ""))
        self.assertFalse(visible(failed_dark, key="dashboard-tile-expand"))
        self.assertFalse(visible(failed_dark, text="dashboard-resource-online", within="dashboards-page"))

        start()
        recovered_dark = self.replay(
            [*start_actions, tap(4.1, "widget-refresh")], until=10.0,
            size="960x640", theme="dark",
        )
        self.expect_rendered(recovered_dark, text="dashboard-resource-online 42", within="dashboards-page")
