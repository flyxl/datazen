"""Narrow-window Retry geometry for the production Native connections home."""
import json
import sqlite3
import socket
import threading
from contextlib import closing

from scenarios import fixture, tap, visible


class ConnectionLandingNarrowJourney:
    def test_light_saved_offline_connection_home_matches_react_card_layout(self):
        self._test_saved_offline_connection_home_matches_react_card_layout("light")

    def test_dark_saved_offline_connection_home_matches_react_card_layout(self):
        self._test_saved_offline_connection_home_matches_react_card_layout("dark")

    def _test_saved_offline_connection_home_matches_react_card_layout(self, theme):
        self.write_tcp_profiles([{
            "id": "e2e-offline-pg",
            "name": "E2E saved connection",
            "databaseType": "postgresql",
            "host": "127.0.0.1",
            "port": 5432,
            "username": "postgres",
            "database": "postgres",
            "sslMode": "disable",
        }])
        saved_store = self.store.read_bytes()
        tree = self.replay(
            [],
            until=1.4,
            size="760x560",
            theme=theme,
            snap=(
                self.artifacts / f"connection-home-saved-offline-native-{theme}.png"
                if self.artifacts else None
            ),
        )
        self.expect_rendered(tree, key="connections-home-title")
        self.expect_rendered(tree, key="connection-e2e-offline-pg")
        status = "conn-status-e2e-offline-pg"
        self.expect_rendered(tree, key="conn-open-e2e-offline-pg")
        self.assertFalse(visible(tree, key=status))
        self.assertFalse(any(
            visible(tree, text=offline, within="connection-e2e-offline-pg")
            for offline in ("离线", "Offline")
        ))
        self.assertFalse(visible(tree, key="connection-open-pending"))
        self.assertFalse(visible(tree, key="connection-open-error"))
        self.assertFalse(visible(tree, key="home-quick-new-query"))
        self.assertFalse(visible(tree, key="tree-table-customers"))

        home = self._settled_rect(tree, "connection-list")
        saved_list = self._settled_rect(tree, "home-connections-section")
        card = self._settled_rect(tree, "connection-e2e-offline-pg")
        self.assertEqual(tree["viewport"], [760, 560])
        if self.artifacts:
            geometry = {
                "viewport": tree["viewport"],
                "home": home,
                "savedList": saved_list,
                "savedCard": card,
            }
            (self.artifacts / f"connection-home-saved-offline-native-{theme}-geometry.json").write_text(
                json.dumps(geometry, ensure_ascii=False, indent=2) + "\n",
                encoding="utf-8",
            )
        self.assertEqual(self.store.read_bytes(), saved_store)
        self.assertFalse(self.db.exists())

    def test_dark_zero_connection_home_shows_create_and_import_actions(self):
        (self.root / "settings.json").write_text(
            '{"ui":{"language":"zh-CN","themeMode":"dark"},'
            '"onboarding":{"completed":true,"version":1}}',
            encoding="utf-8",
        )
        self.store.write_text(json.dumps({"connections": []}), encoding="utf-8")
        saved = self.store.read_bytes()
        tree = self.replay([], until=1.4, size="760x560", theme="dark")
        self.expect_rendered(tree, key="connections-empty")
        self.expect_rendered(tree, key="nav-tree-no-connections")
        self.expect_rendered(tree, key="new-connection-button")
        self.expect_rendered(tree, key="import-connections")
        self.assertFalse(visible(tree, key="conn-open-e2e-sqlite"))
        home = self._settled_rect(tree, "connections-empty")
        content = self._settled_rect(tree, "connection-list")
        self.assertEqual(tree["viewport"], [760, 560])
        self.assertGreaterEqual(home[0], content[0])
        self.assertGreaterEqual(home[1], content[1])
        self.assertLessEqual(home[0] + home[2], content[0] + content[2])
        self.assertLessEqual(home[1] + home[3], content[1] + content[3])
        self.assertEqual(self.store.read_bytes(), saved)
        self.assertFalse(self.db.exists())

    def test_connection_landing_connecting_narrow(self):
        self._test_connection_landing_connecting_narrow("light")

    def test_dark_connection_landing_connecting_narrow(self):
        self._test_connection_landing_connecting_narrow("dark")

    def _test_connection_landing_connecting_narrow(self, theme):
        fixture(self.store, self.db)
        listener = socket.socket()
        listener.bind(("127.0.0.1", 0))
        listener.listen(1)
        listener.settimeout(.1)
        port = listener.getsockname()[1]
        stop = threading.Event()
        peers = []

        def hold_postgres_handshake():
            while not stop.is_set():
                try:
                    peer, _ = listener.accept()
                except TimeoutError:
                    continue
                peers.append(peer)
                if stop.wait(3):
                    return
                peer.close()

        server_thread = threading.Thread(target=hold_postgres_handshake, daemon=True)
        server_thread.start()
        self.write_tcp_profiles([{
            "id": "e2e-pending-pg",
            "name": "Rune Pending PostgreSQL",
            "databaseType": "postgresql",
            "host": "127.0.0.1",
            "port": port,
            "username": "e2e",
            "password": "e2e-pending-only",
            "database": "postgres",
            "connectionTimeout": 15,
            "maxPoolSize": 1,
        }])
        try:
            pending = self.replay(
                [tap(.7, "conn-open-e2e-pending-pg")],
                until=2.4,
                size="760x560",
                theme=theme,
                snap=(
                    self.artifacts / f"connection-home-connecting-narrow-native-{theme}.png"
                    if self.artifacts else None
                ),
            )
        finally:
            stop.set()
            server_thread.join(1)
            listener.close()
            for peer in peers:
                peer.close()

        self.expect_rendered(pending, key="connection-open-pending")
        self.expect_rendered(pending, key="connection-open-spinner")
        self.expect_rendered(pending, key="connection-open-label")
        self.assertFalse(visible(pending, key="connection-open-error"))
        self.assertFalse(visible(pending, key="connection-open-name"))
        self.assertFalse(visible(pending, key="connection-list"))
        self.assertFalse(visible(pending, key="connection-open-home-lane"))
        status = self._settled_rect(pending, "connection-open-pending")
        page = self._settled_rect(pending, "datazen-page")
        self.assertEqual(pending["viewport"], [760, 560])
        for actual, expected in zip(status, page):
            self.assertAlmostEqual(actual, expected, delta=1)
        spinner = self._settled_rect(pending, "connection-open-spinner")
        label = self._settled_rect(pending, "connection-open-label")
        self.assertAlmostEqual(spinner[0] + spinner[2] / 2, page[0] + page[2] / 2, delta=1)
        self.assertAlmostEqual(label[0] + label[2] / 2, page[0] + page[2] / 2, delta=1)
        self.assertGreater(label[1], spinner[1] + spinner[3])
        self.expect_rendered(pending, key="nav-tree-loading-conn:e2e-pending-pg")
        self.assertFalse(visible(pending, key="nav-conn-recent-e2e-pending-pg"))
        self.expect_rendered(
            pending,
            key="datazen-titlebar-label",
            text="Rune Pending PostgreSQL - PostgreSQL - DataZen",
        )
        if self.artifacts:
            geometry = {
                "viewport": pending["viewport"],
                "pending": status,
                "page": page,
                "spinner": spinner,
                "label": label,
                "title": "Rune Pending PostgreSQL - PostgreSQL - DataZen",
            }
            (self.artifacts / f"connection-home-connecting-narrow-native-{theme}-geometry.json").write_text(
                json.dumps(geometry, ensure_ascii=False, indent=2) + "\n",
                encoding="utf-8",
            )

    def test_connection_landing_retry_narrow_matches_react_grid(self):
        self._test_connection_landing_retry_narrow_matches_react_grid("light")

    def test_dark_connection_landing_retry_narrow_matches_react_grid(self):
        self._test_connection_landing_retry_narrow_matches_react_grid("dark")

    def _test_connection_landing_retry_narrow_matches_react_grid(self, theme):
        fixture(self.store, self.db)
        target = self.root / "unavailable" / "retry.sqlite"
        profile = json.loads(self.store.read_bytes())
        profile["connections"][0]["database"] = str(target)
        self.store.write_text(json.dumps(profile), encoding="utf-8")
        original_store = self.store.read_bytes()
        original_database = self.db.read_bytes()
        failed_snap = (
            self.artifacts / f"connection-home-retry-error-narrow-native-{theme}.png"
            if self.artifacts else None
        )

        failed = self.replay(
            [tap(.7, "conn-open-e2e-sqlite")],
            until=2.65,
            size="760x560",
            theme=theme,
            snap=failed_snap,
        )
        self.expect_rendered(failed, key="connection-open-error")
        self.expect_rendered(
            failed,
            key="connection-open-error-message",
            text="连接失败",
        )
        self.expect_rendered(failed, key="connection-open-retry")
        self.expect_rendered(failed, key="connection-open-close")
        self.expect_rendered(failed, key="conn-open-e2e-sqlite")
        self.expect_rendered(
            failed,
            key="datazen-titlebar-label",
            text="Rune SQLite E2E - SQLite - DataZen",
        )
        self.assertFalse(visible(failed, key="nav-conn-recent-e2e-sqlite"))
        self.assertFalse(visible(failed, key="home-quick-new-query"))
        error = self._settled_rect(failed, "connection-open-error")
        home_lane = self._settled_rect(failed, "connection-open-home-lane")
        retry = self._settled_rect(failed, "connection-open-retry")
        close = self._settled_rect(failed, "connection-open-close")
        self.assertEqual(failed["viewport"], [760, 560])
        self.assertAlmostEqual(retry[3], 32.0, delta=1)
        self.assertAlmostEqual(close[3], 32.0, delta=1)
        self.assertAlmostEqual(retry[1], close[1], delta=1)
        if self.artifacts:
            failed_geometry = {
                "viewport": failed["viewport"],
                "error": error,
                "homeLane": home_lane,
                "retry": retry,
                "close": close,
                "savedConnection": self._settled_rect(failed, "conn-open-e2e-sqlite"),
            }
            (self.artifacts / f"connection-home-retry-error-narrow-native-{theme}-geometry.json").write_text(
                json.dumps(failed_geometry, ensure_ascii=False, indent=2) + "\n",
                encoding="utf-8",
            )
        self.assertAlmostEqual(error[0], home_lane[0], delta=1)
        self.assertAlmostEqual(error[1] + error[3], home_lane[1], delta=1)
        self.assertAlmostEqual(error[2], home_lane[2], delta=1)
        self.assertAlmostEqual(error[3], home_lane[3], delta=1)

        def make_target_available():
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(self.db.read_bytes())

        recovered = self.replay(
            [
                tap(.7, "conn-open-e2e-sqlite"),
                {"t": 2.7, "type": "mark", "name": "fixture-mounted", "key": "connection-open-error"},
                tap(4, "connection-open-retry"),
            ],
            until=6.5,
            size="760x560",
            theme=theme,
            marker_callbacks={"fixture-mounted": make_target_available},
            snap=(
                self.artifacts / f"connection-home-retry-connected-narrow-native-{theme}.png"
                if self.artifacts else None
            ),
        )
        self.expect_rendered(recovered, key="tree-table-customers")
        self.expect_rendered(recovered, key="nav-conn-recent-e2e-sqlite")
        action_keys = (
            "home-quick-new-query",
            "home-quick-new-table",
            "home-quick-er-diagram",
            "home-quick-objects",
        )
        cards = {key: self._settled_rect(recovered, key) for key in action_keys}
        self.assertEqual(len({round(rect[1]) for rect in cards.values()}), 2)
        for rect in cards.values():
            self.assertAlmostEqual(rect[3], 88, delta=1)
        actions = self._settled_rect(recovered, "home-connected-actions")
        self.assertAlmostEqual(actions[3], 216, delta=1)
        self.assertLess(cards[action_keys[0]][0], cards[action_keys[1]][0])
        self.assertAlmostEqual(cards[action_keys[0]][1], cards[action_keys[1]][1], delta=1)
        self.assertLess(cards[action_keys[0]][1], cards[action_keys[2]][1])
        self.assertAlmostEqual(cards[action_keys[0]][0], cards[action_keys[2]][0], delta=1)
        self.assertEqual(self.store.read_bytes(), original_store)
        self.assertEqual(self.db.read_bytes(), original_database)
        with closing(sqlite3.connect(f"{target.as_uri()}?mode=ro", uri=True)) as database:
            self.assertEqual(
                database.execute("SELECT customer_name FROM customers ORDER BY id").fetchall(),
                [("fixture-ada",), ("fixture-lin",)],
            )

        if self.artifacts:
            geometry = {
                "viewport": recovered["viewport"],
                "error": error,
                "homeLane": home_lane,
                "home": self._settled_rect(recovered, "connection-workspace-home"),
                "actions": actions,
                "cards": cards,
                "customers": self._settled_rect(recovered, "tree-table-customers"),
            }
            (self.artifacts / f"connection-home-retry-narrow-native-{theme}-geometry.json").write_text(
                json.dumps(geometry, ensure_ascii=False, indent=2) + "\n",
                encoding="utf-8",
            )
