"""Verify a real MySQL table's JSON, bytes and exact scalars in Native."""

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
    ])
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    raise SystemExit(0 if result.wasSuccessful() and not result.skipped else 1)
