"""Open a real disposable PG table in Native and verify type-aware display."""

import argparse
import json
from pathlib import Path
import sys
import unittest
from uuid import uuid4

ROOT = Path(__file__).resolve().parents[4]
sys.path.insert(0, str(ROOT / "e2e" / "rune"))
import run as harness
from scenarios import tap
from tcp_sql import DisposableSql


class TableTransport(harness.NativeJourneys):
    def test_pg_inline_table_keeps_json_array_distinct_from_bytea(self):
        database = DisposableSql("postgresql", self.fixture_config)
        schema = "typed_transport_" + uuid4().hex[:12]
        table = schema + "_table"
        relation = f"{schema}.{table}"
        database.query(f"CREATE SCHEMA {schema};")
        self.addCleanup(database.query, f"DROP SCHEMA {schema} CASCADE;")
        database.query(
            f"""CREATE TABLE {relation} (
                id INTEGER PRIMARY KEY, json_array JSONB, bytes BYTEA,
                json_string JSONB, exact_amount NUMERIC, nullable TEXT
            );
            INSERT INTO {relation} VALUES
                (1, '[65,67]', decode('4143','hex'), '"literal"',
                 '1234567890123456789012.1200', NULL);"""
        )
        expected_json = json.dumps(
            json.loads(database.query(f"SELECT json_array::text FROM {relation};")),
            separators=(",", ":"),
        )
        expected_bytes = database.query(f"SELECT convert_from(bytes, 'UTF8') FROM {relation};")
        self.assertEqual((expected_json, expected_bytes), ("[65,67]", "AC"))
        database.write_profile(self)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en"}, "rowCountMode": "exact"}),
            encoding="utf-8",
        )
        tree = self.replay(
            [tap(.5, "conn-open-e2e-tcp-sql"), tap(4, f"tree-table-{table}")],
            until=6,
        )
        self.expect_rendered(tree, text=expected_json, within="cell-0-1")
        self.expect_rendered(tree, text=expected_bytes, within="cell-0-2")
        self.expect_rendered(tree, text="literal", within="cell-0-3")
        self.expect_rendered(tree, text="1234567890123456789012.1200", within="cell-0-4")
        self.expect_rendered(tree, key="grid-filter-count", text="1 rows")
        self.expect_rendered(tree, key="grid-page-label", text="Page 1 / 1")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--postgres-config", required=True, type=Path)
    parser.add_argument("--artifacts", type=Path)
    args = parser.parse_args()
    harness.BINARY = args.binary.resolve(strict=True)
    harness.ARTIFACTS = args.artifacts.resolve() if args.artifacts else None
    if harness.ARTIFACTS:
        harness.ARTIFACTS.mkdir(parents=True, exist_ok=True)
    TableTransport.fixture_config = args.postgres_config.resolve(strict=True)
    test = TableTransport("test_pg_inline_table_keeps_json_array_distinct_from_bytea")
    result = unittest.TextTestRunner(verbosity=2).run(unittest.TestSuite([test]))
    raise SystemExit(0 if result.wasSuccessful() and not result.skipped else 1)
