"""Real MongoDB browsing in the optional Native document workbench."""

import argparse
from contextlib import closing
import json
import os
from pathlib import Path
import socket
import subprocess
from time import monotonic, sleep
import unittest

from bson import ObjectId
from pymongo import MongoClient
from pymongo.errors import ConnectionFailure

import run as native
from scenarios import tap, visible

THEME = os.environ.get("DATAZEN_NATIVE_THEME", "light")


def query_steps(at, command):
    return [
        tap(at, "doc-view-query-editor"),
        {"t": at + .2, "type": "key", "name": "a", "cmd": True},
        {"t": at + .4, "type": "paste", "text": json.dumps(command, indent=2)},
        {"t": at + .7, "type": "key", "name": "Enter", "cmd": True},
    ]


class DocumentBrowsingJourney(native.NativeJourneys):
    def test_reads_and_filters_the_selected_collection(self):
        self.run_mongo(self.browse)

    def test_writes_only_the_selected_document(self):
        self.run_mongo(self.write_document)

    def test_captures_document_workbench_layouts_for_selected_theme(self):
        self.run_mongo(self.capture_layouts)

    def run_mongo(self, journey):
        data = self.root / "mongo"
        data.mkdir()
        with socket.socket() as listener:
            listener.bind(("127.0.0.1", 0))
            port = listener.getsockname()[1]
        with (self.root / "mongo.log").open("wb") as log, subprocess.Popen([
            str(MONGOD), "--bind_ip", "127.0.0.1", "--port", str(port), "--dbpath", str(data),
        ], stdout=log, stderr=subprocess.STDOUT) as server:
            try:
                with closing(MongoClient("127.0.0.1", port, serverSelectionTimeoutMS=450)) as client:
                    self.wait_for_server(client, server)
                    journey(client, port)
            finally:
                if server.poll() is None:
                    server.terminate()
                    try:
                        server.wait(timeout=15)
                    except subprocess.TimeoutExpired:
                        server.kill()
                        server.wait()

    def wait_for_server(self, client, server):
        deadline = monotonic() + 20
        while True:
            try:
                client.admin.command("ping")
                return
            except ConnectionFailure:
                self.assertIsNone(server.poll(), "the disposable MongoDB process exited")
                self.assertLess(monotonic(), deadline, "the disposable MongoDB process did not bind")
                sleep(.1)

    def write_ui_settings(self):
        path = self.root / "settings.json"
        path.write_text(json.dumps({"ui": {"language": "en", "themeMode": THEME}}))

    def browse(self, client, port):
        self.write_ui_settings()
        first = client["rune_docs_a"]
        second = client["rune_docs_b"]
        first["browse_entry"].insert_one({"_id": "entry", "title": "open-collection"})
        first["orders"].insert_many([
            {"_id": "alpha", "title": "first-db-paid", "state": "paid"},
            {"_id": "beta", "title": "first-db-unpaid", "state": "unpaid"},
        ])
        second["orders"].insert_many([
            {"_id": "alpha", "title": "second-db-paid", "state": "paid"},
            {"_id": "beta", "title": "second-db-extra-paid", "state": "paid"},
        ])
        first.customers.insert_many([
            {"_id": "alpha", "name": "first-db-customer", "parent": "root"},
            {"_id": "root", "name": "first-db-parent"},
        ])
        second.customers.insert_many([
            {"_id": "alpha", "name": "second-db-customer", "parent": "root"},
            {"_id": "root", "name": "second-db-parent"},
        ])
        first.foreign_only.insert_one({"_id": "alpha"})
        self.write_profile(port, read_only=True)
        steps = [
            tap(.5, "conn-open-mongo-fixture"),
            {"t": 2.6, "type": "wheel", "key": "navigator-connections", "dy": -220},
            tap(3.0, "tree-table-browse_entry"),
            tap(4.4, "doc-view-collection-orders"),
            tap(6.0, "doc-view-filter"), {"t": 6.3, "type": "key", "name": "a", "cmd": True},
            {"t": 6.6, "type": "paste", "text": '{"state":"paid"}'},
            tap(7.1, "doc-view-apply-filter"),
            tap(8.5, "doc-view-result-row-0"),
            tap(9.5, "doc-view-db-rune_docs_b"), tap(10.1, "doc-view-collection-orders"),
            tap(12.0, "doc-view-tab-queries"),
            tap(12.4, "doc-view-query-editor"), {"t": 12.6, "type": "key", "name": "a", "cmd": True},
            {"t": 12.8, "type": "paste", "text": "[]"},
            tap(13.1, "doc-view-query-execute"),
            *query_steps(14.0, {"database": "rune_docs_a", "collection": "orders"}),
            *query_steps(15.8, {"database": "rune_docs_b", "collection": "orders",
                                "filter": {"state": "paid"}, "limit": 1}),
            *query_steps(18.3, {"collection": "orders", "pipeline": [
                {"$facet": {"outer": [{"$facet": {"inner": [{"$out": "unexpected_output"}]}}]}},
            ]}),
            *query_steps(20.2, {"collection": "orders", "pipeline": [
                {"$facet": {"paid": [{"$match": {"state": "paid"}}, {"$count": "count"}]}},
                {"$unwind": "$paid"}, {"$project": {"paid_documents": "$paid.count"}},
            ]}),
            *query_steps(22.6, {"collection": "orders", "pipeline": [
                {"$lookup": {"from": "foreign_only", "localField": "_id",
                             "foreignField": "_id", "as": "joined"}},
            ]}),
            *query_steps(24.6, {"collection": "orders", "pipeline": [
                {"$lookup": {"from": "customers", "localField": "_id",
                             "foreignField": "_id", "as": "joined"}},
                {"$unwind": "$joined"}, {"$project": {"customer": "$joined.name"}},
            ]}),
            *query_steps(27.2, {"collection": "orders", "pipeline": [
                {"$match": {"_id": "alpha"}},
                {"$graphLookup": {"from": "customers", "startWith": "$_id",
                                  "connectFromField": "parent", "connectToField": "_id",
                                  "as": "ancestors"}},
                {"$unwind": "$ancestors"}, {"$project": {"ancestor": "$ancestors.name"}},
            ]}),
            *query_steps(29.8, {"collection": "orders", "pipeline": [
                {"$match": {"_id": "alpha"}}, {"$project": {"label": "$title"}},
                {"$unionWith": {"coll": "customers", "pipeline": [
                    {"$match": {"_id": "alpha"}}, {"$project": {"label": "$name"}},
                ]}},
            ]}),
        ]
        snapshot = native.ARTIFACTS / "document-queries.png" if native.ARTIFACTS else None
        result = self.replay(steps, until=32.1, theme=THEME, size="960x640", snap=snapshot,
                             checkpoints=(5.6, 8.2, 9.1, 11.8, 13.8, 15.5, 18.0, 19.9, 22.3, 24.3, 27.0, 29.6))
        (original, filtered, detail, switched, invalid_query, wrong_scope,
         find_result, unsafe_pipeline, facet_result, missing_collection, lookup_result, graph_result) = [
            json.loads((self.root / f"tree.{i}.json").read_bytes()) for i in range(12)
        ]
        self.expect_rendered(original, key="doc-view-selection", text="rune_docs_a.orders")
        self.expect_rendered(original, text="first-db-paid")
        self.expect_rendered(original, text="first-db-unpaid")
        self.expect_rendered(filtered, text="first-db-paid")
        self.assertFalse(visible(filtered, text="first-db-unpaid"))
        self.expect_rendered(detail, key="doc-view-detail-edit")
        self.assertFalse(visible(detail, key="doc-view-detail-save"))
        self.assertFalse(visible(detail, key="doc-view-detail-delete"))
        self.expect_rendered(switched, key="doc-view-selection", text="rune_docs_b.orders")
        self.assertFalse(visible(switched, key="doc-view-detail"))
        self.expect_rendered(switched, text="second-db-paid")
        self.expect_rendered(switched, text="second-db-extra-paid")
        self.assertFalse(visible(switched, text="first-db-paid"))
        self.assertFalse(visible(switched, key="doc-view-insert"))
        self.expect_rendered(invalid_query, text="Enter a MongoDB query as a JSON object.")
        self.expect_rendered(wrong_scope, text="The query must use the selected database and collection.")
        editor = self._settled_rect(result, "doc-view-query-editor")
        query_pane = self._settled_rect(result, "doc-view-queries")
        self.assertAlmostEqual(editor[2], query_pane[2], delta=1)
        self.expect_rendered(result, key="doc-view-query-result")
        self.assertEqual(sum(visible(find_result, text=title) for title in (
            "second-db-paid", "second-db-extra-paid",
        )), 1)
        self.assertFalse(visible(find_result, text="first-db-paid"))
        self.expect_rendered(unsafe_pipeline, key="doc-view-query-error")
        self.assertFalse(visible(unsafe_pipeline, key="doc-view-query-result"))
        self.expect_rendered(facet_result, text="paid_documents", within="doc-view-query-result")
        self.expect_rendered(facet_result, text="2", within="doc-view-query-result")
        self.expect_rendered(missing_collection, key="doc-view-query-error")
        self.assertFalse(visible(missing_collection, key="doc-view-query-result"))
        for tree, expected in (
            (lookup_result, ("second-db-customer",)),
            (graph_result, ("second-db-customer", "second-db-parent")),
            (result, ("second-db-paid", "second-db-customer")),
        ):
            for value in expected:
                self.expect_rendered(tree, text=value, within="doc-view-query-result")
            self.assertFalse(visible(tree, text="first-db-customer"))
            self.assertFalse(visible(tree, text="first-db-parent"))
            self.assertFalse(visible(tree, text="first-db-paid"))
        self.assertNotIn("unexpected_output", second.list_collection_names())
        self.assertEqual(first.orders.count_documents({}), 2)
        self.assertEqual(second.orders.count_documents({}), 2)

    def capture_layouts(self, client, port):
        self.write_ui_settings()
        first = client["rune_docs_a"]
        second = client["rune_docs_b"]
        first["browse_entry"].insert_one({"_id": "entry", "title": "open-collection"})
        first["orders"].insert_many([
            {"_id": "alpha", "title": "first-db-paid", "state": "paid"},
            {"_id": "beta", "title": "first-db-unpaid", "state": "unpaid"},
        ])
        second["orders"].insert_many([
            {"_id": "alpha", "title": "second-db-paid", "state": "paid"},
            {"_id": "beta", "title": "second-db-extra-paid", "state": "paid"},
        ])
        first["customers"].insert_one({"_id": "alpha", "name": "first-db-customer"})
        second["customers"].insert_one({"_id": "alpha", "name": "second-db-customer"})
        self.write_profile(port, read_only=True)
        actions = [
            tap(.5, "conn-open-mongo-fixture"),
            {"t": 2.6, "type": "wheel", "key": "navigator-connections", "dy": -220},
            tap(3.0, "tree-table-browse_entry"),
            tap(4.4, "doc-view-collection-orders"),
            tap(6.5, "doc-view-result-row-0"),
        ]
        for size in ("960x640", "1440x900"):
            snapshot = native.ARTIFACTS / f"native-documents-{THEME}-{size}.png" if native.ARTIFACTS else None
            tree = self.replay(
                actions,
                until=10.5,
                theme=THEME,
                size=size,
                snap=snapshot,
                checkpoints=(5.6, 7.5, 10.1),
            )
            self.expect_rendered(tree, key="doc-view-selection", text="rune_docs_a.orders")
            self.expect_rendered(tree, key="doc-view-db-rune_docs_b")
            self.expect_rendered(tree, key="doc-view-collection-customers")
            self.expect_rendered(tree, key="doc-view-detail-edit")
            detail_editor = self._settled_rect(tree, "doc-view-detail-edit")
            self.assertAlmostEqual(
                detail_editor[1] + detail_editor[3], tree["viewport"][1] - 40.0, delta=1.0
            )
            self.assertTrue(
                any(
                    item.get("text") == "Documents"
                    and "/tab-strip/tab-" in item.get("path", "")
                    and not item.get("exiting")
                    for item in tree.get("elements", [])
                ),
                "Native document workspace tab should use the active UI language",
            )
            for key in (
                "doc-view-databases",
                "doc-view-collections",
                "doc-view-selection",
                "doc-view-detail-title",
            ):
                element = next(
                    item for item in tree.get("elements", []) if item.get("key") == key
                )
                self.assertNotEqual(element.get("color"), "#ffffffff", key)
            expected_text_color = "#e6eaf2ff" if THEME == "dark" else "#26364dff"
            self.assertEqual(
                next(
                    item for item in tree.get("elements", [])
                    if item.get("key") == "doc-view-selection"
                ).get("color"),
                expected_text_color,
            )
            self.assertEqual(
                next(
                    item for item in tree.get("elements", [])
                    if item.get("key") == "doc-view-detail-json"
                ).get("color"),
                expected_text_color,
            )
            accessibility = tree.get("accessibility", {})

            def find_accessible(node, key):
                if isinstance(node, dict):
                    if node.get("key") == key:
                        return node
                    for child in node.values():
                        found = find_accessible(child, key)
                        if found is not None:
                            return found
                elif isinstance(node, list):
                    for child in node:
                        found = find_accessible(child, key)
                        if found is not None:
                            return found
                return None

            row = find_accessible(accessibility, "doc-view-result-row-0")
            detail = find_accessible(accessibility, "doc-view-detail-edit")
            self.assertIn("first-db-paid", row.get("name", "") if row else "")
            self.assertIn("first-db-paid", json.dumps(detail, ensure_ascii=False))
        self.assertEqual(first.orders.count_documents({}), 2)
        self.assertEqual(first.orders.find_one({"_id": "alpha"})["title"], "first-db-paid")


    def write_profile(self, port, *, read_only):
        self.store.write_text(json.dumps({"connections": [{
            "id": "mongo-fixture", "name": "Rune document fixture", "databaseType": "mongodb",
            "host": "127.0.0.1", "port": port, "database": "rune_docs_a", "readOnly": read_only,
            "connectionTimeout": 6, "maxPoolSize": 3,
        }]}), encoding="utf-8")

    def write_document(self, client, port):
        first = client["rune_docs_a"]
        second = client["rune_docs_b"]
        document_id = ObjectId("507f1f77bcf86cd799439011")
        first["browse_entry"].insert_one({"_id": "entry"})
        first.orders.insert_one({"_id": document_id, "title": "original"})
        second.orders.insert_one({"_id": document_id, "title": "other-database"})
        self.write_profile(port, read_only=False)

        def draft(start, document):
            return [tap(start, "doc-view-detail-edit"),
                    {"t": start + .25, "type": "key", "name": "a", "cmd": True},
                    {"t": start + .5, "type": "paste", "text": json.dumps(document)}]

        def verify_update_and_cancel():
            self.assertEqual(first.orders.find_one({"_id": document_id}), {"_id": document_id, "title": "updated"})
            self.assertEqual(first.orders.find_one({"_id": "new-document"})["title"], "inserted")
            self.assertEqual(second.orders.find_one({"_id": document_id})["title"], "other-database")

        final = self.replay([
            tap(.5, "conn-open-mongo-fixture"), tap(3.0, "tree-table-browse_entry"),
            tap(4.4, "doc-view-collection-orders"),
            tap(5.8, "doc-view-insert"), *draft(6.3, {"_id": "new-document", "title": "inserted", "shipping": "batch"}),
            tap(7.5, "doc-view-detail-insert"),
            tap(8.9, "doc-view-result-row-0"), *draft(9.5, {"_id": "wrong", "title": "must-not-write"}),
            tap(10.7, "doc-view-detail-save"),
            *draft(11.8, {"_id": {"$oid": str(document_id)}, "title": "updated", "shipping": None}),
            tap(13.1, "doc-view-detail-save"),
            tap(14.5, "doc-view-result-row-0"), tap(15.1, "doc-view-detail-delete"),
            tap(15.9, "confirm-dialog-cancel"),
            {"t": 16.4, "type": "mark", "name": "cancelled-delete"},
            tap(17.1, "doc-view-detail-delete"), tap(18.0, "confirm-dialog-ok"),
        ], until=20.0, size="1440x900", theme=THEME, checkpoints=(11.3,),
            marker_callbacks={"cancelled-delete": verify_update_and_cancel})
        error = json.loads((self.root / "tree.0.json").read_bytes())
        self.expect_rendered(error, key="doc-view-detail-error")
        self.expect_rendered(final, text="inserted")
        self.assertFalse(visible(final, text="updated"))
        self.assertIsNone(first.orders.find_one({"_id": document_id}))
        self.assertEqual(first.orders.count_documents({}), 1)
        self.assertEqual(second.orders.find_one({"_id": document_id})["title"], "other-database")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--mongod", required=True, type=Path)
    parser.add_argument("--artifacts", type=Path)
    parser.add_argument("--layout-only", action="store_true")
    args = parser.parse_args()
    MONGOD = args.mongod.resolve(strict=True)
    native.BINARY = args.binary.resolve(strict=True)
    native.ARTIFACTS = args.artifacts
    if native.ARTIFACTS:
        native.ARTIFACTS.mkdir(parents=True, exist_ok=True)
    tests = (
        ("test_captures_document_workbench_layouts_for_selected_theme",)
        if args.layout_only
        else (
            "test_reads_and_filters_the_selected_collection",
            "test_writes_only_the_selected_document",
            "test_captures_document_workbench_layouts_for_selected_theme",
        )
    )
    suite = unittest.TestSuite(DocumentBrowsingJourney(name) for name in tests)
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    raise SystemExit(0 if result.wasSuccessful() else 1)
