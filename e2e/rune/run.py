#!/usr/bin/env python3
"""Replay user input in the real DataZen native executable, with real SQLite files."""
import argparse
from contextlib import closing
import json
import os
import selectors
from pathlib import Path
import sqlite3
import subprocess
import tempfile
import unittest

from backup_windows import BackupWindowJourneys, with_restore_journey
from connection_landing import ConnectionLandingJourney
from csv_import import CsvImportJourneys
from create_table import CreateTableJourneys, with_create_table_journey
from create_database import CreateDatabaseJourney, with_create_database_journey
from create_schema import CreateSchemaJourney, with_create_schema_journey
from create_user import CreateUserJourney, with_create_user_journey
from drop_database import DropDatabaseJourney, with_drop_database_journey
from drop_relation import DropRelationJourney, with_drop_relation_journey
from drop_schema import DropSchemaJourney, with_drop_schema_journey
from truncate_table import TruncateTableJourney, with_truncate_table_journey
from query_transactions import QueryTransactionJourneys, with_query_transaction_journey
from dashboard import DashboardJourney
from dashboard_layout import DashboardLayoutJourney
from dashboard_resource_loss import DashboardResourceLossJourney
from data_sync import DataSyncJourneys
from favorites import FavoritesJourney
from field_filter import TableFieldFilterJourney
from grid_drag import GridDragJourney
from migration_history import MigrationHistoryJourneys
from migration_windows import MigrationWindowJourneys
from migration_limitations import MigrationLimitationsJourneys
from navigator_table_export import NavigatorTableExportJourney
from navigator_batch_export import NavigatorBatchExportJourney
from settings_data_browsing import DataBrowsingJourneys
from offline import OfflineJourneys, key
from object_browser import ObjectBrowserJourneys, with_object_browser_journey
from native_tunnels import SavedTunnelJourneys
from saved_ssh_editor import SavedSshEditorJourney
from saved_ssh_delete import SavedSshDeleteJourney
from saved_ssh_probe import SavedSshProbeJourney
from workspace_sql_file import with_workspace_sql_file
from dropped_sql_retry import DroppedSqlRetryJourney
from query_error_retry import QueryErrorRetryJourney
from query_history import QueryHistoryJourney
from query_results_layout import QueryResultsLayoutJourney
from query_row_limit import QueryRowLimitJourney
from redis_replay import add_redis_arguments, configure_redis, register_redis_ui_cases
from scenarios import fixture, query_steps, tap, type_text, visible
from schema_diff import SchemaDiffJourney
from server_monitor import with_server_monitor_journey
from settings_history_cleanup import HistoryCleanupJourney
from settings_appearance import SettingsAppearanceJourney
from settings_behavior import SettingsBehaviorJourney
from shell_dialogs import ShellDialogJourneys
from sql_selection import SqlSelectionJourneys
from sql_comments import SqlLineCommentJourney
from sql_bracket_pairs import SqlBracketPairJourney
from sql_goto_line import SqlGoToLineJourney
from binary_cell_load import BinaryCellLoadJourney
from table_commit import TableCommitJourney
from table_quick_look import TableQuickLookJourneys
from table_row_delete import TableRowDeleteJourney
from table_quick_filter import TableQuickFilterJourney
from temporal_edit import TemporalEditJourney
from tcp_metadata import TcpMetadataJourneys, with_metadata_journeys
from tcp_sql import TcpSqlJourneys, with_tcp_journeys
from table_plan_preview import TablePlanPreviewJourneys, with_postgres_table_plan_preview
from tcp_transfer import TcpTransferJourneys, with_sql_transfer_journeys
from transfer import TransferJourneys
from transfer_failure import DetachedTransferFailureJourney, with_detached_transfer_failure
from workflow import WorkflowJourney
from workflow_compact_chart import WorkflowCompactChartJourney
from chart_fullscreen import ChartFullscreenJourney
from ai_code_fullscreen import AiCodeFullscreenJourney
from column_presentation import ColumnPresentationJourneys


class NativeJourneys(
    ObjectBrowserJourneys,
    CreateTableJourneys,
    CreateDatabaseJourney,
    CreateSchemaJourney,
    CreateUserJourney,
    DropDatabaseJourney,
    DropRelationJourney,
    TruncateTableJourney,
    QueryTransactionJourneys,
    DropSchemaJourney,
    BackupWindowJourneys,
    ConnectionLandingJourney,
    DashboardJourney,
    DashboardLayoutJourney,
    DashboardResourceLossJourney,
    FavoritesJourney,
    DataBrowsingJourneys,
    OfflineJourneys,
    TableCommitJourney,
    TablePlanPreviewJourneys,
    TableQuickLookJourneys,
    BinaryCellLoadJourney,
    TableRowDeleteJourney,
    TableQuickFilterJourney,
    TemporalEditJourney,
    NavigatorTableExportJourney,
    NavigatorBatchExportJourney,
    GridDragJourney,
    TableFieldFilterJourney,
    QueryHistoryJourney,
    QueryResultsLayoutJourney,
    SavedTunnelJourneys,
    SavedSshEditorJourney,
    SavedSshDeleteJourney,
    SavedSshProbeJourney,
    DroppedSqlRetryJourney,
    QueryErrorRetryJourney,
    QueryRowLimitJourney,
    WorkflowJourney,
    WorkflowCompactChartJourney,
    ChartFullscreenJourney,
    AiCodeFullscreenJourney,
    ColumnPresentationJourneys,
    TcpSqlJourneys,
    TcpMetadataJourneys,
    TcpTransferJourneys,
    DetachedTransferFailureJourney,
    TransferJourneys,
    SchemaDiffJourney,
    DataSyncJourneys,
    MigrationWindowJourneys,
    MigrationHistoryJourneys,
    MigrationLimitationsJourneys,
    CsvImportJourneys,
    SqlSelectionJourneys,
    SqlLineCommentJourney,
    SqlBracketPairJourney,
    SqlGoToLineJourney,
    ShellDialogJourneys,
    HistoryCleanupJourney,
    SettingsAppearanceJourney,
    SettingsBehaviorJourney,
    unittest.TestCase,
):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="datazen-native-e2e-")
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.store = self.root / "connections.json"
        self.db = self.root / "customers.sqlite"
        self.replays = 0
        self.artifacts = ARTIFACTS
        self.env = {
            **os.environ,
            "DATAZEN_DATA_DIR": str(self.root),
            "DATAZEN_NATIVE_KEYRING": "file",
            "DATAZEN_NATIVE_CONNECTIONS": str(self.store),
            "XDG_DATA_HOME": str(self.root / "data"),
            "XDG_CONFIG_HOME": str(self.root / "config"),
            "XDG_CACHE_HOME": str(self.root / "cache"),
        }
        self.env.pop("DATAZEN_NATIVE_KEYRING_PATH", None)
        self.env["XDG_RUNTIME_DIR"] = str(self.root / "runtime")
        (self.root / "runtime").mkdir(mode=0o700)

    def write_tcp_profiles(self, profiles):
        # Provision passwords through the native store CLI, never as legacy
        # untagged tokens that could be mistaken for old encrypted secrets.
        rows = []
        passwords = {}
        for profile in profiles:
            row = profile.copy()
            password = row.pop("password", None)
            if password:
                passwords[row["id"]] = password
            rows.append(row)
        fd = os.open(self.store, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, mode=0o600)
        with os.fdopen(fd, "w", encoding="utf-8") as store:
            json.dump({"connections": rows}, store)
        if passwords:
            result = subprocess.run(
                [str(BINARY), "--replace-saved-passwords"],
                input=json.dumps(passwords), text=True, capture_output=True,
                env=self.env, cwd=self.root, timeout=15,
            )
            self.assertEqual(result.returncode, 0, "Native fixture credential setup failed")

    def replay(self, actions, *, until=1, exit_code=0, timeout=75, trace=None, size="1440x900", scale=1,
               marker_callbacks=None, theme=None, snap=None, desktop=None, window=None, checkpoints=(), fps=None,
               stderr_contains=None):
        self.replays += 1
        if theme is None and os.environ.get("DATAZEN_NATIVE_THEME") in {"light", "dark"}:
            theme = os.environ["DATAZEN_NATIVE_THEME"]
        script, tree = self.root / "input.json", self.root / "tree.json"
        tree.unlink(missing_ok=True)
        script.write_text(json.dumps(actions), encoding="utf-8")
        command = [str(BINARY), "--script", str(script), "--tree", str(tree),
                   "--size", size, "--scale", str(scale), "--realtime", "--at", str(until)]
        if fps is not None:
            command.extend(("--fps", str(fps)))
        if theme is not None:
            command.extend(("--theme", theme))
        if trace is not None:
            command.extend(("--trace", str(trace)))
        if snap is not None:
            command.extend(("--snap", str(snap)))
        if desktop is not None:
            command.extend(("--desktop", str(desktop)))
        if window is not None:
            command.extend(("--window", window))
        if checkpoints:
            command.extend(("--tree-at", ",".join(map(str, checkpoints))))
        if marker_callbacks is None:
            result = subprocess.run(
                command, env=self.env, cwd=self.root, capture_output=True, text=True, timeout=timeout,
            )
        else:
            result = self._replay_with_markers(command, marker_callbacks, timeout)
            self._last_marker_replay = result
        self.assertEqual(result.returncode, exit_code, result.stdout + result.stderr)
        if stderr_contains is not None:
            self.assertIn(stderr_contains, result.stderr)
        if exit_code != 0:
            self.assertFalse(tree.exists(), "startup failure must happen before rendering")
            return result.stderr
        self.assertTrue(tree.is_file(), result.stdout + result.stderr)
        parsed = json.loads(tree.read_text(encoding="utf-8"))
        if ARTIFACTS:
            (ARTIFACTS / f"{self._testMethodName}-{self.replays:02d}.tree.json").write_text(
                json.dumps(parsed, ensure_ascii=False, indent=2), encoding="utf-8"
            )
        return parsed

    def _replay_with_markers(self, command, callbacks, timeout):
        from time import monotonic

        pending = dict(callbacks)
        deadline = monotonic() + timeout
        with tempfile.TemporaryFile(dir=self.root) as errors, selectors.DefaultSelector() as poller:
            with subprocess.Popen(
                command, env=self.env, cwd=self.root, stdout=subprocess.PIPE, stderr=errors,
            ) as child:
                output = child.stdout
                poller.register(output, selectors.EVENT_READ)
                try:
                    buffer = b""
                    while pending:
                        remaining = deadline - monotonic()
                        self.assertGreater(remaining, 0, "Native replay markers timed out")
                        self.assertTrue(poller.select(remaining), "Native replay marker did not arrive")
                        chunk = os.read(output.fileno(), 4096)
                        if not chunk:
                            errors.seek(0)
                            detail = errors.read().decode(errors="replace").strip()
                            self.fail(f"Native replay exited before all markers: {detail}")
                        buffer += chunk
                        while b"\n" in buffer:
                            line, buffer = buffer.split(b"\n", 1)
                            if line.startswith(b"rune-mark "):
                                _, name, _ = line.decode().split()
                                if name in pending:
                                    pending.pop(name)()
                    stdout, _ = child.communicate(timeout=max(.1, deadline - monotonic()))
                finally:
                    if child.poll() is None:
                        child.kill()
                errors.seek(0)
                return subprocess.CompletedProcess(
                    command, child.returncode, stdout.decode(errors="replace"),
                    errors.read().decode(errors="replace"),
                )

    @unittest.skipUnless(os.name == "posix", "stock replay streams markers over a POSIX pipe")
    def test_mounted_settings_page_size_merges_latest_disk_write_and_restarts(self):
        import selectors
        import time

        config = self.root / "settings.json"
        first = {"ui": {"language": "en", "tablePageSize": 17, "queryMaxRows": 23},
                 "otherOwner": {"revision": 1}}
        first_bytes = json.dumps(first).encode()
        config.write_bytes(first_bytes)
        changed = {"ui": {**first["ui"], "queryMaxRows": 321},
                   "otherOwner": {"revision": 2, "extra": [1, 2]}}
        expected = {**changed, "ui": {**changed["ui"], "tablePageSize": 50}}
        trigger = "settings-page-size-preset-trigger"
        routes = [tap(.5, "rail-settings"), tap(1.4, "settings-nav-dataBrowsing")]
        script, tree_path = self.root / "live-input.json", self.root / "live-tree.json"
        script.write_text(json.dumps([
            *routes,
            tap(2.1, trigger),
            {"t": 3.2, "type": "mark", "name": "settings-picker-open"},
            tap(5.2, "option1"),
            {"t": 6.0, "type": "mark", "name": "settings-choice-dispatched"},
        ]), encoding="utf-8")
        command = [str(BINARY), "--script", str(script), "--tree", str(tree_path),
                   "--size", "1440x1300", "--scale", "1", "--realtime", "--at", "6.5"]
        marks = []
        pending = b""
        deadline = time.monotonic() + 30
        with tempfile.TemporaryFile(dir=self.root) as errors, selectors.DefaultSelector() as poller:
            child = subprocess.Popen(command, env=self.env, cwd=self.root,
                                     stdout=subprocess.PIPE, stderr=errors)
            try:
                with child.stdout as output:
                    poller.register(output, selectors.EVENT_READ)
                    while True:
                        wait = deadline - time.monotonic()
                        self.assertGreater(wait, 0, "stock settings replay timed out")
                        self.assertTrue(poller.select(wait), "stock settings marker stream stalled")
                        data = os.read(output.fileno(), 4096)
                        if not data:
                            break
                        pending += data
                        self.assertLessEqual(len(pending), 65536, "unexpected stock marker stream")
                        while b"\n" in pending:
                            line, pending = pending.split(b"\n", 1)
                            if not line.startswith(b"rune-mark "):
                                continue
                            fields = line.split()
                            self.assertEqual(len(fields), 3)
                            name = fields[1]
                            if not marks:
                                self.assertEqual(name, b"settings-picker-open")
                                self.assertIsNone(child.poll(), "stock app already exited")
                                # Prove this edit precedes the real preference save. A
                                # late replacement also fails the final 50-row assertion.
                                self.assertEqual(config.read_bytes(), first_bytes)
                                update = self.root / "peer-settings-write.json"
                                update.write_text(json.dumps(changed), encoding="utf-8")
                                os.replace(update, config)
                            else:
                                self.assertEqual(marks, [b"settings-picker-open"])
                                self.assertEqual(name, b"settings-choice-dispatched")
                            marks.append(name)
                code = child.wait(timeout=max(0, deadline - time.monotonic()))
                errors.seek(0)
                self.assertEqual(code, 0, errors.read(8192).decode(errors="replace"))
            finally:
                if child.poll() is None:
                    child.kill()
                    child.wait(timeout=5)

        self.assertEqual(marks, [b"settings-picker-open", b"settings-choice-dispatched"])
        self.assertEqual(json.loads(config.read_bytes()), expected)
        # The Data Browsing page is taller than 900: the Max Returned Rows
        # trigger sits below the fold, so both captures use the same taller
        # viewport as the sibling workflow-order journey.
        for tree in [json.loads(tree_path.read_bytes()),
                     self.replay(routes, until=2.5, size="1440x1300")]:
            self.expect_rendered(tree, text="50 rows", within=trigger)
            self.expect_rendered(tree, text="321 rows", within="settings-query-result-limit-trigger")
        self.assertEqual(json.loads(config.read_bytes()), expected)

    @unittest.skipUnless(os.name == "posix", "stock replay streams markers over a POSIX pipe")
    def test_mounted_logging_level_merges_latest_disk_write_and_restarts(self):
        import selectors
        import time

        config = self.root / "settings.json"
        first = {"logLevel": "info", "ui": {"language": "en", "themeMode": "light",
                                             "tablePageSize": 33}, "otherOwner": {"revision": 1}}
        first_bytes = json.dumps(first).encode()
        config.write_bytes(first_bytes)
        changed = {**first, "ui": {**first["ui"], "tablePageSize": 50},
                   "otherOwner": {"revision": 2, "extra": [1, 2]}}
        expected = {**changed, "logLevel": "debug"}
        trigger = "settings-log-level-trigger"
        popup = "settings-log-level-content"
        routes = [tap(.5, "rail-settings"), tap(1.4, "settings-nav-logging")]
        script, tree_path = self.root / "live-input.json", self.root / "live-tree.json"
        script.write_text(json.dumps([
            *routes,
            tap(2.3, trigger),
            {"t": 3.2, "type": "mark", "name": "settings-picker-open"},
            {"t": 4.5, "type": "key", "name": "Home"},
            {"t": 4.85, "type": "key", "name": "Down"},
            {"t": 5.2, "type": "key", "name": "Enter"},
            {"t": 6.0, "type": "mark", "name": "settings-choice-dispatched"},
        ]), encoding="utf-8")
        command = [str(BINARY), "--script", str(script), "--tree", str(tree_path),
                   "--size", "1440x900", "--scale", "1", "--realtime", "--at", "6.5"]
        marks = []
        pending = b""
        deadline = time.monotonic() + 30
        with tempfile.TemporaryFile(dir=self.root) as errors, selectors.DefaultSelector() as poller:
            child = subprocess.Popen(command, env=self.env, cwd=self.root,
                                     stdout=subprocess.PIPE, stderr=errors)
            try:
                with child.stdout as output:
                    poller.register(output, selectors.EVENT_READ)
                    while True:
                        wait = deadline - time.monotonic()
                        self.assertGreater(wait, 0, "stock settings replay timed out")
                        self.assertTrue(poller.select(wait), "stock settings marker stream stalled")
                        data = os.read(output.fileno(), 4096)
                        if not data:
                            break
                        pending += data
                        self.assertLessEqual(len(pending), 65536, "unexpected stock marker stream")
                        while b"\n" in pending:
                            line, pending = pending.split(b"\n", 1)
                            if not line.startswith(b"rune-mark "):
                                continue
                            fields = line.split()
                            self.assertEqual(len(fields), 3)
                            name = fields[1]
                            if not marks:
                                self.assertEqual(name, b"settings-picker-open")
                                self.assertIsNone(child.poll(), "stock app already exited")
                                # Prove this edit precedes the real preference save. A
                                # late replacement also fails the final Debug assertion.
                                self.assertEqual(config.read_bytes(), first_bytes)
                                update = self.root / "peer-settings-write.json"
                                update.write_text(json.dumps(changed), encoding="utf-8")
                                os.replace(update, config)
                            else:
                                self.assertEqual(marks, [b"settings-picker-open"])
                                self.assertEqual(name, b"settings-choice-dispatched")
                            marks.append(name)
                code = child.wait(timeout=max(0, deadline - time.monotonic()))
                errors.seek(0)
                self.assertEqual(code, 0, errors.read(8192).decode(errors="replace"))
            finally:
                if child.poll() is None:
                    child.kill()
                    child.wait(timeout=5)

        self.assertEqual(marks, [b"settings-picker-open", b"settings-choice-dispatched"])
        self.assertEqual(json.loads(config.read_bytes()), expected)
        for tree in [json.loads(tree_path.read_bytes()), self.replay(routes, until=2.5)]:
            self.expect_rendered(tree, text="Debug", within=trigger)
            self.assertFalse(visible(tree, key=popup))
        self.assertEqual(json.loads(config.read_bytes()), expected)

    @unittest.skipUnless(os.name == "posix", "stock replay streams markers over a POSIX pipe")
    def test_mounted_grid_striping_merges_latest_disk_write_and_restarts(self):
        import selectors
        import time

        config = self.root / "settings.json"
        first = {"ui": {"language": "en", "themeMode": "light", "tablePageSize": 50},
                 "gridAlternatingRows": True, "otherOwner": {"revision": 1}}
        first_bytes = json.dumps(first).encode()
        config.write_bytes(first_bytes)
        changed = {"ui": {**first["ui"], "tablePageSize": 100},
                   "gridAlternatingRows": True, "otherOwner": {"revision": 2, "extra": [1, 2]}}
        expected = {**changed, "gridAlternatingRows": False}
        # `settings-grid-alternating-rows` is the whole row (React's
        # `data-testid` carries over to the row); the switch pill is the
        # `-switch` child.
        switch = "settings-grid-alternating-rows-switch"
        routes = [tap(.5, "rail-settings"), tap(1.4, "settings-nav-dataBrowsing")]
        script, tree_path = self.root / "live-input.json", self.root / "live-tree.json"
        script.write_text(json.dumps([
            *routes,
            {"t": 3.2, "type": "mark", "name": "striping-switch-mounted", "key": switch},
            tap(5.2, switch),
            {"t": 6.0, "type": "mark", "name": "striping-choice-dispatched"},
        ]), encoding="utf-8")
        command = [str(BINARY), "--script", str(script), "--tree", str(tree_path),
                   "--size", "1440x900", "--scale", "1", "--realtime", "--at", "6.5"]
        marks = []
        pending = b""
        deadline = time.monotonic() + 30
        with tempfile.TemporaryFile(dir=self.root) as errors, selectors.DefaultSelector() as poller:
            child = subprocess.Popen(command, env=self.env, cwd=self.root,
                                     stdout=subprocess.PIPE, stderr=errors)
            try:
                with child.stdout as output:
                    poller.register(output, selectors.EVENT_READ)
                    while True:
                        wait = deadline - time.monotonic()
                        self.assertGreater(wait, 0, "stock settings replay timed out")
                        self.assertTrue(poller.select(wait), "stock settings marker stream stalled")
                        data = os.read(output.fileno(), 4096)
                        if not data:
                            break
                        pending += data
                        self.assertLessEqual(len(pending), 65536, "unexpected stock marker stream")
                        while b"\n" in pending:
                            line, pending = pending.split(b"\n", 1)
                            if not line.startswith(b"rune-mark "):
                                continue
                            fields = line.split()
                            self.assertEqual(len(fields), 3)
                            name = fields[1]
                            if not marks:
                                self.assertEqual(name, b"striping-switch-mounted")
                                self.assertIsNone(child.poll(), "stock app already exited")
                                # Prove this edit precedes the real preference save. A
                                # late replacement also fails the final striping assertion.
                                self.assertEqual(config.read_bytes(), first_bytes)
                                update = self.root / "peer-settings-write.json"
                                update.write_text(json.dumps(changed), encoding="utf-8")
                                os.replace(update, config)
                            else:
                                self.assertEqual(marks, [b"striping-switch-mounted"])
                                self.assertEqual(name, b"striping-choice-dispatched")
                            marks.append(name)
                code = child.wait(timeout=max(0, deadline - time.monotonic()))
                errors.seek(0)
                self.assertEqual(code, 0, errors.read(8192).decode(errors="replace"))
            finally:
                if child.poll() is None:
                    child.kill()
                    child.wait(timeout=5)

        self.assertEqual(marks, [b"striping-switch-mounted", b"striping-choice-dispatched"])
        self.assertEqual(json.loads(config.read_bytes()), expected)
        def walk(node):
            yield node
            for child in node.get("children", ()):
                yield from walk(child)

        for tree in [json.loads(tree_path.read_bytes()), self.replay(routes, until=2.5)]:
            self.expect_rendered(tree, key=switch)
            self.expect_rendered(tree, text="100 rows", within="settings-page-size-preset-trigger")
            nodes = [node for node in walk(tree["accessibility"]) if node.get("key") == switch]
            self.assertEqual(len(nodes), 1)
            self.assertEqual(nodes[0]["role"], "switch")
            self.assertNotIn("checked", nodes[0].get("states", ()))
        self.assertEqual(json.loads(config.read_bytes()), expected)

    @unittest.skipUnless(os.name == "posix", "stock replay streams markers over a POSIX pipe")
    def test_mounted_workflow_step_order_merges_latest_disk_write_and_restarts(self):
        import selectors
        import time

        config = self.root / "settings.json"
        first = {"ui": {"language": "en", "themeMode": os.environ.get("DATAZEN_NATIVE_THEME", "light"),
                         "tablePageSize": 50},
                 "workflowStepResultOrder": "desc", "otherOwner": {"revision": 1}}
        first_bytes = json.dumps(first).encode()
        config.write_bytes(first_bytes)
        changed = {**first, "ui": {**first["ui"], "tablePageSize": 100},
                   "otherOwner": {"revision": 2, "extra": [1, 2]}}
        expected = {**changed, "workflowStepResultOrder": "asc"}
        trigger = "settings-workflow-step-order-trigger"
        popup = "settings-workflow-step-order-content"
        routes = [tap(.5, "rail-settings"), tap(1.4, "settings-nav-dataBrowsing")]
        script, tree_path = self.root / "live-input.json", self.root / "live-tree.json"
        script.write_text(json.dumps([
            *routes,
            tap(2.4, trigger),
            {"t": 3.2, "type": "mark", "name": "settings-picker-open", "key": popup},
            tap(5.2, "option1"),
            {"t": 6.0, "type": "mark", "name": "settings-choice-dispatched"},
        ]), encoding="utf-8")
        command = [str(BINARY), "--script", str(script), "--tree", str(tree_path),
                   "--size", "1440x1300", "--scale", "1", "--realtime", "--at", "6.5"]
        marks = []
        pending = b""
        deadline = time.monotonic() + 30
        with tempfile.TemporaryFile(dir=self.root) as errors, selectors.DefaultSelector() as poller:
            child = subprocess.Popen(command, env=self.env, cwd=self.root,
                                     stdout=subprocess.PIPE, stderr=errors)
            try:
                with child.stdout as output:
                    poller.register(output, selectors.EVENT_READ)
                    while True:
                        wait = deadline - time.monotonic()
                        self.assertGreater(wait, 0, "stock settings replay timed out")
                        self.assertTrue(poller.select(wait), "stock settings marker stream stalled")
                        data = os.read(output.fileno(), 4096)
                        if not data:
                            break
                        pending += data
                        self.assertLessEqual(len(pending), 65536, "unexpected stock marker stream")
                        while b"\n" in pending:
                            line, pending = pending.split(b"\n", 1)
                            if not line.startswith(b"rune-mark "):
                                continue
                            fields = line.split()
                            self.assertEqual(len(fields), 3)
                            name = fields[1]
                            if not marks:
                                self.assertEqual(name, b"settings-picker-open")
                                self.assertIsNone(child.poll(), "stock app already exited")
                                # Prove this edit precedes the real preference save. A
                                # late replacement also fails the final order assertion.
                                self.assertEqual(config.read_bytes(), first_bytes)
                                update = self.root / "peer-settings-write.json"
                                update.write_text(json.dumps(changed), encoding="utf-8")
                                os.replace(update, config)
                            else:
                                self.assertEqual(marks, [b"settings-picker-open"])
                                self.assertEqual(name, b"settings-choice-dispatched")
                            marks.append(name)
                code = child.wait(timeout=max(0, deadline - time.monotonic()))
                errors.seek(0)
                self.assertEqual(code, 0, errors.read(8192).decode(errors="replace"))
            finally:
                if child.poll() is None:
                    child.kill()
                    child.wait(timeout=5)

        self.assertEqual(marks, [b"settings-picker-open", b"settings-choice-dispatched"])
        self.assertEqual(json.loads(config.read_bytes()), expected)
        for tree in [json.loads(tree_path.read_bytes()),
                     self.replay(routes, until=2.5, size="1440x1300")]:
            self.expect_rendered(tree, text="Step ascending (first step first)", within=trigger)
            self.expect_rendered(tree, text="100 rows", within="settings-page-size-preset-trigger")
            self.assertFalse(visible(tree, key=popup))
        self.assertEqual(json.loads(config.read_bytes()), expected)

    @unittest.skipUnless(os.name == "posix", "stock replay streams markers over a POSIX pipe")
    def test_mounted_keymap_edit_preserves_latest_peer_settings(self):
        import selectors
        import time

        config = self.root / "settings.json"
        first = {"ui": {"language": "en", "themeMode": "light"},
                 "customKeymap": {"unknown": "preserve"}}
        first_bytes = json.dumps(first).encode()
        config.write_bytes(first_bytes)
        changed = {**first, "customKeymap": {**first["customKeymap"], "formatSql": "Mod-Shift-F9"},
                   "otherOwner": {"revision": 2, "extra": [1, 2]}}
        changed_bytes = json.dumps(changed).encode()
        field = "settings-keymap-input-newQuery"
        chip = "settings-keymap-kbd-newQuery"
        routes = [tap(.5, "rail-settings"), tap(1.4, "settings-nav-editor")]
        script, tree_path = self.root / "live-input.json", self.root / "live-tree.json"
        script.write_text(json.dumps([
            *routes,
            tap(2.55, field),
            {"t": 3.2, "type": "mark", "name": "settings-keymap-focused", "key": field},
            key(4.0, "a", cmd=True),
            {"t": 4.4, "type": "paste", "text": "Mod-Shift-F9"},
            key(5.0, "Enter"),
            {"t": 5.8, "type": "mark", "name": "settings-keymap-committed", "key": chip},
        ]), encoding="utf-8")
        command = [str(BINARY), "--script", str(script), "--tree", str(tree_path),
                   "--size", "1440x900", "--scale", "1", "--realtime", "--at", "6.5"]
        marks = []
        pending = b""
        deadline = time.monotonic() + 30
        with tempfile.TemporaryFile(dir=self.root) as errors, selectors.DefaultSelector() as poller:
            child = subprocess.Popen(command, env=self.env, cwd=self.root,
                                     stdout=subprocess.PIPE, stderr=errors)
            try:
                with child.stdout as output:
                    poller.register(output, selectors.EVENT_READ)
                    while True:
                        wait = deadline - time.monotonic()
                        self.assertGreater(wait, 0, "stock settings replay timed out")
                        self.assertTrue(poller.select(wait), "stock settings marker stream stalled")
                        data = os.read(output.fileno(), 4096)
                        if not data:
                            break
                        pending += data
                        self.assertLessEqual(len(pending), 65536, "unexpected stock marker stream")
                        while b"\n" in pending:
                            line, pending = pending.split(b"\n", 1)
                            if not line.startswith(b"rune-mark "):
                                continue
                            fields = line.split()
                            self.assertEqual(len(fields), 3)
                            name = fields[1]
                            if not marks:
                                self.assertEqual(name, b"settings-keymap-focused")
                                self.assertIsNone(child.poll(), "stock app already exited")
                                # The open settings page must preserve peer fields
                                # when it writes this key's latest value.
                                self.assertEqual(config.read_bytes(), first_bytes)
                                update = self.root / "peer-settings-write.json"
                                update.write_bytes(changed_bytes)
                                os.replace(update, config)
                            else:
                                self.assertEqual(marks, [b"settings-keymap-focused"])
                                self.assertEqual(name, b"settings-keymap-committed")
                            marks.append(name)
                code = child.wait(timeout=max(0, deadline - time.monotonic()))
                errors.seek(0)
                self.assertEqual(code, 0, errors.read(8192).decode(errors="replace"))
            finally:
                if child.poll() is None:
                    child.kill()
                    child.wait(timeout=5)

        self.assertEqual(marks, [b"settings-keymap-focused", b"settings-keymap-committed"])
        expected = {
            **changed,
            "customKeymap": {
                **changed["customKeymap"],
                "newQuery": "Mod-Shift-F9",
            },
        }
        self.assertEqual(json.loads(config.read_bytes()), expected)
        current = json.loads(tree_path.read_bytes())
        shortcut_label = "Cmd+Shift+F9" if os.uname().sysname == "Darwin" else "Ctrl+Shift+F9"
        self.expect_rendered(current, text=shortcut_label, within=chip)
        restarted = self.replay(routes, until=2.5)
        self.expect_rendered(restarted, text=shortcut_label, within=chip)
        self.expect_rendered(restarted, text=shortcut_label, within="settings-keymap-kbd-formatSql")
        self.assertFalse(visible(restarted, key="settings-error"))
        self.assertEqual(json.loads(config.read_bytes()), expected)

    def expect_result_grid_shape(self, tree, rows, columns, *, status_visible=True):
        for key, expected in (("result-status-text", rows), ("result-status-columns", columns)):
            labels = [node.get("text", "") for node in tree["elements"]
                      if node.get("key") == key and not node.get("exiting")]
            self.assertEqual([text.split()[0] for text in labels if text.strip()], [str(expected)])
            if status_visible:
                self.expect_rendered(tree, key=key)
            else:
                self.assertTrue(any(
                    node.get("key") == key and min(node.get("rect", [0, 0, 0, 0])[2:]) > 0
                    for node in tree["elements"]
                ), key)

    def expect_rendered(self, tree, *, key=None, text=None, within=None):
        self.assertTrue(
            visible(tree, key=key, text=text, within=within),
            f"No rendered node for key={key!r}, text={text!r}, within={within!r}",
        )

    def _settled_rect(self, tree, key):
        self.expect_rendered(tree, key=key)
        matches = [node["rect"] for node in tree["elements"]
                   if node.get("key") == key and not node.get("exiting")
                   and node.get("opacity", 0) > .95 and min(node["rect"][2:]) > 0]
        self.assertEqual(len(matches), 1, key)
        return matches[0]

    def _log_geometry(self, tree, keys):
        geometry = {}
        for key in keys:
            matches = [node["rect"] for node in tree["elements"]
                       if node.get("key") == key and not node.get("exiting")
                       and node.get("opacity", 0) > .95 and min(node["rect"][2:]) > 0]
            geometry[key] = matches[0] if len(matches) == 1 else matches
        print(f"DB.home Native geometry: {json.dumps(geometry, ensure_ascii=False)}")

    def _expect_plain_table_fills_workspace(self, tree):
        page = self._settled_rect(tree, "datazen-page")
        toolbar = self._settled_rect(tree, "content-toolbar")
        tabs = self._settled_rect(tree, "tab-strip")
        switcher = self._settled_rect(tree, "table-view-switcher")
        self.assertAlmostEqual(switcher[0], page[0], delta=.5)
        self.assertAlmostEqual(switcher[2], page[2], delta=.5)
        self.assertAlmostEqual(toolbar[1], page[1], delta=.5)
        self.assertAlmostEqual(switcher[1], tabs[1] + tabs[3], delta=.5)
        self.expect_rendered(tree, key="content-status-bar")

    def test_fresh_install_shows_empty_connections(self):
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"zh-CN","themeMode":"light"},'
            '"onboarding":{"completed":true,"version":1}}',
            encoding="utf-8",
        )
        wide_snap = (
            self.artifacts / "connections-zero-1440x900-native.png"
            if self.artifacts else None
        )
        tree = self.replay([], until=1.0, size="1440x900", theme="light", snap=wide_snap)
        self.expect_rendered(tree, key="connections-empty")
        self._log_geometry(tree, (
            "nav-tree-no-connections", "new-connection-button",
            "connections-empty", "connections-empty-actions",
        ))
        self.assertFalse(self.store.exists())
        compact_snap = (
            self.artifacts / "connections-zero-960x640-native.png"
            if self.artifacts else None
        )
        compact = self.replay(
            [], until=1.0, size="960x640", theme="light", snap=compact_snap,
        )
        self.expect_rendered(compact, key="connections-empty")
        self._log_geometry(compact, (
            "nav-tree-no-connections", "new-connection-button",
            "connections-empty", "connections-empty-actions",
        ))
        self.assertFalse(self.store.exists())
        narrow_snap = (
            self.artifacts / "connections-zero-760x560-native.png"
            if self.artifacts else None
        )
        narrow = self.replay(
            [], until=1.0, size="760x560", theme="light", snap=narrow_snap,
        )
        self.expect_rendered(narrow, key="connections-empty")
        self._log_geometry(narrow, (
            "nav-tree-no-connections", "new-connection-button",
            "connections-empty", "connections-empty-actions",
        ))
        self.assertFalse(self.store.exists())

    def test_corrupt_store_stays_on_retry_screen_without_overwriting_user_data(self):
        corrupt = b'{"connections":'
        self.store.write_bytes(corrupt)
        failed = self.replay([tap(1.2, "main-load-retry")], until=2.0, size="960x640")
        self.expect_rendered(failed, key="main-load-error-message", within="main-load-error")
        self.expect_rendered(failed, key="main-load-retry", within="main-load-error")
        self.assertFalse(visible(failed, key="connections-empty"))
        self.assertEqual(self.store.read_bytes(), corrupt)

    @unittest.skipUnless(os.name == "posix", "stock replay marks stream over a POSIX pipe")
    def test_corrupt_store_retry_reads_replacement_in_same_process(self):
        corrupt = b'{"connections":'
        replacement = self.root / "restored-connections.json"
        fixture(replacement, self.db)
        restored = replacement.read_bytes()
        self.store.write_bytes(corrupt)

        def replace_after_failed_retry():
            self.assertEqual(self.store.read_bytes(), corrupt)
            os.replace(replacement, self.store)

        tree = self.replay([
            {"t": .8, "focus_key": "main-load-retry"},
            {"t": 1.0, "type": "key", "name": "Enter"},
            {"t": 2.2, "type": "mark", "name": "connection-store-replace"},
            {"t": 3.0, "type": "key", "name": "Enter"},
        ], until=4.3, size="960x640", checkpoints=(1.8,), marker_callbacks={
            "connection-store-replace": replace_after_failed_retry,
        })
        failed = json.loads((self.root / "tree.0.json").read_bytes())
        self.expect_rendered(failed, key="main-load-error-message")
        self.assertTrue(any(node.get("key") == "main-load-retry" and node.get("focused")
                            for node in failed["elements"]))
        self.expect_rendered(tree, key="conn-open-e2e-sqlite")
        self.assertFalse(visible(tree, key="main-load-error"))
        self.assertEqual(self.store.read_bytes(), restored)

    def test_create_connection_is_saved_and_reappears_after_relaunch(self):
        shared_database = os.environ.get("DATAZEN_E2E_DB_HOME_SHARED_SQLITE")
        if shared_database:
            self.db = Path(shared_database)
            with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
                self.assertEqual(db.execute("SELECT * FROM customers").fetchall(), [(42,)])
        else:
            with sqlite3.connect(self.db) as db:
                db.execute("CREATE TABLE customers (id INTEGER PRIMARY KEY)")
                db.execute("INSERT INTO customers VALUES (42)")
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"zh-CN","themeMode":"light"},'
            '"onboarding":{"completed":true,"version":1}}',
            encoding="utf-8",
        )
        name = "E2E saved connection"
        wide_snap = (
            self.artifacts / "connections-saved-offline-1440x900-native.png"
            if self.artifacts else None
        )
        tree = self.replay([
            tap(.5, "connections-create-first"),
            tap(1.5, "connection-name-input"),
            type_text(1.8, name),
            tap(3, "connection-engine-option-sqlite"),
            tap(3.5, "connection-database-input"),
            type_text(3.8, str(self.db)),
            tap(7.5, "connection-save"),
        ], until=9, size="1440x900", theme="light", snap=wide_snap)
        rows = json.loads(self.store.read_text(encoding="utf-8"))["connections"]
        self.assertEqual([(row["name"], row["databaseType"], row["database"]) for row in rows],
                         [(name, "sqlite", str(self.db))])
        for network_field in ("host", "port", "username", "password"):
            self.assertIsNone(rows[0].get(network_field), network_field)
        self.assertFalse(visible(tree, key="connection-form-error"))
        saved_id = rows[0]["id"]
        # Saving must display the actual persisted card in the same process,
        # without opening it. Only the next replay explicitly connects.
        self.expect_rendered(tree, key=f"connection-{saved_id}")
        self.expect_rendered(tree, text=name, within=f"connection-{saved_id}")
        self.expect_rendered(tree, key=f"conn-open-{saved_id}")
        status = f"conn-status-{saved_id}"
        self.assertFalse(visible(tree, key=status))
        self.assertFalse(any(visible(tree, text=offline, within=f"connection-{saved_id}")
                            for offline in ("Offline", "离线")), "no redundant offline label on saved connections")
        self.assertFalse(visible(tree, key="connection-dialog"))
        self.assertFalse(visible(tree, key="connections-empty"))
        self.assertFalse(visible(tree, key="connect-loading"))
        self.assertFalse(visible(tree, key="tree-table-customers"))
        self.assertIsNone(rows[0].get("lastConnectedAt"))
        compact_snap = (
            self.artifacts / "connections-saved-offline-960x640-native.png"
            if self.artifacts else None
        )
        compact = self.replay(
            [], until=1.0, size="960x640", theme="light", snap=compact_snap,
        )
        self.expect_rendered(compact, key=f"connection-{saved_id}")
        self.expect_rendered(compact, key=f"conn-open-{saved_id}")
        self.assertFalse(visible(compact, key=status))
        self.assertFalse(any(visible(compact, text=offline, within=f"connection-{saved_id}")
                            for offline in ("Offline", "离线")))
        self.assertFalse(visible(compact, key="connect-loading"))
        self.assertFalse(visible(compact, key="tree-table-customers"))
        narrow_snap = (
            self.artifacts / "connections-saved-offline-760x560-native.png"
            if self.artifacts else None
        )
        narrow = self.replay(
            [], until=1.0, size="760x560", theme="light", snap=narrow_snap,
        )
        self.expect_rendered(narrow, key=f"connection-{saved_id}")
        self.expect_rendered(narrow, key=f"conn-open-{saved_id}")
        self.assertFalse(visible(narrow, key=status))
        self.assertFalse(any(visible(narrow, text=offline, within=f"connection-{saved_id}")
                            for offline in ("Offline", "离线")))
        self.assertFalse(visible(narrow, key="connect-loading"))
        self.assertFalse(visible(narrow, key="tree-table-customers"))
        self._log_geometry(narrow, (
            "connections-home-hero", "home-connections-section",
            "connections-section-header", "connections-card-list",
            f"connection-{saved_id}", "connections-recent-queries",
            "connections-recent-card", "home-mcp-promo-bar",
            "connections-shortcut-footer",
        ))
        connected_snap = (
            self.artifacts / "connections-connected-960x640-native.png"
            if self.artifacts else None
        )
        connected_home = self.replay(
            [tap(.5, f"conn-open-{saved_id}")], until=3, size="960x640",
            theme="light", snap=connected_snap,
        )
        self.expect_rendered(connected_home, key="home-connected-banner")
        self.expect_rendered(connected_home, key="home-connected-status")
        self.expect_rendered(connected_home, key="home-quick-new-query")
        self.assertFalse(visible(connected_home, key="connect-loading"))
        connected_wide_snap = (
            self.artifacts / "connections-connected-1440x900-native.png"
            if self.artifacts else None
        )
        connected_wide = self.replay(
            [tap(.5, f"conn-open-{saved_id}")], until=3, size="1440x900",
            theme="light", snap=connected_wide_snap,
        )
        self.expect_rendered(connected_wide, key="home-connected-banner")
        self.expect_rendered(connected_wide, key="home-connected-status")
        self.expect_rendered(connected_wide, key="home-quick-new-query")
        connected_narrow_snap = (
            self.artifacts / "connections-connected-760x560-native.png"
            if self.artifacts else None
        )
        connected_narrow = self.replay(
            [tap(.5, f"conn-open-{saved_id}")], until=3, size="760x560",
            theme="light", snap=connected_narrow_snap,
        )
        self.expect_rendered(connected_narrow, key="home-connected-banner")
        self.expect_rendered(connected_narrow, key="home-connected-status")
        self.expect_rendered(connected_narrow, key="home-quick-new-query")
        self.assertFalse(visible(connected_narrow, key="connect-loading"))
        self._log_geometry(connected_narrow, (
            "home-connected-banner", "home-connected-action-cards",
            "home-connected-actions", "tree-table-customers",
        ))
        reopened = self.replay([tap(.5, f"conn-open-{saved_id}"),
                                tap(3, "tree-table-customers")], until=5)
        self.expect_rendered(reopened, key="tree-table-customers")
        self.expect_rendered(reopened, text="42", within="cell-0-0")

    def test_connection_browse_reads_sqlite_rows(self):
        fixture(self.store, self.db)
        profile = json.loads(self.store.read_text(encoding="utf-8"))
        profile["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        before = self.db.read_bytes()
        browse = [tap(.5, "conn-open-e2e-sqlite"), tap(3, "tree-table-customers")]
        data = self.replay(browse, until=5)
        self.expect_rendered(data, key="tree-table-customers")
        self.expect_rendered(data, text="fixture-ada", within="cell-0-1")
        self.expect_rendered(data, text="fixture-lin", within="cell-1-1")
        self.expect_rendered(data, key="grid-readonly", within="data-grid")
        self._expect_plain_table_fills_workspace(data)

        columns = [*browse, tap(5, "view-columns")]
        structure = self.replay(columns, until=7)
        self.expect_rendered(structure, text="id", within="columns-list")
        self.expect_rendered(structure, text="customer_name", within="columns-list")
        self._expect_plain_table_fills_workspace(structure)
        self.assertEqual(self._settled_rect(data, "table-view-switcher"),
                         self._settled_rect(structure, "table-view-switcher"))

        query = self.replay([*columns, tap(7.5, "conn-toolbar-new-query")], until=9)
        self.expect_rendered(query, key="sql-editor-scroll")
        self.assertFalse(visible(query, key="table-view-switcher"))
        navigator = self._settled_rect(data, "datazen-navigator")
        self.assertEqual(navigator, self._settled_rect(structure, "datazen-navigator"))
        self.assertEqual(navigator, self._settled_rect(query, "datazen-navigator"))
        self.assertEqual(self.db.read_bytes(), before)

    def test_connection_failure_keeps_connection_picker_open(self):
        fixture(self.store, self.db)
        self.db.write_bytes(b"not a SQLite database")
        tree = self.replay([tap(.5, "conn-open-e2e-sqlite")], until=4)
        # A failed open now owns the whole content lane (React's
        # `connection-open-error`) instead of the connections-page banner.
        self.expect_rendered(tree, key="connection-open-error")
        self.expect_rendered(tree, key="connection-open-error-message")
        self.expect_rendered(tree, key="conn-open-e2e-sqlite")
        self.expect_rendered(tree, key="connection-open-retry")
        self.assertFalse(visible(tree, key="tree-table-customers"))
        self.assertEqual(self.db.read_bytes(), b"not a SQLite database")

    def test_table_ddl_matches_sqlite_catalog(self):
        fixture(self.store, self.db)
        with sqlite3.connect(self.db) as db:
            expected = db.execute("SELECT sql FROM sqlite_schema WHERE name = 'customers'").fetchone()[0]
        tree = self.replay([
            tap(.5, "conn-open-e2e-sqlite"), tap(3, "tree-table-customers"), tap(5, "view-ddl"),
        ], until=7)
        self.expect_rendered(tree, text=expected, within="table-ddl")
        self._expect_plain_table_fills_workspace(tree)

    def test_table_edit_commit_and_rollback(self):
        fixture(self.store, self.db)

        def edit(at, value):
            return [
                tap(at, "cell-0-1"),
                {"t": at + .35, "type": "key", "name": "Enter"},
                tap(at + .6, "grid-editor"),
                {"t": at + .95, "type": "key", "name": "a", "cmd": True},
                {"t": at + 1.3, "type": "type", "text": value},
                {"t": at + 2.15, "type": "key", "name": "Enter"},
            ]
        browse = [tap(.5, "conn-open-e2e-sqlite"), tap(3, "tree-table-customers")]
        staging = [*browse, *edit(5, "fixture-rolled-back")]
        staged = self.replay(staging, until=7.7)
        self.expect_rendered(staged, text="fixture-rolled-back", within="cell-0-1")
        with sqlite3.connect(self.db) as db:
            self.assertEqual(db.execute("SELECT customer_name FROM customers WHERE id = 1").fetchone(),
                             ("fixture-ada",))
        tree = self.replay([*staging, tap(7.8, "pending-rollback")], until=9)
        self.expect_rendered(tree, key="cell-0-1")
        self.expect_rendered(tree, text="fixture-ada", within="cell-0-1")
        with sqlite3.connect(self.db) as db:
            self.assertEqual(db.execute("SELECT customer_name FROM customers WHERE id = 1").fetchone(),
                             ("fixture-ada",))
        tree = self.replay([
            *browse, *edit(5, "fixture-edited"), tap(7.8, "pending-commit"),
        ], until=9)
        self.expect_rendered(tree, text="fixture-edited", within="cell-0-1")
        self.assertFalse(visible(tree, key="pending-changes-bar"))
        with sqlite3.connect(self.db) as db:
            self.assertEqual(db.execute("SELECT customer_name FROM customers WHERE id = 1").fetchone(),
                             ("fixture-edited",))

    def test_sql_query_result_matches_independent_database_read(self):
        fixture(self.store, self.db)
        sql = "SELECT customer_name FROM customers WHERE id = 2;"
        with sqlite3.connect(self.db) as db:
            expected = db.execute(sql).fetchone()[0]
        tree = self.replay(query_steps(sql), until=11)
        self.expect_rendered(tree, text=expected, within="result-workspace")
        self.assertFalse(visible(tree, text="fixture-ada", within="result-workspace"))
        self.assertFalse(visible(tree, key="table-view-switcher"))
        page = self._settled_rect(tree, "datazen-page")
        toolbar = self._settled_rect(tree, "content-toolbar")
        # Plain Query deliberately fills the connection content lane: the
        # current ConnectionPage geometry contract has no outer inset here.
        self.assertAlmostEqual(toolbar[0] - page[0], 0.0, delta=.5)
        self.assertAlmostEqual(toolbar[1] - page[1], 0.0, delta=.5)

    def test_sql_write_persists_and_is_read_on_relaunch(self):
        fixture(self.store, self.db)
        self.replay(query_steps("UPDATE customers SET customer_name = 'fixture-updated' WHERE id = 1;"), until=11)
        with sqlite3.connect(self.db) as db:
            self.assertEqual(db.execute("SELECT customer_name FROM customers WHERE id = 1").fetchone(),
                             ("fixture-updated",))
        tree = self.replay([tap(0.5, "conn-open-e2e-sqlite"),
                            tap(3, "tree-table-customers")], until=5)
        self.expect_rendered(tree, text="fixture-updated")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--artifacts", type=Path)
    parser.add_argument("--status-json", type=Path, help="write exact unittest result counts")
    parser.add_argument("--list-tests", action="store_true")
    parser.add_argument("--postgres-config", type=Path)
    parser.add_argument("--mysql-config", type=Path)
    add_redis_arguments(parser)
    parsed, remaining = parser.parse_known_args()
    redis_fixture = configure_redis(parser, parsed)
    configs = {
        engine: config.resolve(strict=True)
        for engine, config in (("postgresql", parsed.postgres_config), ("mysql", parsed.mysql_config))
        if config is not None
    }
    with_tcp_journeys(NativeJourneys, configs)
    with_postgres_table_plan_preview(NativeJourneys, configs)
    with_restore_journey(NativeJourneys, configs)
    with_workspace_sql_file(NativeJourneys, configs)
    with_create_table_journey(NativeJourneys, configs)
    with_create_database_journey(NativeJourneys, configs)
    with_create_schema_journey(NativeJourneys, configs)
    with_create_user_journey(NativeJourneys, configs)
    with_drop_database_journey(NativeJourneys, configs)
    with_drop_relation_journey(NativeJourneys, configs)
    with_truncate_table_journey(NativeJourneys, configs)
    with_query_transaction_journey(NativeJourneys, configs)
    with_drop_schema_journey(NativeJourneys, configs)
    with_object_browser_journey(NativeJourneys, configs)
    with_server_monitor_journey(NativeJourneys, configs)
    with_metadata_journeys(NativeJourneys, configs)
    with_sql_transfer_journeys(NativeJourneys, configs)
    with_detached_transfer_failure(NativeJourneys, configs)
    register_redis_ui_cases(NativeJourneys, parsed.binary.resolve(), redis_fixture, parsed.artifacts)
    if parsed.list_tests:
        if remaining:
            parser.error("--list-tests does not take test selectors")
        names = unittest.defaultTestLoader.getTestCaseNames(NativeJourneys)
        print(json.dumps([f"NativeJourneys.{name}" for name in names]))
        raise SystemExit(0)
    BINARY = parsed.binary.resolve(strict=True)
    ARTIFACTS = parsed.artifacts
    if ARTIFACTS:
        ARTIFACTS = ARTIFACTS.resolve()
        ARTIFACTS.mkdir(parents=True, exist_ok=True)
    run = unittest.main(argv=[__file__, *remaining], verbosity=2, exit=False).result
    failures = len(run.failures) + len(run.errors) + len(run.unexpectedSuccesses)
    skipped = len(run.skipped) + len(run.expectedFailures)
    if parsed.status_json:
        parsed.status_json.write_text(json.dumps({
            "run": run.testsRun, "passed": run.testsRun - failures - skipped,
            "failed": failures, "skipped": skipped,
        }) + "\n", encoding="utf-8")
    raise SystemExit(0 if run.wasSuccessful() else 1)
