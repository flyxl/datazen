"""R26: verify Native transaction switching against disposable PostgreSQL."""
from concurrent.futures import ThreadPoolExecutor
import json
from time import monotonic, sleep
import uuid

from offline import key
from scenarios import tap, visible

PICKER = "query-context-database-trigger"
DIALOG = "query-panel-switch-tx-confirm"
CANCEL = "confirm-dialog-cancel"
CONFIRM = "confirm-dialog-ok"


def run_r26(self, primary, alternate, theme, size, *, layout_only=False):
    (self.root / "settings.json").write_text(
        json.dumps({"ui": {"language": "en", "themeMode": theme}}), encoding="utf-8",
    )
    primary.write_profile(self, default_database=False)
    databases = primary.query(
        "SELECT datname FROM pg_database WHERE NOT datistemplate ORDER BY datname;"
    ).splitlines()
    self.assertEqual(databases[0], primary.database)
    option = f"option{databases.index(alternate.database)}"
    tag = uuid.uuid4().hex[:12]
    relation = "public.rune_r26_" + tag
    primary.query(f"CREATE TABLE {relation} (value integer NOT NULL);")
    self.addCleanup(primary.query, f"DROP TABLE {relation};")

    def run(at, sql):
        steps = [
            tap(at, "sql-editor-scroll"), key(at + .25, "a", cmd=True),
            {"t": at + .5, "type": "paste", "text": sql}, tap(at + 1, "sql-run"),
        ]
        if sql.lstrip().upper().startswith(("BEGIN", "START TRANSACTION")):
            steps.append(tap(at + 1.6, "query-tx-unclosed-confirm"))
        return steps

    def pick(at):
        return [tap(at, PICKER), tap(at + .7, option)]

    opened = [tap(.5, "conn-open-e2e-tcp-sql"), tap(4, "home-quick-new-query")]
    active = [
        *opened, *run(5, "BEGIN;"), *run(7, f"INSERT INTO {relation} VALUES (26);"),
        *run(9, f"SELECT value AS r26_draft FROM {relation};"), *pick(11),
    ]
    dialog = self.replay(active, until=12.6, size=size)
    self.expect_rendered(dialog, text=primary.database, within=PICKER)
    self.expect_rendered(dialog, text="26", within="result-cell-0-0")
    self.expect_rendered(dialog, text="A transaction is active. Roll it back and switch database?", within=DIALOG)
    self.expect_rendered(dialog, text=f"SELECT value AS r26_draft FROM {relation};", within="sql-editor-scroll")
    rects = {
        node.get("key"): node["rect"]
        for node in dialog["elements"]
        if not node.get("exiting")
    }
    x, y, width, height = rects[DIALOG]
    viewport_w, viewport_h = map(int, size.split("x"))
    self.assertAlmostEqual(x + width / 2, viewport_w / 2, delta=2)
    self.assertAlmostEqual(y + height / 2, viewport_h / 2, delta=2)
    self.assertGreaterEqual(x, 15)
    self.assertGreaterEqual(y, 15)
    self.assertLess(rects[f"{DIALOG}-header"][1], rects[f"{DIALOG}-message-row"][1])
    self.assertLess(rects[f"{DIALOG}-message-row"][1], rects[f"{DIALOG}-footer"][1])
    self.assertLess(rects[CANCEL][0], rects[CONFIRM][0])
    self.assertAlmostEqual(rects[CANCEL][1], rects[CONFIRM][1], delta=1)

    self.assertTrue(any(node.get("key") == f"{DIALOG}-close" and node.get("focused")
                        for node in dialog["elements"]), "initial focus must be on the dismiss control")
    if layout_only:
        return

    dismiss = tap(12.2, CANCEL) if theme == "light" else key(12.2, "Escape")
    cancelled = self.replay([*active, dismiss], until=13.3, size=size)
    self.assertFalse(visible(cancelled, key=DIALOG))
    self.expect_rendered(cancelled, text=primary.database, within=PICKER)
    self.expect_rendered(cancelled, text=f"SELECT value AS r26_draft FROM {relation};", within="sql-editor-scroll")
    self.assertTrue(any(node.get("key") == PICKER and node.get("focused")
                        for node in cancelled["elements"]), "dismissal did not restore picker focus")

    def check_transaction(phase):
        return (
            f"SELECT 1 / CASE WHEN count(*)=1 AND min(value)=26 THEN 1 ELSE 0 END "
            f"FROM {relation} CROSS JOIN (SELECT pg_sleep(1.1)) delay /* {tag}_{phase} */;"
        )

    check_target = (
        f"SELECT current_database(), 1 / CASE WHEN current_database()='{alternate.database}' "
        f"THEN 1 ELSE 0 END /* {tag}_target */ FROM (SELECT pg_sleep(1.1)) delay;"
    )
    actions = [
        *active, tap(12.2, CANCEL), *run(13, check_transaction("cancel")),
        *pick(17), key(18.6, "Escape"), *run(19.5, check_transaction("escape")),
        *pick(23.5), tap(25, CONFIRM), *run(27, check_target),
    ]
    seen = {}
    with ThreadPoolExecutor(max_workers=1) as pool:
        replay = pool.submit(self.replay, actions, until=32, timeout=95, size=size)
        deadline = monotonic() + 90
        while not replay.done() and monotonic() < deadline:
            rows = primary.query(
                f"SELECT pid, datname, substring(query FROM '{tag}_(cancel|escape|target)') "
                f"FROM pg_stat_activity WHERE pid <> pg_backend_pid() AND state='active' "
                f"AND query LIKE '%/* {tag}_%';"
            )
            for row in rows.splitlines():
                pid, database, phase = row.split("|")
                if phase and phase not in seen:
                    seen[phase] = (int(pid), database)
                    self.assertEqual(primary.query(f"SELECT count(*) FROM {relation};"), "0")
                    if phase == "target":
                        self.assertIn("escape", seen)
                        self.assertEqual(primary.query(
                            f"SELECT count(*) FROM pg_stat_activity WHERE pid={seen['escape'][0]} "
                            "AND xact_start IS NOT NULL;"
                        ), "0")
            if len(seen) == 3:
                break
            sleep(.12)
        final = replay.result()

    self.assertEqual(set(seen), {"cancel", "escape", "target"})
    self.assertEqual(seen["cancel"], seen["escape"])
    self.assertEqual(seen["cancel"][1], primary.database)
    self.assertEqual(seen["target"][1], alternate.database)
    self.expect_rendered(final, text=alternate.database, within=PICKER)
    self.expect_rendered(final, text=alternate.database, within="result-cell-0-0")
    self.assertFalse(visible(final, key=DIALOG))
    self.assertEqual(primary.query(f"SELECT count(*) FROM {relation};"), "0")


def run_r26_rollback_failure(self, primary, alternate):
    """A lost transaction resource leaves the source selected and exposes the failure."""
    (self.root / "settings.json").write_text(
        '{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8",
    )
    primary.write_profile(self, default_database=False)
    databases = primary.query(
        "SELECT datname FROM pg_database WHERE NOT datistemplate ORDER BY datname;"
    ).splitlines()
    self.assertEqual(databases[0], primary.database)
    tag = "r26_failure_" + uuid.uuid4().hex[:12]
    draft = f"SELECT 26 /* {tag} */;"

    def terminate_owned_resource():
        pid = primary.query(
            f"SELECT pid FROM pg_stat_activity WHERE pid <> pg_backend_pid() "
            f"AND datname=current_database() AND state='idle in transaction' "
            f"AND application_name = '{tag}';"
        )
        self.assertTrue(pid.isdecimal(), "expected one exact editor transaction backend")
        self.assertEqual(primary.query(f"SELECT pg_terminate_backend({int(pid)});"), "t")

    final = self.replay([
        tap(.5, "conn-open-e2e-tcp-sql"), tap(4, "home-quick-new-query"),
        tap(5, "sql-editor-scroll"), {"t": 5.4, "type": "paste", "text": "BEGIN;"},
        tap(6, "sql-run"), tap(6.6, "query-tx-unclosed-confirm"),
        tap(7, "sql-editor-scroll"), key(7.25, "a", cmd=True),
        {"t": 7.5, "type": "paste", "text": f"SET LOCAL application_name = '{tag}';"},
        tap(8, "sql-run"),
        tap(9, "sql-editor-scroll"), key(9.25, "a", cmd=True),
        {"t": 9.5, "type": "paste", "text": draft}, tap(10, "sql-run"),
        tap(12, PICKER), tap(12.7, f"option{databases.index(alternate.database)}"),
        {"t": 14, "type": "mark", "name": "lose-transaction-resource"},
        tap(17, CONFIRM),
    ], until=22, size="960x640", marker_callbacks={
        "lose-transaction-resource": terminate_owned_resource,
    })
    self.expect_rendered(final, text=primary.database, within=PICKER)
    self.expect_rendered(final, text=draft, within="sql-editor-scroll")
    self.expect_rendered(final, text="Could not switch database: Error", within="query-notice")
    self.assertFalse(visible(final, key=DIALOG))
    self.assertTrue(any(node.get("key") == PICKER and node.get("focused")
                        for node in final["elements"]), "failure did not restore picker focus")
