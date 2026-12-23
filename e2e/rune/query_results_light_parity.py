#!/usr/bin/env python3
"""Capture Native SQLite result sizing alongside the React/Tauri theme fixture."""

import argparse
from contextlib import closing
import json
from pathlib import Path
import sqlite3
import unittest

import run as native
from scenarios import fixture, query_steps, tap

THEME_MODE = "light"


class QueryResultsParityJourney(native.NativeJourneys):
    def test_result_grid_command_c_keeps_selection_available_without_db_mutation(self):
        fixture(self.store, self.db)
        profiles = json.loads(self.store.read_text(encoding="utf-8"))
        profiles["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME_MODE}}), encoding="utf-8",
        )
        original = self.db.read_bytes()
        sql = "SELECT id, customer_name, 'ready' AS status FROM customers WHERE id = 1;"
        steps = [
            *query_steps(sql),
            tap(10.55, "result-cell-0-1"),
            {"t": 11.1, "type": "key", "name": "c", "cmd": True},
            {"t": 11.5, "type": "key", "name": "Right"},
        ]
        copied = self.replay(steps, until=12.2, size="960x720", theme=THEME_MODE)
        self.expect_rendered(copied, text="fixture-ada", within="result-cell-0-1")
        self.expect_rendered(copied, text="ready", within="result-cell-0-2")

        def find_accessibility(node, key):
            if node.get("key") == key:
                return node
            for child in node.get("children", []):
                found = find_accessibility(child, key)
                if found is not None:
                    return found
            return None

        grid = find_accessibility(copied["accessibility"], "result-data-grid-scroll")
        self.assertIsNotNone(grid)
        self.assertEqual(grid.get("activeDescendant"), "result-cell-0-2")
        self.assertEqual(self.db.read_bytes(), original)

    def test_one_and_three_row_sqlite_results_at_960x720(self):
        fixture(self.store, self.db)
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute(
                "WITH RECURSIVE n(i) AS (VALUES (3) UNION ALL SELECT i + 1 FROM n WHERE i < 96) "
                "INSERT INTO customers SELECT i, 'auto-row-' || printf('%02d', i) FROM n"
            )
        profiles = json.loads(self.store.read_text(encoding="utf-8"))
        profiles["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME_MODE}}), encoding="utf-8",
        )

        captures = {}
        for count in (1, 3):
            query = (
                "SELECT id, customer_name FROM customers "
                f"WHERE id <= {count} ORDER BY id;"
            )
            with closing(sqlite3.connect(f"{self.db.as_uri()}?mode=ro", uri=True)) as db:
                expected = db.execute(query).fetchall()
            self.assertEqual(len(expected), count)
            screenshot = self.artifacts / f"native-result-{count}-rows-960x720.png" if self.artifacts else None
            tree = self.replay(
                query_steps(query),
                until=10.4,
                size="960x720",
                theme=THEME_MODE,
                snap=screenshot,
            )
            self.expect_result_grid_shape(tree, count, 2, status_visible=count > 1)
            self.expect_rendered(tree, text=expected[0][1], within="result-cell-0-1")
            results = self._settled_rect(tree, "query-results-host")
            editor = self._settled_rect(tree, "query-editor-pane")
            table = self._settled_rect(tree, "result-workspace")
            cell = self._settled_rect(tree, "result-cell-0-1")
            self.assertEqual(tree["viewport"], [960.0, 720.0])
            self.assertGreaterEqual(editor[3], 120)
            self.assertGreaterEqual(results[3], 140)
            self.assertGreaterEqual(cell[1], results[1])
            self.assertLessEqual(cell[1] + cell[3], results[1] + results[3])
            captures[count] = {"results": results, "editor": editor, "table": table}

        self.assertGreater(captures[3]["results"][3], captures[1]["results"][3])
        bottom = lambda rect: rect[1] + rect[3]
        self.assertAlmostEqual(bottom(captures[1]["results"]), bottom(captures[3]["results"]), delta=.25)

    def test_96_rows_find_scrolls_last_match_into_view_at_960x640(self):
        fixture(self.store, self.db)
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute(
                "WITH RECURSIVE n(i) AS (VALUES (3) UNION ALL SELECT i + 1 FROM n WHERE i < 96) "
                "INSERT INTO customers SELECT i, 'auto-row-' || printf('%02d', i) FROM n"
            )
            expected = db.execute(
                "SELECT id, customer_name FROM customers WHERE id <= 96 ORDER BY id"
            ).fetchall()
        self.assertEqual(len(expected), 96)
        profiles = json.loads(self.store.read_text(encoding="utf-8"))
        profiles["connections"][0]["readOnly"] = True
        self.store.write_text(json.dumps(profiles), encoding="utf-8")
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME_MODE}}), encoding="utf-8",
        )
        original = self.db.read_bytes()
        screenshot = (
            self.artifacts / "native-result-96-rows-find-960x640.png"
            if self.artifacts else None
        )
        tree = self.replay([
            *query_steps("SELECT id, customer_name FROM customers WHERE id <= 96 ORDER BY id;"),
            tap(10.55, "result-find-toggle"),
            {"t": 11.25, "type": "paste", "text": "auto-row-96"},
        ], until=12.5, size="960x640", theme=THEME_MODE, snap=screenshot)
        self.expect_rendered(tree, key="result-find-count", text="1 of 96 rows")
        self.expect_rendered(tree, text="auto-row-96", within="result-cell-0-1")
        cell = self._settled_rect(tree, "result-cell-0-1")
        viewport = self._settled_rect(tree, "result-data-grid-scroll-scroll-area")
        result_viewport = self._settled_rect(tree, "result-grid-scroll")
        header = self._settled_rect(tree, "result-data-grid-header")
        evidence = {
            "viewportSize": tree["viewport"],
            "queryResultsHost": self._settled_rect(tree, "query-results-host"),
            "resultGridViewport": viewport,
            "resultContentViewport": result_viewport,
            "resultGridHeader": header,
            "matchingCell": cell,
        }
        if self.artifacts:
            (self.artifacts / "native-result-96-rows-find-960x640.json").write_text(
                f"{json.dumps(evidence, indent=2)}\n", encoding="utf-8",
            )
        self.assertGreaterEqual(cell[1] + .25, viewport[1] + header[3])
        self.assertLessEqual(cell[1] + cell[3], viewport[1] + viewport[3] + .25)
        self.assertGreaterEqual(cell[1] + .25, result_viewport[1])
        self.assertLessEqual(cell[1] + cell[3], result_viewport[1] + result_viewport[3] + .25)
        self.assertEqual(self.db.read_bytes(), original)


def main():
    global THEME_MODE
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--artifacts", type=Path)
    parser.add_argument("--theme", choices=("light", "dark"), default="light")
    args = parser.parse_args()
    THEME_MODE = args.theme
    native.BINARY = args.binary.resolve(strict=True)
    native.ARTIFACTS = None
    if args.artifacts:
        native.ARTIFACTS = args.artifacts.resolve()
        native.ARTIFACTS.mkdir(parents=True, exist_ok=True)
    suite = unittest.TestSuite([
        QueryResultsParityJourney(
            "test_result_grid_command_c_keeps_selection_available_without_db_mutation"
        ),
        QueryResultsParityJourney("test_one_and_three_row_sqlite_results_at_960x720"),
        QueryResultsParityJourney("test_96_rows_find_scrolls_last_match_into_view_at_960x640"),
    ])
    return int(not unittest.TextTestRunner(verbosity=2).run(suite).wasSuccessful())


if __name__ == "__main__":
    raise SystemExit(main())
