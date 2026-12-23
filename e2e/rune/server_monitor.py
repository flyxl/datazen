"""Headless Navigator journeys for the live server monitoring panels."""
import json
import os
import re
import subprocess
import uuid
from time import monotonic, sleep

from offline import fill, key
from scenarios import fixture, tap, visible
from tcp_sql import DisposableSql

MENU = "navigator-connection-context"
THEME = os.environ.get("DATAZEN_NATIVE_THEME", "light")
if THEME not in {"light", "dark"}:
    raise ValueError("DATAZEN_NATIVE_THEME must be light or dark")


def parity_screenshot(name):
    directory = os.environ.get("DATAZEN_DB_ADMIN_NATIVE_SCREENSHOT_DIR")
    if not directory:
        return None
    os.makedirs(directory, exist_ok=True)
    return os.path.join(directory, name)


def menu_item(tree, key):
    marker = next(node for node in tree["elements"] if node.get("key") == key
                  and not node.get("exiting"))
    return re.search(rf"/({MENU}-item\d+(?:-sub-item\d+)?)/", marker["path"]).group(1)


def server_menu(journey):
    prefix = [tap(.5, "conn-open-e2e-tcp-sql"),
              {"t": 3.4, "type": "secondary-click", "key": "nav-conn-recent-e2e-tcp-sql"}]
    popup = journey.replay(prefix, until=4.2, size="960x640", theme=THEME)
    server = menu_item(popup, "navigator-server-submenu")
    prefix.append({"t": 4.35, "type": "move", "key": server})
    submenu = journey.replay(prefix, until=5.2, size="960x640", theme=THEME)
    return prefix, submenu


def postgres_monitor(journey, config):
    pg = DisposableSql("postgresql", config)
    pg.write_profile(journey, read_only=True)
    prefix, submenu = server_menu(journey)
    for key, panel, contents, error in (
        ("navigator-server-status", "server-status-view", "server-status-dashboard", "server-status-error"),
        ("navigator-process-list", "process-list-view", "process-list-table-row-0", "process-list-error"),
    ):
        with journey.subTest(panel=panel):
            steps = [*prefix, tap(5.45, menu_item(submenu, key))]
            if panel == "process-list-view":
                steps += [tap(7.4, contents), tap(7.8, "process-list-kill")]
            result = journey.replay(
                steps, until=8.2, size="960x640", theme=THEME,
                snap=parity_screenshot(f"native-{panel}-{THEME}-960x640.png"),
            )
            journey.expect_rendered(result, key=panel)
            journey.expect_rendered(result, key=contents)
            if panel == "process-list-view":
                query = next(node for node in result["elements"]
                             if node.get("key") == "process-list-table-col-5"
                             and not node.get("exiting"))
                journey.assertGreaterEqual(query["rect"][2], 70)
                journey.expect_rendered(result, key="process-list-table-col-5-title")
            journey.assertFalse(visible(result, key=error))
            journey.assertFalse(visible(result, key="confirm-dialog-ok"))


    opened = [*prefix, tap(5.45, menu_item(submenu, "navigator-process-list"))]
    scrolled = journey.replay([
        *opened, {"t": 7.7, "type": "wheel", "key": "process-list-horizontal-scroll", "dx": -800},
    ], until=8.7, size="800x640", theme=THEME, checkpoints=(7.3,))
    initial = json.loads((journey.root / "tree.0.json").read_bytes())
    duration = "process-list-table-col-6-title"
    journey.assertFalse(visible(initial, key=duration))
    journey.expect_rendered(scrolled, key=duration)
    journey.expect_rendered(scrolled, key="process-list-table-cell-0-6-text")


def with_server_monitor_journey(suite, configs):
    if "postgresql" in configs:
        def journey(self):
            postgres_monitor(self, configs["postgresql"])

        suite.test_postgres_read_only_server_monitor = journey

        def privileges(self):
            postgres_privileges(self, configs["postgresql"])

        suite.test_postgres_read_only_privilege_catalog = privileges

        def termination(self):
            postgres_termination(self, configs["postgresql"])

        suite.test_postgres_process_termination = termination

        def grant(self):
            postgres_grant(self, configs["postgresql"])

        suite.test_postgres_privilege_grant_with_confirmation = grant

        def revoke(self):
            postgres_revoke(self, configs["postgresql"])

        suite.test_postgres_revokes_only_the_confirmed_schema_table = revoke


        def drop_role(self):
            postgres_drop_role(self, configs["postgresql"])

        suite.test_postgres_privilege_role_drop_confirmation = drop_role


def postgres_privileges(journey, config):
    fixture(journey.store, journey.db)
    (journey.root / "settings.json").write_text(
        json.dumps({"ui": {"language": "en", "themeMode": THEME}}),
        encoding="utf-8",
    )
    sqlite = json.loads(journey.store.read_bytes())["connections"][0]
    sqlite["readOnly"] = True
    before = journey.db.read_bytes()
    pg = DisposableSql("postgresql", config)
    role = f"rune_reader_{THEME}"
    allowed = f"a_visible_grant_{THEME}"
    hidden = f"z_hidden_grant_{THEME}"
    pg.query(f"DROP TABLE IF EXISTS {allowed}, {hidden}; "
             f"DO $$ BEGIN IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname='{role}') "
             f"THEN EXECUTE format('DROP OWNED BY %I', '{role}'); "
             f"EXECUTE format('DROP ROLE %I', '{role}'); END IF; END $$;")
    pg.query(f"\\getenv rune_fixture_password PGPASSWORD\n"
             f"CREATE ROLE {role} LOGIN PASSWORD :'rune_fixture_password';")
    journey.addCleanup(pg.query, f"DROP ROLE {role};")
    pg.query(f"CREATE TABLE {allowed}(id integer); CREATE TABLE {hidden}(id integer);")
    journey.addCleanup(pg.query, f"DROP TABLE {allowed}, {hidden};")
    pg.query(f"GRANT SELECT ON {allowed} TO {role};")
    journey.write_tcp_profiles([{
        "id": "e2e-tcp-sql", "name": "Rune privilege reader",
        "databaseType": "postgresql", "host": "127.0.0.1", "port": pg.port,
        "database": pg.database, "username": role, "password": pg.password,
        "readOnly": True, "connectionTimeout": 8, "maxPoolSize": 4,
    }])
    profiles = json.loads(journey.store.read_bytes())
    profiles["connections"].insert(0, sqlite)
    journey.store.write_text(json.dumps(profiles), encoding="utf-8")
    steps = [
        tap(.5, "conn-open-e2e-tcp-sql"),
        tap(3.0, f"tree-table-{allowed}"),
        tap(4.5, "content-toolbar-privileges"),
    ]
    by_user = journey.replay(
        steps,
        until=6.0,
        size="960x640",
        theme=THEME,
        snap=parity_screenshot(f"native-privilege-view-{THEME}-960x640.png"),
    )
    journey.expect_rendered(by_user, key=f"priv-tree-node-user-{role}")
    journey.expect_rendered(by_user, text=allowed, within="privilege-view")
    journey.assertFalse(visible(by_user, text=hidden, within="privilege-view"))
    switched = [*steps, tap(6.2, "priv-mode-by-object")]
    final = journey.replay(switched, until=7.6, size="1440x900", theme=THEME)
    journey.expect_rendered(final, text=allowed, within="privilege-view")
    journey.expect_rendered(final, text="SELECT", within="privilege-view")
    journey.assertFalse(visible(final, text=hidden, within="privilege-view"))
    for key in ("priv-grant-open", "priv-sql-execute", f"priv-revoke-{role}-public-{allowed}-SELECT",
                f"priv-drop-user-{role}"):
        journey.assertFalse(visible(final, key=key), key)
    journey.assertEqual(pg.query(
        f"SELECT has_table_privilege('{role}', '{allowed}', 'SELECT'), "
        f"has_table_privilege('{role}', '{hidden}', 'SELECT');"
    ), "t|f")

    sqlite_tree = journey.replay(
        [*switched, tap(8.0, "rail-connections"),
         {"t": 8.5, "type": "wheel", "key": "navigator-connections", "dy": -700},
         tap(9.1, "nav-conn-e2e-sqlite"), tap(11.5, "tree-table-customers")],
        until=13.2, size="1440x900", theme=THEME,
    )
    journey.expect_rendered(sqlite_tree, text="fixture-ada", within="cell-0-1")
    for key in ("privilege-view", "content-toolbar-privileges"):
        journey.assertFalse(visible(sqlite_tree, key=key), key)
    journey.assertEqual(journey.db.read_bytes(), before)


def target_row(tree, pid):
    key = f"process-list-pid-{pid}"
    if not visible(tree, key=key):
        raise AssertionError(f"PID {pid} is not visible in the process list")
    return key


def postgres_termination(journey, config):
    pg = DisposableSql("postgresql", config)
    journey.assertEqual(pg.query(
        "SELECT rolsuper FROM pg_roles WHERE rolname = current_user;"
    ), "t", "process termination fixture requires an isolated PostgreSQL administrator")
    role = f"rune_monitor_{uuid.uuid4().hex[:8]}"
    pg.query(f"\\getenv rune_fixture_password PGPASSWORD\n"
             f"CREATE ROLE {role} LOGIN PASSWORD :'rune_fixture_password';")
    journey.addCleanup(pg.query, f"DROP ROLE {role};")
    env = {**os.environ, "PGPASSWORD": pg.password, "PGAPPNAME": role}
    command = [pg.cli, "-X", "-qAt", "-w", "-h", "127.0.0.1", "-p", str(pg.port),
               "-U", pg.user, "-d", pg.database, "-c", "SELECT pg_sleep(90)"]
    with subprocess.Popen(command, env=env, stdout=subprocess.DEVNULL,
                          stderr=subprocess.DEVNULL) as target:
        try:
            run_termination_cases(journey, pg, role)
        finally:
            if target.poll() is None:
                target.terminate()
            target.wait(timeout=5)


def run_termination_cases(journey, pg, role):
    lookup = (f"SELECT pid FROM pg_stat_activity WHERE application_name='{role}' "
              f"AND datname=current_database() AND usename=current_user;")
    deadline = monotonic() + 5
    pid = pg.query(lookup)
    while not pid and monotonic() < deadline:
        sleep(.1)
        pid = pg.query(lookup)
    journey.assertTrue(pid.isdecimal(), "the isolated target session did not start")

    pg.query(f"GRANT SELECT ON rune_e2e_fixture TO {role};")
    journey.addCleanup(pg.query, f"REVOKE SELECT ON rune_e2e_fixture FROM {role};")
    for username in (role, pg.user):
        journey.write_tcp_profiles([{
            "id": "e2e-tcp-sql", "name": "Rune process termination fixture",
            "databaseType": "postgresql", "host": "127.0.0.1", "port": pg.port,
            "database": pg.database, "username": username, "password": pg.password,
            "readOnly": False, "connectionTimeout": 8, "maxPoolSize": 4,
        }])
        prefix, submenu = server_menu(journey)
        opened = [*prefix, tap(5.45, menu_item(submenu, "navigator-process-list"))]
        listing = journey.replay(opened, until=7.3, size="960x640", theme=THEME)
        row = target_row(listing, pid)
        review = [*opened, tap(7.4, row), tap(7.8, "process-list-kill"),
                  {"t": 8.5, "type": "mark", "name": "verify-target"}]

        def verify_target():
            snapshot = json.loads((journey.root / "tree.0.json").read_bytes())
            journey.expect_rendered(snapshot, key="confirm-dialog-ok")
            message = next(node["text"] for node in snapshot["elements"]
                           if node.get("key") == "confirm-dialog-message-text"
                           and not node.get("exiting"))
            journey.assertRegex(message, rf"\b{pid}\b")
            journey.assertEqual(pg.query(lookup), pid)

        replay_options = {
            "size": "960x640", "theme": "light", "checkpoints": (8.3,),
            "marker_callbacks": {"verify-target": verify_target},
        }
        if username == role:
            denied = journey.replay([*review, tap(9.2, "confirm-dialog-ok")],
                                    until=10.4, **replay_options)
            journey.expect_rendered(denied, key="process-list-error")
            journey.assertEqual(pg.query(lookup), pid)
            continue

        cancelled = journey.replay([*review, key(9.2, "Escape")],
                                   until=10.4, **replay_options)
        journey.expect_rendered(cancelled, key=row)
        journey.assertTrue(any(node.get("key") == "process-list-kill" and node.get("focused")
                               for node in cancelled["elements"]))
        journey.assertFalse(visible(cancelled, key="confirm-dialog-ok"))
        journey.assertFalse(visible(cancelled, key="process-list-error"))
        journey.assertEqual(pg.query(lookup), pid)

        terminated = journey.replay([*review, tap(9.2, "confirm-dialog-ok")],
                                    until=11.2, **replay_options)
        journey.expect_rendered(terminated, key="process-list-view")
        journey.assertFalse(visible(terminated, key="process-list-error"))
        journey.assertFalse(visible(terminated, text=pid, within="process-list-table"))
        journey.assertEqual(pg.query(lookup), "")


def postgres_grant(journey, config):
    pg = DisposableSql("postgresql", config)
    suffix = uuid.uuid4().hex[:8]
    table, role = f"rune_grant_table_{suffix}", f"rune_grant_role_{suffix}"
    pg.query(f"CREATE ROLE {role}; CREATE TABLE {table}(id integer);")
    journey.addCleanup(pg.query, f"DROP TABLE {table};")
    journey.addCleanup(pg.query, f"DROP ROLE {role};")
    journey.addCleanup(pg.query, f"REVOKE SELECT ON ALL TABLES IN SCHEMA public FROM {role};")
    pg.write_profile(journey)
    has_select = f"SELECT has_table_privilege('{role}', '{table}', 'SELECT');"
    journey.assertEqual(pg.query(has_select), "f")

    review = [
        tap(.5, "conn-open-e2e-tcp-sql"),
        tap(3.0, f"tree-table-{table}"),
        tap(4.5, "content-toolbar-privileges"), tap(6.0, "priv-grant-open"),
        *fill(6.5, "priv-grant-user", role),
        tap(8.1, "priv-grant-option-SELECT"), tap(8.6, "priv-grant-submit"),
    ]
    dismissed = journey.replay([*review[:4], key(6.7, "Escape")],
                               until=7.5, size="1440x900", theme=THEME)
    journey.assertFalse(visible(dismissed, key="priv-grant-dialog"))
    journey.assertTrue(any(node.get("key") == "priv-grant-open" and node.get("focused")
                           for node in dismissed["elements"]))
    journey.assertEqual(pg.query(has_select), "f")

    cancelled = journey.replay([*review, tap(9.3, "confirm-dialog-cancel")],
                               until=10.1, size="1440x900", theme=THEME,
                               checkpoints=(9.0,))
    message_tree = json.loads((journey.root / "tree.0.json").read_bytes())
    message = next(node["text"] for node in message_tree["elements"]
                   if node.get("key") == "confirm-dialog-message-text"
                   and not node.get("exiting"))
    for text in (role, pg.database, "SELECT", "public"):
        journey.assertIn(text, message)
    journey.expect_rendered(cancelled, key="priv-grant-dialog")
    journey.assertTrue(any(node.get("key") == "priv-grant-submit" and node.get("focused")
                           for node in cancelled["elements"]))
    journey.assertFalse(visible(cancelled, key="confirm-dialog-ok"))
    journey.assertEqual(pg.query(has_select), "f")

    invalid = journey.replay([
        *review[:-1], *fill(8.6, "priv-grant-database", "other_database"),
        tap(10.0, "priv-grant-submit"),
    ], until=10.8, size="1440x900", theme=THEME)
    journey.expect_rendered(invalid, key="priv-grant-error")
    journey.assertFalse(visible(invalid, key="confirm-dialog-ok"))
    journey.assertEqual(pg.query(has_select), "f")

    failed = [event.copy() for event in review]
    for event in failed:
        if event.get("type") == "type" and event.get("text") == role:
            event["text"] = f"no_{role}"
    rejected = journey.replay([*failed, tap(9.3, "confirm-dialog-ok")],
                              until=11.0, size="1440x900", theme=THEME)
    journey.expect_rendered(rejected, key="priv-grant-error")
    journey.assertEqual(pg.query(has_select), "f")

    applied = journey.replay([
        *review, tap(9.3, "confirm-dialog-ok"),
        {"t": 11.0, "type": "wheel", "key": "privilege-view", "dy": -280},
    ], until=12.1, size="1440x900", theme=THEME)
    journey.expect_rendered(applied, key=f"priv-tree-node-user-{role}")
    journey.assertFalse(visible(applied, key="priv-grant-dialog"))
    journey.assertTrue(any(node.get("key") == "priv-grant-open" and node.get("focused")
                           for node in applied["elements"]))
    journey.assertFalse(visible(applied, key="priv-error"))
    journey.assertEqual(pg.query(has_select), "t")


def postgres_revoke(journey, config):
    pg = DisposableSql("postgresql", config)
    suffix = uuid.uuid4().hex[:8]
    a, b, role = f"aa_revoke_{suffix}", f"bb_revoke_{suffix}", f"aa_reader_{suffix}"
    anchor = f"rune_revoke_anchor_{suffix}"
    pg.query(f"CREATE TABLE {anchor}(id integer);")
    journey.addCleanup(pg.query, f"DROP TABLE {anchor};")
    pg.query(f"CREATE ROLE {role}; CREATE SCHEMA {a}; CREATE SCHEMA {b};")
    journey.addCleanup(pg.query, f"DROP ROLE {role};")
    journey.addCleanup(pg.query, f"DROP SCHEMA {a}, {b} CASCADE;")
    pg.query(f"""
        CREATE TABLE {a}.matched(id integer);
        CREATE TABLE {b}.matched(id integer);
        GRANT SELECT ON {a}.matched, {b}.matched TO {role};
    """)
    pg.write_profile(journey)
    check = (f"SELECT has_table_privilege('{role}', '{a}.matched', 'SELECT'), "
             f"has_table_privilege('{role}', '{b}.matched', 'SELECT');")
    journey.assertEqual(pg.query(check), "t|t")
    target = f"priv-revoke-{role}-{a}-matched-SELECT"
    other = f"priv-revoke-{role}-{b}-matched-SELECT"
    review = [
        tap(.5, "conn-open-e2e-tcp-sql"),
        {"t": 2.8, "type": "wheel", "key": "navigator-connections", "dy": -760},
        tap(3.5, f"tree-table-{anchor}"),
        tap(4.5, "content-toolbar-privileges"), tap(6.2, "priv-mode-by-object"),
        tap(7.7, target),
    ]
    scroll_to_other = {"t": 9.6, "type": "wheel", "key": "privilege-view", "dy": -420}
    cancelled = journey.replay([*review, key(8.7, "Escape"), scroll_to_other],
                               until=10.1, size="1440x900", theme=THEME,
                               checkpoints=(8.3, 9.4))
    before_decision = json.loads((journey.root / "tree.0.json").read_bytes())
    message = next(node["text"] for node in before_decision["elements"]
                   if node.get("key") == "confirm-dialog-message-text"
                   and not node.get("exiting"))
    for label in (role, pg.database, f'"{a}"."matched"', "SELECT"):
        journey.assertIn(label, message)
    journey.assertNotIn(b, message)
    returned = json.loads((journey.root / "tree.1.json").read_bytes())
    journey.expect_rendered(returned, key=target)
    journey.expect_rendered(cancelled, key=other)
    journey.assertTrue(any(node.get("key") == target and node.get("focused")
                           for node in returned["elements"]))
    journey.assertEqual(pg.query(check), "t|t")

    def rename_target():
        pg.query(f"ALTER TABLE {a}.matched RENAME TO renamed;")

    try:
        rejected = journey.replay([
            *review, {"t": 8.3, "type": "mark", "name": "rename-target"},
            tap(9.2, "confirm-dialog-ok"),
        ], until=10.8, size="1440x900", theme=THEME,
            marker_callbacks={"rename-target": rename_target})
        journey.expect_rendered(rejected, key="priv-action-error")
        journey.assertEqual(pg.query(
            f"SELECT has_table_privilege('{role}', '{a}.renamed', 'SELECT'), "
            f"has_table_privilege('{role}', '{b}.matched', 'SELECT');"
        ), "t|t")
    finally:
        pg.query(f"ALTER TABLE IF EXISTS {a}.renamed RENAME TO matched;")

    applied = journey.replay([
        *review, tap(8.7, "confirm-dialog-ok"), {**scroll_to_other, "t": 10.4},
    ], until=11.2, size="1440x900", theme=THEME)
    journey.expect_rendered(applied, key=other)
    journey.assertFalse(visible(applied, key=target))
    journey.assertTrue(any(node.get("key") == "priv-refresh" and node.get("focused")
                           for node in applied["elements"]))
    journey.assertFalse(visible(applied, key="priv-action-error"))
    journey.assertEqual(pg.query(check), "f|t")


def postgres_drop_role(journey, config):
    pg = DisposableSql("postgresql", config)
    suffix = uuid.uuid4().hex[:8]
    role, control = f"aa_drop_role_{suffix}", f"bb_keep_role_{suffix}"
    owned = f"rune_drop_owned_{suffix}"
    shared = f"rune_drop_db_{suffix}"
    pg.query(f"""
        CREATE ROLE {role} LOGIN;
        CREATE ROLE {control} LOGIN;
        CREATE TABLE {owned}(id integer);
        ALTER TABLE {owned} OWNER TO {role};
        GRANT SELECT ON {owned} TO {control};
    """)
    journey.addCleanup(pg.query, f"DROP ROLE IF EXISTS {role}, {control};")
    journey.addCleanup(pg.query, f"DROP TABLE {owned};")
    pg.query(f"CREATE DATABASE {shared} OWNER {role};")
    journey.addCleanup(pg.query, f"DROP DATABASE {shared};")
    pg.write_profile(journey)
    (journey.root / "settings.json").write_text(
        json.dumps({"ui": {"language": "en", "themeMode": THEME}}), encoding="utf-8",
    )

    def assert_state(exists):
        expected = "t" if exists else "f"
        journey.assertEqual(pg.query(
            f"SELECT EXISTS (SELECT FROM pg_roles WHERE rolname='{role}'), "
            f"EXISTS (SELECT FROM pg_roles WHERE rolname='{control}'), "
            f"has_table_privilege('{control}', '{owned}', 'SELECT');"
        ), f"{expected}|t|t")
        owner = role if exists else pg.user
        journey.assertEqual(pg.query(
            f"SELECT tableowner FROM pg_tables WHERE schemaname='public' AND tablename='{owned}';"
        ), owner)
        journey.assertEqual(pg.query(
            f"SELECT pg_get_userbyid(datdba) FROM pg_database WHERE datname='{shared}';"
        ), owner)

    opened = [tap(.5, "conn-open-e2e-tcp-sql"), tap(3.2, f"tree-table-{owned}"),
              tap(4.5, "content-toolbar-privileges")]
    review = [*opened, tap(6.4, f"priv-drop-user-{role}")]
    cancelled = journey.replay([*review, key(7.7, "Escape")],
                               until=8.7, size="1440x900", theme=THEME,
                               checkpoints=(7.2,))
    confirmation = json.loads((journey.root / "tree.0.json").read_bytes())
    message = next(node["text"] for node in confirmation["elements"]
                   if node.get("key") == "confirm-dialog-message-text"
                   and not node.get("exiting"))
    for value in (role, pg.database):
        journey.assertIn(value, message)
    journey.assertIn("tablespaces", message)
    journey.expect_rendered(cancelled, key=f"priv-drop-user-{role}")
    journey.assertTrue(any(node.get("key") == f"priv-drop-user-{role}" and node.get("focused")
                           for node in cancelled["elements"]))
    journey.assertFalse(visible(cancelled, key="confirm-dialog-ok"))
    assert_state(True)

    rejected = journey.replay([
        *opened, {"t": 6.0, "type": "wheel", "key": "privilege-view", "dy": -310},
        tap(6.8, f"priv-drop-user-{pg.user}"), tap(7.7, "confirm-dialog-ok"),
        {"t": 9.0, "type": "wheel", "key": "privilege-view", "dy": 1200},
    ], until=9.5, size="1440x900", theme=THEME)
    journey.expect_rendered(rejected, key="priv-action-error")
    journey.assertEqual(pg.query("SELECT current_user;"), pg.user)
    assert_state(True)

    pg.query(f"\\connect {shared}\nCREATE TABLE elsewhere(id integer); ALTER TABLE elsewhere OWNER TO {role};")
    try:
        blocked = journey.replay([*review, tap(7.7, "confirm-dialog-ok")],
                                 until=9.5, size="1440x900", theme=THEME)
        journey.expect_rendered(blocked, key="priv-action-error")
        assert_state(True)
    finally:
        pg.query(f"\\connect {shared}\nDROP TABLE elsewhere;")

    removed = journey.replay([*review, tap(7.7, "confirm-dialog-ok")],
                             until=9.9, size="1440x900", theme=THEME)
    journey.expect_rendered(removed, key=f"priv-tree-node-user-{control}")
    journey.assertFalse(visible(removed, key=f"priv-tree-node-user-{role}"))
    journey.assertFalse(visible(removed, key="priv-action-error"))
    assert_state(False)
