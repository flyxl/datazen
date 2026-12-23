#!/usr/bin/env python3
"""Opt-in real Redis, Light 960x640: terminal query reset must not act like Stop."""
import argparse
from hashlib import file_digest
from pathlib import Path
import re
import unittest

import redis_search_all_light as support
from scenarios import tap, type_text

Q = support.QUERY
OLD, NEW = "original-only", "fresh-only"
ROWS = {"original-only-case": "legacy sample", "fixture-second": "distinct fresh-only content",
        "plain": "a control value"}
EDIT = "native-kv-edit-input"
DRAFT = "unsaved-local-only"
IDLE = "Search key names and String values. The scan and each value preview are bounded."


def key(t, name, **options):
    return {"t": t, "type": "key", "name": name, "code": name, **options}


def mark(t, name):
    return {"t": t, "type": "mark", "name": name}


class ClearJourney(support.SearchAllLight):
    def write_tcp_profiles(self, profiles):
        # Enable the local editor only. The disposable app ACL still denies SET,
        # and no tape clicks Save. Verify stored Redis bytes after every case.
        super().write_tcp_profiles([{**p, "readOnly": False} for p in profiles])

    def _replay_with_markers(self, command, callbacks, timeout):
        if support.run.ARTIFACTS:
            name = f"Rune-Light960-{self._testMethodName}-{self.replays:02d}.png"
            command = [*command, "--snap", str(support.run.ARTIFACTS / name)]
        return super()._replay_with_markers(command, callbacks, timeout)

    def replay_state(self, actions, until):
        counters = {}
        def counter(name):
            info = self.redis("INFO", "commandstats")
            match = re.search(r"(?m)^cmdstat_scan:calls=(\d+),", info)
            counters[name] = int(match[1]) if match else 0
        callbacks = {e["name"]: lambda name=e["name"]: counter(name)
                     for e in actions if e["type"] == "mark"}
        tree = self.replay(actions, until=until, size=support.SIZE, theme="light",
                           marker_callbacks=callbacks)
        self.assertEqual(tree["viewport"], [960, 640])
        self.assertFalse(tree["dark_system"])
        return tree, support.settled(tree), counters

    def input_state(self, tree, control):
        hits = [n for n in tree["elements"] if n.get("path", "").endswith(f"/{control}/value/input")
                and not n.get("exiting") and n.get("opacity", 0) > .5]
        self.assertEqual(len(hits), 1, control)
        return hits[0].get("text", ""), hits[0].get("focused", False)

    def hits(self, nodes):
        return [node["label"] for k, node in nodes.items() if re.fullmatch(r"native-kv-value-hit-\d+", k)]

    def begin(self, seed):
        proc, stop, self.redis, settings = self.start_fixture()
        protected = {p: p.read_bytes() for p in (settings, self.store)}
        self.assertEqual(self.redis("MSET", *(x for item in seed.items() for x in item)), "OK")
        def verify():
            self.assertEqual(self.redis("DBSIZE"), str(len(seed)))
            self.assertEqual(self.redis("MGET", *seed).splitlines(), list(seed.values()))
            for path, data in protected.items():
                self.assertEqual(path.read_bytes(), data)
            self.assertFalse(list(self.root.glob("*.rdb")))
            self.assertFalse(list(self.root.glob("appendonly*")))
            stop()
            self.assertEqual(proc.returncode, 0)
        self.addCleanup(verify)
        return [tap(.55, "conn-open-search-all"), tap(2.7, "native-kv-overview-browse"),
                tap(4.25, "native-kv-search-mode-all"), tap(5, Q), type_text(5.26, OLD),
                mark(5.95, "before-start"), key(6.15, "Enter"), mark(7.85, "after-start")]

    def terminal_clear(self, escape):
        init = self.begin(ROWS)
        selected = init + [tap(8.3, "native-kv-value-hit-0"), tap(9.35, "native-kv-edit-string"),
                           tap(9.95, EDIT), key(10.14, "a", cmd=True), type_text(10.36, DRAFT),
                           tap(11.25, Q)]
        def detail(tree, nodes):
            self.assertEqual(nodes["status-kv-selected-key"]["text"], "original-only-case")
            self.assertEqual(self.input_state(tree, EDIT)[0], DRAFT)
        tree, nodes, counts = self.replay_state(selected, 11.65)
        self.assertEqual(counts["after-start"], counts["before-start"] + 1)
        self.assertEqual(self.hits(nodes), ["original-only-case (Key)"])
        self.assertEqual(nodes["native-kv-value-status"]["text"], "Search All completed.")
        self.assertEqual(nodes["native-kv-search-all-scanned"]["text"], "3 scanned")
        self.assertEqual(nodes["native-kv-search-all-shown"]["text"], "1 hits shown")
        self.assertEqual(self.input_state(tree, Q), (OLD, True))
        detail(tree, nodes)
        clear = selected + [mark(11.8, "before-clear")]
        if escape:
            clear += [key(12.1, "Escape")]
        else:
            # Non-empty whitespace is an independent keyboard path, not Escape.
            clear += [key(12.1, "a", cmd=True), type_text(12.38, "   "), key(13, "Enter")]
        clear += [mark(14, "after-clear")]
        tree, nodes, counts = self.replay_state(clear, 14.35)
        self.assertEqual(counts["before-clear"], counts["after-clear"])
        self.assertEqual(self.hits(nodes), [])
        for absent in ("native-kv-search-all-facts", "native-kv-search-all-scanned",
                       "native-kv-search-all-shown", support.NEXT, support.STOP):
            self.assertNotIn(absent, nodes)
        self.assertEqual(nodes["native-kv-value-status"]["text"], IDLE)
        text, focused = self.input_state(tree, Q)
        self.assertEqual(text if escape else text.strip(), "")
        self.assertTrue(focused)
        detail(tree, nodes)
        dirty = clear + [key(14.65, "a", cmd=True), type_text(14.9, NEW),
                         mark(15.65, "before-dirty"), key(15.9, "Enter"), mark(17.15, "after-dirty")]
        tree, nodes, counts = self.replay_state(dirty, 17.45)
        self.assertEqual(counts["after-dirty"], counts["before-dirty"])
        self.assertEqual(self.hits(nodes), [])
        self.assertEqual(nodes["native-kv-value-status"]["text"], IDLE)
        self.assertEqual(self.input_state(tree, Q), (NEW, True))
        detail(tree, nodes)
        fresh = dirty + [tap(17.9, "native-kv-discard"), tap(18.8, Q),
                         mark(19.35, "before-fresh"), key(19.65, "Enter"), mark(21.25, "after-fresh")]
        tree, nodes, counts = self.replay_state(fresh, 21.65)
        self.assertEqual(counts["after-clear"], counts["before-clear"])
        self.assertEqual(counts["after-fresh"], counts["before-fresh"] + 1)
        self.assertEqual(self.hits(nodes), ["fixture-second (String value)"])
        self.assertEqual(nodes["native-kv-search-all-scanned"]["text"], "3 scanned")
        self.assertEqual(nodes["native-kv-search-all-shown"]["text"], "1 hits shown")
        self.assertEqual(nodes["native-kv-value-status"]["text"], "Search All completed.")
        self.assertEqual(self.input_state(tree, Q), (NEW, True))
        self.assertEqual(nodes["status-kv-selected-key"]["text"], "original-only-case")
        self.assertNotIn("native-kv-discard", nodes)

    def test_terminal_escape(self):
        self.terminal_clear(True)

    def test_terminal_whitespace_enter(self):
        self.terminal_clear(False)

    def test_explicit_stop_retains_accepted_rows(self):
        actions = self.begin({f"{OLD}-{i:03}": "control" for i in range(140)})
        _, before, _ = self.replay_state(actions, 8.05)
        self.assertIn(support.STOP, before)
        self.assertIn(support.NEXT, before)
        self.assertTrue(self.hits(before))
        _, after, counts = self.replay_state(actions + [mark(8.2, "before-stop"), tap(8.5, support.STOP),
                                                        mark(9.75, "after-stop")], 10.0)
        self.assertEqual(counts["after-stop"], counts["before-stop"])
        self.assertEqual(self.hits(after), self.hits(before))
        for field in ("native-kv-search-all-scanned", "native-kv-search-all-shown"):
            self.assertEqual(after[field]["text"], before[field]["text"])
        self.assertEqual(after["native-kv-value-status"]["text"],
                         "Value search stopped. Any shown results are partial.")
        self.assertNotIn(support.NEXT, after)
        self.assertNotIn(support.STOP, after)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--sha256", required=True)
    parser.add_argument("--artifacts", type=Path)
    support.add_redis_arguments(parser)
    args = parser.parse_args()
    support.REDIS = support.configure_redis(parser, args)
    if support.REDIS is None:
        parser.error("provide both private Redis fixture executables")
    support.run.BINARY = args.binary.resolve(strict=True)
    with support.run.BINARY.open("rb") as binary:
        if file_digest(binary, "sha256").hexdigest() != args.sha256:
            parser.error("native binary SHA-256 mismatch")
    support.run.ARTIFACTS = args.artifacts.absolute() if args.artifacts else None
    if support.run.ARTIFACTS:
        support.run.ARTIFACTS.mkdir()
    suite = unittest.TestSuite(ClearJourney(name) for name in ClearJourney.__dict__ if name.startswith("test_"))
    raise SystemExit(not unittest.TextTestRunner(verbosity=2).run(suite).wasSuccessful())
