"""Run the independent backup/restore windows in Rune's offscreen desktop."""
from contextlib import closing
import errno
import json
import sqlite3
import uuid

from scenarios import desktop_backdrop, fixture, open_tool_steps, tap, visible
from tcp_sql import DisposableSql


class BackupWindowJourneys:
    def test_detached_backup_cancels_reports_output_failure_and_exports_real_sql(self):
        fixture(self.store, self.db)
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute("PRAGMA journal_mode=WAL").fetchone(), ("wal",))
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8",
        )
        before = self.db.read_bytes()
        dump = self.root / "isolated.sql"
        blocked_parent = self.root / "not-a-directory"
        blocked_parent.write_bytes(b"fixture sentinel")
        actions = [
            tap(.5, "conn-open-e2e-sqlite"),
            *open_tool_steps(3, 3.4, "backup"),
            {"t": 4.7, "focus_key": "backup-start-backup"},
            {"t": 4.8, "type": "key", "name": "Enter"},
            {"t": 5.3, "type": "file-dialog-cancel"},
            tap(6.3, "backup-start-backup"),
            {"t": 6.8, "type": "file-dialog", "path": str(blocked_parent / "blocked.sql")},
            tap(9.3, "backup-start-backup"),
            {"t": 9.8, "type": "file-dialog", "path": str(dump)},
        ]
        tree = self.replay(actions, until=12.5, desktop=desktop_backdrop(self.root),
                           window="backup-singleton", theme="light", checkpoints=(5.9, 8.9))
        cancelled = json.loads((self.root / "tree.0.json").read_bytes())
        failed = json.loads((self.root / "tree.1.json").read_bytes())
        self.assertFalse(visible(cancelled, key="backup-status-text"))
        self.expect_rendered(cancelled, key="backup-start-backup")
        self.expect_rendered(failed, key="backup-status-text")
        self.expect_rendered(failed, key="backup-start-backup")
        failure_text = [node["text"] for node in failed["elements"]
                        if node.get("key") == "backup-status-text" and not node.get("exiting")]
        self.assertEqual(len(failure_text), 1)
        self.assertIn(f"os error {errno.ENOTDIR}", failure_text[0])
        self.assertEqual(blocked_parent.read_bytes(), b"fixture sentinel")
        self.expect_rendered(tree, key="backup-status-text", text="Backup completed")
        self.assertEqual(tree["viewport"], [750, 520])
        self.assertTrue(any(w["key"] == "backup-singleton" and w["focused"] for w in tree["windows"]))
        with closing(sqlite3.connect(":memory:")) as restored:
            restored.executescript(dump.read_text(encoding="utf-8"))
            self.assertEqual(restored.execute(
                "SELECT id, customer_name FROM customers ORDER BY id"
            ).fetchall(), [(1, "fixture-ada"), (2, "fixture-lin")])
        self.assertEqual(self.db.read_bytes(), before)

    def run_detached_restore(self, config, theme="light"):
        primary = DisposableSql("postgresql", config)
        has_alternate = json.loads(config.read_text()).get("alternateDatabase") == "datazen_e2e_alt"
        pg = DisposableSql("postgresql", config, alternate=True) if has_alternate else primary
        primary.write_profile(self)
        (self.root / "settings.json").write_text(
            json.dumps({"safeMode": False, "ui": {"language": "en", "themeMode": theme}}),
            encoding="utf-8",
        )
        unique = uuid.uuid4().hex[:12]
        restored = f"rune_restored_{unique}"
        cancelled = f"rune_cancelled_{unique}"
        rejected = f"rune_rejected_{unique}"
        for name in (restored, cancelled, rejected):
            self.addCleanup(pg.query, f"DROP TABLE IF EXISTS {name};")
        if has_alternate:
            primary.query(f"CREATE TABLE public.{restored}(id INT PRIMARY KEY); "
                          f"INSERT INTO public.{restored} VALUES (7);")
            self.addCleanup(primary.query, f"DROP TABLE IF EXISTS public.{restored};")

        good, cancel, bad = (self.root / name for name in ("good.sql", "cancel.sql", "bad.sql"))
        good.write_text(f"CREATE TABLE public.{restored}(id INT PRIMARY KEY); INSERT INTO public.{restored} VALUES (42);")
        cancel.write_text(f"CREATE TABLE public.{cancelled}(id INT PRIMARY KEY);")
        bad.write_text(f"INSERT INTO public.{rejected} VALUES (99);")

        actions = [
            tap(.5, "conn-open-e2e-tcp-sql"),
            *open_tool_steps(3, 3.4, "restore"),
            *([tap(4.3, f"backup-db-row-{pg.database}")] if has_alternate else []),
            tap(4.7, "backup-start-restore"),
            {"t": 5.1, "type": "file-dialog-cancel"},
            tap(5.9, "backup-start-restore"),
            {"t": 6.3, "type": "file-dialog", "path": str(cancel)},
            {"t": 6.8, "focus_key": "confirm-dialog-cancel"},
            {"t": 6.9, "type": "key", "name": "Enter"},
            tap(7.8, "backup-start-restore"),
            {"t": 8.2, "type": "file-dialog", "path": "cancel.sql"},
            tap(9.9, "backup-start-restore"),
            {"t": 10.3, "type": "file-dialog", "path": str(good)},
            {"t": 10.8, "focus_key": "confirm-dialog-ok"},
            {"t": 10.9, "type": "key", "name": "Enter"},
            tap(14.1, "backup-start-restore"),
            {"t": 14.5, "type": "file-dialog", "path": str(bad)},
            tap(15.1, "confirm-dialog-ok"),
        ]
        snapshot = self.artifacts / f"restore-error-desktop-{theme}.png" if self.artifacts else None
        tree = self.replay(actions, until=18.1, desktop=desktop_backdrop(self.root),
                           window="backup-restore-singleton", theme=theme, snap=snapshot,
                           checkpoints=(5.5, 6.6, 7.4, 9.5, 13.9), timeout=150)
        picker_cancelled, review, cancelled_tree, rejected_input, success = [
            json.loads((self.root / f"tree.{i}.json").read_bytes()) for i in range(5)
        ]
        if self.artifacts:
            for name, checkpoint in (("file-picker-cancelled", picker_cancelled),
                                     ("review", review), ("confirmation-cancelled", cancelled_tree),
                                     ("rejected-input", rejected_input), ("success", success)):
                (self.artifacts / f"restore-{name}-{theme}.tree.json").write_text(json.dumps(checkpoint))
        self.assertFalse(visible(picker_cancelled, key="backup-status-text"))
        self.expect_rendered(picker_cancelled, key="backup-start-restore")
        self.expect_rendered(review, key="backup-status-text", text="Restoring…")
        self.expect_rendered(review, text=f"cancel.sql → Rune disposable SQL E2E / {pg.database}")
        # The detached restore window uses its production 750 x 520 bounds.
        self.assertEqual(review["viewport"], [750, 520])
        rects = {node.get("key"): node["rect"] for node in review["elements"]
                 if not node.get("exiting")}
        dialog = "backup-restore-confirm"
        x, y, width, height = rects[dialog]
        self.assertAlmostEqual(x + width / 2, 375, delta=2)
        self.assertAlmostEqual(y + height / 2, 260, delta=2)
        self.assertGreaterEqual(x, 12)
        self.assertGreaterEqual(y, 12)
        message = rects[f"{dialog}-message-text"]
        overwrite = rects["backup-restore-overwrite"]
        cancel_button = rects["confirm-dialog-cancel"]
        confirm_button = rects["confirm-dialog-ok"]
        self.assertLess(message[1], overwrite[1])
        self.assertLess(overwrite[1], cancel_button[1])
        self.assertLess(cancel_button[0], confirm_button[0])
        self.assertAlmostEqual(cancel_button[1], confirm_button[1], delta=1)
        self.assertFalse(visible(review, key="mark", within="backup-restore-overwrite"))
        self.assertFalse(visible(cancelled_tree, key="backup-status-text"))
        self.expect_rendered(rejected_input, key="backup-status-text",
                             text="The selected restore input or target changed.")
        self.expect_rendered(success, key="backup-status-text", text="Restore completed")
        self.expect_rendered(tree, key="backup-status-text",
                             text="The restore outcome could not be verified. Inspect the target before retrying.")
        summary = next(node for node in tree["elements"] if node.get("key") == "backup-status-text"
                       and not node.get("exiting"))
        self.assertEqual(round(summary["rect"][3] / summary["textStyle"]["lineHeight"]), 2)
        for state, checkpoint in (("file picker cancelled", picker_cancelled),
                                  ("confirmation cancelled", cancelled_tree),
                                  ("rejected input", rejected_input), ("success", success),
                                  ("failed", tree)):
            self.assertTrue(any(node.get("key") == "backup-start-restore" and node.get("focused")
                                and node.get("focusVisible") and node["rect"][2] >= 120
                                for node in checkpoint["elements"]),
                            f"No visible restore focus on the start button after {state}")
        with closing(sqlite3.connect(self.root / "rune-restore-jobs.sqlite")) as jobs:
            self.assertEqual(jobs.execute(
                "SELECT state FROM jobs ORDER BY state"
            ).fetchall(), [("failed",), ("succeeded",)])
        self.assertEqual(pg.query(f"SELECT id FROM {restored};"), "42")
        self.assertEqual(pg.query(f"SELECT to_regclass('{cancelled}'), to_regclass('{rejected}');"), "|")
        if has_alternate:
            self.assertEqual(primary.query(f"SELECT id FROM public.{restored};"), "7")
            self.assertEqual(primary.query(
                f"SELECT to_regclass('{cancelled}'), to_regclass('{rejected}');"
            ), "|")


    def run_detached_restore_overwrite(self, config):
        primary = DisposableSql("postgresql", config)
        target = DisposableSql("postgresql", config, alternate=True)
        primary.write_profile(self)
        (self.root / "settings.json").write_text(
            '{"safeMode":false,"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8",
        )
        decoy = f"rune_overwrite_old_{uuid.uuid4().hex[:12]}"
        for db, value in ((primary, 7), (target, 8)):
            db.query(f"CREATE TABLE public.{decoy}(id INT); INSERT INTO public.{decoy} VALUES ({value});")
            self.addCleanup(db.query, f"DROP TABLE IF EXISTS public.{decoy};")
        candidate = self.root / "replace.sql"
        candidate.write_text(
            f"CREATE TABLE public.{decoy}(id INT); INSERT INTO public.{decoy} VALUES (42);",
            encoding="utf-8",
        )
        opened = [
            tap(.5, "conn-open-e2e-tcp-sql"),
            *open_tool_steps(3, 3.4, "restore"),
            tap(4.3, f"backup-db-row-{target.database}"),
            tap(4.7, "backup-start-restore"),
        ]
        actions = [
            *opened,
            {"t": 5.1, "type": "file-dialog", "path": str(candidate)},
            tap(5.8, "backup-restore-overwrite"),
            tap(6.5, "confirm-dialog-cancel"),
            tap(7.5, "backup-start-restore"),
            {"t": 8.0, "type": "file-dialog-cancel"},
            tap(9.0, "backup-start-restore"),
            {"t": 9.4, "type": "file-dialog", "path": str(candidate)},
            tap(10.5, "confirm-dialog-ok"),
        ]
        failed = self.replay(actions, until=13.9, desktop=desktop_backdrop(self.root),
                             window="backup-restore-singleton", theme="light",
                             checkpoints=(5.5, 6.2, 10.1))
        for index, expected in enumerate((False, True, False)):
            state = json.loads((self.root / f"tree.{index}.json").read_text(encoding="utf-8"))
            self.expect_rendered(state, key="backup-restore-overwrite")
            self.assertEqual(visible(state, key="mark", within="backup-restore-overwrite"), expected)
        self.expect_rendered(failed, key="backup-status-text",
                             text="The restore outcome could not be verified. Inspect the target before retrying.")
        self.assertEqual(target.query(f"SELECT id FROM public.{decoy};"), "8")
        self.assertEqual(primary.query(f"SELECT id FROM public.{decoy};"), "7")
        with closing(sqlite3.connect(self.root / "rune-restore-jobs.sqlite")) as jobs:
            self.assertEqual(jobs.execute("SELECT state FROM jobs").fetchall(), [("failed",)])

        tree = self.replay([
            *opened,
            {"t": 5.1, "type": "file-dialog", "path": str(candidate)},
            tap(5.8, "backup-restore-overwrite"),
            tap(6.5, "confirm-dialog-ok"),
        ], until=10.5, desktop=desktop_backdrop(self.root),
           window="backup-restore-singleton", theme="light")
        self.expect_rendered(tree, key="backup-status-text", text="Restore completed")
        self.assertEqual(primary.query(f"SELECT id FROM public.{decoy};"), "7")
        self.assertEqual(target.query(f"SELECT id FROM public.{decoy};"), "42")
        self.assertEqual(target.query("SELECT marker FROM public.rune_e2e_fixture;"), "datazen-rune-disposable")
        with closing(sqlite3.connect(self.root / "rune-restore-jobs.sqlite")) as jobs:
            self.assertEqual(jobs.execute("SELECT state FROM jobs ORDER BY state").fetchall(),
                             [("failed",), ("succeeded",)])


def with_restore_journey(suite, configs):
    if "postgresql" in configs:
        def journey(self):
            self.run_detached_restore(configs["postgresql"])

        suite.test_postgresql_detached_restore_success_failure_and_cancel = journey

        def dark_journey(self):
            self.run_detached_restore(configs["postgresql"], theme="dark")

        suite.test_postgresql_detached_restore_success_failure_and_cancel_dark = dark_journey
        if json.loads(configs["postgresql"].read_text(encoding="utf-8")).get("alternateDatabase") == "datazen_e2e_alt":
            def overwrite_journey(self):
                self.run_detached_restore_overwrite(configs["postgresql"])

            suite.test_postgresql_detached_restore_optional_overwrite = overwrite_journey
