"""Capture Light Native query running, error, and transaction states headlessly."""

import argparse
import json
from pathlib import Path
import unittest

import run as native
from offline import key
from scenarios import tap, visible
from tcp_sql import DisposableSql

THEME = "light"


class QueryRunLightParityJourney(native.NativeJourneys):
    def test_running_error_and_unclosed_transaction_light_states(self):
        database = DisposableSql("postgresql", self.postgres_config)
        database.write_profile(self, default_database=False)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME}, "safeMode": False}),
            encoding="utf-8",
        )

        def actions(sql):
            return [
                tap(.5, "conn-open-e2e-tcp-sql"),
                tap(6.5, "home-quick-new-query"),
                tap(7.5, "sql-editor-scroll"),
                key(7.7, "a", cmd=True),
                {"t": 7.9, "type": "paste", "text": sql},
                tap(8.5, "sql-run"),
            ]

        states = (
            ("running", "SELECT pg_sleep(30);", 10.0, "sql-cancel"),
            ("error", "SELECT * FROM public.rune_missing_light_parity;", 12.0,
             "query-error-message"),
            ("transaction", "BEGIN;", 10.0, "query-tx-unclosed-modal"),
        )
        for name, sql, until, expected_key in states:
            with self.subTest(state=name):
                screenshot = (
                    self.artifacts / f"native-query-{name}-{THEME}-960x720.png"
                    if self.artifacts else None
                )
                tree = self.replay(
                    actions(sql), until=until, size="960x720", theme=THEME, snap=screenshot,
                )
                self.assertEqual(tree["viewport"], [960.0, 720.0])
                self.expect_rendered(tree, key=expected_key)
                if name == "error":
                    error_message = next(
                        node.get("text", "") for node in tree["elements"]
                        if node.get("key") == "query-error-message" and not node.get("exiting")
                    )
                    self.assertIn("rune_missing_light_parity", error_message)
                    self.assertTrue(error_message.startswith("failed: "), error_message)
                    self.assertTrue(error_message.endswith("; effect: unknown"), error_message)
                    self.assertNotIn("/Users/", error_message)
                    # The Native error surface reuses React's QueryErrorPanel;
                    # compare every action on the same failed result, not just
                    # the message container.
                    for action_key in (
                        "query-copy-error",
                        "query-explain-error",
                        "query-fix-sql",
                        "query-error-retry-open",
                        "query-ask-in-chat",
                    ):
                        self.expect_rendered(tree, key=action_key)
                geometry_keys = (
                    "tab-strip-shell", "query-editor-pane", "query-execution-status",
                    "sql-cancel", "query-loading", "query-results-host", "query-error-message",
                    "query-error-panel", "query-error-actions", "query-copy-error", "query-explain-error",
                    "query-fix-sql", "query-error-retry-open", "query-ask-in-chat",
                    "query-tx-unclosed-modal",
                )
                geometry = {
                    key: next((node["rect"] for node in tree["elements"]
                               if node.get("key") == key and not node.get("exiting")), None)
                    for key in geometry_keys
                }
                if self.artifacts:
                    (self.artifacts / f"native-query-{name}-{THEME}-960x720.json").write_text(
                        json.dumps({
                            "viewport": tree["viewport"],
                            "geometry": geometry,
                            "errorMessage": error_message if name == "error" else None,
                        }, indent=2)
                        + "\n",
                        encoding="utf-8",
                    )
                for rect in geometry.values():
                    if rect is not None:
                        self.assertEqual(len(rect), 4)

    def test_failed_query_ask_in_chat_opens_a_local_draft(self):
        database = DisposableSql("postgresql", self.postgres_config)
        database.write_profile(self)
        (self.root / "settings.json").write_text(
            json.dumps({"ui": {"language": "en", "themeMode": THEME}, "safeMode": False}),
            encoding="utf-8",
        )
        sql = "SELECT * FROM public.rune_missing_ask_in_chat;"
        tree = self.replay([
            tap(.5, "conn-open-e2e-tcp-sql"),
            tap(6.5, "home-quick-new-query"),
            tap(7.5, "sql-editor-scroll"),
            key(7.7, "a", cmd=True),
            {"t": 7.9, "type": "paste", "text": sql},
            tap(8.5, "sql-run"),
            tap(12.5, "query-ask-in-chat"),
        ], until=15, size="960x720", theme=THEME)

        self.expect_rendered(tree, key="query-error-message")
        self.expect_rendered(tree, key="ai-chat-aside")
        self.expect_rendered(tree, key="ai-not-configured")
        self.assertFalse(visible(tree, key="ai-chat-panel"),
                         "without a configured provider the draft cannot send")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--postgres-config", required=True, type=Path)
    parser.add_argument("--artifacts", required=True, type=Path)
    parser.add_argument("--theme", choices=("light", "dark"), default="light")
    args = parser.parse_args()
    global THEME
    THEME = args.theme
    native.BINARY = args.binary.resolve(strict=True)
    native.ARTIFACTS = args.artifacts.resolve()
    native.ARTIFACTS.mkdir(parents=True, exist_ok=True)
    QueryRunLightParityJourney.postgres_config = args.postgres_config.resolve(strict=True)
    suite = unittest.TestSuite([
        QueryRunLightParityJourney("test_running_error_and_unclosed_transaction_light_states"),
        QueryRunLightParityJourney("test_failed_query_ask_in_chat_opens_a_local_draft"),
    ])
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    return int(not result.wasSuccessful())


if __name__ == "__main__":
    raise SystemExit(main())
