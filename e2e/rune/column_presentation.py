"""Native headless journeys for the shared column-presentation dialog."""

from contextlib import closing
import csv
import json
import os
import sqlite3

from offline import OPEN, key
from scenarios import fixture, tap, visible

RAW_TIMESTAMP = "2026-12-21T10:11:12Z"
THEME = os.environ.get("DATAZEN_NATIVE_THEME", "light")


def header_menu(at, raw):
    return {"t": at, "type": "secondary-click", "key": f"head-{raw}"}


def cell_texts(tree, key):
    parents = [node.get("path", "") for node in tree["elements"] if node.get("key") == key]
    return [
        node["text"] for node in tree["elements"]
        if node.get("text") is not None
        and any(node.get("path", "").startswith(parent + "/") for parent in parents)
    ]


class ColumnPresentationJourneys:
    def _column_presentation_fixture(self):
        fixture(self.store, self.db)
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("ALTER TABLE customers ADD COLUMN joined_on DATETIME")
            db.execute("UPDATE customers SET joined_on=? WHERE id=1", (RAW_TIMESTAMP,))
        settings = {
            "ui": {"language": "en", "themeMode": THEME, "tablePageSize": 25},
            "valuePresentation": {
                "version": 1,
                "renderers": {
                    "datazen.timestamp": {
                        "enabled": True,
                        "options": {
                            "interpretation": {"kind": "native"},
                            "format": "locale",
                            "displayTimeZone": {"kind": "utc"},
                        },
                    }
                },
            },
            "columnPresentationFixture": {"keep": [19, "unchanged"]},
        }
        path = self.root / "settings.json"
        path.write_text(json.dumps(settings), encoding="utf-8")
        return path, settings

    def _open_header_dialog(self, raw=2):
        return [
            *OPEN,
            header_menu(4.8, raw),
            tap(5.45, "table-column-freeze-item3"),
        ]

    def test_native_column_presentation_header_escape_restores_focus_without_writing(self):
        settings_path, settings = self._column_presentation_fixture()
        original = settings_path.read_bytes()
        menu = self.replay(
            [*OPEN, header_menu(4.8, 2)], until=5.4, size="960x640", theme=THEME
        )
        self.expect_rendered(menu, text="Display…", within="table-column-freeze-item3")
        self.expect_rendered(menu, text="Column Stats", within="table-column-freeze-item5")

        opened = self.replay(
            self._open_header_dialog(), until=6.4, size="960x640", theme=THEME
        )
        self.expect_rendered(opened, key="column-presentation-dialog")
        self.expect_rendered(opened, key="column-presentation-mode")
        dialog = next(
            node for node in opened["elements"]
            if node.get("key") == "column-presentation-dialog" and not node.get("exiting")
        )
        x, y, width, height = dialog["rect"]
        viewport_width, viewport_height = opened["viewport"]
        self.assertGreaterEqual(x, 0)
        self.assertGreaterEqual(y, 0)
        self.assertLessEqual(x + width, viewport_width)
        self.assertLessEqual(y + height, viewport_height)
        self.assertAlmostEqual(x + width / 2, viewport_width / 2, delta=1.0)
        self.assertAlmostEqual(y + height / 2, viewport_height / 2, delta=1.0)
        mode = next(
            node for node in opened["elements"]
            if node.get("key") == "column-presentation-mode-item-1"
        )["rect"]
        save = next(
            node for node in opened["elements"]
            if node.get("key") == "column-presentation-save"
        )["rect"]
        cancel = next(
            node for node in opened["elements"]
            if node.get("key") == "column-presentation-cancel"
        )["rect"]
        self.assertLess(mode[1], save[1], "mode choices precede the action row")
        self.assertAlmostEqual(save[1], cancel[1], delta=1.0)
        self.assertLess(save[0], cancel[0], "Save precedes Cancel")

        narrow_opened = self.replay(
            self._open_header_dialog(),
            until=6.4,
            size="700x560",
            theme=THEME,
        )
        narrow_dialog = next(
            node for node in narrow_opened["elements"]
            if node.get("key") == "column-presentation-dialog" and not node.get("exiting")
        )
        nx, ny, nw, nh = narrow_dialog["rect"]
        narrow_width, narrow_height = narrow_opened["viewport"]
        self.assertGreaterEqual(nx, 0)
        self.assertGreaterEqual(ny, 0)
        self.assertLessEqual(nx + nw, narrow_width)
        self.assertLessEqual(ny + nh, narrow_height)
        self.assertAlmostEqual(nx + nw / 2, narrow_width / 2, delta=1.0)
        self.assertAlmostEqual(ny + nh / 2, narrow_height / 2, delta=1.0)

        narrow_cancelled = self.replay(
            [*self._open_header_dialog(), key(5.9, "Escape")],
            until=6.7,
            size="700x560",
            theme=THEME,
        )
        self.assertFalse(visible(narrow_cancelled, key="column-presentation-dialog"))
        self.assertEqual(settings_path.read_bytes(), original)

        cancelled = self.replay(
            [*self._open_header_dialog(), key(5.9, "Escape")],
            until=6.7,
            size="960x640",
            theme=THEME,
        )
        self.assertFalse(visible(cancelled, key="column-presentation-dialog"))
        self.assertTrue(
            any(
                node.get("key") == "data-grid-scroll"
                and node.get("focused")
                and not node.get("exiting")
                for node in cancelled["elements"]
            ),
            "Escape returns focus to the originating data grid",
        )
        self.assertEqual(settings_path.read_bytes(), original)

    def test_native_column_presentation_keyboard_submits_raw(self):
        settings_path, _ = self._column_presentation_fixture()
        submitted = self.replay(
            [
                *self._open_header_dialog(),
                {"t": 5.85, "focus_key": "column-presentation-mode-item-1"},
                key(6.1, " "),
                {"t": 6.45, "focus_key": "column-presentation-save"},
                key(6.7, "Enter"),
            ],
            until=7.6,
            size="960x640",
            theme=THEME,
        )
        self.assertFalse(visible(submitted, key="column-presentation-dialog"))
        self.expect_rendered(submitted, text=RAW_TIMESTAMP, within="cell-0-2")
        document = json.loads(settings_path.read_text(encoding="utf-8"))
        [value] = [
            value for encoded, value in document["valuePresentation"]["columnOverrides"].items()
            if json.loads(encoded)[-1] == "joined_on"
        ]
        self.assertEqual(value, {"mode": "raw"})

    def test_native_column_presentation_save_failure_preserves_newer_settings(self):
        settings_path, initial = self._column_presentation_fixture()
        newer = {
            **initial,
            "valuePresentation": {**initial["valuePresentation"], "version": 2},
            "futureOwner": {"mustRemain": ["newer", 27]},
        }
        newer_bytes = json.dumps(newer, separators=(",", ":")).encode("utf-8")
        failed = self.replay(
            [
                *self._open_header_dialog(),
                tap(5.9, "column-presentation-mode-item-1"),
                {"t": 6.2, "type": "mark", "name": "replace-settings"},
                tap(6.65, "column-presentation-save"),
            ],
            until=7.5,
            size="960x640",
            theme=THEME,
            marker_callbacks={"replace-settings": lambda: settings_path.write_bytes(newer_bytes)},
        )
        self.expect_rendered(failed, key="column-presentation-dialog")
        self.expect_rendered(failed, key="column-presentation-error")
        self.expect_rendered(failed, key="column-presentation-save")
        self.assertEqual(settings_path.read_bytes(), newer_bytes)

    def test_native_detail_panel_column_presentation_reuses_dialog_and_restores_focus(self):
        settings_path, _ = self._column_presentation_fixture()
        original = settings_path.read_bytes()
        theme = THEME
        route = [*OPEN, tap(4.3, "cell-0-0"), tap(4.9, "content-toolbar-detail-toggle")]
        screenshot = self.artifacts / "native-detail-panel.png" if self.artifacts else None
        details = self.replay(route, until=5.8, size="960x640", theme=theme, snap=screenshot)
        self.expect_rendered(details, key="detail-panel")
        panel = self._settled_rect(details, "detail-panel")
        grid = self._settled_rect(details, "data-grid-scroll")
        viewport_width, viewport_height = details["viewport"]
        self.assertGreaterEqual(panel[0], grid[0] + grid[2] - 1.0)
        self.assertGreaterEqual(panel[0], 0)
        self.assertGreaterEqual(panel[1], 0)
        self.assertLessEqual(panel[0] + panel[2], viewport_width)
        self.assertLessEqual(panel[1] + panel[3], viewport_height)
        self.expect_rendered(details, text="fixture-ada", within="detail-panel")
        self.expect_rendered(details, text="customer_name", within="detail-panel")
        detail_keys = sorted(
            node.get("key")
            for node in details["elements"]
            if str(node.get("key", "")).startswith("detail-")
        )
        self.assertTrue(
            visible(details, key="detail-field-presentation-id"),
            f"Detail panel content keys: {detail_keys}",
        )

        opened = self.replay(
            [*route, tap(5.8, "detail-field-presentation-id")],
            until=6.5,
            size="960x640",
            theme=theme,
        )
        self.expect_rendered(opened, key="column-presentation-dialog")
        self.expect_rendered(
            opened,
            text="Display…",
            within="detail-field-presentation-id",
        )

        cancelled = self.replay(
            [*route, tap(5.8, "detail-field-presentation-id"), key(6.5, "Escape")],
            until=7.2,
            size="960x640",
            theme=theme,
        )
        self.assertFalse(visible(cancelled, key="column-presentation-dialog"))
        self.assertTrue(visible(cancelled, key="detail-panel"))
        self.assertTrue(
            any(
                node.get("key") == "detail-field-presentation-id"
                and node.get("focused")
                and not node.get("exiting")
                for node in cancelled["elements"]
            ),
            "Escape restores focus to the detail field action",
        )
        self.assertEqual(settings_path.read_bytes(), original)

    def test_detail_presentation_refresh_retires_a_physically_removed_column(self):
        settings, _ = self._column_presentation_fixture()
        settings_before = settings.read_bytes()
        source = self.db.as_uri() + "?mode=ro"

        def inspect():
            with closing(sqlite3.connect(source, uri=True)) as db:
                return (
                    [row[1] for row in db.execute("PRAGMA table_info(customers)")],
                    db.execute("SELECT id, customer_name FROM customers ORDER BY id").fetchall(),
                )

        columns, rows_before = inspect()
        self.assertEqual(columns, ["id", "customer_name", "joined_on"])
        after_fixture_drop = []

        def drop_fixture_column():
            # This is the test's disposable database and only this explicit
            # fixture operation changes its schema. No user database is read.
            self.assertEqual(inspect(), (columns, rows_before))
            self.assertEqual(settings.read_bytes(), settings_before)
            with closing(sqlite3.connect(self.db)) as db, db:
                db.execute("ALTER TABLE customers DROP COLUMN joined_on")
            self.assertEqual(inspect(), (["id", "customer_name"], rows_before))
            after_fixture_drop.append(self.db.read_bytes())

        old = "detail-field-presentation-joined_on"
        live = "detail-field-presentation-id"
        dialog = "column-presentation-dialog"
        route = [
            *OPEN, tap(4.3, "cell-0-0"), tap(4.9, "content-toolbar-detail-toggle"),
            tap(5.9, old), key(6.8, "Escape"),
            {"t": 7.4, "type": "mark", "name": "drop-fixture-column"},
            tap(8.0, "table-data-refresh"),
            tap(9.4, "cell-0-0"), tap(10.0, "content-toolbar-detail-toggle"),
            tap(11.0, live),
        ]
        tree = self.replay(
            route, until=11.8, size="960x640", theme=THEME,
            checkpoints=(6.5, 7.2, 10.8),
            marker_callbacks={"drop-fixture-column": drop_fixture_column},
            snap=self.artifacts / "detail-presentation-after-removed-column.png" if self.artifacts else None,
        )
        snapshots = [
            json.loads((self.root / f"tree.{i}.json").read_text(encoding="utf-8"))
            for i in range(3)
        ]
        opened, closed, refreshed = snapshots
        self.expect_rendered(opened, key=dialog)
        self.expect_rendered(opened, key=old)
        self.assertFalse(visible(closed, key=dialog))
        self.assertTrue(visible(closed, key=old))
        self.assertFalse(visible(refreshed, key=dialog))
        self.expect_rendered(refreshed, key="detail-panel")
        self.expect_rendered(refreshed, key=live)
        self.assertFalse(visible(refreshed, key=old))
        self.assertFalse(visible(refreshed, text="joined_on", within="detail-panel"))
        self.expect_rendered(tree, key=dialog)
        self.assertFalse(visible(tree, key=old))
        self.assertEqual(inspect(), (["id", "customer_name"], rows_before))
        self.assertEqual(settings.read_bytes(), settings_before)
        self.assertEqual(len(after_fixture_drop), 1)
        self.assertEqual(self.db.read_bytes(), after_fixture_drop[0])
        if self.artifacts:
            for name, snapshot in zip(("opened", "closed", "refreshed"), snapshots):
                (self.artifacts / f"detail-presentation-removed-column-{name}.tree.json").write_text(
                    json.dumps(snapshot, ensure_ascii=False), encoding="utf-8"
                )

    def test_real_detail_and_grid_share_the_active_column_presentation(self):
        """Same real SQLite field, actual Detail Display saves, raw and NULL stay raw."""
        settings_path, initial = self._column_presentation_fixture()
        route = [*OPEN, tap(4.3, "cell-0-0"), tap(4.9, "content-toolbar-detail-toggle")]
        options = {"size": "1440x900", "theme": THEME, "fps": 15, "timeout": 180}
        formatted = "12/21/2026, 10:11:12 AM GMT+0"
        offer = "detail-field-presentation-joined_on"

        def rows():
            with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
                return db.execute("SELECT id, joined_on FROM customers ORDER BY id").fetchall()

        original = [(1, RAW_TIMESTAMP), (2, None)]
        self.assertEqual(rows(), original)
        config = settings_path.read_bytes()
        before = self.replay(route, until=5.8, **options,
                             snap=self.artifacts / "detail-value-inherited.png" if self.artifacts else None)
        self.expect_rendered(before, text=formatted, within="cell-0-2")
        self.expect_rendered(before, key="detail-owned-field-2-text", text=formatted)
        self.assertNotEqual(formatted, RAW_TIMESTAMP)
        self.assertEqual(settings_path.read_bytes(), config)

        # Exact size/theme of the original Grid/Detail real mismatch receipt.
        narrow = self.replay(route, until=5.8, **{**options, "size": "960x640"},
                             snap=self.artifacts / "detail-value-inherited-960.png" if self.artifacts else None)
        self.expect_rendered(narrow, text=formatted, within="cell-0-2")
        self.expect_rendered(narrow, key="detail-owned-field-2-text", text=formatted)
        self.assertEqual(settings_path.read_bytes(), config)
        self.assertEqual(rows(), original)

        def save_mode(mode):
            return [
                *route, tap(5.9, offer),
                tap(6.6, f"column-presentation-mode-item-{mode}"),
                tap(7.2, "column-presentation-save"),
            ]

        raw = self.replay(save_mode(1), until=8.5, **options,
                          snap=self.artifacts / "detail-value-raw.png" if self.artifacts else None)
        self.assertFalse(visible(raw, key="column-presentation-dialog"))
        self.expect_rendered(raw, text=RAW_TIMESTAMP, within="cell-0-2")
        self.expect_rendered(raw, key="detail-owned-field-2-text", text=RAW_TIMESTAMP)
        self.assertFalse(visible(raw, key="pending-changes-bar"))
        self.assertEqual(rows(), original)
        stored_raw = json.loads(settings_path.read_text(encoding="utf-8"))
        overrides = stored_raw["valuePresentation"]["columnOverrides"]
        matching = [(key, value) for key, value in overrides.items()
                    if json.loads(key)[0] == "e2e-sqlite" and json.loads(key)[-1] == "joined_on"]
        self.assertEqual(len(matching), 1)
        self.assertEqual(matching[0][1], {"mode": "raw"})
        self.assertEqual(stored_raw["ui"], initial["ui"])
        self.assertEqual(stored_raw["columnPresentationFixture"], initial["columnPresentationFixture"])

        inherited = self.replay(save_mode(0), until=8.5, **options)
        self.assertFalse(visible(inherited, key="column-presentation-dialog"))
        self.expect_rendered(inherited, text=formatted, within="cell-0-2")
        self.expect_rendered(inherited, key="detail-owned-field-2-text", text=formatted)
        final = json.loads(settings_path.read_text(encoding="utf-8"))
        self.assertEqual(final["valuePresentation"].get("columnOverrides", {}), {})
        self.assertEqual(final["valuePresentation"]["renderers"], initial["valuePresentation"]["renderers"])
        self.assertEqual(final["ui"], initial["ui"])
        self.assertEqual(final["columnPresentationFixture"], initial["columnPresentationFixture"])
        self.assertEqual(rows(), original)

        null = self.replay([*route, tap(6.2, "cell-1-0")], until=7.2, **options)
        self.expect_rendered(null, text="NULL", within="cell-1-2")
        self.expect_rendered(null, key="detail-owned-field-2-null", text="NULL")
        self.assertFalse(visible(null, key="pending-changes-bar"))
        self.assertEqual(rows(), original)

    def test_native_column_presentation_persists_raw_and_inherit_as_a_single_column_update(self):
        settings_path, initial = self._column_presentation_fixture()
        actions = [
            *self._open_header_dialog(),
            tap(5.9, "column-presentation-mode-item-1"),
            tap(6.5, "column-presentation-save"),
        ]
        saved = self.replay(actions, until=7.5, size="960x640", theme=THEME)
        self.assertFalse(visible(saved, key="column-presentation-dialog"))
        self.expect_rendered(saved, text=RAW_TIMESTAMP, within="cell-0-2")
        document = json.loads(settings_path.read_text(encoding="utf-8"))
        self.assertEqual(document["ui"], initial["ui"])
        self.assertEqual(document["columnPresentationFixture"], initial["columnPresentationFixture"])
        presentation = document["valuePresentation"]
        self.assertEqual(presentation["version"], 1)
        self.assertEqual(presentation["renderers"], initial["valuePresentation"]["renderers"])
        overrides = presentation["columnOverrides"]
        selected = [
            (key, value) for key, value in overrides.items()
            if json.loads(key)[0] == "e2e-sqlite" and json.loads(key)[-1] == "joined_on"
        ]
        self.assertEqual(len(selected), 1)
        self.assertEqual(selected[0][1], {"mode": "raw"})

        inherited = self.replay(
            [
                *OPEN,
                header_menu(4.8, 2),
                tap(5.45, "table-column-freeze-item3"),
                tap(5.9, "column-presentation-mode-item-0"),
                tap(6.5, "column-presentation-save"),
            ],
            until=7.5,
            size="960x640",
            theme=THEME,
        )
        self.assertFalse(visible(inherited, key="column-presentation-dialog"))
        self.assertFalse(visible(inherited, text=RAW_TIMESTAMP, within="cell-0-2"))
        self.assertTrue(cell_texts(saved, "cell-0-2"))
        self.assertTrue(cell_texts(inherited, "cell-0-2"))
        self.assertNotEqual(cell_texts(saved, "cell-0-2"), cell_texts(inherited, "cell-0-2"))
        final = json.loads(settings_path.read_text(encoding="utf-8"))
        self.assertEqual(final["valuePresentation"].get("columnOverrides", {}), {})
        self.assertEqual(final["ui"], initial["ui"])
        self.assertEqual(final["columnPresentationFixture"], initial["columnPresentationFixture"])

    def _raw_presentation_fixture(self):
        for name in ("HOME", "TMPDIR"):
            home = self.root / name
            home.mkdir(mode=0o700)
            self.env[name] = str(home)
        settings, _ = self._column_presentation_fixture()
        profiles = json.loads(self.store.read_text())
        profiles["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profiles))
        return settings, settings.read_bytes(), self.db.read_bytes()

    def _assert_presented_raw_witness(self, tree):
        self.expect_rendered(tree, key="cell-0-2")
        labels = cell_texts(tree, "cell-0-2")
        self.assertTrue(labels, "the actual timestamp cell has a visible label")
        self.assertNotIn(RAW_TIMESTAMP, labels, "the actual visible label is formatted, not raw")

    def test_native_column_presentation_copy_paste_preserves_raw_timestamp(self):
        settings, original, db = self._raw_presentation_fixture()
        # No injected clipboard text: only real native Copy and keyboard Paste.
        actions = [*OPEN, {"t":5.3,"type":"secondary-click","key":"cell-0-2"},
                   tap(5.95,"table-cell-context-item0"), tap(7.0,"conn-toolbar-new-query"),
                   tap(8.0,"sql-editor-scroll"), key(8.3,"a",cmd=True), key(8.6,"v",cmd=True)]
        pasted = self.replay(actions, until=10.1, size="1440x900", theme="light", checkpoints=(4.9, 5.8))
        displayed = json.loads((self.root / "tree.0.json").read_bytes())
        menu = json.loads((self.root / "tree.1.json").read_bytes())
        if self.artifacts:
            for name, i in (("copy-formatted", 0), ("copy-menu", 1)):
                (self.artifacts / f"{self._testMethodName}-{name}.tree.json").write_bytes(
                    (self.root / f"tree.{i}.json").read_bytes(),
                )
        self._assert_presented_raw_witness(displayed)
        self.expect_rendered(menu, text="Copy", within="table-cell-context-menu")
        self.expect_rendered(pasted, text=RAW_TIMESTAMP, within="sql-editor-scroll")
        self.assertFalse((self.root / "query-history.json").exists(), "Copy and Paste do not execute SQL")
        self.assertEqual(settings.read_bytes(), original)
        self.assertEqual(self.db.read_bytes(), db)

    def test_native_column_presentation_csv_export_preserves_raw_timestamp(self):
        settings, original, db = self._raw_presentation_fixture()
        route = [*OPEN, {"t":5.2,"type":"secondary-click","key":"tree-table-customers"}]
        menu = self.replay(route, until=6.0, size="1440x900", theme="light")
        self._assert_presented_raw_witness(menu)
        export_items = [n["key"] for n in menu["elements"]
                        if (n.get("key") or "").startswith("navigator-table-structure-item")
                        and visible(menu, text="Export Data", within=n["key"])]
        self.assertEqual(len(export_items), 1)
        path = self.root / "presented-source.csv"
        steps = [*route, tap(6.2, export_items[0]),
                 tap(8.8,"content-view-export-dialog-confirm"),
                 {"t":9.6,"type":"file-dialog","path":str(path)}]
        exported = self.replay(steps, until=12.0, size="1440x900", theme="light")
        self.expect_rendered(exported, key="content-view-export-dialog-success")
        self.assertTrue(path.is_file(), "real Native export creates the file")
        with path.open(newline="", encoding="utf-8") as file:
            rows = list(csv.reader(file))
        self.assertEqual(rows, [["id", "customer_name", "joined_on"],
                               ["1", "fixture-ada", RAW_TIMESTAMP], ["2", "fixture-lin", ""]])
        if self.artifacts:
            (self.artifacts / f"{self._testMethodName}.csv").write_bytes(path.read_bytes())
        self.assertEqual(settings.read_bytes(), original)
        self.assertEqual(self.db.read_bytes(), db)
