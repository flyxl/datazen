"""Shared theme selection and assertions for isolated Native dashboard journeys."""

import os


def native_dashboard_theme():
    theme = os.environ.get("DATAZEN_NATIVE_THEME", "light")
    if theme not in ("light", "dark"):
        raise AssertionError("DATAZEN_NATIVE_THEME must be light or dark")
    return theme


def expect_native_dashboard_theme(test_case, tree, theme):
    root = next((node for node in tree["elements"] if node.get("key") == "datazen-root"), None)
    toggle = next((node for node in tree["elements"] if node.get("key") == "theme-toggle-button"), None)
    test_case.assertIsNotNone(root, "dashboard replay must expose the app root")
    test_case.assertIsNotNone(toggle, "dashboard replay must expose the theme toggle")
    test_case.assertEqual(root["fill"], "#0b0e14ff" if theme == "dark" else "#f6f8fbff")
    test_case.assertEqual(toggle["label"], "Dark" if theme == "dark" else "Light")
