"""Visible detached Schema Diff with explicitly selected PostgreSQL namespaces."""
import json
import uuid

from scenarios import desktop_backdrop, open_tool_steps, tap
from tcp_sql import DisposableSql


def verify_explicit_schema_plan_and_deploy(journey, config, theme):
    """A scoped real DDL review must never read/write the profile defaults."""
    source = DisposableSql("postgresql", config)
    target = DisposableSql("postgresql", config, alternate=True)
    for db in (source, target):
        journey.assertEqual(
            db.query("SELECT inet_server_addr(),current_database(),marker FROM public.rune_e2e_fixture"),
            f"127.0.0.1|{db.database}|datazen-rune-disposable",
        )
    tag = uuid.uuid4().hex[:12]
    table = f"entries_{tag}"
    source_schema = f"aaa_schema_source_{tag}"
    target_schema = f"aaa_schema_target_{tag}"
    hidden_schema = f"zzz_schema_decoy_{tag}"

    def create(db, schema, ddl, rows):
        relation = f"{schema}.{table}"
        db.query(f"CREATE TABLE {relation} ({ddl})")
        journey.addCleanup(db.query, f"DROP TABLE IF EXISTS {relation}")
        db.query(f"INSERT INTO {relation} VALUES {rows}")

    for db, schema in ((source, source_schema), (target, target_schema),
                       (source, hidden_schema), (target, hidden_schema)):
        db.query(f"CREATE SCHEMA {schema}")
        journey.addCleanup(db.query, f"DROP SCHEMA IF EXISTS {schema}")
    create(source, source_schema, "id BIGINT PRIMARY KEY, wanted TEXT",
           "(9007199254740993,'true source witness')")
    create(target, target_schema, "id BIGINT PRIMARY KEY",
           "(9007199254740993),(9007199254740995)")
    for db in (source, target):
        create(db, "public", "id BIGINT PRIMARY KEY, decoy_public TEXT",
               "(9007199254741001,'profile-default decoy')")
        create(db, hidden_schema, "id BIGINT PRIMARY KEY, decoy_hidden TEXT",
               "(9007199254741003,'foreign-schema decoy')")

    def profile(id_, name, default, *, read_only):
        return {
            "id": id_, "name": name, "databaseType": "postgresql",
            "host": "127.0.0.1", "port": default.port,
            "database": default.database, "schema": "public",
            "username": default.user, "password": default.password,
            "sslMode": "disable", "readOnly": read_only,
            "connectionTimeout": 8, "maxPoolSize": 4,
        }

    # Both profile defaults are deliberately the opposite database and public
    # schema; in the wizard select the actual database and schema on each side.
    journey.write_tcp_profiles([
        profile("schema-source", "A Schema source", target, read_only=True),
        profile("schema-target", "B Schema target", source, read_only=False),
    ])
    (journey.root / "settings.json").write_text(
        json.dumps({"ui": {"language": "en", "themeMode": theme}, "safeMode": False}),
        encoding="utf-8",
    )

    # Independent catalog order gives the concrete options in these fresh
    # databases. Every selected caption and exact reviewed DDL is asserted
    # before any execution is attempted.
    def database_option(db, desired):
        values = db.query(
            "SELECT datname FROM pg_database WHERE NOT datistemplate AND datallowconn "
            "AND has_database_privilege(current_user, datname, 'CONNECT') ORDER BY datname"
        ).splitlines()
        return f"option{values.index(desired)}"

    def schema_option(db, desired):
        values = db.query(
            "SELECT nspname::text FROM pg_namespace "
            "WHERE nspname NOT IN ('pg_catalog','information_schema') "
            "AND nspname NOT LIKE 'pg_toast%' AND nspname NOT LIKE 'pg_temp_%' "
            "AND has_schema_privilege(oid,'USAGE') ORDER BY nspname"
        ).splitlines()
        return f"option{values.index(desired)}"

    actions = [
        *open_tool_steps(.5, 1.2, "schema-diff"),
        tap(2.4, "schema-diff-source-connection-field-trigger"), tap(2.7, "option0"),
        tap(6.0, "schema-diff-source-database-field-trigger"),
        tap(6.5, database_option(target, source.database)),
        tap(10.0, "schema-diff-source-schema-field-trigger"),
        tap(10.5, schema_option(source, source_schema)),
        tap(14.0, "schema-diff-target-connection-field-trigger"), tap(14.5, "option1"),
        tap(18.0, "schema-diff-target-database-field-trigger"),
        tap(18.5, database_option(source, target.database)),
        tap(22.0, "schema-diff-target-schema-field-trigger"),
        tap(22.5, schema_option(target, target_schema)),
        tap(27.0, "schema-diff-next"),
        tap(29.0, "schema-diff-objects-select-all"),
        tap(30.5, "native-schema-compare"),
        tap(35.0, "schema-diff-next"),
        tap(39.0, "schema-diff-next"),
    ]
    window = {
        "desktop": desktop_backdrop(journey.root), "window": "schema-diff-singleton",
        "size": "900x640", "theme": theme, "fps": 15, "timeout": 360,
    }

    def snapshot(db, schema):
        columns = json.loads(db.query(
            f"SELECT json_agg(column_name ORDER BY ordinal_position) "
            f"FROM information_schema.columns WHERE table_schema='{schema}' AND table_name='{table}'"
        ))
        rows = json.loads(db.query(
            f"SELECT coalesce(jsonb_agg(to_jsonb(t) ORDER BY id),'[]'::jsonb) "
            f"FROM {schema}.{table} t"
        ))
        return {"columns": columns, "rows": rows}

    def all_snapshots():
        return {
            f"{db.database}.{schema}": snapshot(db, schema)
            for db, selected in ((source, source_schema), (target, target_schema))
            for schema in (selected, "public", hidden_schema)
        }

    def record_snapshot(name, value):
        if journey.artifacts:
            (journey.artifacts / f"schema-diff-pg-{name}.json").write_text(
                json.dumps(value, indent=2, ensure_ascii=False), encoding="utf-8",
            )

    before = all_snapshots()
    record_snapshot("before-readback", before)
    ready = journey.replay(
        actions, until=42.0, checkpoints=(26.0, 29.8, 34.5, 38.0),
        snap=journey.artifacts / "schema-diff-pg-reviewed.png" if journey.artifacts else None,
        **window,
    )
    reviewed_readback = all_snapshots()
    record_snapshot("reviewed-readback", reviewed_readback)
    journey.assertEqual(reviewed_readback, before, "compare, prepare and deploy review are read-only")
    journey.assertFalse(list(journey.root.rglob("migration-runs.json")))

    endpoints, objects, comparison, plan = [
        json.loads((journey.root / f"tree.{i}.json").read_bytes()) for i in range(4)
    ]
    for name, tree in (("endpoints", endpoints), ("objects", objects),
                       ("compare", comparison), ("plan", plan)):
        record_snapshot(f"{name}.tree", tree)
    for side, db, schema in (("source", source, source_schema), ("target", target, target_schema)):
        journey.expect_rendered(endpoints, text=db.database,
                                within=f"schema-diff-{side}-database")
        journey.expect_rendered(endpoints, text=schema,
                                within=f"schema-diff-{side}-schema")
    source_name = f"{source_schema}.{table}"
    journey.expect_rendered(objects, key=f"schema-diff-table-row-{source_name}")
    journey.expect_rendered(objects, key=f"schema-diff-table-name-{source_name}", text=source_name)
    journey.expect_rendered(objects, key=f"schema-diff-table-origin-{source_name}", text="BOTH")
    journey.expect_rendered(objects, key="schema-diff-objects-count", text="1 of 1 tables selected")
    journey.expect_rendered(comparison, key="schema-diff-detail-panel")
    journey.expect_rendered(comparison, text="wanted", within="schema-diff-detail-panel")
    journey.assertEqual(journey.plan_statement_sql(plan), [
        f'ALTER TABLE "{target_schema}"."{table}" ADD COLUMN "wanted" text'
    ])
    journey.assertEqual(journey.plan_risk_chips(plan), ["ADDITIVE"])
    journey.expect_rendered(ready, key="schema-diff-deploy-panel")
    buttons = [node for node in ready["elements"]
               if node.get("key") == "schema-diff-execute" and not node.get("exiting")]
    journey.assertEqual(len(buttons), 1)
    journey.assertTrue(buttons[0]["focusable"])

    committed = journey.replay(
        [*actions, tap(44.0, "schema-diff-execute")], until=50.0,
        snap=journey.artifacts / "schema-diff-pg-committed.png" if journey.artifacts else None,
        **window,
    )
    result = "schema-diff-deploy-result"
    journey.expect_rendered(committed, text="Deploy status: committed", within=result)
    journey.expect_rendered(committed, text="1/1 executed", within=result)
    expected = dict(before)
    expected[f"{target.database}.{target_schema}"] = {
        "columns": ["id", "wanted"],
        "rows": [{"id": 9007199254740993, "wanted": None},
                 {"id": 9007199254740995, "wanted": None}],
    }
    deployed_readback = all_snapshots()
    record_snapshot("deployed-readback", deployed_readback)
    journey.assertEqual(deployed_readback, expected, "only the selected target namespace may change")
    history, = journey.root.rglob("migration-runs.json")
    records = json.loads(history.read_bytes())
    journey.assertEqual(len(records), 1)
    journey.assertEqual((records[0]["outcome"], records[0]["selectedCount"],
                         records[0]["committedCount"]), ("success", 1, 1))
