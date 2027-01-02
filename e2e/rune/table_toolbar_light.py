#!/usr/bin/env python3
"""Exercise the shared table toolbar with real SQLite, saved views and a loopback model."""

import argparse
from contextlib import closing
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import sqlite3
from threading import Thread
from time import sleep
import unittest

from ai_write_approval import fill
from database_view_light import DatabaseViewJourney, CONNECT
from offline import key
import run as native
from scenarios import tap, visible


OPEN = [CONNECT, tap(3.2, "tree-table-customer_view")]
SAVED = "named-view-trigger"
CONFIRM = "confirm-dialog-ok"


class Model(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        body = self.rfile.read(int(self.headers["Content-Length"]))
        if (self.path != "/v1/chat/completions"
                or self.headers.get("Authorization") != "Bearer fixture-model-key"
                or any(secret in body for secret in
                       (b"fixture-ada", b"fixture-lin", b"customers.sqlite", b"fixture-model-key"))):
            self.send_error(400)
            return
        request = json.loads(body)
        prompt = next(message["content"] for message in request["messages"] if message["role"] == "user")
        system = next(message["content"] for message in request["messages"] if message["role"] == "system")
        if request.get("tools") or "customer_id" not in system or "label" not in system:
            self.send_error(422)
            return
        self.server.prompts.append(prompt)
        if "unavailable" in prompt:
            self.send_error(401)
            return
        if "switch ownership" in prompt:
            # Leave the provider reply outstanding while the user selects a
            # different table. Only this isolated local fixture is delayed.
            sleep(2)
        column = "missing_column" if "missing column" in prompt else "customer_id"
        answer = json.dumps([{"column": column, "operator": "eq", "value": 2}])
        payload = json.dumps({"id": "fixture", "model": "fixture", "choices": [
            {"message": {"role": "assistant", "content": answer}, "finish_reason": "stop"}
        ], "usage": {"prompt_tokens": 20, "completion_tokens": 10, "total_tokens": 30}}).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)


class ToolbarJourney(DatabaseViewJourney):
    def setUp(self):
        super().setUp()
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("DROP VIEW customer_view")
            db.execute("CREATE VIEW customer_view AS SELECT id AS customer_id, customer_name AS label FROM customers")
        self.records = self.root / "named_views.json"

    def record(self, name, *, identity="", value=2, default=False):
        return {
            "id": identity, "name": name,
            "scope": {"connectionId": "e2e-sqlite", "database": "main", "schema": "main", "table": "customer_view"},
            "filters": [{"column": "customer_id", "operator": "eq", "value": value}],
            "filterLogic": "and", "sorts": [], "visibleColumns": None, "columnOrder": None,
            "rawWhere": None, "isDefault": default, "createdAt": "2026-12-07T00:00:00Z",
        }

    def test_saved_view_saves_and_reapplies_real_grid_state(self):
        for size in ("960x640", "700x560"):
            with self.subTest(size=size):
                if self.records.exists():
                    self.records.unlink()
                create = [*OPEN, *fill(4.7, "table-quick-filter", "customer_id = 2"), key(5.4, "Enter"),
                          tap(6.25, SAVED), tap(6.95, "named-view-save-as"),
                          *fill(7.65, "named-view-name-input", "Only Lin"), key(8.3, "Enter")]
                recorded = self.capture("saved-list", create, size=size, until=9.45)
                record, = json.loads(self.records.read_text())
                self.assertEqual(record["name"], "Only Lin")
                self.assertEqual(record["scope"], self.record("Only Lin")["scope"])
                self.assertEqual(record["filters"], self.record("Only Lin")["filters"])
                self.expect_rendered(recorded, text="Only Lin", within="named-view-panel")
                applied = self.capture("saved-applied", [*OPEN, tap(4.7, SAVED),
                    tap(5.55, "named-view-apply-" + record["id"])], size=size, until=6.6)
                self.expect_rendered(applied, text="fixture-lin", within="cell-0-1")
                self.assertFalse(visible(applied, key="cell-1-1"))
                self.assertFalse(visible(applied, key="named-view-panel"))
                self.assertFalse(visible(applied, key="commit-staged"))
                self.expect_rendered(applied, key="filter-body")
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute("SELECT id FROM customers ORDER BY id").fetchall(), [(1,), (2,)])

    def test_saved_view_rename_default_file_roundtrip_and_delete(self):
        self.records.write_text(json.dumps([
            self.record("Only Lin", identity="lin"),
            self.record("Only Ada", identity="ada", value=1, default=True),
        ]))
        opened = [*OPEN, tap(4.7, SAVED)]
        export = self.root / "exported-views.json"
        transfer = [*opened, tap(5.6, "named-view-export"),
                    {"t": 6.3, "type": "file-dialog", "path": str(export)}]
        self.replay(transfer, size="700x560", until=7.4)
        payload = json.loads(export.read_text())
        self.assertEqual({record["id"] for record in payload["views"]}, {"lin", "ada"})
        imported = self.capture("saved-imported", [*opened, tap(5.6, "named-view-import"),
            {"t": 6.3, "type": "file-dialog", "path": str(export)}], size="700x560", until=7.4)
        self.expect_rendered(imported, text="Only Lin (2)", within="named-view-panel")
        records = json.loads(self.records.read_text())
        self.assertEqual(len({item["id"] for item in records}), 4)
        self.assertEqual([item["id"] for item in records if item["isDefault"]], ["ada"])

        rename = [*opened, tap(5.6, "named-view-rename-lin"),
                  *fill(6.25, "named-view-rename-input", "Only Ada"), key(6.95, "Enter")]
        reviewed = self.capture("saved-overwrite", rename, size="700x560", until=7.6)
        self.expect_rendered(reviewed, key="named-view-confirm")
        self.assertEqual(json.loads(self.records.read_text()), records)
        self.replay([*rename, tap(7.65, CONFIRM)], size="700x560", until=8.6)
        records = json.loads(self.records.read_text())
        self.assertNotIn("lin", [item["id"] for item in records])
        self.assertEqual(next(item for item in records if item["id"] == "ada")["filters"][0]["value"], 2)

        self.replay([*opened, tap(5.6, "named-view-set-default-ada")], size="700x560", until=6.6)
        records = json.loads(self.records.read_text())
        self.assertEqual([item["id"] for item in records if item["isDefault"]], ["ada"])
        delete = [*opened, tap(5.6, "named-view-delete-ada")]
        cancelled = self.replay([*delete, key(6.3, "Escape")], size="700x560", until=7.15)
        self.assertEqual(json.loads(self.records.read_text()), records)
        self.assertFalse(visible(cancelled, key="named-view-confirm"))
        self.replay([*delete, tap(6.3, CONFIRM)], size="700x560", until=7.15)
        self.assertNotIn("ada", [item["id"] for item in json.loads(self.records.read_text())])

    def assert_dialog_focus(self, tree, target):
        self.assertTrue(
            any(node.get("key") == target and node.get("focused") and not node.get("exiting")
                for node in tree["elements"]),
            f"Expected keyboard focus on {target}",
        )

    def check_named_view_confirmation(self, *, overwrite):
        source = self.record("Only Lin", identity="lin")
        target = self.record("Only Ada", identity="ada", value=1)
        other_scope = self.record("Only Ada", identity="other")
        other_scope["scope"]["table"] = "customers"
        opened = [*OPEN, tap(4.7, SAVED)]
        if overwrite:
            opener = "named-view-rename-lin"
            actions = [*opened, tap(5.6, opener),
                       *fill(6.25, "named-view-rename-input", "Only Ada"), key(6.95, "Enter")]
            review_at = 7.55
            confirm_focus = "named-view-rename-ada"
            screenshot = "r48-overwrite"
            message = "A view with this name already exists for this table"
        else:
            opener = "named-view-delete-ada"
            actions = [*opened, tap(5.6, opener)]
            review_at = 6.2
            confirm_focus = "named-view-save-as"
            screenshot = "r49-delete"
            message = 'Delete the saved view "Only Ada"?'

        def database_contents():
            with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as database:
                return tuple(database.iterdump())

        for size in ("960x640", "700x560"):
            with self.subTest(size=size):
                self.records.write_text(json.dumps([source, target, other_scope]))
                before = self.records.read_bytes()
                db_before = database_contents()
                review = self.capture(screenshot, actions, size=size, until=review_at)
                self.expect_rendered(review, key="named-view-confirm")
                self.expect_rendered(review, text=message, within="named-view-confirm")
                self.assertFalse(visible(review, key="named-view-panel"))
                self.assert_dialog_focus(review, "named-view-confirm-close")
                left, top, width, height = self._settled_rect(review, "named-view-confirm")
                window_width, window_height = map(int, size.split("x"))
                self.assertAlmostEqual(left + width / 2, window_width / 2, delta=1)
                self.assertAlmostEqual(top + height / 2, window_height / 2, delta=1)
                self.assertAlmostEqual(width, 512, delta=1)
                self.assertAlmostEqual(height, 170, delta=4)
                cancel_rect = self._settled_rect(review, "confirm-dialog-cancel")
                ok_rect = self._settled_rect(review, CONFIRM)
                self.assertAlmostEqual(cancel_rect[1], ok_rect[1], delta=1)
                self.assertLessEqual(cancel_rect[0] + cancel_rect[2], ok_rect[0])
                self.assertEqual(self.records.read_bytes(), before)

                for cancel in (key(review_at, "Escape"), tap(review_at, "confirm-dialog-cancel")):
                    dismissed = self.replay([*actions, cancel], size=size, until=review_at + .85)
                    self.assertFalse(visible(dismissed, key="named-view-confirm"))
                    self.assert_dialog_focus(dismissed, opener)
                    self.assertEqual(self.records.read_bytes(), before)

                confirmed = self.replay([*actions, key(review_at, "Tab"),
                                         key(review_at + .3, "Tab"), key(review_at + .6, "Enter")],
                                        size=size, until=review_at + 1.65)
                self.assertFalse(visible(confirmed, key="named-view-confirm"))
                self.assert_dialog_focus(confirmed, confirm_focus)
                records = {record["id"]: record for record in json.loads(self.records.read_text())}
                self.assertEqual(set(records), {"ada", "other"} if overwrite else {"lin", "other"})
                if overwrite:
                    self.assertEqual(records["ada"]["name"], "Only Ada")
                    self.assertEqual(records["ada"]["filters"], source["filters"])
                self.assertEqual(records["other"]["scope"], other_scope["scope"])
                self.assertEqual(records["other"]["filters"], other_scope["filters"])
                self.assertEqual(database_contents(), db_before)

        self.records.write_text(json.dumps([source, target, other_scope]))
        after_external_change = json.dumps([source, other_scope])
        marker = {"t": review_at, "type": "mark", "key": "named-view-confirm", "name": "stale-target"}
        rejected = self.replay([*actions, marker, tap(review_at + .5, CONFIRM)],
                               marker_callbacks={"stale-target": lambda: self.records.write_text(after_external_change)},
                               size="700x560", until=review_at + 1.55)
        self.expect_rendered(rejected, key="named-view-error", text="The selected relation is no longer current.")
        self.assert_dialog_focus(rejected, "named-view-retry")
        self.assertEqual(self.records.read_text(), after_external_change)
        self.assertEqual(database_contents(), db_before)

    def test_saved_view_overwrite_confirmation_and_focus(self):
        self.check_named_view_confirmation(overwrite=True)

    def test_saved_view_delete_confirmation_and_focus(self):
        self.check_named_view_confirmation(overwrite=False)

    def test_saved_view_scope_is_shared_with_table_data_and_import_cancels_cleanly(self):
        different_relation = self.record("Only Table Lin", identity="table-only")
        different_relation["scope"]["table"] = "customers"
        different_relation["filters"][0]["column"] = "id"
        different_relation["visibleColumns"] = ["customer_name"]
        different_relation["sorts"] = [{"column": "id", "descending": True}]
        view_record = self.record("Only View Lin", identity="view-only")
        self.records.write_text(json.dumps([different_relation, view_record]))
        before = self.records.read_bytes()
        view = [*OPEN, tap(4.7, SAVED)]
        cancelled = self.replay([*view, tap(5.6, "named-view-import"),
            {"t": 6.3, "type": "file-dialog-cancel"}], size="700x560", until=7.4)
        self.expect_rendered(cancelled, text="Only View Lin", within="named-view-panel")
        self.assertFalse(visible(cancelled, text="Only Table Lin", within="named-view-panel"))
        self.assertEqual(self.records.read_bytes(), before)

        table = [CONNECT, tap(3.2, "tree-table-customers"), tap(4.7, SAVED)]
        owned = self.replay(table, size="700x560", until=5.55)
        self.expect_rendered(owned, text="Only Table Lin", within="named-view-panel")
        self.assertFalse(visible(owned, text="Only View Lin", within="named-view-panel"))
        selected = self.replay([*table, tap(5.65, "named-view-apply-table-only")],
                               size="700x560", until=6.7)
        self.expect_rendered(selected, text="fixture-lin", within="cell-0-1")
        self.assertFalse(visible(selected, key="cell-1-1"))
        self.assertFalse(visible(selected, key="head-0"))
        self.expect_rendered(selected, text="customer_name", within="head-1")
        self.assertEqual(self.records.read_bytes(), before)

    def test_configured_ai_filter_uses_current_view_schema_and_preserves_rows_on_failure(self):
        server = ThreadingHTTPServer(("127.0.0.1", 0), Model)
        server.prompts = []
        worker = Thread(target=server.serve_forever, daemon=True)
        worker.start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        endpoint = f"http://127.0.0.1:{server.server_port}/v1"
        profile = [
            tap(.5, "rail-settings"), tap(1.3, "settings-nav-ai"),
            {"t": 1.8, "type": "wheel", "key": "settings-content", "dy": -1500},
            tap(2.5, "add-ai-model-button"),
            *fill(3.3, "ai-profile-form-name", "Local filter fixture"),
            *fill(4.1, "ai-profile-form-api-key", "fixture-model-key"),
            *fill(4.9, "ai-profile-form-endpoint", endpoint),
            *fill(5.7, "ai-profile-form-model", "fixture"),
            tap(6.5, "ai-profile-save"),
            {"t": 7.2, "type": "wheel", "key": "settings-content", "dy": -700},
        ]
        configured = self.replay(profile, until=8.0)
        self.expect_rendered(configured, key="ai-models-list")
        self.assertNotIn(b"fixture-model-key", (self.root / "ai/profiles.enc").read_bytes())
        with closing(sqlite3.connect(self.db)) as database:
            original = list(database.iterdump())

        def assert_no_database_write():
            with closing(sqlite3.connect(self.db)) as database:
                self.assertEqual(list(database.iterdump()), original)

        self.addCleanup(assert_no_database_write)
        for size in ("960x640", "700x560"):
            with self.subTest(size=size):
                expanded = [*OPEN, tap(4.65, "smart-filter-toggle")]
                before = len(server.prompts)
                request = [*expanded, *fill(5.25, "nl-filter-input-field", "Customer id equals two"),
                           key(6.1, "Enter")]
                applied = self.capture("smart-filter-applied", request, size=size, until=7.25)
                self.assertEqual(len(server.prompts), before + 1)
                self.assertGreaterEqual(self._settled_rect(applied, "nl-filter-input-field")[2], 90)
                self.expect_rendered(applied, text="fixture-lin", within="cell-0-1")
                self.assertFalse(visible(applied, key="cell-1-1"))
                self.assertFalse(visible(applied, key="commit-staged"))
                self.expect_rendered(applied, key="filter-body")
                self.expect_rendered(applied, key="nl-filter-input-parsed",
                                     text="1 filter condition(s) parsed")
                self.assertFalse(visible(applied, key="nl-filter-input-empty"))
                failed = self.capture("smart-filter-error", [*request,
                    *fill(7.35, "nl-filter-input-field", "Model unavailable"), tap(8.1, "nl-filter-input-parse"),
                ], size=size, until=9.4)
                self.expect_rendered(failed, key="nl-filter-input-error")
                self.expect_rendered(failed, text="fixture-lin", within="cell-0-1")
                self.assertFalse(visible(failed, key="cell-1-1"))
                self.assertFalse(visible(failed, key="nl-filter-input-parsed"))
                self.assertFalse(visible(failed, key="nl-filter-input-empty"))

                # The real Core normalizes a missing column to zero usable
                # conditions. This must not erase the already-applied filter
                # or leave the preceding parsed count visible.
                invalid = self.capture("smart-filter-no-usable-conditions", [*request,
                    *fill(7.35, "nl-filter-input-field", "missing column"),
                    tap(8.1, "nl-filter-input-parse"),
                ], size=size, until=9.4)
                self.expect_rendered(invalid, key="nl-filter-input-error")
                self.expect_rendered(invalid, text="The model did not return a usable filter.",
                                     within="nl-filter-input-error")
                self.expect_rendered(invalid, text="fixture-lin", within="cell-0-1")
                self.assertFalse(visible(invalid, key="cell-1-1"))
                self.assertFalse(visible(invalid, key="nl-filter-input-parsed"))
                self.assertFalse(visible(invalid, key="nl-filter-input-empty"))

                cleared = self.replay([*request, tap(7.4, "nl-filter-input-clear")], size=size, until=8.5)
                self.expect_rendered(cleared, key="smart-filter-toggle")
                self.expect_rendered(cleared, text="fixture-ada", within="cell-0-1")
                self.expect_rendered(cleared, text="fixture-lin", within="cell-1-1")
                self.assertFalse(visible(cleared, key="nl-filter-input-parsed"))
                self.assertFalse(visible(cleared, key="nl-filter-input-error"))

                # A late reply for the previous View must never populate a
                # different table or apply its conditions there.
                before = len(server.prompts)
                switched = self.capture("smart-filter-owner-switched", [
                    *expanded, *fill(5.25, "nl-filter-input-field", "switch ownership"),
                    key(6.1, "Enter"), tap(6.8, "tree-table-customers"),
                ], size=size, until=9.5)
                self.assertEqual(len(server.prompts), before + 1)
                self.expect_rendered(switched, key="smart-filter-toggle")
                self.expect_rendered(switched, text="fixture-ada", within="cell-0-1")
                self.expect_rendered(switched, text="fixture-lin", within="cell-1-1")
                self.assertFalse(visible(switched, key="nl-filter-input-parsed"))
                self.assertFalse(visible(switched, key="nl-filter-input-error"))
                self.assertFalse(visible(switched, key="commit-staged"))
                assert_no_database_write()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--artifacts", type=Path)
    args, tests = parser.parse_known_args()
    native.BINARY = args.binary.resolve(strict=True)
    if args.artifacts:
        native.ARTIFACTS = args.artifacts.resolve()
        native.ARTIFACTS.mkdir(parents=True, exist_ok=True)
    selected = [name for name in dir(ToolbarJourney) if name.startswith((
        "test_saved_view_", "test_configured_ai_filter_",
    ))]
    unittest.main(argv=[__file__, *(tests or [f"ToolbarJourney.{name}" for name in selected])], verbosity=2)
