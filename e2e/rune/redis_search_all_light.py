#!/usr/bin/env python3
"""Opt-in Native Light Search All continuation against an owned Redis server."""

import argparse
from hashlib import file_digest
import json
import os
from pathlib import Path
import re
import secrets
import socket
import subprocess
import time
import unittest

import run
from redis_replay import add_redis_arguments, configure_redis
from scenarios import tap, type_text

QUERY = "native-kv-value-query"
NEXT, STOP = "native-kv-value-next", "native-kv-value-stop"
RESULTS = "native-kv-value-results"
NEEDLE = "needle"
SIZE = "960x640"


def settled(tree):
    return {node["key"]: node for node in tree["elements"]
            if node.get("key") and not node.get("exiting") and node["opacity"] > .5
            and min(node["rect"][2:]) > 0}


class SearchAllLight(run.NativeJourneys):
    def start_fixture(self):
        with socket.socket() as probe:
            probe.bind(("127.0.0.1", 0))
            port = probe.getsockname()[1]
        admin, app = secrets.token_urlsafe(24), secrets.token_urlsafe(24)
        config = self.root / "redis.conf"
        config.touch(mode=0o600)
        config.write_text(
            f'bind 127.0.0.1\nprotected-mode yes\nport {port}\nsave ""\n'
            f"appendonly no\nrequirepass {admin}\n", encoding="utf-8",
        )
        with (self.root / "redis.log").open("wb") as log:
            server = subprocess.Popen([str(REDIS[0]), str(config)], cwd=self.root,
                                      stdout=log, stderr=subprocess.STDOUT)

        def stop():
            if server.poll() is None:
                server.terminate()
                try:
                    server.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    server.kill()
                    server.wait(timeout=5)
        self.addCleanup(stop)

        def cli(*args, secret_tail=None):
            # -x takes the final argument from stdin, so the app ACL secret is
            # never exposed in argv. Only the disposable admin gets this env.
            result = subprocess.run(
                [str(REDIS[1]), "-h", "127.0.0.1", "-p", str(port), "--raw",
                 *(["-x"] if secret_tail else []), *args],
                env={**os.environ, "REDISCLI_AUTH": admin}, input=secret_tail,
                capture_output=True, text=True, timeout=8,
            )
            result.check_returncode()
            return result.stdout.rstrip("\n")

        deadline = time.monotonic() + 8
        while server.poll() is None and time.monotonic() < deadline:
            try:
                if cli("PING") == "PONG":
                    break
            except subprocess.CalledProcessError:
                pass
            time.sleep(.1)
        else:
            self.fail("Private Redis fixture did not start")
        self.assertEqual(cli("ACL", "WHOAMI"), "default")
        self.assertEqual(cli("ACL", "SETUSER", "runeqa", "on", "~*", "+@all",
                             "-@write", "-@admin", secret_tail=">" + app), "OK")
        self.assertEqual(cli("ACL", "DRYRUN", "runeqa", "SCAN", "0"), "OK")
        self.assertEqual(cli("ACL", "DRYRUN", "runeqa", "GETRANGE", "fixture", "0", "10"), "OK")
        self.assertIn("permission", cli("ACL", "DRYRUN", "runeqa",
                                       "SET", "fixture", "never-executed").lower())

        # Use the existing isolated app file-keyring and native provisioner.
        for var in ("HOME", "TMPDIR"):
            location = self.root / var
            location.mkdir(mode=0o700)
            self.env[var] = str(location)
        self.env.pop("REDISCLI_AUTH", None)
        settings = self.root / "settings.json"
        settings.write_text(json.dumps({"ui": {"language": "en", "themeMode": "light"}}))
        self.write_tcp_profiles([{
            "id": "search-all", "name": "Redis Search All", "databaseType": "redis",
            "database": "0", "host": "127.0.0.1", "port": port, "username": "runeqa",
            "password": app, "readOnly": True,
        }])
        self.assertNotIn(app, self.store.read_text())
        return server, stop, cli, settings

    def test_three_pages_complete_and_open_final_page_hit(self):
        server, stop, redis, settings = self.start_fixture()
        protected = {p: p.read_bytes() for p in (self.store, settings)}
        # Small enough for fast local replay, large enough for three COUNT 64
        # pages. Name and value matches include some keys with both origins.
        seed = {(("needle-" if n % 9 == 0 else "ordinary-") + f"seed-{n:03d}"):
                ("old needle value" if n % 13 == 0 else "control") for n in range(172)}
        self.assertEqual(redis("MSET", *(item for pair in seed.items() for item in pair)), "OK")

        # Ask the real server for the expected batch boundaries. SCAN's order
        # and COUNT are not guarantees; never hard-code the original sizes.
        cursor, pages = "0", []
        for _ in range(5):
            cursor, *keys = redis("SCAN", cursor, "COUNT", "64").splitlines()
            pages.append(keys)
            if cursor == "0":
                break
        self.assertEqual(cursor, "0")
        self.assertEqual(len(pages), 3, "fixture must produce three Redis pages")
        self.assertEqual({key for page in pages for key in page}, set(seed))
        expected, counts = [], []
        ordered = {}
        for page in pages:
            for origin in ("Key", "String value"):
                for key in page:
                    preview = key if origin == "Key" else seed[key]
                    if NEEDLE in preview:
                        ordered[(key, origin)] = (key, origin, preview)
            expected.append(list(ordered.values()))
            counts.append(len(page) + (counts[-1] if counts else 0))
        self.assertLess(len(expected[1]), len(expected[2]))

        def scans():
            match = re.search(r"(?m)^cmdstat_scan:calls=(\d+),", redis("INFO", "commandstats"))
            return int(match[1]) if match else 0

        def marked(actions, *, until):
            counters = {}
            callbacks = {}
            for event in actions:
                if event["type"] == "mark":
                    marker = event["name"]
                    callbacks[marker] = lambda key=marker: counters.__setitem__(key, scans())
            tree = self.replay(actions, until=until, size=SIZE, marker_callbacks=callbacks, theme="light")
            self.assertEqual(tree["viewport"], [960, 640])
            self.assertFalse(tree["dark_system"], "run the isolated Light fixture")
            return tree, counters

        def check(tree, batch):
            nodes = settled(tree)
            done = batch == 2
            self.assertEqual(nodes["native-kv-value-status"]["text"],
                             "Search All completed." if done else "More batches are available.")
            self.assertEqual(nodes["native-kv-search-all-scanned"]["text"], f"{counts[batch]} scanned")
            self.assertEqual(nodes["native-kv-search-all-shown"]["text"],
                             f"{len(expected[batch])} hits shown")
            self.assertEqual((NEXT in nodes, STOP in nodes), (not done, not done))
            indices = sorted(int(key.rsplit("-", 1)[1]) for key in nodes
                             if re.fullmatch(r"native-kv-value-hit-\d+", key))
            self.assertEqual(indices, list(range(len(expected[batch]))))
            for index, (key, origin, preview) in enumerate(expected[batch]):
                self.assertEqual(nodes[f"native-kv-value-hit-{index}"]["label"], f"{key} ({origin})")
                self.assertEqual(nodes[f"native-kv-search-origin-{index}"]["text"], origin)
                self.assertEqual(nodes[f"native-kv-search-preview-{index}"]["text"], preview)
            return nodes

        def mark(t, name):
            return {"t": t, "type": "mark", "name": name}

        actions = [tap(.55, "conn-open-search-all"), tap(2.7, "native-kv-overview-browse"),
                   tap(4.25, "native-kv-search-mode-all"), tap(5, QUERY), type_text(5.26, NEEDLE),
                   mark(5.9, "before-start"), {"t": 6.15, "type": "key", "name": "Enter", "code": "Enter"},
                   mark(7.85, "after-start")]
        tree, markers = marked(actions, until=8)
        self.assertEqual(markers["after-start"], markers["before-start"] + 1)
        check(tree, 0)
        actions += [mark(8.16, "before-next"), tap(8.4, NEXT), mark(9.85, "after-next")]
        tree, markers = marked(actions, until=10)
        self.assertEqual(markers["after-next"], markers["before-next"] + 1)
        check(tree, 1)
        actions += [mark(10.12, "before-final"), tap(10.7, NEXT), mark(12.25, "after-final")]
        tree, markers = marked(actions, until=12.6)
        self.assertEqual(markers["after-final"], markers["before-final"] + 1)
        nodes = check(tree, 2)

        key = expected[2][-1][0]
        self.assertIn(key, pages[2])
        self.assertNotIn(key, {k for page in pages[:2] for k in page})
        row = f"native-kv-value-hit-{len(expected[2]) - 1}"
        x, y, width, height = nodes[RESULTS]["rect"]
        self.assertGreater(nodes[row]["rect"][1], y + height)
        actions += [{"t": 13.1, "type": "wheel", "x": x + width / 2, "y": y + height / 2, "dy": -3900},
                    mark(13.9, "before-row"), tap(14.15, row), mark(15.65, "after-row")]
        tree, markers = marked(actions, until=16)
        nodes = check(tree, 2)
        self.assertEqual(markers["after-row"], markers["before-row"])
        row_y, row_h = nodes[row]["rect"][1::2]
        result_y, result_h = nodes[RESULTS]["rect"][1::2]
        self.assertGreaterEqual(row_y, result_y - 1)
        self.assertLessEqual(row_y + row_h, result_y + result_h + 1)
        self.assertEqual(nodes["status-kv-selected-key"]["text"], key)
        self.assertEqual(nodes["native-kv-value"]["text"], seed[key])

        self.assertEqual(redis("DBSIZE"), str(len(seed)))
        self.assertEqual(redis("MGET", *seed).splitlines(), list(seed.values()))
        self.assertRegex(redis("INFO", "keyspace"), rf"(?m)^db0:keys={len(seed)},expires=0,")
        for path, content in protected.items():
            self.assertEqual(path.read_bytes(), content)
        self.assertFalse(list(self.root.glob("*.rdb")))
        self.assertFalse(list(self.root.glob("appendonly*")))
        stop()
        self.assertEqual(server.returncode, 0)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--sha256", required=True)
    parser.add_argument("--artifacts", type=Path)
    add_redis_arguments(parser)
    args = parser.parse_args()
    REDIS = configure_redis(parser, args)
    if REDIS is None:
        parser.error("this opt-in test requires --redis-server and --redis-cli")
    run.BINARY = args.binary.resolve(strict=True)
    with run.BINARY.open("rb") as binary:
        if file_digest(binary, "sha256").hexdigest() != args.sha256:
            parser.error("native binary SHA-256 mismatch")
    run.ARTIFACTS = args.artifacts.absolute() if args.artifacts else None
    if run.ARTIFACTS:
        run.ARTIFACTS.mkdir()
    suite = unittest.TestSuite([SearchAllLight("test_three_pages_complete_and_open_final_page_hit")])
    raise SystemExit(not unittest.TextTestRunner(verbosity=2).run(suite).wasSuccessful())
