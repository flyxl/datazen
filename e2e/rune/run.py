#!/usr/bin/env python3
"""Replay user input in the real DataZen native executable, with real SQLite files."""
import argparse
import json
import os
import selectors
from pathlib import Path
import sqlite3
import subprocess
import tempfile
import unittest

from connection_landing import ConnectionLandingJourney
from csv_import import CsvImportJourneys
from dashboard import DashboardJourney
from data_sync import DataSyncJourneys
from favorites import FavoritesJourney
from field_filter import TableFieldFilterJourney
from grid_drag import GridDragJourney
from migration_history import MigrationHistoryJourneys
from migration_limitations import MigrationLimitationsJourneys
from navigator_table_export import NavigatorTableExportJourney
from offline import OfflineJourneys
from native_tunnels import SavedTunnelJourneys
from query_history import QueryHistoryJourney
from query_results_layout import QueryResultsLayoutJourney
from query_row_limit import QueryRowLimitJourney
from redis_replay import add_redis_arguments, configure_redis, register_redis_ui_cases
from scenarios import fixture, query_steps, tap, type_text, visible
from schema_diff import SchemaDiffJourney
from settings_history_cleanup import HistoryCleanupJourney
from shell_dialogs import ShellDialogJourneys
from sql_selection import SqlSelectionJourneys
from sql_comments import SqlLineCommentJourney
from sql_bracket_pairs import SqlBracketPairJourney
from sql_goto_line import SqlGoToLineJourney
from table_commit import TableCommitJourney
from tcp_metadata import TcpMetadataJourneys, with_metadata_journeys
from tcp_sql import TcpSqlJourneys, with_tcp_journeys
from tcp_transfer import TcpTransferJourneys, with_sql_transfer_journeys
from transfer import TransferJourneys
from workflow import WorkflowJourney


class NativeJourneys(ConnectionLandingJourney, DashboardJourney, FavoritesJourney, OfflineJourneys, TableCommitJourney, NavigatorTableExportJourney, GridDragJourney, TableFieldFilterJourney, QueryHistoryJourney, QueryResultsLayoutJourney, SavedTunnelJourneys, QueryRowLimitJourney, WorkflowJourney, TcpSqlJourneys, TcpMetadataJourneys, TcpTransferJourneys, TransferJourneys, SchemaDiffJourney, DataSyncJourneys, MigrationHistoryJourneys, MigrationLimitationsJourneys, CsvImportJourneys, SqlSelectionJourneys, SqlLineCommentJourney, SqlBracketPairJourney, SqlGoToLineJourney, ShellDialogJourneys, HistoryCleanupJourney, unittest.TestCase):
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
        rows = [profile.copy() for profile in profiles]
        passwords = {row["id"]: row.pop("password") for row in rows}
        fd = os.open(self.store, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, mode=0o600)
        with os.fdopen(fd, "w", encoding="utf-8") as store:
            json.dump({"connections": rows}, store)
        result = subprocess.run(
            [str(BINARY), "--replace-saved-passwords"],
            input=json.dumps(passwords), text=True, capture_output=True,
            env=self.env, cwd=self.root, timeout=15,
        )
        self.assertEqual(result.returncode, 0, "Native fixture credential setup failed")

    def replay(self, actions, *, until=1, exit_code=0, timeout=75, trace=None, size="1440x900",
               marker_callbacks=None, theme=None, snap=None):
        self.replays += 1
        script, tree = self.root / "input.json", self.root / "tree.json"
        tree.unlink(missing_ok=True)
        script.write_text(json.dumps(actions), encoding="utf-8")
        command = [str(BINARY), "--script", str(script), "--tree", str(tree),
                   "--size", size, "--scale", "1", "--realtime", "--at", str(until)]
        if theme is not None:
            command.extend(("--theme", theme))
        if trace is not None:
            command.extend(("--trace", str(trace)))
        if snap is not None:
            command.extend(("--snap", str(snap)))
        if marker_callbacks is None:
            result = subprocess.run(
                command, env=self.env, cwd=self.root, capture_output=True, text=True, timeout=timeout,
            )
        else:
            result = self._replay_with_markers(command, marker_callbacks, timeout)
        self.assertEqual(result.returncode, exit_code, result.stdout + result.stderr)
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
                        self.assertTrue(chunk, "Native replay exited before all markers")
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
        for tree in [json.loads(tree_path.read_bytes()), self.replay(routes, until=2.5)]:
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
        switch = "settings-grid-alternating-rows"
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
        first = {"ui": {"language": "en", "themeMode": "light", "tablePageSize": 50},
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
        for tree in [json.loads(tree_path.read_bytes()), self.replay(routes, until=2.5)]:
            self.expect_rendered(tree, text="Step ascending (first step first)", within=trigger)
            self.expect_rendered(tree, text="100 rows", within="settings-page-size-preset-trigger")
            self.assertFalse(visible(tree, key=popup))
        self.assertEqual(json.loads(config.read_bytes()), expected)

    @unittest.skipUnless(os.name == "posix", "stock replay streams markers over a POSIX pipe")
    def test_mounted_new_query_shortcut_rejects_latest_peer_format_collision(self):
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
        trigger = "settings-new-query-shortcut-trigger"
        popup = "settings-new-query-shortcut-content"
        routes = [tap(.5, "rail-settings"), tap(1.4, "settings-nav-editor")]
        script, tree_path = self.root / "live-input.json", self.root / "live-tree.json"
        script.write_text(json.dumps([
            *routes,
            tap(2.55, trigger),
            {"t": 3.2, "type": "mark", "name": "settings-picker-open", "key": popup},
            tap(5.2, "option1"),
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
                                # The in-flight picker must reject the peer's newer
                                # Format binding, not overwrite it with a stale choice.
                                self.assertEqual(config.read_bytes(), first_bytes)
                                update = self.root / "peer-settings-write.json"
                                update.write_bytes(changed_bytes)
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
        self.assertEqual(config.read_bytes(), changed_bytes)
        current = json.loads(tree_path.read_bytes())
        self.expect_rendered(current, text="Mod+N", within=trigger)
        self.expect_rendered(current, text="Shortcut already assigned to Format SQL", within="settings-error")
        self.assertFalse(visible(current, key=popup))
        restarted = self.replay(routes, until=2.5)
        self.expect_rendered(restarted, text="Mod+N", within=trigger)
        # Format passes through the OS-specific shortcut display formatter;
        # the New Query picker above intentionally uses its fixed option labels.
        format_label = "Cmd+Shift+F9" if os.uname().sysname == "Darwin" else "Ctrl+Shift+F9"
        self.expect_rendered(restarted, text=format_label, within="settings-keymap-kbd-formatSql")
        self.assertFalse(visible(restarted, key="settings-error"))
        self.assertEqual(config.read_bytes(), changed_bytes)

    def expect_result_grid_shape(self, tree, rows, columns):
        for key, expected in (("result-status-text", rows), ("result-status-columns", columns)):
            self.expect_rendered(tree, key=key)
            labels = [node.get("text", "") for node in tree["elements"]
                      if node.get("key") == key and not node.get("exiting")]
            self.assertEqual([text.split()[0] for text in labels if text.strip()], [str(expected)])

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
        tree = self.replay([])
        self.expect_rendered(tree, key="connections-empty")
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
        import selectors

        corrupt = b'{"connections":'
        replacement = self.root / "restored-connections.json"
        fixture(replacement, self.db)
        restored = replacement.read_bytes()
        self.store.write_bytes(corrupt)
        script, tree_path = self.root / "retry-input.json", self.root / "retry-tree.json"
        script.write_text(json.dumps([
            {"t": 1.1, "type": "mark", "name": "connection-store-replace"},
            tap(3.0, "main-load-retry"),
        ]), encoding="utf-8")
        argv = [str(BINARY), "--script", str(script), "--tree", str(tree_path),
                "--size", "960x640", "--realtime", "--at", "4.3"]

        with subprocess.Popen(argv, env=self.env, cwd=self.root,
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE) as child:
            try:
                with selectors.DefaultSelector() as stream:
                    stream.register(child.stdout, selectors.EVENT_READ)
                    self.assertTrue(stream.select(30), "stock app did not reach the replacement marker")
                    self.assertEqual(child.stdout.readline().split()[:2],
                                     [b"rune-mark", b"connection-store-replace"])
                self.assertIsNone(child.poll(), "Retry must use the same process")
                self.assertEqual(self.store.read_bytes(), corrupt)
                os.replace(replacement, self.store)
                stdout, stderr = child.communicate(timeout=15)
                self.assertEqual(child.returncode, 0, stdout + stderr)
            finally:
                if child.poll() is None:
                    child.kill()
                    child.wait(timeout=5)

        tree = json.loads(tree_path.read_bytes())
        self.expect_rendered(tree, key="conn-open-e2e-sqlite")
        self.assertFalse(visible(tree, key="main-load-error"))
        self.assertEqual(self.store.read_bytes(), restored)

    def test_create_connection_is_saved_and_reappears_after_relaunch(self):
        with sqlite3.connect(self.db) as db:
            db.execute("CREATE TABLE customers (id INTEGER PRIMARY KEY)")
            db.execute("INSERT INTO customers VALUES (42)")
        name = "E2E saved connection"
        tree = self.replay([
            tap(.5, "connections-create-first"),
            tap(1.5, "connection-name-input"),
            type_text(1.8, name),
            tap(3, "connection-engine-option-sqlite"),
            tap(3.5, "connection-database-input"),
            type_text(3.8, str(self.db)),
            tap(7.5, "connection-save"),
        ], until=9)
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
        self.assertTrue(any(visible(tree, text=offline, within=status)
                            for offline in ("Offline", "离线")), "the saved connection is offline")
        self.assertFalse(visible(tree, key="connection-dialog"))
        self.assertFalse(visible(tree, key="connections-empty"))
        self.assertFalse(visible(tree, key="connect-loading"))
        self.assertFalse(visible(tree, key="tree-table-customers"))
        self.assertIsNone(rows[0].get("lastConnectedAt"))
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
        self.expect_rendered(tree, key="desktop-adapter-message")
        self.expect_rendered(tree, key="conn-open-e2e-sqlite")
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
        tree = self.replay([*staging, tap(7.8, "rollback-staged")], until=9)
        self.expect_rendered(tree, key="cell-0-1")
        self.expect_rendered(tree, text="fixture-ada", within="cell-0-1")
        with sqlite3.connect(self.db) as db:
            self.assertEqual(db.execute("SELECT customer_name FROM customers WHERE id = 1").fetchone(),
                             ("fixture-ada",))
        tree = self.replay([
            *browse, *edit(5, "fixture-edited"), tap(7.8, "commit-staged"),
            tap(8.5, "confirm-dialog-ok"),
        ], until=11)
        self.expect_rendered(tree, text="fixture-edited", within="cell-0-1")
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
        self.assertAlmostEqual(toolbar[0] - page[0], 24.0, delta=.5)
        self.assertAlmostEqual(toolbar[1] - page[1], 24.0, delta=.5)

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
    with_metadata_journeys(NativeJourneys, configs)
    with_sql_transfer_journeys(NativeJourneys, configs)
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
