"""Rune UI transfer from an exact PostgreSQL namespace to real MySQL tables."""
from concurrent.futures import ThreadPoolExecutor
import json
import os
import re
from time import monotonic, sleep
import uuid

from scenarios import desktop_backdrop, tap, visible, open_tool_steps
from tcp_sql import DisposableSql

THEME = os.environ.get("DATAZEN_NATIVE_THEME", "light")
if THEME not in {"light", "dark"}:
    raise ValueError("DATAZEN_NATIVE_THEME must be light or dark")


def wait_for_transfer_review(trace, replay):
    """Read ordinary Rune motion frames until the actual review button is painted."""
    required = ("native-transfer-confirm", "native-transfer-yes")
    ids, shown = {}, set()
    offset = 0
    deadline = monotonic() + 60
    while not replay.done() and monotonic() < deadline:
        if not trace.is_file():
            sleep(.1)
            continue
        with trace.open("rb") as stream:
            stream.seek(offset)
            while line := stream.readline():
                if not line.endswith(b"\n"):
                    # This frame is still being written; retry it next poll.
                    break
                offset = stream.tell()
                frame = json.loads(line)
                for meta in frame.get("m", []):
                    key = meta["nm"].rsplit("/", 1)[-1]
                    if key in required:
                        ids[meta["id"]] = key
                gone = set(frame.get("g", []))
                for item in frame.get("e", []):
                    element, x, y, width, height, opacity = item[:6]
                    if element in ids:
                        if x + width > 0 and y + height > 0 and x < 1440 and y < 900 and (
                            width > 0 and height > 0 and opacity > .5
                        ):
                            shown.add(element)
                        else:
                            shown.discard(element)
                shown.difference_update(gone)
                # Refuse to start external DDL if a delayed dialog appears
                # close to the scripted confirm at t=40.
                if frame.get("t", 0) >= 19_000:
                    return False
                if {ids[n] for n in shown} == set(required):
                    return True
        sleep(.1)
    return False


class TcpTransferJourneys:
    def write_transfer_profiles(self, source, target, *, source_options=None, target_options=None):
        labels = {"postgresql": "PostgreSQL fixture", "mysql": "MySQL fixture"}
        def profile(server, identifier, caption, **extra):
            return dict(id=identifier, name=caption, databaseType=server.engine,
                        host="127.0.0.1", port=server.port, database=server.database,
                        username=server.user, password=server.password, sslMode="disable",
                        connectionTimeout=8, **extra)
        self.write_tcp_profiles([
            profile(source, "xfer-src", labels[source.engine], **(source_options or {})),
            profile(target, "xfer-dst", labels[target.engine], **(target_options or {})),
        ])

    def run_detached_postgresql_write_mode(self, config, mode, option, *, review_edited_ddl_only=False):
        """Exercise the detached production wizard through a destructive write mode."""
        if review_edited_ddl_only:
            self.assertEqual(mode, "DropCreateInsert")
        source = DisposableSql("postgresql", config)
        target = DisposableSql("postgresql", config, alternate=True)
        table = "rune_mode_" + uuid.uuid4().hex[:12]
        source_relation = f"public.{table}"
        target_relation = source_relation
        source.query(
            f"CREATE TABLE {source_relation} (id INTEGER PRIMARY KEY, label TEXT NOT NULL); "
            f"INSERT INTO {source_relation} VALUES (1, 'source-one'), (2, 'source-two');"
        )
        self.addCleanup(source.query, f"DROP TABLE IF EXISTS {source_relation};")
        target.query(
            f"CREATE TABLE {target_relation} (id INTEGER PRIMARY KEY, label TEXT NOT NULL, "
            "target_marker TEXT NOT NULL DEFAULT 'target-default'); "
            f"INSERT INTO {target_relation} VALUES (8, 'target-existing', 'sentinel');"
        )
        self.addCleanup(target.query, f"DROP TABLE IF EXISTS {target_relation};")
        self.write_transfer_profiles(
            source,
            target,
            source_options={"schema": "public", "readOnly": True},
            target_options={"schema": "public"},
        )
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME}}), encoding="utf-8",
        )

        def rows(database, relation, *, include_marker):
            marker = " || '|' || target_marker" if include_marker else ""
            return database.query(
                f"SELECT id::text || '|' || label{marker} FROM {relation} ORDER BY id;"
            ).splitlines()

        def columns(database, relation):
            return database.query(
                "SELECT column_name FROM information_schema.columns "
                f"WHERE table_schema='public' AND table_name='{table}' "
                "ORDER BY ordinal_position;"
            ).splitlines()

        source_before = ["1|source-one", "2|source-two"]
        target_before = ["8|target-existing|sentinel"]
        self.assertEqual(rows(source, source_relation, include_marker=False), source_before)
        self.assertEqual(rows(target, target_relation, include_marker=True), target_before)
        self.assertEqual(columns(source, source_relation), ["id", "label"])
        self.assertEqual(columns(target, target_relation), ["id", "label", "target_marker"])

        desktop = desktop_backdrop(self.root)
        actions = [
            *open_tool_steps(.5, .9, "data-transfer"),
            tap(1.8, "data-transfer-source-connection-field-trigger"),
            tap(2.1, "option1"),
            tap(4.0, "data-transfer-target-connection-field-trigger"),
            tap(4.3, "option2"),
            tap(7.0, "data-transfer-next"),
            tap(8.4, "data-transfer-write-mode-trigger"),
            tap(8.9, f"option{option}"),
            tap(9.5, "data-transfer-destructive-confirm"),
            tap(10.2, "data-transfer-next"),
        ]
        window = "data-transfer-singleton"

        def save_stage(name, tree):
            if self.artifacts:
                (self.artifacts / f"postgres-transfer-{name}.tree.json").write_text(
                    json.dumps(tree, ensure_ascii=False, indent=2), encoding="utf-8",
                )

        objects = self.replay(
            actions,
            until=11.6,
            checkpoints=(7.8, 11.6),
            desktop=desktop,
            window=window,
            theme=THEME,
            size="1000x720",
        )
        save_stage("setup", json.loads((self.root / "tree.0.json").read_bytes()))
        save_stage("objects", json.loads((self.root / "tree.1.json").read_bytes()))
        row_indexes = sorted({
            int(node["key"].rsplit("-", 1)[1])
            for node in objects["elements"]
            if node.get("key", "").startswith("data-transfer-table-row-")
        })
        table_rows = [
            index for index in row_indexes
            if visible(objects, text=table, within=f"data-transfer-table-row-{index}")
        ]
        self.assertEqual(len(table_rows), 1)
        table_index = table_rows[0]
        self.expect_rendered(objects, key=f"data-transfer-table-check-{table_index}")
        self.expect_rendered(objects, text=table, within=f"data-transfer-table-row-{table_index}")
        self.assertEqual(rows(target, target_relation, include_marker=True), target_before)

        actions.extend([
            tap(12.3, "data-transfer-deselect-all"),
            tap(13.0, f"data-transfer-table-check-{table_index}"),
            tap(14.0, "data-transfer-next"),
            tap(16.2, "data-transfer-next"),
        ])
        preview = self.replay(
            actions, until=19.4, checkpoints=(11.6, 15.0, 19.4), desktop=desktop,
            window=window, theme=THEME, size="1000x720",
        )
        objects, mapping, preview_tree = [
            json.loads((self.root / f"tree.{index}.json").read_bytes())
            for index in range(3)
        ]
        save_stage("objects", objects)
        save_stage("mapping", mapping)
        save_stage("preview", preview_tree)
        self.expect_rendered(preview, key="data-transfer-preview")
        write_mode = "truncateInsert" if mode == "TruncateInsert" else "dropCreateInsert"
        self.expect_rendered(
            preview,
            text=f"{table} → {table} ({write_mode})",
            within="data-transfer-preview",
        )
        if mode == "DropCreateInsert":
            self.expect_rendered(preview, key=f"data-transfer-ddl-editor-{table}")
        else:
            self.assertFalse(visible(preview, key=f"data-transfer-ddl-preview-{table}-truncateTable-0"))
        self.expect_rendered(objects, key=f"data-transfer-table-check-{table_index}")
        self.expect_rendered(objects, text=table, within=f"data-transfer-table-row-{table_index}")
        self.assertEqual(rows(target, target_relation, include_marker=True), target_before)

        if review_edited_ddl_only:
            editor_key = f"data-transfer-ddl-editor-{table}"

            def editor_text(tree):
                self.expect_rendered(tree, key=editor_key)
                nodes = [node for node in tree["elements"]
                         if node.get("key") == editor_key and not node.get("exiting")
                         and node.get("opacity", 0) > 0]
                self.assertEqual(len(nodes), 1)
                value = nodes[0].get("text")
                self.assertIsInstance(value, str)
                self.assertTrue(value.strip(), "reviewed CREATE draft must contain real SQL")
                return value

            def unchanged():
                self.assertEqual(rows(source, source_relation, include_marker=False), source_before)
                self.assertEqual(rows(target, target_relation, include_marker=True), target_before)
                self.assertEqual(columns(source, source_relation), ["id", "label"])
                self.assertEqual(columns(target, target_relation), ["id", "label", "target_marker"])
                self.assertFalse(list(self.root.rglob("migration-runs.json")))

            def review_confirmation(tree):
                self.expect_rendered(tree, key="data-transfer-execute-confirm-dialog")
                self.expect_rendered(tree, key="data-transfer-execute-confirm-cancel")
                self.expect_rendered(tree, key="data-transfer-execute-confirm-proceed")
                self.expect_rendered(tree, key=f"data-transfer-execute-confirm-table-{table}")
                self.assertFalse(visible(tree, key=editor_key), "reviewed DDL must not be editable while confirming")
                self.assertFalse(visible(tree, key="data-transfer-result"))

            before = editor_text(preview)
            unchanged()
            draft_actions = [
                *actions, tap(20.0, editor_key),
                {"t": 20.4, "type": "key", "name": "Home"},
                {"t": 20.8, "type": "key", "name": "Enter"},
            ]
            draft = self.replay(
                draft_actions, until=22.0, timeout=120, checkpoints=(19.4, 22.0),
                desktop=desktop, window=window, theme=THEME, size="1000x720",
            )
            self.assertEqual(editor_text(json.loads((self.root / "tree.0.json").read_bytes())), before)
            edited = editor_text(draft)
            self.assertEqual(len(edited), len(before) + 1)
            self.assertTrue(any(
                ch == "\n" and (index == 0 or before[index - 1:index] == "\n")
                and edited[:index] + edited[index + 1:] == before
                for index, ch in enumerate(edited)
            ), "physical Home/Enter must insert exactly one newline at a line start, preserving every SQL byte")
            self.assertFalse(visible(draft, key="data-transfer-execute-confirm-dialog"))
            self.assertFalse(visible(draft, key="data-transfer-result"))
            save_stage("ddl-draft", draft)
            unchanged()

            review_actions = [*draft_actions, tap(22.8, "data-transfer-execute")]
            confirmed_review = self.replay(
                review_actions, until=26.5, timeout=120, checkpoints=(22.0, 26.5),
                desktop=desktop, window=window, theme=THEME, size="1000x720",
            )
            self.assertEqual(editor_text(json.loads((self.root / "tree.0.json").read_bytes())), edited)
            review_confirmation(confirmed_review)
            save_stage("ddl-reviewed", confirmed_review)
            unchanged()

            cancelled = self.replay(
                [*review_actions, tap(27.0, "data-transfer-execute-confirm-cancel")],
                until=29.5, timeout=120, checkpoints=(22.0, 26.5, 29.5),
                desktop=desktop, window=window, theme=THEME, size="1000x720",
            )
            self.assertEqual(editor_text(json.loads((self.root / "tree.0.json").read_bytes())), edited)
            review_confirmation(json.loads((self.root / "tree.1.json").read_bytes()))
            self.assertEqual(editor_text(cancelled), edited)
            self.expect_rendered(cancelled, key="data-transfer-execute")
            self.assertTrue(any(node.get("key") == "data-transfer-execute" and node.get("focused")
                                and not node.get("exiting") for node in cancelled["elements"]))
            self.assertFalse(visible(cancelled, key="data-transfer-execute-confirm-dialog"))
            self.assertFalse(visible(cancelled, key="data-transfer-result"))
            save_stage("ddl-cancelled", cancelled)
            unchanged()
            return

        result = self.replay(
            [*actions, tap(20.0, "data-transfer-execute"),
             tap(22.8, "data-transfer-execute-confirm-proceed")],
            until=29.0, timeout=90, checkpoints=(21.5,), desktop=desktop,
            window=window, theme=THEME, size="1000x720",
        )
        confirmation = json.loads((self.root / "tree.0.json").read_bytes())
        save_stage("confirmation", confirmation)
        save_stage("result", result)
        self.expect_rendered(confirmation, key="data-transfer-execute-confirm-dialog")
        self.expect_rendered(confirmation, key="data-transfer-execute-confirm-cancel")
        self.expect_rendered(confirmation, key="data-transfer-execute-confirm-proceed")
        self.expect_rendered(result, key="data-transfer-result")
        self.expect_rendered(
            result, key="data-transfer-job-rows", text="Confirmed rows: 2",
        )
        self.expect_rendered(result, key="data-transfer-job-verdict-status", text="Completed")
        self.expect_rendered(
            result, text="Committed with evidence", within="data-transfer-job-boundaries",
        )
        self.assertEqual(rows(source, source_relation, include_marker=False), source_before)
        if mode == "TruncateInsert":
            self.assertEqual(rows(target, target_relation, include_marker=True), [
                "1|source-one|target-default", "2|source-two|target-default",
            ])
            self.assertEqual(columns(target, target_relation), ["id", "label", "target_marker"])
        else:
            self.assertEqual(rows(target, target_relation, include_marker=False), source_before)
            self.assertEqual(columns(target, target_relation), ["id", "label"])

    def run_detached_postgresql_cancel_during_write(self, config):
        """Cancel the live detached Data Transfer from its running state."""
        source = DisposableSql("postgresql", config)
        target = DisposableSql("postgresql", config, alternate=True)
        table = "rune_cancel_" + uuid.uuid4().hex[:12]
        function = table + "_pause"
        relation = f"public.{table}"
        source.query(
            f"CREATE TABLE {relation} (id INTEGER PRIMARY KEY, qty INTEGER NOT NULL); "
            f"INSERT INTO {relation} VALUES (1, 2), (2, 4);"
        )
        self.addCleanup(source.query, f"DROP TABLE IF EXISTS {relation};")
        target.query(f"CREATE TABLE {relation} (id INTEGER PRIMARY KEY, qty INTEGER NOT NULL);")
        self.addCleanup(target.query, f"DROP TABLE IF EXISTS {relation};")
        target.query(f"""
            CREATE FUNCTION public.{function}() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF NEW.id = 1 THEN
                    PERFORM pg_sleep(8);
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
            json.dumps({"ui": {"language": "zh-CN", "themeMode": THEME}}), encoding="utf-8",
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
        fixture_rows = [
            index for index in row_indices
            if visible(objects, text="rune_e2e_fixture", within=f"data-transfer-table-row-{index}")
        ]
        self.assertEqual(len(table_rows), 1)
        self.assertEqual(len(fixture_rows), 1)
        self.assertNotEqual(table_rows[0], fixture_rows[0])
        table_index = table_rows[0]

        review_actions = [
            *prefix,
            tap(12.3, "data-transfer-deselect-all"),
            tap(13.0, f"data-transfer-table-check-{table_index}"),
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
        self.assertFalse(visible(preview, text="rune_e2e_fixture", within="data-transfer-preview"))

        actions = [
            *review_actions,
            tap(20.0, "data-transfer-execute"),
            {"t": 27.0, "type": "tap", "key": "data-transfer-cancel", "wait_s": 20.0},
        ]
        active_query = (
            "SELECT count(*) FROM pg_stat_activity "
            "WHERE datname='datazen_e2e_alt' AND wait_event_type='Timeout' "
            f"AND wait_event='PgSleep' AND query LIKE '%{table}%';"
        )
        screenshot = self.artifacts / "postgres-transfer-cancel-native.png" if self.artifacts else None
        started = monotonic()
        with ThreadPoolExecutor(max_workers=1) as pool:
            replay = pool.submit(
                self.replay,
                actions,
                until=140.0,
                timeout=90,
                desktop=desktop,
                window="data-transfer-singleton",
                theme=THEME,
                size="1000x720",
                snap=screenshot,
                checkpoints=(25.5, 120.0, 139.0),
            )
            deadline = started + 26.5
            trigger_active_at = None
            while monotonic() < deadline and not replay.done():
                if source.query(active_query) != "0":
                    trigger_active_at = monotonic()
                    break
                sleep(.1)
            if replay.done():
                tree = replay.result()
            else:
                self.assertIsNotNone(
                    trigger_active_at,
                    "Target trigger never entered its wait state before the scheduled cancel",
                )
                self.assertLess(trigger_active_at - started, 26.5)
                tree = replay.result(timeout=90)
        running, settling, result = [
            json.loads((self.root / f"tree.{index}.json").read_bytes())
            for index in range(3)
        ]
        if self.artifacts:
            for index, name in enumerate(("running", "settling", "result")):
                (self.artifacts / f"cancel-{name}.tree.json").write_bytes(
                    (self.root / f"tree.{index}.json").read_bytes(),
                )
        self.expect_rendered(running, key="data-transfer-result")
        self.expect_rendered(running, text="正在执行传输…", within="data-transfer-result")
        self.expect_rendered(running, key="data-transfer-cancel")
        self.expect_rendered(settling, key="data-transfer-result")
        self.expect_rendered(
            settling, key="data-transfer-job-verdict-status", text="未应用",
        )
        self.expect_rendered(
            settling,
            key="data-transfer-job-cancel",
            text="已记录取消请求，但没有已确认的提交边界。",
        )
        self.expect_rendered(
            settling,
            key="data-transfer-job-boundaries-empty",
            text="未记录任何写入边界，因此无法报告任何内容已提交。",
        )
        self.expect_rendered(
            settling, key="data-transfer-job-recovery-verdict", text="恢复判定: 未执行",
        )
        self.expect_rendered(
            settling, key="data-transfer-job-recovery-reason", text="noCommittedWrites",
        )
        self.expect_rendered(
            settling, key="data-transfer-job-error-text", text="handlerStageTerminated",
        )
        self.expect_rendered(result, key="data-transfer-result")
        self.expect_rendered(
            result, key="data-transfer-job-verdict-status", text="未应用",
        )
        self.expect_rendered(
            result,
            key="data-transfer-job-cancel",
            text="已记录取消请求，但没有已确认的提交边界。",
        )
        self.expect_rendered(
            result,
            key="data-transfer-job-boundaries-empty",
            text="未记录任何写入边界，因此无法报告任何内容已提交。",
        )
        self.expect_rendered(
            result, key="data-transfer-job-recovery-verdict", text="恢复判定: 未执行",
        )
        self.expect_rendered(
            result, key="data-transfer-job-recovery-reason", text="noCommittedWrites",
        )
        self.expect_rendered(
            result, key="data-transfer-job-error-text", text="handlerStageTerminated",
        )
        result_rect = next(
            node["rect"] for node in result["elements"]
            if node.get("key") == "data-transfer-job-verdict"
        )
        self.assertEqual(result_rect, [188.0, 121.0, 624.0, 296.0])
        self.assertFalse(visible(result, key="data-transfer-cancel"))
        self.assertEqual(
            target.query(f"SELECT id || '|' || qty FROM {relation} ORDER BY id;").splitlines(),
            [],
        )
        self.assertEqual(source.query(f"SELECT id || '|' || qty FROM {relation} ORDER BY id;")
                         .splitlines(), ["1|2", "2|4"])
        self.assertEqual(target.query(f"SELECT count(*) FROM {relation};"), "0")
        self.assertEqual(
            target.query("SELECT marker FROM public.rune_e2e_fixture;"),
            "datazen-rune-disposable",
        )

    def sql_transfer_fixture(self, configs, scale, *, engine="InnoDB", navigator=False):
        pg = DisposableSql("postgresql", configs["postgresql"])
        mysql = DisposableSql("mysql", configs["mysql"])
        tag = uuid.uuid4().hex[:10]
        schema = f"rune_xfer_{tag}"
        table = f"rune_xfer_{tag}"
        src = f"{schema}.{table}"
        decoy = f"public.{table}"
        pg.query(f"CREATE SCHEMA {schema};")
        self.addCleanup(pg.query, f"DROP SCHEMA {schema};")
        for relation in (src, decoy):
            pg.query(f"CREATE TABLE {relation}(id INT PRIMARY KEY, amount NUMERIC(30,6), note VARCHAR(8));")
            self.addCleanup(pg.query, f"DROP TABLE {relation};")
        pg.query(f"""INSERT INTO {src} VALUES
            (1,9007199254740993.010001,NULL),(2,9007199254740993.010002,'');
            INSERT INTO {decoy} VALUES (77,77,'decoy');""")
        mysql.query(f"""CREATE TABLE {table}(id INT PRIMARY KEY, amount DECIMAL(30,{scale}),
            note VARCHAR(80), sticky VARCHAR(20) DEFAULT 'from-default')
            ENGINE={engine} DEFAULT CHARSET=utf8mb4;
            INSERT INTO {table} VALUES (8,8,'keep','sentinel');""")
        self.addCleanup(mysql.query, f"DROP TABLE {table};")

        self.write_transfer_profiles(pg, mysql, source_options=None if navigator else {"schema": schema})

        pg_rows = f"""
            SELECT id::text || '|' || amount::text || '|' ||
              CASE WHEN note IS NULL THEN '<NULL>' WHEN note='' THEN '<EMPTY>' ELSE note END
            FROM {src} ORDER BY id;"""
        target_rows = f"""
            SELECT CONCAT(id,'|',CAST(amount AS CHAR),'|',
              CASE WHEN note IS NULL THEN '<NULL>' WHEN note='' THEN '<EMPTY>' ELSE note END,
              '|',sticky) FROM {table} ORDER BY id;"""
        steps = [
            *open_tool_steps(.5, 1.0, "data-transfer"),
            tap(1.5, "native-transfer-source-profile-xfer-src"),
            tap(2.0, "native-transfer-target-profile-xfer-dst"),
            tap(4.2, f"native-transfer-target-pick-table-{table}"),
            tap(6.0, "native-transfer-map"),
            tap(6.6, "native-transfer-source-column"),
            tap(7.0, "native-transfer-target-column"),
            tap(7.5, "native-transfer-map"),
            tap(8.1, "native-transfer-source-column"),
            tap(8.5, "native-transfer-target-column"),
            tap(9.0, "native-transfer-map"),
            tap(9.7, "native-transfer-review"),
        ]
        if navigator:
            (self.root / "settings.json").write_text(
                json.dumps({"ui": {"language": "en", "themeMode": THEME}}), encoding="utf-8",
            )
            prefix = [
                tap(.8, "conn-open-xfer-src"),
                {"t": 6.2, "type": "secondary-click", "key": f"tree-schema-{pg.database}-{schema}"},
            ]
            menu = self.replay(prefix, until=7.5)
            action = next((node for node in menu["elements"] if node.get("text") == "Data Transfer"
                           and "navigator-batch-export-menu-menu/" in node["path"]), None)
            self.assertIsNotNone(action, "The PostgreSQL Schema menu has no Data Transfer entry")
            key = re.search(r"/(navigator-batch-export-menu-item\d+)/", action["path"]).group(1)
            opened = [*prefix, tap(8.0, key)]
            endpoints = self.replay(opened, until=9.5)
            if visible(endpoints, key="data-transfer-limitations-close"):
                opened.append(tap(9.55, "data-transfer-limitations-close"))
            target_step = next(index for index, event in enumerate(steps)
                               if event.get("key") == "native-transfer-target-profile-xfer-dst")
            steps = [*opened, *({**event, "t": event["t"] + 8} for event in steps[target_step:])]
        expected = ["1|9007199254740993.010001|<NULL>", "2|9007199254740993.010002|<EMPTY>"]
        self.assertEqual(pg.query(pg_rows).splitlines(), expected)
        return pg, mysql, schema, table, decoy, pg_rows, target_rows, steps, expected

    def run_sql_transfer_exact(self, configs, *, navigator=False):
        pg, mysql, schema, table, decoy, source, target, steps, expected = self.sql_transfer_fixture(
            configs, 6, navigator=navigator,
        )
        offset = 8 if navigator else 0
        confirmation = self.replay(steps, until=12.4 + offset)
        self.expect_rendered(confirmation, key="native-transfer-confirm",
                             text=f"From PostgreSQL fixture / datazen_e2e / {schema} / {table} to MySQL fixture / datazen_e2e / {table}")
        self.expect_rendered(confirmation, key="native-transfer-confirm-pair-1", text="amount → amount")
        self.expect_rendered(confirmation, key="native-transfer-confirm-pair-2", text="note → note")
        self.assertEqual(mysql.query(target), "8|8.000000|keep|sentinel")

        cancelled = self.replay([*steps, tap(12.5 + offset, "native-transfer-no")], until=13.8 + offset)
        self.assertFalse(visible(cancelled, key="native-transfer-confirm"))
        self.assertEqual(mysql.query(target), "8|8.000000|keep|sentinel")

        result = self.replay([*steps, tap(12.5 + offset, "native-transfer-yes")], until=17.0 + offset)
        self.expect_rendered(result, key="native-transfer-success", text="Inserted 2 rows.")
        self.assertEqual(mysql.query(target).splitlines(),
                         [*(f"{row}|from-default" for row in expected), "8|8.000000|keep|sentinel"])
        self.assertEqual(pg.query(source).splitlines(), expected)
        self.assertEqual(pg.query(f"SELECT id||'|'||note FROM {decoy};"), "77|decoy")

    def run_sql_transfer_rejects_stale_collation(self, configs):
        """Native drift regression: a changed MySQL collation invalidates the painted review."""
        pg, mysql, _, table, decoy, source, target, steps, expected = self.sql_transfer_fixture(configs, 6)
        before, after = "utf8mb4_0900_ai_ci", "utf8mb4_0900_as_cs"

        def set_note_collation(collation):
            mysql.query(
                f"ALTER TABLE {table} MODIFY note VARCHAR(80) CHARACTER SET utf8mb4 "
                f"COLLATE {collation} NULL DEFAULT NULL;"
            )

        set_note_collation(before)
        column_oracle = f"""
            SELECT CONCAT(COLUMN_NAME,'|',COLUMN_TYPE,'|',IS_NULLABLE,'|',
                          COALESCE(COLUMN_DEFAULT,'<NULL>'),'|',
                          COALESCE(CHARACTER_SET_NAME,'-'),'|',COALESCE(COLLATION_NAME,'-'))
            FROM information_schema.columns
            WHERE TABLE_SCHEMA=DATABASE() AND TABLE_NAME='{table}'
            ORDER BY ORDINAL_POSITION;
        """
        # Compare the actual stored column, not an expression with explicit
        # COLLATE that could mask the fixture's real sorting/equality semantics.
        equalities = f"""
            SELECT CONCAT(note='KEEP','|',note=_utf8mb4 X'6BC3A96570')
            FROM {table} WHERE id=8;
        """
        columns = mysql.query(column_oracle).splitlines()
        note = f"note|varchar(80)|YES|<NULL>|utf8mb4|{before}"
        self.assertIn(note, columns)
        self.assertEqual(mysql.query(equalities), "1|1")
        self.assertEqual(mysql.query(target), "8|8.000000|keep|sentinel")

        trace = self.root / "transfer-collation-review.jsonl"
        with ThreadPoolExecutor(max_workers=1) as pool:
            replay = pool.submit(self.replay, [*steps, tap(40, "native-transfer-yes")],
                                 until=45, timeout=110, trace=trace)
            self.assertTrue(wait_for_transfer_review(trace, replay),
                            "Native confirmation never painted before the intervening DDL window")
            self.assertEqual(mysql.query(target), "8|8.000000|keep|sentinel")
            self.assertFalse(replay.done(), "Native process exited before the independent DDL")
            set_note_collation(after)
            self.assertEqual(mysql.query(column_oracle).splitlines(), [
                note.removesuffix(before) + after if row == note else row for row in columns
            ])
            self.assertEqual(mysql.query(equalities), "0|0")
            result = replay.result()

        self.expect_rendered(result, key="native-transfer-error",
                             text="A table structure changed. Review the transfer again.")
        self.assertFalse(visible(result, key="native-transfer-success"))
        self.assertFalse(visible(result, key="native-transfer-yes"))
        self.assertEqual(mysql.query(target), "8|8.000000|keep|sentinel")
        self.assertEqual(mysql.query(equalities), "0|0")
        self.assertEqual(pg.query(source).splitlines(), expected)
        self.assertEqual(pg.query(f"SELECT id||'|'||note FROM {decoy};"), "77|decoy")

    def run_sql_transfer_rejects_narrow(self, configs):
        pg, mysql, _, table, _, source, target, steps, expected = self.sql_transfer_fixture(configs, 4)
        result = self.replay(steps, until=12.5)
        self.expect_rendered(
            result, key="native-transfer-error",
            text=f"cannot map source column '{table}.amount' to '{table}.amount': "
                 "target type 'decimal(30,4)' is narrower than source numeric type 'numeric(30,6)'",
        )
        self.assertFalse(visible(result, key="native-transfer-yes"))
        self.assertFalse(visible(result, key="native-transfer-success"))
        self.assertEqual(mysql.query(target), "8|8.0000|keep|sentinel")
        self.assertEqual(pg.query(source).splitlines(), expected)


    def run_sql_transfer_rejects_nontransactional(self, configs):
        pg, mysql, _, _, _, source, target, steps, expected = self.sql_transfer_fixture(
            configs, 6, engine="MyISAM",
        )
        result = self.replay(steps, until=12.5)
        self.expect_rendered(result, key="native-transfer-error",
                             text="The selected MySQL table is not proven transactional.")
        self.assertFalse(visible(result, key="native-transfer-yes"))
        self.assertEqual(mysql.query(target), "8|8.000000|keep|sentinel")
        self.assertEqual(pg.query(source).splitlines(), expected)

    def reverse_fixture(self, configs, scale, *, identity=False):
        mysql = DisposableSql("mysql", configs["mysql"])
        pg = DisposableSql("postgresql", configs["postgresql"])
        table = f"rune_rev_{uuid.uuid4().hex[:10]}"
        schema = table
        dst, decoy = f"{schema}.{table}", f"public.{table}"
        mysql.query(f"""CREATE TABLE {table}
            (id INT PRIMARY KEY, amount DECIMAL(30,6), note VARCHAR(80))
            ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;
            INSERT INTO {table} VALUES (1,9007199254740993.010001,NULL),
            (2,9007199254740993.010002,''),(3,42.125000,'雪');""")
        self.addCleanup(mysql.query, f"DROP TABLE {table};")
        pg.query(f"CREATE SCHEMA {schema};")
        self.addCleanup(pg.query, f"DROP SCHEMA {schema};")
        for relation in (dst, decoy):
            id_definition = (
                "INT GENERATED BY DEFAULT AS IDENTITY (START WITH 1 CACHE 1)"
                if identity and relation == dst else "INT"
            )
            pg.query(f"""CREATE TABLE {relation}
                (id {id_definition} PRIMARY KEY, amount NUMERIC(30,{scale}), note TEXT,
                 sticky TEXT NOT NULL DEFAULT 'default-before');
                INSERT INTO {relation} VALUES (8,8,'keep','sentinel');""")
            self.addCleanup(pg.query, f"DROP TABLE {relation};")
        self.write_transfer_profiles(mysql, pg, target_options={"schema": schema})
        steps = [
            *open_tool_steps(.5, 1.0, "data-transfer"),
            tap(1.5, "native-transfer-source-profile-xfer-src"),
            tap(2.0, "native-transfer-target-profile-xfer-dst"),
            tap(4.2, f"native-transfer-source-pick-table-{table}"),
            tap(6.0, "native-transfer-map"),
            tap(6.6, "native-transfer-source-column"), tap(7.0, "native-transfer-target-column"),
            tap(7.5, "native-transfer-map"),
            tap(8.1, "native-transfer-source-column"), tap(8.5, "native-transfer-target-column"),
            tap(9.0, "native-transfer-map"), tap(9.7, "native-transfer-review"),
        ]
        mysql_rows = f"""
            SELECT CONCAT(id,'|',CAST(amount AS CHAR),'|',
              CASE WHEN note IS NULL THEN '<NULL>' WHEN note='' THEN '<EMPTY>' ELSE note END)
            FROM {table} ORDER BY id;"""
        def pg_rows(relation):
            return f"""SELECT id||'|'||amount::text||'|'||
              CASE WHEN note IS NULL THEN '<NULL>' WHEN note='' THEN '<EMPTY>' ELSE note END
              ||'|'||sticky FROM {relation} ORDER BY id;"""
        values = ["1|9007199254740993.010001|<NULL>", "2|9007199254740993.010002|<EMPTY>",
                  "3|42.125000|雪"]
        self.assertEqual(mysql.query(mysql_rows).splitlines(), values)
        return (mysql, pg, schema, table, steps, mysql_rows, pg_rows(dst), pg_rows(decoy), values)

    def run_reverse_exact(self, configs):
        mysql, pg, schema, table, steps, source, target, decoy, values = self.reverse_fixture(configs, 6)
        review = self.replay(steps, until=12.4)
        self.expect_rendered(review, key="native-transfer-confirm",
                             text=f"From MySQL fixture / datazen_e2e / {table} "
                                  f"to PostgreSQL fixture / datazen_e2e / {schema} / {table}")
        self.assertEqual(pg.query(target), "8|8.000000|keep|sentinel")
        result = self.replay([*steps, tap(12.5, "native-transfer-yes")], until=17.0)
        self.expect_rendered(result, key="native-transfer-success", text="Inserted 3 rows.")
        self.assertEqual(pg.query(target).splitlines(),
                         [*(f"{row}|default-before" for row in values), "8|8.000000|keep|sentinel"])
        self.assertEqual(pg.query(decoy), "8|8.000000|keep|sentinel")
        self.assertEqual(mysql.query(source).splitlines(), values)

    def run_reverse_identity_advances(self, configs):
        """Migrate the R3 data-only explicit identity import and generated-ID follow-up."""
        mysql, pg, schema, table, steps, source, target, decoy, values = self.reverse_fixture(
            configs, 6, identity=True,
        )
        relation = f"{schema}.{table}"
        mysql.query(f"UPDATE {table} SET id=101 WHERE id=3;")
        source_rows = [*values[:2], "101|" + values[2].split("|", 1)[1]]
        self.assertEqual(mysql.query(source).splitlines(), source_rows)
        # Advance this real sequence once before transfer, then remove the
        # control row. Without reseeding, the next generated value would be
        # 2, which the native import is explicitly about to occupy.
        self.assertEqual(pg.query(
            f"INSERT INTO {relation}(amount,note) VALUES (1,'control') RETURNING id;"
        ), "1")
        pg.query(f"DELETE FROM {relation} WHERE id=1;")
        self.assertEqual(pg.query(target), "8|8.000000|keep|sentinel")

        result = self.replay([*steps, tap(12.5, "native-transfer-yes")], until=17.0)
        self.expect_rendered(result, key="native-transfer-success", text="Inserted 3 rows.")
        rows_after_transfer = [
            *(f"{row}|default-before" for row in source_rows[:2]),
            "8|8.000000|keep|sentinel",
            f"{source_rows[2]}|default-before",
        ]
        self.assertEqual(pg.query(target).splitlines(), rows_after_transfer)

        # Independent ordinary INSERT omits id; prove the target itself
        # generates usable next IDs above both existing and imported rows.
        self.assertEqual(pg.query(
            f"INSERT INTO {relation}(amount,note) VALUES (19.5,'new-first') RETURNING id;"
        ), "102")
        self.assertEqual(pg.query(
            f"INSERT INTO {relation}(amount,note) VALUES (20.5,'new-second') RETURNING id;"
        ), "103")
        self.assertEqual(pg.query(target).splitlines(), [
            *rows_after_transfer, "102|19.500000|new-first|default-before",
            "103|20.500000|new-second|default-before",
        ])
        self.assertEqual(pg.query(decoy), "8|8.000000|keep|sentinel")
        self.assertEqual(mysql.query(source).splitlines(), source_rows)

    def run_reverse_rejects_scale_loss(self, configs):
        mysql, pg, _, _, steps, source, target, decoy, values = self.reverse_fixture(configs, 4)
        result = self.replay(steps, until=12.5)
        self.expect_rendered(result, key="native-transfer-error",
                             text="Cannot prove a lossless conversion from amount (decimal(30,6)) to amount (numeric(30,4)).")
        self.assertFalse(visible(result, key="native-transfer-yes"))
        self.assertEqual(pg.query(target), "8|8.0000|keep|sentinel")
        self.assertEqual(pg.query(decoy), "8|8.0000|keep|sentinel")
        self.assertEqual(mysql.query(source).splitlines(), values)

    def run_reverse_duplicate_conflict(self, configs):
        mysql, pg, schema, table, steps, source, target, decoy, values = self.reverse_fixture(configs, 6)
        pg.query(f"INSERT INTO {schema}.{table} VALUES (3,3,'clash','existing');")
        rows_before = ["3|3.000000|clash|existing", "8|8.000000|keep|sentinel"]
        self.assertEqual(pg.query(target).splitlines(), rows_before)
        result = self.replay([*steps, tap(12.5, "native-transfer-yes")], until=17.0)
        self.expect_rendered(result, key="native-transfer-error",
                             text="The transfer did not commit. Check the mappings and table constraints.")
        self.assertFalse(visible(result, key="native-transfer-success"))
        self.assertEqual(pg.query(target).splitlines(), rows_before)
        self.assertEqual(pg.query(decoy), "8|8.000000|keep|sentinel")
        self.assertEqual(mysql.query(source).splitlines(), values)


    def run_reverse_deferred_commit_conflict(self, configs):
        mysql, pg, schema, table, steps, source, target, decoy, values = self.reverse_fixture(configs, 6)
        relation = f"{schema}.{table}"
        pg.query(f"""ALTER TABLE {relation} ADD UNIQUE (amount) DEFERRABLE INITIALLY DEFERRED;
            UPDATE {relation} SET amount=42.125000 WHERE id=8;""")
        sentinel = "8|42.125000|keep|sentinel"

        # Distinct IDs and a deferred UNIQUE violation: prove INSERT succeeded
        # inside the transaction, then inspect the SQLSTATE from COMMIT itself.
        proof = pg.query(rf"""
            BEGIN;
            INSERT INTO {relation}(id, amount, note) VALUES(91,42.125000,'proof');
            SELECT 'visible-in-transaction' FROM {relation} WHERE id=91;
            \set ON_ERROR_STOP off
            COMMIT;
            \echo :SQLSTATE
        """)
        self.assertEqual(proof.splitlines(), ["visible-in-transaction", "23505"])
        self.assertEqual(pg.query(target), sentinel)

        result = self.replay([*steps, tap(12.5, "native-transfer-yes")], until=17.0)
        self.expect_rendered(result, key="native-transfer-error",
                             text="The commit outcome is unknown. Check the target before retrying.")
        self.assertFalse(visible(result, key="native-transfer-success"))
        self.assertEqual(pg.query(target), sentinel)
        self.assertEqual(pg.query(decoy), "8|8.000000|keep|sentinel")
        self.assertEqual(mysql.query(source).splitlines(), values)


def with_sql_transfer_journeys(suite, configs):
    if "postgresql" in configs:
        suite.test_detached_postgresql_truncate_insert_replaces_target_rows = (
            lambda self: self.run_detached_postgresql_write_mode(
                configs["postgresql"], "TruncateInsert", 1,
            )
        )
        suite.test_detached_postgresql_drop_create_insert_replaces_target_structure_and_rows = (
            lambda self: self.run_detached_postgresql_write_mode(
                configs["postgresql"], "DropCreateInsert", 2,
            )
        )
        suite.test_detached_postgresql_edited_ddl_is_rereviewed_and_cancelled_without_write = (
            lambda self: self.run_detached_postgresql_write_mode(
                configs["postgresql"], "DropCreateInsert", 2, review_edited_ddl_only=True,
            )
        )
        suite.test_detached_postgresql_transfer_cancels_during_target_write = (
            lambda self: self.run_detached_postgresql_cancel_during_write(configs["postgresql"])
        )
    if {"mysql", "postgresql"} <= configs.keys():
        suite.test_postgresql_to_mysql_preserves_exact_reviewed_values = lambda self: self.run_sql_transfer_exact(configs)
        suite.test_postgresql_navigator_transfer_preserves_exact_reviewed_values = lambda self: self.run_sql_transfer_exact(configs, navigator=True)
        suite.test_postgresql_to_mysql_review_refuses_collation_drift = lambda self: self.run_sql_transfer_rejects_stale_collation(configs)
        suite.test_postgresql_to_mysql_review_refuses_narrow_decimal = lambda self: self.run_sql_transfer_rejects_narrow(configs)
        suite.test_postgresql_to_mysql_review_refuses_nontransactional_table = lambda self: self.run_sql_transfer_rejects_nontransactional(configs)
        suite.test_mysql_to_postgresql_preserves_values_and_namespace = lambda self: self.run_reverse_exact(configs)
        suite.test_mysql_to_postgresql_advances_identity_after_explicit_ids = lambda self: self.run_reverse_identity_advances(configs)
        suite.test_mysql_to_postgresql_review_refuses_scale_loss = lambda self: self.run_reverse_rejects_scale_loss(configs)
        suite.test_mysql_to_postgresql_duplicate_conflict_keeps_target_unchanged = lambda self: self.run_reverse_duplicate_conflict(configs)
        suite.test_mysql_to_postgresql_deferred_conflict_fails_at_commit = lambda self: self.run_reverse_deferred_commit_conflict(configs)
