"""Run SQL file confirmation and execution in the real connection workspace."""
import json
import re
import sqlite3
import uuid
from contextlib import closing

from offline import key
from scenarios import tap, visible
from tcp_sql import DisposableSql

DIALOG = "content-view-sql-file-dialog"
CONFIRM = "workspace-sql-file-confirm"
EXECUTE = "sql-file-execute"


def workspace_sql_file(journey, config, theme):
    primary = DisposableSql("postgresql", config)
    has_alternate = json.loads(config.read_bytes()).get("alternateDatabase") == "datazen_e2e_alt"
    pg = DisposableSql("postgresql", config, alternate=True) if theme == "dark" and has_alternate else primary
    primary.write_profile(journey)
    (journey.root / "settings.json").write_text(json.dumps({
        "safeMode": False, "ui": {"language": "en", "themeMode": theme},
    }))
    table = "rune_workspace_sql_" + uuid.uuid4().hex[:12]
    missing = table + "_missing"
    journey.addCleanup(pg.query, f"DROP TABLE IF EXISTS public.{table};")
    good, bad = journey.root / "valid.sql", journey.root / "invalid.sql"
    good.write_text(f"CREATE TABLE public.{table}(value int); INSERT INTO public.{table} VALUES (32);")
    bad.write_text(f"INSERT INTO public.{missing} VALUES (33);")
    size = "960x640" if theme == "light" else "1440x900"
    origin = f"tree-db-{pg.database}" if theme == "light" else f"tree-schema-{pg.database}-public"
    prefix = [
        tap(.5, "conn-open-e2e-tcp-sql"),
        {"t": 3.4, "type": "secondary-click", "key": origin},
    ]
    menu = journey.replay(prefix, until=4.2, size=size, theme=theme)
    # Both database and schema trees now mount the owned navigator menu.
    # Select its actual visible action rather than the old batch-menu-only marker.
    items = {
        match.group(1)
        for node in menu["elements"]
        if not node.get("exiting") and node.get("text") == "Execute SQL File"
        if (match := re.search(
            r"/(navigator-(?:sqlite-database-|sqlite-schema-|batch-export-menu-)item\d+)(?:/|$)",
            node["path"],
        ))
    }
    journey.assertEqual(len(items), 1)
    item = next(iter(items))
    opened = [*prefix, tap(4.6, item)]
    actions = [
        *opened,
        tap(5.5, EXECUTE),
        key(6.7, "Escape"),
        tap(8.3, EXECUTE),
        tap(9.2, "confirm-dialog-ok"),
        {"t": 9.8, "type": "file-dialog-cancel"},
        tap(11.4, EXECUTE),
        *([key(11.9, "Tab"), key(12.1, "Tab"), key(12.3, "Enter")]
          if theme == "dark" else [tap(12.3, "confirm-dialog-ok")]),
        {"t": 12.9, "type": "file-dialog", "path": str(good)},
        tap(16.5, EXECUTE),
        tap(17.4, "confirm-dialog-ok"),
        {"t": 18, "type": "file-dialog", "path": str(bad)},
    ]
    final = journey.replay(actions, until=21, size=size, theme=theme,
                           checkpoints=(5.2, 6.3, 7.6, 10.6, 15.8))
    prepared, confirm, cancelled, no_file, succeeded = [
        json.loads((journey.root / f"tree.{i}.json").read_bytes()) for i in range(5)
    ]
    journey.expect_rendered(prepared, key=DIALOG)
    journey.expect_rendered(prepared,
                             text=f"Rune disposable SQL E2E · Target database: {pg.database}", within=DIALOG)
    journey.expect_rendered(confirm, key=CONFIRM)
    rects = {node.get("key"): node["rect"] for node in confirm["elements"] if not node.get("exiting")}
    x, y, width, height = rects[CONFIRM]
    window_width, window_height = confirm["viewport"]
    journey.assertAlmostEqual(x + width / 2, window_width / 2, delta=2)
    journey.assertAlmostEqual(y + height / 2, window_height / 2, delta=2)
    journey.assertGreaterEqual(x, 12)
    journey.assertGreaterEqual(y, 12)
    cancel_button = rects["confirm-dialog-cancel"]
    confirm_button = rects["confirm-dialog-ok"]
    journey.assertLess(cancel_button[0], confirm_button[0])
    journey.assertAlmostEqual(cancel_button[1], confirm_button[1], delta=1)
    for state in (cancelled, no_file):
        journey.assertFalse(visible(state, key=CONFIRM))
        journey.assertFalse(visible(state, key="sql-file-status"))
        journey.assertTrue(any(node.get("key") == EXECUTE and node.get("focused")
                               for node in state["elements"]))
    journey.expect_rendered(succeeded, text="SQL file executed successfully", within="sql-file-status")
    journey.expect_rendered(final, text="The restore outcome could not be verified. Inspect the target before retrying.",
                             within="sql-file-status")
    journey.assertEqual(pg.query(f"SELECT value FROM public.{table};"), "32")
    if pg is not primary:
        journey.assertEqual(primary.query(f"SELECT to_regclass('public.{table}') IS NULL;"), "t")
    with closing(sqlite3.connect(journey.root / "rune-restore-jobs.sqlite")) as jobs:
        journey.assertEqual(jobs.execute("SELECT state FROM jobs ORDER BY state").fetchall(),
                            [("failed",), ("succeeded",)])


def with_workspace_sql_file(suite, configs):
    if "postgresql" in configs:
        for theme in ("light", "dark"):
            def test(self, theme=theme):
                workspace_sql_file(self, configs["postgresql"], theme)
            setattr(suite, f"test_postgres_workspace_sql_file_{theme}", test)
