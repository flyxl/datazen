"""Verify typed browsing and Grid/Settings export on a real disposable MySQL."""

import argparse
import csv
import json
from pathlib import Path
import sys
import unittest
from uuid import uuid4

ROOT = Path(__file__).resolve().parents[4]
sys.path.insert(0, str(ROOT / "e2e" / "rune"))
import run as harness
from offline import scroll_settings
from scenarios import tap, visible
from tcp_sql import DisposableSql


class TableTransport(harness.NativeJourneys):
    def test_mysql_inline_table_distinguishes_json_binary_and_zero_date(self):
        db = DisposableSql("mysql", self.fixture_config)
        table = "aaa_rune_mysql_typed_" + uuid4().hex[:12]
        db.query(
            f"""SET SESSION sql_mode='ALLOW_INVALID_DATES';
            CREATE TABLE {table} (
                id INT PRIMARY KEY, doc JSON, bytes BLOB,
                exact_amount DECIMAL(30,4), exact_id BIGINT UNSIGNED, day DATE
            );
            INSERT INTO {table} VALUES (1, CAST('[65,67]' AS JSON), X'4143',
                1234567890123456789012.1200, 18446744073709551615, '0000-00-00');"""
        )
        self.addCleanup(db.query, f"DROP TABLE {table}")
        actual = db.query(
            f"SELECT CAST(doc AS CHAR), CONVERT(bytes USING utf8mb4), "
            f"CAST(exact_amount AS CHAR), CAST(exact_id AS CHAR), CAST(day AS CHAR) FROM {table};"
        ).split("\t")
        actual[0] = json.dumps(json.loads(actual[0]), separators=(",", ":"))
        self.assertEqual(actual, ["[65,67]", "AC", "1234567890123456789012.1200",
                                  "18446744073709551615", "0000-00-00"])
        db.write_profile(self)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en"}, "rowCountMode": "exact"}),
            encoding="utf-8",
        )
        tree = self.replay([tap(.5, "conn-open-e2e-tcp-sql"), tap(4, f"tree-table-{table}")], until=6)
        for column, value in enumerate(actual, 1):
            self.expect_rendered(tree, text=value, within=f"cell-0-{column}")
        self.expect_rendered(tree, key="grid-filter-count", text="1 rows")
        self.expect_rendered(tree, key="grid-page-label", text="Page 1 / 1")

    def test_settings_export_streams_exact_mysql_values_without_a_default_database(self):
        db = DisposableSql("mysql", self.fixture_config)
        table = "aaa_rune_settings_export_" + uuid4().hex[:12]
        db.query(f"""CREATE TABLE {table} (id INT PRIMARY KEY, doc JSON, payload BLOB,
            amount DECIMAL(35,6), note TEXT, optional TEXT);
            INSERT INTO {table} VALUES
                (1, CAST('[65,67]' AS JSON), X'4143FF', 123456789012345678901.230000,
                    CONCAT('first',CHAR(13),'line'), NULL),
                (2, CAST('{{"ok":true}}' AS JSON), X'00220D', 0.125000, 'second', '');""")
        self.addCleanup(db.query, f"DROP TABLE {table}")
        witness = (f"SELECT id,CAST(doc AS CHAR),HEX(payload),CAST(amount AS CHAR),"
                   f"HEX(note),COALESCE(CONCAT('x',HEX(optional)),'NULL') FROM {table} ORDER BY id;")

        def stored_rows():
            return [
                {"id": int(i), "doc": json.loads(doc), "payload": bytes.fromhex(payload),
                 "amount": amount, "note": bytes.fromhex(note).decode(),
                 "optional": None if optional == "NULL" else bytes.fromhex(optional[1:]).decode()}
                for i, doc, payload, amount, note, optional in
                (line.split("\t") for line in db.query(witness).splitlines())
            ]

        expected = stored_rows()
        self.assertEqual(len(expected), 2)
        db.write_profile(self, read_only=True, default_database=False)
        (self.root / "settings.json").write_text('{"ui":{"language":"en"}}', encoding="utf-8")
        open_connection = [tap(.5, "conn-open-e2e-tcp-sql")]
        catalog = self.replay(open_connection, until=4.7, theme="light")
        if not visible(catalog, key=f"tree-table-{table}"):
            database_key = f"tree-db-{db.database}"
            self.expect_rendered(catalog, key=database_key)
            open_connection.append(tap(5.1, database_key))
        actions = [*open_connection, tap(6.5, f"tree-table-{table}"), tap(8.1, "rail-settings"),
                   tap(9, "settings-nav-dataBrowsing"), scroll_settings(9.8)]

        def pick(path, as_json=False):
            desired_format = [tap(10.4, "export-format")] if as_json else []
            return self.replay([*actions, *desired_format, tap(11.2, "export-start"),
                                {"t": 12, "type": "file-dialog", "path": str(path)}],
                               until=14.8, theme="light")

        csv_path = self.root / "mysql.csv"
        pick(csv_path)
        with csv_path.open(newline="", encoding="utf-8") as stream:
            rows = list(csv.DictReader(stream))
        for row in rows:
            row["id"] = int(row["id"])
            row["doc"] = json.loads(row["doc"])
            self.assertTrue(row["payload"].startswith("datazen:bytes:hex:"))
            row["payload"] = bytes.fromhex(row["payload"].removeprefix("datazen:bytes:hex:"))
        self.assertCountEqual(rows, [{**row, "optional": row["optional"] or ""} for row in expected])

        json_path = self.root / "mysql.json"
        pick(json_path, as_json=True)
        rows = json.loads(json_path.read_text(encoding="utf-8"))
        for row in rows:
            marker = row["payload"]
            self.assertEqual((marker["$datazenType"], marker["encoding"]), ("bytes", "hex"))
            row["payload"] = bytes.fromhex(marker["value"])
        self.assertCountEqual(rows, expected)
        self.assertEqual(stored_rows(), expected)

    def test_mysql_loaded_json_preserves_binary_and_json_origins(self):
        db = DisposableSql("mysql", self.fixture_config)
        table = "aaa_rune_loaded_export_" + uuid4().hex[:12]
        db.query(f"""CREATE TABLE {table} (
            id INT PRIMARY KEY, doc JSON, payload BLOB, exact_amount DECIMAL(35,6),
            exact_id BIGINT UNSIGNED, signed_id BIGINT, optional TEXT);
            INSERT INTO {table} VALUES
                (1, CAST('[65,67]' AS JSON), X'4143', 123456789012345678901.230000,
                    18446744073709551615, -9223372036854775808, NULL),
                (2, CAST('{{"$datazenType":"bytes","encoding":"hex","value":"4143"}}' AS JSON),
                    X'0022FF', 0.125000, 18446744073709551614, 9223372036854775807, '');""")
        self.addCleanup(db.query, f"DROP TABLE {table}")
        query = (f"SELECT id,CAST(doc AS CHAR),HEX(payload),CAST(exact_amount AS CHAR),"
                 f"CAST(exact_id AS CHAR),CAST(signed_id AS CHAR),IF(optional IS NULL,'SQL-NULL',CONCAT('x',HEX(optional)))"
                 f" FROM {table} ORDER BY id;")
        witness = db.query(query)
        expected = []
        for line in witness.splitlines():
            rid, doc, payload, amount, exact, signed, optional = line.split("\t")
            document = json.loads(doc)
            if isinstance(document, dict) and document.get("$datazenType") == "bytes":
                document = {"$datazenType": "json", "value": document}
            expected.append({
                "id": int(rid), "doc": document,
                "payload": {"$datazenType": "bytes", "encoding": "hex", "value": payload.lower()},
                "exact_amount": amount, "exact_id": exact, "signed_id": signed,
                "optional": None if optional == "SQL-NULL" else bytes.fromhex(optional[1:]).decode(),
            })

        db.write_profile(self, read_only=True)
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en"},"rowCountMode":"exact"}', encoding="utf-8")
        opened = [tap(.6, "conn-open-e2e-tcp-sql"), tap(4, f"tree-table-{table}"),
                  tap(6.3, "table-data-export")]
        dialog = self.replay([*opened, tap(7.35, "data-export-dialog-range-field-trigger")],
                             until=8, size="1440x900", theme="light")
        self.expect_rendered(dialog, text="Current Page (2 rows)", within="option0")
        self.expect_rendered(dialog, text="Entire Table (2 rows)", within="option3")

        actual = []
        for scope, choice in (("loaded", []), ("entire", [
            tap(7.35, "data-export-dialog-range-field-trigger"), tap(8.2, "option3"),
        ])):
            destination = self.root / f"{scope}.json"
            saved = self.replay([*opened, *choice,
                tap(9.4, "data-export-dialog-format-field-trigger"), tap(10.25, "option2"),
                tap(11.4, "data-export-dialog-footer-export"),
                {"t": 12.5, "type": "file-dialog", "path": str(destination)}],
                until=15, size="1440x900", theme="light")
            self.expect_rendered(saved, key="data-export-dialog-success")
            rows = json.loads(destination.read_text(encoding="utf-8"))
            if scope == "loaded":
                self.assertEqual(list(rows[0]), list(expected[0]), "keep the display column order")
            actual.append(sorted(rows, key=lambda row: row["id"]))
        self.assertEqual(db.query(query), witness)
        loaded, entire = actual
        loaded, entire = actual
        self.assertEqual(entire, expected)
        self.assertEqual(loaded, expected)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--mysql-config", required=True, type=Path)
    parser.add_argument("--artifacts", type=Path)
    args = parser.parse_args()
    harness.BINARY = args.binary.resolve(strict=True)
    harness.ARTIFACTS = args.artifacts.resolve() if args.artifacts else None
    if harness.ARTIFACTS:
        harness.ARTIFACTS.mkdir(parents=True, exist_ok=True)
    TableTransport.fixture_config = args.mysql_config.resolve(strict=True)
    suite = unittest.TestSuite([
        TableTransport("test_mysql_inline_table_distinguishes_json_binary_and_zero_date"),
        TableTransport("test_settings_export_streams_exact_mysql_values_without_a_default_database"),
        TableTransport("test_mysql_loaded_json_preserves_binary_and_json_origins"),
    ])
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    raise SystemExit(0 if result.wasSuccessful() and not result.skipped else 1)
