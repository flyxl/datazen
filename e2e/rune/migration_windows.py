"""Offscreen lifecycle journeys for production Native migration windows."""
from contextlib import closing
import json
import os
import sqlite3

from scenarios import desktop_backdrop, fixture, open_tool_steps, tap, visible

THEME = os.environ.get("DATAZEN_NATIVE_THEME", "light")
if THEME not in {"light", "dark"}:
    raise ValueError("DATAZEN_NATIVE_THEME must be light or dark")


class MigrationWindowJourneys:
    def test_detached_sync_refocuses_the_same_child_and_reopens_after_close(self):
        self.check_detached_tool("data-sync", "native-data-sync-window", "option0", [1000, 700])

    def test_detached_transfer_refocuses_the_same_child_and_reopens_after_close(self):
        self.check_detached_tool("data-transfer", "native-data-transfer-window", "option1", [1000, 720])

    def test_detached_transfer_setup_exposes_mode_and_destructive_options(self):
        fixture(self.store, self.db)
        target = self.root / "transfer-target.sqlite"
        with closing(sqlite3.connect(target)) as database, database:
            database.execute(
                "CREATE TABLE customers (id INTEGER PRIMARY KEY, customer_name TEXT NOT NULL)"
            )
            database.execute("INSERT INTO customers VALUES (8, 'existing target row')")
        profiles = json.loads(self.store.read_bytes())
        source = profiles["connections"][0]
        source["readOnly"] = True
        profiles["connections"].append({
            **source,
            "id": "transfer-target",
            "name": "Transfer target",
            "database": str(target),
            "readOnly": False,
        })
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME}}), encoding="utf-8",
        )
        source_before, target_before = self.db.read_bytes(), target.read_bytes()
        backdrop = desktop_backdrop(self.root)
        child = "data-transfer-singleton"
        endpoints = [
            *open_tool_steps(.5, .9, "data-transfer"),
            tap(1.8, "data-transfer-source-connection-field-trigger"),
            tap(2.1, "option1"),
            tap(4.0, "data-transfer-target-connection-field-trigger"),
            tap(4.3, "option2"),
            tap(7.0, "data-transfer-next"),
        ]
        data = self.replay(
            endpoints, until=7.9, desktop=backdrop, window=child, theme=THEME,
        )
        self.assertTrue(
            any(window["key"] == child and window["visible"] for window in data["windows"]),
            f"Transfer child did not open: {data['windows']}",
        )
        for key in ("data-transfer-mode-data", "data-transfer-mode-structure",
                    "data-transfer-mode-both", "data-transfer-write-mode-trigger",
                    "data-transfer-batch-size"):
            self.expect_rendered(data, key=key)
        self.assertFalse(visible(data, key="data-transfer-destructive-confirm"))
        self.assertFalse(visible(data, key="data-transfer-use-target-default-collation"))

        structure = self.replay(
            [*endpoints, tap(8.4, "data-transfer-mode-structure")],
            until=9.2, desktop=backdrop, window=child, theme=THEME,
        )
        self.expect_rendered(structure, key="data-transfer-use-target-default-collation")
        self.assertFalse(visible(structure, key="data-transfer-destructive-confirm"))

        destructive = self.replay(
            [
                *endpoints,
                tap(8.4, "data-transfer-mode-both"),
                tap(9.0, "data-transfer-write-mode-trigger"),
                tap(9.5, "option2"),
            ],
            until=10.3,
            desktop=backdrop,
            window=child,
            theme=THEME,
        )
        self.expect_rendered(destructive, key="data-transfer-use-target-default-collation")
        self.expect_rendered(destructive, key="data-transfer-destructive-confirm")
        self.assertEqual(self.db.read_bytes(), source_before)
        self.assertEqual(target.read_bytes(), target_before)

    def test_detached_transfer_later_wizard_steps_render_and_apply(self):
        fixture(self.store, self.db)
        target = self.root / "transfer-parity-target.sqlite"
        with closing(sqlite3.connect(target)) as database, database:
            database.execute(
                "CREATE TABLE customers (id INTEGER PRIMARY KEY, customer_name TEXT NOT NULL)"
            )
        profiles = json.loads(self.store.read_bytes())
        source = profiles["connections"][0]
        source["name"] = "Source fixture"
        source["readOnly"] = True
        profiles["connections"] = [
            source,
            {
                **source,
                "id": "transfer-target",
                "name": "Target fixture",
                "database": str(target),
                "readOnly": False,
            },
        ]
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME}}), encoding="utf-8",
        )
        source_before = self.db.read_bytes()
        backdrop = desktop_backdrop(self.root)
        child = "data-transfer-singleton"
        actions = [
            *open_tool_steps(.5, .9, "data-transfer"),
            tap(1.8, "data-transfer-source-connection-field-trigger"),
            tap(2.1, "option1"),
            tap(4.0, "data-transfer-target-connection-field-trigger"),
            tap(4.3, "option2"),
            tap(7.0, "data-transfer-next"),
            tap(8.3, "data-transfer-next"),
            tap(10.5, "data-transfer-next"),
            tap(13.2, "data-transfer-next"),
            tap(15.5, "data-transfer-execute"),
        ]
        result = self.replay(
            actions,
            until=20.0,
            desktop=backdrop,
            window=child,
            checkpoints=(7.8, 9.8, 12.2, 15.0, 19.2),
            theme=THEME,
        )
        stage_names = ("setup", "objects", "mapping", "preview", "result")
        snapshots = [
            json.loads((self.root / f"tree.{index}.json").read_bytes())
            for index in range(5)
        ]
        setup, objects, mapping, preview, finished = snapshots
        if self.artifacts:
            for stage, snapshot in zip(stage_names, snapshots):
                artifact = self.artifacts / (
                    f"{self._testMethodName}-{stage}.tree.json"
                )
                artifact.write_text(
                    json.dumps(snapshot, ensure_ascii=False, indent=2), encoding="utf-8",
                )
        self.expect_rendered(setup, key="data-transfer-setup")
        self.expect_rendered(objects, key="data-transfer-objects")
        self.expect_rendered(mapping, key="data-transfer-mapping-step")
        self.expect_rendered(preview, key="data-transfer-preview")
        self.expect_rendered(finished, key="data-transfer-result")
        self.assertEqual(self.db.read_bytes(), source_before)
        with closing(sqlite3.connect(target)) as database:
            self.assertEqual(
                database.execute(
                    "SELECT id, customer_name FROM customers ORDER BY id"
                ).fetchall(),
                [(1, "fixture-ada"), (2, "fixture-lin")],
            )

    def test_detached_transfer_recordset_applies_only_exact_range(self):
        """Real source draft and column edits must keep the scoped table's rows exact."""
        target = self.root / "recordset-target.sqlite"
        start = 9007199254740993
        with closing(sqlite3.connect(self.db)) as source, source:
            source.executescript("""
                CREATE TABLE a_records(id BIGINT PRIMARY KEY NOT NULL, payload TEXT NOT NULL);
                CREATE TABLE z_control(id BIGINT PRIMARY KEY NOT NULL, payload TEXT NOT NULL);
            """)
            source.executemany("INSERT INTO a_records VALUES (?, ?)", [
                (start - 1, "outside lower"), (start, "first exact"),
                (start + 1, "second exact"), (start + 2, "outside limit"),
            ])
            source.executemany("INSERT INTO z_control VALUES (?, ?)", [
                (3, "control first"), (4, "control second"),
            ])
        with closing(sqlite3.connect(target)) as destination, destination:
            destination.executescript("""
                CREATE TABLE a_records(id BIGINT PRIMARY KEY NOT NULL, payload TEXT NOT NULL);
                CREATE TABLE z_control(id BIGINT PRIMARY KEY NOT NULL, payload TEXT NOT NULL);
                INSERT INTO a_records VALUES (1, 'existing scoped target');
                INSERT INTO z_control VALUES (2, 'existing control target');
            """)
        source_before = self.db.read_bytes()
        profiles = [{"id": identifier, "name": name, "databaseType": "sqlite",
                     "database": str(path), "readOnly": read_only, "connectionTimeout": 8}
                    for identifier, name, path, read_only in (
                        ("recordset-source", "Source fixture", self.db, True),
                        ("recordset-target", "Target fixture", target, False),
                    )]
        self.store.write_text(json.dumps({"connections": profiles}), encoding="utf-8")
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME}}), encoding="utf-8",
        )

        def stored():
            with closing(sqlite3.connect(f"{target.as_uri()}?mode=ro", uri=True)) as db:
                return [db.execute(f"SELECT id, payload FROM {name} ORDER BY id").fetchall()
                        for name in ("a_records", "z_control")]

        initial = [[(1, "existing scoped target")], [(2, "existing control target")]]
        self.assertEqual(stored(), initial)
        actions = [
            *open_tool_steps(.5, .9, "data-transfer"),
            tap(1.8, "data-transfer-source-connection-field-trigger"), tap(2.1, "option1"),
            tap(4.0, "data-transfer-target-connection-field-trigger"), tap(4.3, "option2"),
            tap(7.0, "data-transfer-next"), tap(8.3, "data-transfer-next"),
            tap(10.5, "data-transfer-next"),
            tap(13.2, "data-transfer-recordset-enable"),
            {"t": 14.0, "type": "wheel", "key": "migration-wizard-scroll", "dy": -500},
            tap(15.0, "data-transfer-recordset-start"),
            {"t": 15.3, "type": "paste", "text": str(start)},
            {"t": 16.0, "type": "key", "name": "Enter"},
            tap(16.8, "data-transfer-recordset-limit"),
            {"t": 17.1, "type": "paste", "text": "2"},
            {"t": 17.7, "type": "key", "name": "Enter"},
            {"t": 18.5, "type": "wheel", "key": "migration-wizard-scroll", "dy": 500},
            tap(19.5, "data-transfer-auto-match"),
            tap(20.5, "data-transfer-mapping-table-item-z_control"),
            tap(24.0, "data-transfer-mapping-table-item-a_records"),
            {"t": 27.0, "type": "wheel", "key": "migration-wizard-scroll", "dy": -500},
            tap(28.5, "data-transfer-next"),
        ]
        # The virtual desktop replay does not emit the single-window stock
        # stdout marks. Stop at a real rendered review and independently
        # inspect both databases before a second identical journey applies.
        backdrop = desktop_backdrop(self.root)
        reviewed = self.replay(
            actions, until=34.0, timeout=240, size="1440x900", fps=15,
            desktop=backdrop, window="data-transfer-singleton",
            checkpoints=(12.2, 18.1, 23.4, 28.1), theme=THEME,
        )
        mapping, edited, control, restored = [
            json.loads((self.root / f"tree.{i}.json").read_bytes()) for i in range(4)
        ]
        self.expect_rendered(mapping, key="data-transfer-source-scope-a_records")
        self.expect_rendered(edited, key="data-transfer-recordset-editor")
        self.expect_rendered(edited, text=str(start), within="data-transfer-recordset-start")
        self.expect_rendered(edited, text="2", within="data-transfer-recordset-limit")
        self.expect_rendered(control, key="data-transfer-source-scope-z_control")
        self.expect_rendered(control, key="data-transfer-recordset-empty")
        self.assertFalse(visible(control, key="data-transfer-recordset-editor"))
        self.expect_rendered(restored, key="data-transfer-source-scope-a_records")
        self.expect_rendered(restored, text=str(start), within="data-transfer-recordset-start")
        self.expect_rendered(restored, text="2", within="data-transfer-recordset-limit")
        self.expect_rendered(reviewed, key="data-transfer-preview")
        self.expect_rendered(reviewed, text="a_records → a_records (insert)")
        self.expect_rendered(reviewed, text="z_control → z_control (insert)")
        def preview_card(label):
            matches = [node["path"].rsplit("/", 1)[0] for node in reviewed["elements"]
                       if node.get("text") == label and not node.get("exiting")]
            self.assertEqual(len(matches), 1, label)
            return [node.get("text") for node in reviewed["elements"]
                    if node["path"].startswith(matches[0] + "/") and not node.get("exiting")]

        scoped_card = preview_card("a_records → a_records (insert)")
        control_card = preview_card("z_control → z_control (insert)")
        summary = 'Source recordset: ORDER BY "id" ASC LIMIT 2'
        self.expect_rendered(reviewed, text=summary)
        self.assertIn(summary, scoped_card)
        self.assertNotIn(summary, control_card)
        # Native enriches the Core preview with an independent scoped COUNT,
        # capped by the recordset limit; it must not show the four raw rows.
        self.assertIn("Estimated rows: 2", scoped_card)
        self.assertNotIn("Estimated rows: 4", scoped_card)
        self.assertIn("Estimated rows: 2", control_card)
        self.assertEqual(stored(), initial, "real reviewed source scope must not write target rows")
        self.assertEqual(self.db.read_bytes(), source_before)
        finished = self.replay(
            [*actions, tap(35.0, "data-transfer-execute")], until=41.0,
            timeout=240, size="1440x900", fps=15,
            desktop=backdrop, window="data-transfer-singleton", theme=THEME,
        )
        self.expect_rendered(finished, key="data-transfer-result")
        self.assertEqual(stored(), [
            [(1, "existing scoped target"), (start, "first exact"), (start + 1, "second exact")],
            [(2, "existing control target"), (3, "control first"), (4, "control second")],
        ])
        self.assertEqual(self.db.read_bytes(), source_before)

    def test_detached_schema_diff_refocuses_the_same_child_and_reopens_after_close(self):
        self.check_detached_tool("schema-diff", "native-schema-diff-window", "option0", [900, 640])

    def test_detached_sync_empty_selects_are_dismissible_without_selecting(self):
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8",
        )
        fields = (
            "data-sync-profile-select",
            "data-sync-source-connection-field",
            "data-sync-source-database-field",
            "data-sync-target-connection-field",
            "data-sync-target-database-field",
        )
        actions = open_tool_steps(.5, 1.2, "data-sync")
        checkpoints = []
        for index, field in enumerate(fields):
            start = 2.8 + index * 1.9
            actions.extend([
                tap(start, f"{field}-trigger"),
                {"t": start + .4, "type": "key", "name": "Enter"},
                {"t": start + 1.0, "type": "key", "name": "Escape"},
            ])
            checkpoints.extend([start + .7, start + 1.4])
        self.replay(actions, until=checkpoints[-1] + .4, desktop=desktop_backdrop(self.root),
                    window="data-sync-singleton", checkpoints=checkpoints, theme="light")
        for index, field in enumerate(fields):
            with self.subTest(field=field):
                opened, closed = [
                    json.loads((self.root / f"tree.{point}.json").read_bytes())
                    for point in (index * 2, index * 2 + 1)
                ]
                self.expect_rendered(opened, text="No matches", within=f"{field}-empty")
                self.assertFalse(visible(closed, key=f"{field}-empty"))
                self.assertTrue(any(e.get("focused") and e.get("key") == f"{field}-trigger"
                                    for e in closed["elements"]))
                next_button = next(e for e in closed["elements"] if e.get("key") == "data-sync-next")
                self.assertFalse(next_button.get("focusable"))

    def test_detached_sync_at_minimum_size_scrolls_to_target_without_moving_footer(self):
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8",
        )
        trigger = "data-sync-target-connection-field-trigger"
        actions = [
            *open_tool_steps(.5, 1.2, "data-sync"),
            {"t": 2.3, "type": "resize", "dw": -400, "dh": -220, "dur": .4},
            {"t": 3.5, "type": "wheel", "key": "migration-wizard-scroll", "dy": -400},
            tap(4.4, trigger),
            {"t": 5.2, "type": "key", "name": "Escape"},
        ]
        result = self.replay(actions, until=5.8, desktop=desktop_backdrop(self.root),
                             window="data-sync-singleton", checkpoints=(3.2, 4.1, 5.0),
                             theme="light")
        initial, scrolled, opened = [
            json.loads((self.root / f"tree.{i}.json").read_bytes()) for i in range(3)
        ]
        footer = self._settled_rect(initial, "data-sync-wizard-nav")
        for frame in (initial, scrolled, opened, result):
            self.assertEqual(frame["viewport"], [600, 480])
            self.assertEqual(self._settled_rect(frame, "data-sync-wizard-nav"), footer)
            x, _, width, _ = self._settled_rect(frame, "data-sync-window-title")
            self.assertAlmostEqual(x + width / 2, 300, delta=1)
        self.assertGreater(self._settled_rect(initial, trigger)[1], footer[1])
        _, y, _, height = self._settled_rect(scrolled, trigger)
        self.assertLessEqual(y + height, footer[1])
        self.expect_rendered(opened, text="No matches", within="data-sync-target-connection-field-empty")
        self.assertFalse(visible(result, key="data-sync-target-connection-field-empty"))
        self.assertTrue(any(e.get("focused") and e.get("key") == trigger for e in result["elements"]))

    def check_detached_tool(self, tool, root_key, option_key, viewport):
        fixture(self.store, self.db)
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute("PRAGMA journal_mode=WAL").fetchone(), ("wal",))
        source = json.loads(self.store.read_bytes())["connections"][0]
        source["readOnly"] = True
        self.store.write_text(json.dumps({"connections": [source]}), encoding="utf-8")
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en","themeMode":"light"}}', encoding="utf-8",
        )
        original = self.db.read_bytes()
        backdrop = desktop_backdrop(self.root)
        child = f"{tool}-singleton"
        actions = [
            tap(.5, "conn-open-e2e-sqlite"),
            tap(2.7, "tree-table-customers"),
            *open_tool_steps(3.8, 4.2, tool),
            tap(4.9, f"{tool}-source-connection-field-trigger"),
            tap(5.2, option_key),
            {"t": 6.1, "window": "main"},
            *open_tool_steps(6.5, 6.9, tool, dismiss_limitations=False),
            {"t": 8.0, "close_request": True},
            *open_tool_steps(9.0, 9.4, tool),
        ]
        tree = self.replay(actions, until=11, desktop=backdrop, window=child,
                           theme="light", checkpoints=(5.8, 6.3, 7.7, 8.7))
        snapshots = [json.loads((self.root / f"tree.{i}.json").read_bytes()) for i in range(4)]

        def windows(frame, key):
            return [(w["visible"], w["focused"]) for w in frame["windows"] if w["key"] == key]

        opened, parent_focused, refocused, closed = snapshots
        self.assertEqual(windows(opened, child), [(True, True)])
        self.assertEqual(windows(parent_focused, child), [(True, False)])
        self.assertEqual(windows(refocused, child), [(True, True)])
        for frame in (opened, refocused, tree):
            self.expect_rendered(frame, key=root_key)
            self.assertEqual(frame["viewport"], viewport)
            self.assertFalse(visible(frame, key="datazen-rail"))
            x, _, width, _ = self._settled_rect(frame, f"{tool}-window-title")
            actions_x, _, _, _ = self._settled_rect(frame, f"{tool}-window-actions")
            self.assertAlmostEqual(x + width / 2, viewport[0] / 2, delta=1)
            self.assertLessEqual(x + width, actions_x)
        for frame in (opened, refocused):
            self.expect_rendered(frame, text="Rune SQLite E2E (sqlite)", within=f"{tool}-source")
        self.assertEqual(windows(closed, child), [(False, False)])
        self.assertEqual(windows(closed, "main"), [(True, True)])
        self.assertEqual(windows(tree, child), [(False, False), (True, True)])
        self.assertFalse(visible(tree, text="Rune SQLite E2E (sqlite)", within=f"{tool}-source"))

        parent = self.replay(actions, until=11, desktop=backdrop, window="main", theme="light")
        self.expect_rendered(parent, text="fixture-ada", within="cell-0-1")
        self.assertFalse(visible(parent, key=root_key))
        self.assertEqual(self.db.read_bytes(), original)
