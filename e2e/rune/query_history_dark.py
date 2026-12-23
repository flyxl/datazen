"""Headless Dark parity checks for the Native global query-history dialog."""

import argparse
import json
from pathlib import Path
import unittest

import run as native_runner
from run import NativeJourneys
from offline import fill, key
from scenarios import fixture, tap, visible


class NativeR24Dark(NativeJourneys):
    def test_global_history_dark_wide_narrow_search_cancel_focus_and_delete(self):
        fixture_rows = [
            {
                "id": "r24-dark-alpha",
                "connectionId": "e2e-sqlite",
                "database": "main",
                "schema": None,
                "sql": "SELECT 'r24_dark_headless_alpha' AS marker;",
                "executedAt": "2026-12-22T20:00:00Z",
                "executionTimeMs": 5,
                "rowsAffected": 1,
                "success": True,
                "errorMessage": None,
            },
            {
                "id": "r24-dark-beta",
                "connectionId": "e2e-sqlite",
                "database": "main",
                "schema": None,
                "sql": "SELECT 'r24_dark_headless_beta' AS marker;",
                "executedAt": "2026-12-22T20:01:00Z",
                "executionTimeMs": 7,
                "rowsAffected": 1,
                "success": True,
                "errorMessage": None,
            },
        ]
        fixture(self.store, self.db)
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"en","themeMode":"dark"}}', encoding="utf-8"
        )
        history = self.root / "query-history.json"
        history.write_text(json.dumps(fixture_rows), encoding="utf-8")
        protected = (history, self.store, self.db)
        before = [path.read_bytes() for path in protected]
        opener = tap(0.6, "connections-recent-view-all")

        def rect(tree, key_name):
            matches = [
                node["rect"]
                for node in tree["elements"]
                if node.get("key") == key_name
                and not node.get("exiting")
                and node.get("opacity", 0) > 0.95
                and min(node["rect"][2:]) > 0
            ]
            self.assertEqual(len(matches), 1, key_name)
            return matches[0]

        def focused(tree):
            return [node.get("key") for node in tree["elements"] if node.get("focused")]

        alpha_search = fill(2.6, "history-filter-bar-search-field", "r24_dark_headless_alpha")
        clear = tap(4.5, "global-query-history-clear")
        cancel = tap(6.0, "global-query-history-clear-cancel")
        close = key(7.2, "Escape")
        for size in ("1440x900", "960x640"):
            with self.subTest(viewport=size):
                tree = self.replay(
                    [opener], until=2.4, size=size, theme="dark",
                    snap=(self.artifacts / f"r24-global-history-dark-{size}.png")
                    if self.artifacts else None,
                )
                self.expect_rendered(tree, key="global-query-history")
                self.expect_rendered(tree, key="history-entry-card-r24-dark-alpha")
                for control in (
                    "history-filter-bar-search-field",
                    "global-query-history-select-all",
                    "global-query-history-export",
                    "global-query-history-clear",
                ):
                    self.expect_rendered(tree, key=control)
                for action in ("copy", "favorite", "open", "delete"):
                    self.expect_rendered(
                        tree,
                        key=f"history-entry-card-r24-dark-alpha-action-{action}",
                    )
                dialog = rect(tree, "global-query-history")
                body = rect(tree, "global-query-history-body")
                width = int(size.split("x", 1)[0])
                height = int(size.split("x", 1)[1])
                self.assertGreater(dialog[2], 600)
                self.assertGreaterEqual(dialog[0], 15)
                self.assertLessEqual(dialog[0] + dialog[2], width - 15)
                self.assertGreaterEqual(dialog[1], 15)
                self.assertLessEqual(dialog[1] + dialog[3], height - 15)
                self.assertGreater(body[3], 300)
                print("R24 Native Dark geometry", size, json.dumps({"dialog": dialog, "body": body}))

                filtered = self.replay(
                    [opener, *alpha_search], until=4.2, size=size, theme="dark"
                )
                self.expect_rendered(filtered, key="history-entry-card-r24-dark-alpha")
                self.assertFalse(visible(filtered, key="history-entry-card-r24-dark-beta"))

                reviewed = self.replay(
                    [opener, clear], until=5.5, size=size, theme="dark"
                )
                self.expect_rendered(reviewed, key="global-query-history-clear-confirm")
                self.assertEqual([path.read_bytes() for path in protected], before)

                cancelled = self.replay(
                    [opener, clear, cancel], until=6.8, size=size, theme="dark"
                )
                self.assertFalse(visible(cancelled, key="global-query-history-clear-confirm"))
                # The app dialog deliberately returns focus to its search field
                # after cancelling the inline clear confirmation.
                self.assertEqual(focused(cancelled), ["input"])
                self.assertEqual([path.read_bytes() for path in protected], before)

                dismissed = self.replay(
                    [opener, close], until=8.0, size=size, theme="dark"
                )
                self.assertFalse(visible(dismissed, key="global-query-history"))
                self.assertEqual(focused(dismissed), ["connections-recent-view-all"])
                self.assertEqual([path.read_bytes() for path in protected], before)

        failed_row = {
            "id": "r24-dark-error",
            "connectionId": "e2e-sqlite",
            "database": "main",
            "schema": None,
            "sql": "SELECT * FROM r24_dark_missing_relation;",
            "executedAt": "2026-12-22T20:02:00Z",
            "executionTimeMs": 3,
            "rowsAffected": None,
            "success": False,
            "errorMessage": "executionFailed",
        }
        history.write_text(json.dumps([*fixture_rows, failed_row]), encoding="utf-8")
        failed = self.replay([opener], until=3.2, size="1440x900", theme="dark")
        self.expect_rendered(
            failed,
            within="history-entry-card-r24-dark-error",
            text="Execution failed",
        )

        deleted = self.replay(
            [opener, tap(2.8, "history-entry-card-r24-dark-alpha-action-delete")],
            until=4.0,
            size="1440x900",
            theme="dark",
        )
        self.assertFalse(visible(deleted, key="history-entry-card-r24-dark-alpha"))
        self.assertEqual(
            [row["id"] for row in json.loads(history.read_text(encoding="utf-8"))],
            ["r24-dark-beta", "r24-dark-error"],
        )

        cleared = self.replay(
            [
                opener,
                clear,
                tap(5.8, "global-query-history-clear-confirm"),
            ],
            until=6.8,
            size="1440x900",
            theme="dark",
        )
        self.assertFalse(visible(cleared, key="history-entry-card-r24-dark-beta"))
        self.assertFalse(visible(cleared, key="history-entry-card-r24-dark-error"))
        self.assertEqual(json.loads(history.read_text(encoding="utf-8")), [])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--artifacts", type=Path)
    parsed, remaining = parser.parse_known_args()
    native_runner.BINARY = parsed.binary.resolve(strict=True)
    native_runner.ARTIFACTS = parsed.artifacts.resolve() if parsed.artifacts else None
    unittest.main(argv=[__file__, *remaining], verbosity=2)
