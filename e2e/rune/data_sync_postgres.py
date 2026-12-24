"""Headless Native Data Sync workflows against an isolated PostgreSQL pair."""
import argparse
import json
import os
from pathlib import Path
import unittest
import uuid

import run as native
from scenarios import desktop_backdrop, open_tool_steps, tap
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
