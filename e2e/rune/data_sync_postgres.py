"""Headless Native Data Sync workflows against an isolated PostgreSQL pair."""
import argparse
from contextlib import closing
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import time
import unittest
import uuid

import run as native
from scenarios import desktop_backdrop, open_tool_steps, tap, visible
from tcp_sql import DisposableSql


THEME = os.environ.get("DATAZEN_NATIVE_THEME", "light")
if THEME not in {"light", "dark"}:
    raise ValueError("DATAZEN_NATIVE_THEME must be light or dark")


class PostgresDataSyncJourneys(native.NativeJourneys):
    def fixture_pair(self):
        source = DisposableSql("postgresql", POSTGRES_CONFIG)
        target = DisposableSql("postgresql", POSTGRES_CONFIG, alternate=True)
        table = "aaa_rune_sync_" + uuid.uuid4().hex[:12]
        source_table = f"public.{table}"
        target_table = source_table
        for db in (source, target):
            db.query(
                f"CREATE TABLE {source_table} (id INTEGER PRIMARY KEY, value TEXT NOT NULL);"
            )
            self.addCleanup(db.query, f"DROP TABLE IF EXISTS {source_table};")
        source.query(f"""
            INSERT INTO {source_table} VALUES
                (1, 'a'), (2, 'B-new'), (3, 'c'), (4, 'd'), (5, 'e');
        """)
        target.query(f"""
            INSERT INTO {target_table} VALUES
                (1, 'a'), (2, 'b'), (3, 'c');
        """)
        self.write_tcp_profiles([
            {
                "id": "sync-source",
                "name": "Sync source",
                "databaseType": "postgresql",
                "host": "127.0.0.1",
                "port": source.port,
                "database": source.database,
                "schema": "public",
                "username": source.user,
                "password": source.password or "rune-e2e-fixture-only",
                "sslMode": "disable",
                "readOnly": True,
                "connectionTimeout": 8,
                "maxPoolSize": 4,
            },
            {
                "id": "sync-target",
                "name": "Sync target",
                "databaseType": "postgresql",
                "host": "127.0.0.1",
                "port": target.port,
                "database": target.database,
                "schema": "public",
                "username": target.user,
                "password": target.password or "rune-e2e-fixture-only",
                "sslMode": "disable",
                "connectionTimeout": 8,
                "maxPoolSize": 4,
            },
        ])
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME}}), encoding="utf-8",
        )
        return source, target, table

    def workflow(
        self, table, *, execute_at=None, cancel_at=None, until=None, snap=None,
        extra_actions=(),
    ):
        desktop = desktop_backdrop(self.root)
        child = "data-sync-singleton"
        actions = [
            *open_tool_steps(.5, .9, "data-sync"),
            tap(1.7, "data-sync-source-connection-field-trigger"),
            tap(2.0, "option0"),
            tap(4.0, "data-sync-target-connection-field-trigger"),
            tap(4.3, "option1"),
            tap(8.5, "data-sync-next"),
            tap(9.9, "data-sync-next"),
            *extra_actions,
            tap(18.5, "native-sync-compare"),
            tap(26.0, "data-sync-next"),
        ]
        if execute_at is not None:
            actions.append(tap(execute_at, "data-sync-execute"))
        if cancel_at is not None:
            actions.append({
                "t": cancel_at,
                "type": "tap",
                "key": "data-sync-cancel-execution",
                "wait_s": 20.0,
            })
        final_time = until if until is not None else (
            cancel_at + 20 if cancel_at is not None else
            execute_at + 12 if execute_at is not None else 22
        )
        return self.replay(
            actions,
            until=final_time,
            timeout=90,
            size="1000x700",
            desktop=desktop,
            window=child,
            theme=THEME,
            snap=snap,
        )

    def test_postgres_schema_diff_explicit_namespace_review_then_deploy(self):
        from schema_diff_postgres import verify_explicit_schema_plan_and_deploy
        verify_explicit_schema_plan_and_deploy(self, POSTGRES_CONFIG, THEME)

    def test_postgres_objects_reports_scoped_unmapped_and_disabled_without_writes(self):
        source, target, table = self.fixture_pair()
        tag = uuid.uuid4().hex[:10]
        excluded = f"aab_disabled_{tag}"
        source_only, target_only = f"z_source_only_{tag}", f"z_target_only_{tag}"
        other_schema = f"qa_hidden_{tag}"
        decoy = f"z_outside_scope_{tag}"
        for db, name, value in [
            (source, excluded, "before-source"), (target, excluded, "before-target"),
            (source, source_only, "source-only"), (target, target_only, "target-only"),
        ]:
            db.query(f"CREATE TABLE public.{name}(id BIGINT PRIMARY KEY, value TEXT NOT NULL)")
            self.addCleanup(db.query, f"DROP TABLE public.{name}")
            db.query(f"INSERT INTO public.{name} VALUES (9007199254740993, '{value}')")
        source.query(f"CREATE SCHEMA {other_schema}")
        self.addCleanup(source.query, f"DROP SCHEMA {other_schema} CASCADE")
        source.query(f"CREATE TABLE {other_schema}.{decoy}(id BIGINT PRIMARY KEY)")
        source.query(f"INSERT INTO {other_schema}.{decoy} VALUES (9007199254740995)")
        # Read every fixture relation outside the app, before and after.
        def rows(db, names):
            return {name: db.query(f"SELECT id::text || '|' || value FROM public.{name} ORDER BY id")
                    for name in names}
        source_names = [table, excluded, source_only]
        target_names = [table, excluded, target_only]
        expected_source, expected_target = rows(source, source_names), rows(target, target_names)
        self.verify_mapping_objects(table, excluded, source_only, target_only, decoy=decoy, theme=THEME)
        self.assertEqual(rows(source, source_names), expected_source)
        self.assertEqual(rows(target, target_names), expected_target)
        self.assertEqual(source.query(f"SELECT id::text FROM {other_schema}.{decoy}"), "9007199254740995")

    def test_incompatible_mapping_opens_native_migration_sibling(self):
        _, _, table = self.fixture_pair()
        incompatible = "data-sync-mapping-row-rune_e2e_fixture->rune_e2e_fixture"
        for button, sibling in (
            (f"{incompatible}-schema-diff", "schema-diff-singleton"),
            (f"{incompatible}-data-sync-open-transfer", "data-transfer-singleton"),
        ):
            with self.subTest(sibling=sibling):
                tree = self.workflow(
                    table,
                    extra_actions=(tap(16.5, button),),
                    until=18.0,
                )
                self.expect_rendered(tree, key=button)
                windows = {
                    window["key"]: (window["visible"], window["focused"])
                    for window in tree["windows"]
                }
                self.assertEqual(windows.get("data-sync-singleton"), (True, False))
                self.assertEqual(windows.get(sibling), (True, True))

    def parity_snapshot(self, name):
        if not self.artifacts:
            return None
        directory = self.artifacts / f"sync-{THEME}-page-parity"
        directory.mkdir(parents=True, exist_ok=True)
        return directory / name

    def test_postgres_light_ui_parity_stages(self):
        self._assert_postgres_ui_parity_stages()

    def test_postgres_dark_ui_parity_stages(self):
        self._assert_postgres_ui_parity_stages()

    def _assert_postgres_ui_parity_stages(self):
        source, target, table = self.fixture_pair()
        self.assertEqual(target.query("SELECT to_regclass('public.product') IS NULL;"), "t")
        target.query("""
            CREATE TABLE public.product (
                id SERIAL,
                name TEXT NOT NULL DEFAULT 'item',
                status TEXT NOT NULL
            );
            INSERT INTO public.product (name, status) VALUES
                ('Widget', 'active'), ('Gadget', 'active'),
                ('Thing', 'pending'), ('Gizmo', 'inactive');
        """)
        self.addCleanup(target.query, "DROP TABLE IF EXISTS public.product;")
        stages = (
            ("endpoints", 5.2, "data-sync-source-connection-field-trigger"),
            ("setup", 9.4, "data-sync-setup"),
            ("objects", 15.0, "data-sync-objects-step"),
            ("compare", 22.0, "data-sync-compare"),
            ("preview", 28.0, "data-sync-sql-preview"),
        )
        for name, until, key in stages:
            with self.subTest(stage=name):
                if name != "endpoints":
                    # Every replay starts a fresh app process but shares this
                    # fixture's durable job store. Clear only its disposable
                    # history so a later stage does not inherit earlier jobs.
                    for filename in (
                        "rune-data-sync-jobs.sqlite",
                        "rune-data-sync-jobs.lock",
                    ):
                        (self.root / filename).unlink(missing_ok=True)
                tree = self.workflow(
                    table,
                    until=until,
                    snap=self.parity_snapshot(f"native-{name}.png"),
                )
                self.expect_rendered(tree, key=key)
                if name == "endpoints":
                    elements = {node.get("key"): node for node in tree["elements"]}
                    note = elements["data-sync-path"]
                    self.assertEqual(note["text"], "DIRECT")
                    self.assertEqual(
                        note["color"],
                        "#5f6879ff" if THEME == "dark" else "#8498afff",
                    )
                    for actual, expected, tolerance in zip(
                        note["rect"], (213.0, 443.0, 38.55, 12.0), (1.0, 1.0, 2.0, 1.5),
                    ):
                        self.assertAlmostEqual(actual, expected, delta=tolerance)
                if name == "objects":
                    self.assertFalse(any(
                        node.get("key") == "data-sync-server-table-choices"
                        for node in tree["elements"]
                    ))
                    elements = {node.get("key"): node for node in tree["elements"]}
                    matched = f"data-sync-mapping-row-{table}->{table}"
                    incompatible = "data-sync-mapping-row-rune_e2e_fixture->rune_e2e_fixture"
                    self.assertIn("2 incompatible", elements["data-sync-mapping-summary"]["text"])
                    self.assertIn("0 unmapped", elements["data-sync-mapping-summary"]["text"])
                    self.assertEqual(elements[f"{incompatible}-status"]["text"], "Incompatible")
                    self.assertIn("both tables must have a PRIMARY KEY", elements[f"{incompatible}-reason"]["text"])
                    self.assertEqual(elements["data-sync-mapping-panel"]["rect"], [24.0, 113.0, 952.0, 209.0])
                    self.assertEqual(elements["data-sync-mapping-panel-list-scroll-area"]["rect"], [40.0, 145.0, 920.0, 144.0])
                    self.assertEqual(elements["data-sync-mapping-panel-header"]["rect"], [41.0, 146.0, 909.0, 28.0])
                    self.assertEqual(elements[matched]["rect"], [41.0, 174.0, 909.0, 41.0])
                    incompatible_row = elements[f"{incompatible}"]["rect"]
                    self.assertEqual(incompatible_row[0], 41.0)
                    self.assertEqual(incompatible_row[2:], [909.0, 57.0])
                    self.assertIn(incompatible_row[1], (215.0, 272.0))
                    self.assertEqual(
                        elements[f"{incompatible}-reason"]["rect"],
                        [89.0, incompatible_row[1] + 35.0, 849.0, 16.0],
                    )
                    self.assertEqual(
                        elements[f"{incompatible}-schema-diff"]["rect"],
                        [820.0, incompatible_row[1] + 7.0, 56.0, 28.0],
                    )
                    self.assertEqual(
                        elements[f"{incompatible}-data-sync-open-transfer"]["rect"],
                        [880.0, incompatible_row[1] + 7.0, 58.0, 28.0],
                    )
                if name == "compare":
                    elements = {node.get("key"): node for node in tree["elements"]}
                    summary = elements["data-sync-summary"]["rect"]
                    self.assertEqual(summary, [24.0, 150.0, 952.0, 45.0])
                    detail = elements["data-sync-row-diff"]["rect"]
                    for actual, expected, tolerance in zip(
                        detail, (421.421875, 196.0, 553.578125, 378.0), (3.0, 1.0, 3.0, 2.0),
                    ):
                        self.assertAlmostEqual(actual, expected, delta=tolerance)
                    self.assertAlmostEqual(
                        elements["data-sync-copy-report"]["rect"][0],
                        773.359375,
                        delta=2.0,
                    )
                if name == "preview":
                    preview = next(
                        node["rect"] for node in tree["elements"]
                        if node.get("key") == "data-sync-sql-preview"
                    )
                    for actual, expected, tolerance in zip(
                        preview, (25.0, 151.0, 950.0, 362.0), (1.0, 1.0, 2.0, 1.0),
                    ):
                        self.assertAlmostEqual(actual, expected, delta=tolerance)

    def assert_result_layout_matches_react(self, tree):
        elements = {node.get("key"): node for node in tree["elements"] if node.get("key")}
        result = elements["data-sync-result"]["rect"]
        status = elements["data-sync-execute-done"]["rect"]
        summary = elements["data-sync-summary"]["rect"]
        self.assertAlmostEqual(result[0], 188.0, delta=1.0)
        self.assertAlmostEqual(result[2], 624.0, delta=1.0)
        self.assertAlmostEqual(result[3], 159.0, delta=1.0)
        for index, expected in enumerate((25.0, 25.0, 574.0, 28.0)):
            actual = status[index] - result[index] if index < 2 else status[index]
            self.assertAlmostEqual(actual, expected, delta=0.5)
        for index, expected in enumerate((25.0, 69.0, 574.0, 65.0)):
            actual = summary[index] - result[index] if index < 2 else summary[index]
            self.assertAlmostEqual(actual, expected, delta=0.5)

        react_button_widths = {
            "data-sync-re-compare": 90.515625,
            "data-sync-copy-report": 86.390625,
            "data-sync-explain-diff": 84.25,
        }
        react_button_x = {
            "data-sync-copy-report": 584.359375,
            "data-sync-explain-diff": 678.75,
        }
        for key, expected in react_button_widths.items():
            rect = elements[key]["rect"]
            self.assertAlmostEqual(rect[2], expected, delta=1.25, msg=key)
            self.assertAlmostEqual(rect[3], 28.0, delta=0.5, msg=key)
        for key, expected in react_button_x.items():
            self.assertAlmostEqual(elements[key]["rect"][0], expected, delta=2.0, msg=key)

    def assert_result_summary_includes_unselected_incompatibles(self, tree):
        self.expect_rendered(tree, text="1 incompatible")

    def test_postgres_formal_sync_applies_reviewed_insert_and_update(self):
        source, target, table = self.fixture_pair()
        tree = self.workflow(
            table,
            execute_at=29.0,
            snap=self.parity_snapshot("native-result-success.png"),
        )
        self.expect_rendered(tree, key="data-sync-result")
        self.assert_result_layout_matches_react(tree)
        self.assert_result_summary_includes_unselected_incompatibles(tree)
        self.expect_rendered(tree, text="Changes applied successfully")
        self.expect_rendered(tree, key="data-sync-job-history")
        for label in ("+0 inserts", "~0 updates", "−0 deletes", "1 unchanged tables"):
            self.expect_rendered(tree, text=label)
        self.assertTrue(any(
            node.get("key", "").endswith("-state") and node.get("text") == "succeeded"
            for node in tree["elements"]
        ))
        self.assertEqual(source.query(f"SELECT id || '|' || value FROM public.{table} ORDER BY id;"),
                         "1|a\n2|B-new\n3|c\n4|d\n5|e")
        self.assertEqual(target.query(f"SELECT id || '|' || value FROM public.{table} ORDER BY id;"),
                         "1|a\n2|B-new\n3|c\n4|d\n5|e")

    def test_postgres_formal_sync_failure_rolls_back_all_target_changes(self):
        source, target, table = self.fixture_pair()
        source.query(f"UPDATE public.{table} SET value = 'A-new' WHERE id = 1;")
        target.query(f"UPDATE public.{table} SET value = 'target-first' WHERE id = 1;")
        function = table + "_reject"
        target.query(f"""
            CREATE FUNCTION public.{function}() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF NEW.id = 2 THEN RAISE EXCEPTION 'rune sync fixture rejection'; END IF;
                RETURN NEW;
            END $$;
            CREATE TRIGGER {function} BEFORE UPDATE ON public.{table}
            FOR EACH ROW EXECUTE FUNCTION public.{function}();
        """)
        self.addCleanup(target.query, f"DROP FUNCTION IF EXISTS public.{function}() CASCADE;")
        tree = self.workflow(
            table,
            execute_at=29.0,
            snap=self.parity_snapshot("native-result-rollback.png"),
        )
        self.expect_rendered(tree, key="data-sync-result")
        self.assert_result_layout_matches_react(tree)
        self.assert_result_summary_includes_unselected_incompatibles(tree)
        self.expect_rendered(tree, text="Execution was rolled back due to an error")
        for label in ("+2 inserts", "~2 updates", "−0 deletes"):
            self.expect_rendered(tree, text=label)
        self.assertEqual(source.query(f"SELECT id || '|' || value FROM public.{table} ORDER BY id;"),
                         "1|A-new\n2|B-new\n3|c\n4|d\n5|e")
        self.assertEqual(target.query(f"SELECT id || '|' || value FROM public.{table} ORDER BY id;"),
                         "1|target-first\n2|b\n3|c")

    def test_postgres_formal_sync_reports_a_confirmed_earlier_batch(self):
        source, target, table = self.fixture_pair()
        function = table + "_reject_insert"
        entered = table + "_insert_attempted_seq"
        target.query(f"CREATE SEQUENCE public.{entered};")
        self.addCleanup(target.query, f"DROP SEQUENCE IF EXISTS public.{entered};")
        target.query(f"""
            CREATE FUNCTION public.{function}() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF NEW.id = 4 THEN
                    PERFORM nextval('public.{entered}');
                    RAISE EXCEPTION 'rune sync fixture rejection after update batch';
                END IF;
                RETURN NEW;
            END $$;
            CREATE TRIGGER {function} BEFORE INSERT ON public.{table}
            FOR EACH ROW EXECUTE FUNCTION public.{function}();
        """)
        self.addCleanup(target.query, f"DROP FUNCTION IF EXISTS public.{function}() CASCADE;")

        tree = self.workflow(
            table,
            execute_at=29.0,
            snap=self.parity_snapshot("native-result-partial.png"),
        )
        self.expect_rendered(tree, key="data-sync-result")
        self.assert_result_layout_matches_react(tree)
        self.assert_result_summary_includes_unselected_incompatibles(tree)
        self.expect_rendered(tree, text="Partially applied")
        for label in ("+2 inserts", "~0 updates", "−0 deletes"):
            self.expect_rendered(tree, text=label)
        self.assertTrue(any(
            node.get("key", "").endswith("-state") and node.get("text") == "failed"
            for node in tree["elements"]
        ))
        self.assertEqual(source.query(f"SELECT id || '|' || value FROM public.{table} ORDER BY id;"),
                         "1|a\n2|B-new\n3|c\n4|d\n5|e")
        self.assertEqual(target.query(f"SELECT id || '|' || value FROM public.{table} ORDER BY id;"),
                         "1|a\n2|B-new\n3|c")
        self.assertEqual(target.query(f"SELECT last_value FROM public.{entered};"), "1")

    def test_postgres_formal_sync_cancels_during_target_trigger(self):
        source, target, table = self.fixture_pair()
        function = table + "_pause"
        entered = table + "_entered_seq"
        target.query(f"CREATE SEQUENCE public.{entered};")
        self.addCleanup(target.query, f"DROP SEQUENCE IF EXISTS public.{entered};")
        target.query(f"""
            CREATE FUNCTION public.{function}() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF NEW.id = 2 THEN
                    PERFORM nextval('public.{entered}');
                    PERFORM pg_sleep(12);
                END IF;
                RETURN NEW;
            END $$;
            CREATE TRIGGER {function} BEFORE UPDATE ON public.{table}
            FOR EACH ROW EXECUTE FUNCTION public.{function}();
        """)
        self.addCleanup(target.query, f"DROP FUNCTION IF EXISTS public.{function}() CASCADE;")

        tree = self.workflow(
            table,
            execute_at=29.0,
            cancel_at=32.0,
            until=140.0,
            snap=self.parity_snapshot("native-result-cancelled.png"),
        )
        self.assert_result_layout_matches_react(tree)
        self.assert_result_summary_includes_unselected_incompatibles(tree)
        self.expect_rendered(tree, key="data-sync-job-history")
        self.assertTrue(any(
            node.get("key", "").endswith("-state") and node.get("text") == "cancelled"
            for node in tree["elements"]
        ))
        self.expect_rendered(tree, text="Data Sync apply job was cancelled.")
        for label in ("+2 inserts", "~1 updates", "−0 deletes"):
            self.expect_rendered(tree, text=label)
        self.assertEqual(source.query(f"SELECT id || '|' || value FROM public.{table} ORDER BY id;"),
                         "1|a\n2|B-new\n3|c\n4|d\n5|e")
        self.assertEqual(target.query(f"SELECT id || '|' || value FROM public.{table} ORDER BY id;"),
                         "1|a\n2|b\n3|c")
        self.assertEqual(target.query(f"SELECT last_value FROM public.{entered};"), "1")


    @unittest.skipUnless(os.name == "posix", "requires a controlled POSIX fixture subprocess")
    def test_postgres_interrupted_sync_verifies_only_original_endpoints_after_restart(self):
        source, target, table = self.fixture_pair()
        # DisposableSql already verified the private TCP fixture markers. The
        # generated relation contains no externally supplied SQL identifiers.
        select = f"SELECT id || '|' || value FROM public.{table} ORDER BY id;"
        source_before, target_before = source.query(select), target.query(select)
        job_store = self.root / "rune-data-sync-jobs.sqlite"
        child_window = "data-sync-singleton"
        backdrop = desktop_backdrop(self.root)
        open_steps = open_tool_steps(.5, .9, "data-sync")
        endpoints = [
            *open_steps,
            tap(1.7, "data-sync-source-connection-field-trigger"),
            tap(2.0, "option0"),
            tap(4.0, "data-sync-target-connection-field-trigger"),
            tap(4.3, "option1"),
        ]

        def persisted(job_id=None):
            if not job_store.exists():
                return []
            # Only read the isolated local job store. No job state simulation
            # or write is used in this full-process interruption witness.
            with closing(sqlite3.connect(f"{job_store.as_uri()}?mode=ro", uri=True, timeout=2)) as db:
                rows = db.execute("""
                    SELECT j.job_id, j.kind, j.state, j.state_version,
                           j.progress_json, j.plan_json, d.recovery_json
                    FROM jobs j LEFT JOIN job_result_details d USING(job_id)
                    ORDER BY j.job_id
                """).fetchall()
            return [row for row in rows if job_id is None or row[0] == job_id]

        def wait_for(predicate, timeout, description, child=None):
            deadline = time.monotonic() + timeout
            while time.monotonic() < deadline:
                if child is not None:
                    self.assertIsNone(child.poll(), "Native exited before the interruption witness")
                value = predicate()
                if value:
                    return value
                time.sleep(.2)
            self.fail(description)

        # SHARE is compatible with the real read-only comparison and preview,
        # but blocks the target writer's ROW EXCLUSIVE lock. Hold it from an
        # independently opened fixture-only session until the Native process
        # has actually exited.
        lock_env = {**os.environ, "PGPASSWORD": target.password}
        lock_args = [target.cli, "-X", "-qAt", "-w", "-v", "ON_ERROR_STOP=1",
                     "-h", "127.0.0.1", "-p", str(target.port), "-U", target.user,
                     "-d", target.database]
        script = self.root / "interrupt-input.json"
        tree = self.root / "interrupted-tree.json"
        script.write_text(json.dumps([
            *endpoints,
            tap(8.5, "data-sync-next"), tap(9.9, "data-sync-next"),
            tap(18.5, "native-sync-compare"), tap(26.0, "data-sync-next"),
            tap(29.0, "data-sync-execute"),
        ]), encoding="utf-8")
        command = [
            str(native.BINARY), "--script", str(script), "--tree", str(tree),
            "--size", "1000x700", "--scale", "1", "--realtime", "--at", "150",
            "--fps", "15", "--desktop", str(backdrop), "--window", child_window,
            "--theme", THEME,
        ]
        locked = (
            "SELECT count(*) FROM pg_locks WHERE granted AND mode='ShareLock' AND "
            "database=(SELECT oid FROM pg_database WHERE datname=current_database()) AND "
            f"relation=to_regclass('public.{table}');"
        )
        active_write = (
            "SELECT count(*) FROM pg_stat_activity "
            "WHERE datname=current_database() AND pid<>pg_backend_pid() AND state='active' "
            f"AND query LIKE '%{table}%' "
            "AND (upper(query) LIKE '%UPDATE%' OR upper(query) LIKE '%INSERT%')"
        )
        waiting_write = active_write + " AND wait_event_type='Lock';"
        with subprocess.Popen(lock_args, stdin=subprocess.PIPE, stdout=subprocess.DEVNULL,
                              stderr=subprocess.DEVNULL, env=lock_env, text=True) as locker:
            try:
                locker.stdin.write(f"BEGIN; LOCK TABLE public.{table} IN SHARE MODE;\n")
                locker.stdin.flush()
                wait_for(lambda: target.query(locked) == "1", 15, "fixture lock was not granted")
                with subprocess.Popen(command, cwd=self.root, env=self.env,
                                      stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL) as child:
                    try:
                        def blocked_job():
                            try:
                                candidates = [row for row in persisted()
                                              if row[1:3] == ("dataSyncApply", "running")]
                            except sqlite3.OperationalError:
                                return None
                            if len(candidates) == 1 and int(target.query(waiting_write)) > 0:
                                return candidates[0]
                            return None
                        running = wait_for(blocked_job, 180,
                                           "No real blocked target DML and running durable apply",
                                           child)
                        job_id = running[0]
                        plan = json.loads(running[5])
                        self.assertEqual([entry["connectionId"] for entry in plan["recoveryTargets"]],
                                         ["sync-source", "sync-target"])
                        self.assertTrue(all(
                            any(value.startswith("physical:") for value in entry["objectIds"])
                            for entry in plan["recoveryTargets"]
                        ))
                        # Terminate only the specific Native child started by
                        # this isolated test, after observing actual target DML.
                        child.kill()
                        self.assertNotEqual(child.wait(timeout=10), 0)
                        if self.artifacts:
                            (self.artifacts / "recovery-interruption-witness.json").write_text(
                                json.dumps({
                                    "jobId": job_id, "durableStateBeforeTermination": "running",
                                    "targetDmlObservedWaitingForLock": True,
                                    "nativeExit": child.returncode,
                                }, indent=2), encoding="utf-8",
                            )
                    finally:
                        if child.poll() is None:
                            child.kill()
                            child.wait(timeout=10)
            finally:
                if locker.poll() is None:
                    locker.stdin.write("ROLLBACK;\n\\q\n")
                    locker.stdin.flush()
                    locker.stdin.close()
                    try:
                        locker.wait(timeout=15)
                    finally:
                        if locker.poll() is None:
                            locker.kill()
                            locker.wait(timeout=10)

        wait_for(lambda: target.query(active_write + ";") == "0", 15,
                 "interrupted target statement did not release the fixture lock")
        self.assertEqual(source.query(select), source_before)
        self.assertEqual(target.query(select), target_before)
        ids_before = {row[0] for row in persisted()}

        def replay(actions, until, snap_name):
            snap = self.parity_snapshot(snap_name)
            return self.replay(actions, until=until, timeout=240, fps=15,
                               size="1000x700", desktop=backdrop, window=child_window,
                               theme=THEME, snap=snap)

        verify = f"data-sync-verify-recovery-{job_id}"
        opened = replay(open_steps, 4.0, "recovery-pending.png")
        self.expect_rendered(opened, key="data-sync-pending-hint")
        self.expect_rendered(opened, key=verify)
        pending = persisted(job_id)[0]
        self.assertEqual(pending[2], "failed")
        self.assertEqual(json.loads(pending[6])["verdict"], "pendingVerification")
        # Swap the two valid, independently backed profiles. Even though
        # their schemas are identical, the endpoint order/identity is wrong.
        swapped = [*open_steps,
                   tap(1.7, "data-sync-source-connection-field-trigger"), tap(2.0, "option1"),
                   tap(4.0, "data-sync-target-connection-field-trigger"), tap(4.3, "option0")]
        rejected = replay([*swapped, tap(10.5, verify)], 13.0, "recovery-wrong-endpoints.png")
        self.expect_rendered(rejected, key="data-sync-error-dialog")
        self.expect_rendered(rejected, text="Select the original source and target scopes for Data Sync recovery.")
        self.assertEqual(persisted(job_id)[0], pending)
        self.assertEqual(target.query(select), target_before)

        verified = replay([*endpoints, tap(10.5, verify)], 14.0, "recovery-manual-review.png")
        self.expect_rendered(verified, text="Recovery evidence was recorded. Compare current data before applying anything.")
        self.assertFalse(visible(verified, key=verify))
        self.assertFalse(visible(verified, key="data-sync-pending-hint"))
        receipt = persisted(job_id)[0]
        self.assertEqual(receipt[2], "failed")
        self.assertGreater(receipt[3], pending[3])
        self.assertEqual(receipt[4], pending[4], "verification cannot invent progress")
        self.assertEqual(json.loads(receipt[6]), {
            "verdict": "requireManualReview", "reasonCode": "syncEffectsRequireFreshComparison",
        })
        self.assertEqual({row[0] for row in persisted()}, ids_before, "verification never dispatches another job")
        self.assertEqual(source.query(select), source_before)
        self.assertEqual(target.query(select), target_before)
        restarted = replay(open_steps, 4.0, "recovery-persisted.png")
        self.assertFalse(visible(restarted, key=verify))
        self.assertEqual(persisted(job_id)[0], receipt)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--postgres-config", required=True, type=Path)
    parser.add_argument("--artifacts", type=Path)
    parsed, remaining = parser.parse_known_args()
    POSTGRES_CONFIG = parsed.postgres_config.resolve(strict=True)
    native.BINARY = parsed.binary.resolve(strict=True)
    native.ARTIFACTS = parsed.artifacts.resolve() if parsed.artifacts else None
    if native.ARTIFACTS:
        native.ARTIFACTS.mkdir(parents=True, exist_ok=True)
    result = unittest.main(argv=[__file__, *remaining], verbosity=2, exit=False).result
    raise SystemExit(0 if result.wasSuccessful() else 1)
