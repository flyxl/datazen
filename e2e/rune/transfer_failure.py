"""Headless Native Data Transfer failure/rollback journey."""
import json
import os
from uuid import uuid4

from scenarios import desktop_backdrop, open_tool_steps, tap, visible
from tcp_sql import DisposableSql

THEME = os.environ.get("DATAZEN_NATIVE_THEME", "light")
if THEME not in {"light", "dark"}:
    raise ValueError("DATAZEN_NATIVE_THEME must be light or dark")


class DetachedTransferFailureJourney:
    def run_detached_postgresql_failure(self, config):
        source = DisposableSql("postgresql", config)
        target = DisposableSql("postgresql", config, alternate=True)
        table = "rune_failure_" + uuid4().hex[:12]
        function = table + "_reject"
        relation = f"public.{table}"
        source.query(
            f"CREATE TABLE {relation} (id INTEGER PRIMARY KEY, label TEXT NOT NULL); "
            f"INSERT INTO {relation} VALUES (1, 'fixture-one'), (2, 'fixture-two');"
        )
        self.addCleanup(source.query, f"DROP TABLE IF EXISTS {relation};")
        target.query(
            f"CREATE TABLE {relation} (id INTEGER PRIMARY KEY, label TEXT NOT NULL); "
            f"INSERT INTO {relation} VALUES (8, 'preserve-me');"
        )
        self.addCleanup(target.query, f"DROP TABLE IF EXISTS {relation} CASCADE;")
        target.query(f"""
            CREATE FUNCTION public.{function}() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF NEW.id = 2 THEN
                    RAISE EXCEPTION 'rune transfer fixture rejection' USING ERRCODE = '23514';
                END IF;
                RETURN NEW;
            END $$;
            CREATE TRIGGER {function} BEFORE INSERT ON {relation}
            FOR EACH ROW EXECUTE FUNCTION public.{function}();
        """)
        self.addCleanup(target.query, f"DROP FUNCTION IF EXISTS public.{function}() CASCADE;")
        self.write_transfer_profiles(
            source,
            target,
            source_options={"schema": "public", "readOnly": True},
            target_options={"schema": "public"},
        )
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME}}), encoding="utf-8",
        )
        desktop = desktop_backdrop(self.root)
        prefix = [
            *open_tool_steps(.5, .9, "data-transfer"),
            tap(1.8, "data-transfer-source-connection-field-trigger"),
            tap(2.1, "option1"),
            tap(4.0, "data-transfer-target-connection-field-trigger"),
            tap(4.3, "option2"),
            tap(7.0, "data-transfer-next"),
            tap(10.2, "data-transfer-next"),
        ]
        objects = self.replay(
            prefix,
            until=11.6,
            checkpoints=(7.8, 11.6),
            desktop=desktop,
            window="data-transfer-singleton",
            theme=THEME,
            size="1000x720",
        )
        row_indices = sorted({
            int(node["key"].rsplit("-", 1)[1])
            for node in objects["elements"]
            if node.get("key", "").startswith("data-transfer-table-row-")
        })
        table_rows = [
            index for index in row_indices
            if visible(objects, text=table, within=f"data-transfer-table-row-{index}")
        ]
        self.assertEqual(len(table_rows), 1)
        review_actions = [
            *prefix,
            tap(12.3, "data-transfer-deselect-all"),
            tap(13.0, f"data-transfer-table-check-{table_rows[0]}"),
            tap(14.0, "data-transfer-next"),
            tap(16.2, "data-transfer-next"),
        ]
        preview = self.replay(
            review_actions,
            until=19.4,
            checkpoints=(19.4,),
            desktop=desktop,
            window="data-transfer-singleton",
            theme=THEME,
            size="1000x720",
        )
        self.expect_rendered(
            preview,
            text=f"{table} → {table} (insert)",
            within="data-transfer-preview",
        )
        self.assertEqual(source.query(f"SELECT count(*) FROM {relation};"), "2")
        self.assertEqual(
            target.query(f"SELECT id || '|' || label FROM {relation} ORDER BY id;"),
            "8|preserve-me",
        )

        screenshot = self.artifacts / "postgres-transfer-failure-native.png" if self.artifacts else None
        result = self.replay(
            [*review_actions, tap(20.0, "data-transfer-execute")],
            until=29.0,
            timeout=90,
            checkpoints=(22.8,),
            desktop=desktop,
            window="data-transfer-singleton",
            theme=THEME,
            size="1000x720",
            snap=screenshot,
        )
        self.expect_rendered(result, key="data-transfer-result")
        self.expect_rendered(
            result, key="data-transfer-job-verdict-status", text="Not applied",
        )
        self.expect_rendered(
            result,
            key="data-transfer-job-boundaries-empty",
            text="No write boundary was recorded, so nothing can be reported as committed.",
        )
        self.expect_rendered(result, key="data-transfer-job-rows", text="Confirmed rows: 0")
        self.assertEqual(source.query(f"SELECT id || '|' || label FROM {relation} ORDER BY id;"),
                         "1|fixture-one\n2|fixture-two")
        self.assertEqual(
            target.query(f"SELECT id || '|' || label FROM {relation} ORDER BY id;"),
            "8|preserve-me",
        )


def with_detached_transfer_failure(suite, configs):
    if "postgresql" in configs:
        suite.test_detached_postgresql_transfer_failure_rolls_back_target_table = (
            lambda self: self.run_detached_postgresql_failure(configs["postgresql"])
        )
