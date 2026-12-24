"""Native Create User dialog against the isolated disposable PostgreSQL server."""
import os
import re
import uuid

from offline import fill, key
from scenarios import fixture, tap, visible
from tcp_sql import DisposableSql


THEME = os.environ.get("DATAZEN_NATIVE_THEME", "light").strip().lower()
if THEME not in {"light", "dark"}:
    raise RuntimeError("DATAZEN_NATIVE_THEME must be 'light' or 'dark'")


class CreateUserJourney:
    def test_create_user_is_hidden_for_unsupported_sqlite(self):
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            f'{{"ui":{{"language":"en","themeMode":"{THEME}"}}}}', encoding="utf-8",
        )
        menu = self.replay([
            tap(.5, "conn-open-e2e-sqlite"),
            {"t": 3.2, "type": "secondary-click", "key": "nav-conn-e2e-sqlite"},
        ], until=4.2, size="700x560", theme=THEME)
        self.assertFalse(
            visible(menu, text="Create User"),
            "drivers without create_user capability must not offer user creation",
        )

    def run_postgres_create_user(self, config):
        pg = DisposableSql("postgresql", config)
        (self.root / "settings.json").write_text(
            f'{{"ui":{{"language":"en","themeMode":"{THEME}"}}}}', encoding="utf-8",
        )
        pg.write_profile(self)
        suffix = uuid.uuid4().hex[:12]
        created = f"rune_user_{suffix}"
        cancelled = f"rune_cancel_user_{suffix}"
        duplicate = f"rune_existing_user_{suffix}"

        def drop_role(role):
            pg.query(
                "DO $cleanup$ BEGIN "
                f"IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = '{role}') THEN "
                f"EXECUTE format('DROP OWNED BY %I', '{role}'); "
                f"EXECUTE format('DROP ROLE %I', '{role}'); "
                "END IF; END $cleanup$;"
            )

        for role in (created, cancelled, duplicate):
            self.addCleanup(drop_role, role)
        pg.query(f'CREATE ROLE "{duplicate}" LOGIN;')

        def entry(at=3.4):
            return [
                tap(.5, "conn-open-e2e-tcp-sql"),
                {"t": at, "type": "secondary-click", "key": "nav-conn-recent-e2e-tcp-sql"},
            ]

        pg.write_profile(self, read_only=True)
        read_only_menu = self.replay(entry(), until=4.2, size="700x560", theme=THEME)
        self.assertFalse(visible(read_only_menu, text="Create User"),
                         "read-only connections must not offer user creation")
        pg.write_profile(self)

        menu_steps = entry()
        menu = self.replay(menu_steps, until=4.2, size="700x560", theme=THEME)
        user_item = next((node for node in menu["elements"]
                          if node.get("text") == "Create User"
                          and re.search(r"/navigator-connection-context-item\d+", node["path"])), None)
        self.assertIsNotNone(user_item, "Create User must be available from the live connection root")
        if visible(menu, text="Create Database"):
            database_item = next(node for node in menu["elements"]
                                 if node.get("text") == "Create Database"
                                 and re.search(r"/navigator-connection-context-item\d+", node["path"]))
            self.assertLess(
                int(re.search(r"navigator-connection-context-item(\d+)", database_item["path"]).group(1)),
                int(re.search(r"navigator-connection-context-item(\d+)", user_item["path"]).group(1)),
                "Create User follows the existing Create Database entry",
            )
        user_key = re.search(r"/(navigator-connection-context-item\d+)/", user_item["path"]).group(1)
        open_dialog = [*menu_steps, tap(4.35, user_key)]
        prepared = self.replay(
            open_dialog,
            until=5.5,
            size="700x560",
            theme=THEME,
            snap=self.artifacts / f"create-user-{THEME}-700x560.png" if self.artifacts else None,
        )
        for key_name in (
            "content-view-create-user-dialog",
            "content-view-create-user-dialog-username",
            "content-view-create-user-dialog-password",
            "content-view-create-user-dialog-cancel",
            "content-view-create-user-dialog-confirm",
        ):
            self.expect_rendered(prepared, key=key_name)
        username_field = next(node for node in prepared["elements"]
                              if node.get("key") == "content-view-create-user-dialog-username"
                              and not node.get("exiting"))
        username_path = f"{username_field['path']}/"
        self.assertTrue(any(
            node.get("key") == "input" and node.get("path", "").startswith(username_path)
            and node.get("path", "").endswith("/value/input")
            and node.get("focused") and node.get("focusable") and not node.get("exiting")
            for node in prepared["elements"]
        ), "the username input must receive initial focus")
        password_field = next(node for node in prepared["elements"]
                              if node.get("key") == "content-view-create-user-dialog-password"
                              and not node.get("exiting"))
        self.assertEqual(password_field.get("role"), "textbox")
        panel = next(node["rect"] for node in prepared["elements"]
                     if node.get("key") == "content-view-create-user-dialog" and not node.get("exiting"))
        self.assertGreaterEqual(panel[0], 0)
        self.assertGreaterEqual(panel[1], 0)
        self.assertLessEqual(panel[0] + panel[2], prepared["viewport"][0])
        self.assertLessEqual(panel[1] + panel[3], prepared["viewport"][1])
        cancel_rect = next(node["rect"] for node in prepared["elements"]
                           if node.get("key") == "content-view-create-user-dialog-cancel"
                           and not node.get("exiting"))
        create_rect = next(node["rect"] for node in prepared["elements"]
                           if node.get("key") == "content-view-create-user-dialog-confirm"
                           and not node.get("exiting"))
        self.assertAlmostEqual(cancel_rect[1], create_rect[1], delta=1)
        self.assertLess(cancel_rect[0], create_rect[0])

        cancel_steps = [*open_dialog, *fill(4.8, "content-view-create-user-dialog-username", cancelled),
                        key(6.2, "Escape")]
        cancelled_tree = self.replay(cancel_steps, until=7.0, size="700x560", theme=THEME)
        self.assertFalse(visible(cancelled_tree, key="content-view-create-user-dialog"))
        self.assertTrue(any(node.get("key") == "nav-conn-recent-e2e-tcp-sql"
                            and node.get("focused") and not node.get("exiting")
                            for node in cancelled_tree["elements"]),
                        "Escape must restore focus to the root connection row")
        self.assertEqual(pg.query(f"SELECT COUNT(*) FROM pg_roles WHERE rolname='{cancelled}';"), "0")

        password = "rune-test-secret-" + suffix
        create_steps = [
            *open_dialog,
            *fill(4.8, "content-view-create-user-dialog-username", created),
            *fill(6.2, "content-view-create-user-dialog-password", password),
            key(7.9, "Enter"),
        ]
        grant_step = self.replay(create_steps, until=11.0, size="700x560", theme=THEME)
        self.expect_rendered(grant_step, key="content-view-create-user-dialog-success")
        self.assertIn(created, next(node.get("text", "") for node in grant_step["elements"]
                                    if node.get("key") == "content-view-create-user-dialog-success"))
        self.expect_rendered(grant_step, key="content-view-create-user-dialog-grant-option")
        self.assertFalse(any(password in str(node.get(field, ""))
                             for node in grant_step["elements"]
                             for field in ("text", "label", "selected")),
                         "the password must stay out of the observable element tree")
        self.assertEqual(
            pg.query(f"SELECT rolcanlogin::text || ':' || (rolpassword IS NOT NULL)::text FROM pg_authid WHERE rolname='{created}';"),
            "true:true",
            "the driver command must create a login role with the supplied password",
        )
        selector_checkbox = "content-view-create-user-dialog-privilege-selector-group-Table-item-SELECT-checkbox"
        self.expect_rendered(grant_step, key=selector_checkbox)
        # The replay below starts a fresh app process and repeats creation
        # before exercising the grant controls, so retire this replay's role.
        pg.query(f'DROP ROLE "{created}";')
        self.assertEqual(
            pg.query(f"SELECT COUNT(*) FROM pg_roles WHERE rolname='{created}';"),
            "0",
            "the first independent replay role must be gone before the grant replay",
        )
        granted = self.replay([
            *create_steps,
            {"t": 13.8, "type": "wheel", "key": "content-view-create-user-dialog-body", "dy": -180},
            tap(14.3, selector_checkbox),
            tap(15.0, "content-view-create-user-dialog-grant-option"),
            tap(15.7, "content-view-create-user-dialog-confirm"),
        ], until=22.0, size="700x560", theme=THEME)
        self.assertFalse(visible(granted, key="content-view-create-user-dialog"))
        self.assertTrue(any(node.get("key") == "nav-conn-recent-e2e-tcp-sql"
                            and node.get("focused") and not node.get("exiting")
                            for node in granted["elements"]),
                        "successful grant closes the dialog and returns focus to its opener")
        self.assertEqual(pg.query(
            f"SELECT has_table_privilege('{created}', 'public.rune_e2e_fixture', 'SELECT')::text;"
        ), "true")
        self.assertEqual(pg.query(
            "SELECT is_grantable FROM information_schema.role_table_grants "
            f"WHERE grantee='{created}' AND table_schema='public' "
            "AND table_name='rune_e2e_fixture' AND privilege_type='SELECT';"
        ), "YES")

        failure_steps = [
            *open_dialog,
            *fill(4.8, "content-view-create-user-dialog-username", duplicate),
            key(6.5, "Enter"),
        ]
        failed = self.replay(failure_steps, until=9.5, size="700x560", theme=THEME)
        self.expect_rendered(failed, key="content-view-create-user-dialog")
        self.expect_rendered(failed, key="content-view-create-user-dialog-error")
        self.assertEqual(pg.query(f"SELECT COUNT(*) FROM pg_roles WHERE rolname='{duplicate}';"), "1")
        dismissed = self.replay([*failure_steps, tap(9.7, "content-view-create-user-dialog-cancel")],
                                until=10.5, size="700x560", theme=THEME)
        self.assertFalse(visible(dismissed, key="content-view-create-user-dialog"))
        self.assertEqual(pg.query(f"SELECT COUNT(*) FROM pg_roles WHERE rolname='{duplicate}';"), "1")


def with_create_user_journey(suite, configs):
    if "postgresql" not in configs:
        return

    def journey(self):
        self.run_postgres_create_user(configs["postgresql"])

    suite.test_postgresql_native_create_user_root_dialog_lifecycle = journey
