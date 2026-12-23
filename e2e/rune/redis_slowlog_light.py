#!/usr/bin/env python3
"""Opt-in real Redis, Rune Light: read-only Slowlog rows, empty, and ACL denial."""
import argparse
import hashlib
import json
import os
import re
import secrets
import socket
import subprocess
import time
import unittest
from pathlib import Path

import redis_search_all_light as sup
from scenarios import tap


def marker(t, name):
    return dict(t=t, type="mark", name=name)


class SlowLog(sup.SearchAllLight):
    def report(self, name, evidence):
        if sup.run.ARTIFACTS:
            (sup.run.ARTIFACTS / (name + ".counters.json")).write_text(json.dumps(evidence))

    def fixture(self, identity, allowed, tag):
        with socket.socket() as bind:
            bind.bind(("127.0.0.1",0))
            port = bind.getsockname()[1]
        root = self.root / identity
        root.mkdir(mode=0o700)
        admin, password = secrets.token_hex(20), secrets.token_hex(20)
        config = root / "redis.conf"
        config.touch(mode=0o600)
        config.write_text(f'bind 127.0.0.1\nport {port}\nsave ""\nappendonly no\nrequirepass {admin}\nslowlog-log-slower-than -1\n')
        with (root / "redis.log").open("wb") as log:
            server = subprocess.Popen([str(sup.REDIS[0]), str(config)], cwd=root, stdout=log, stderr=subprocess.STDOUT)

        def stop():
            server.terminate()
            server.wait(timeout=8)
            self.assertEqual(server.returncode, 0)
            self.assertFalse(list(root.glob("*.rdb")))
            self.assertFalse(list(root.glob("appendonly*")))
        self.addCleanup(stop)
        def cli(*args, secret=None, credential=admin, user="default"):
            # Redis CLI reads the ACL secret from stdin, not argv.
            reply = subprocess.run([str(sup.REDIS[1]), "-p", str(port), "--raw", "--user", user,
                    *(["-x"] if secret else []), *args], input=secret, capture_output=True, text=True,
                    env={**os.environ, "REDISCLI_AUTH":credential}, timeout=12, check=True)
            return reply.stdout.rstrip("\n")

        for _ in range(50):
            try:
                if cli("PING") == "PONG":
                    break
            except subprocess.CalledProcessError:
                pass
            time.sleep(.1)
        else:
            self.fail("Redis unavailable")
        self.assertEqual(cli("ACL","SETUSER","qa","on","~*","+@all","-@write","-@admin",
                             *(["+slowlog|get"] if allowed else []),secret=">"+password),"OK")
        for command in (("SET","never-write","unused"),("SLOWLOG","RESET")):
            self.assertIn("permission",cli("ACL","DRYRUN","qa",*command).lower())
        def seed(token):
            self.assertEqual(cli("CONFIG","SET","slowlog-log-slower-than","0"),"OK")
            self.assertEqual(cli("ECHO" if identity == "rows-b" else "PING",token),token)
            self.assertEqual(cli("CONFIG","SET","slowlog-log-slower-than","-1"),"OK")
        if tag:
            seed(tag)
        baseline = cli("SLOWLOG","GET","16",credential=password,user="qa")
        if not allowed:
            self.assertIn("NOPERM",baseline)
        elif tag:
            self.assertIn(tag,baseline)
        else:
            self.assertEqual(baseline,"")
        def count():
            stats = cli("INFO","commandstats")
            found = re.search(r"(?m)^cmdstat_slowlog\|get:calls=(\d+),usec=\d+,usec_per_call=[^,]+,rejected_calls=(\d+)",stats)
            return tuple(map(int,found.groups())) if found else (0,0)
        self.addCleanup(lambda: self.assertEqual(cli("DBSIZE"), "0"))
        return dict(id=identity,name=identity,databaseType="redis",database="0",host="127.0.0.1",
                    port=port,username="qa",password=password,readOnly=True), count

    def test_mounted(self):
        for var in ("HOME","TMPDIR"):
            path = self.root / var
            path.mkdir(mode=0o700)
            self.env[var] = str(path)
        self.env.pop("REDISCLI_AUTH", None)
        counts_by_profile = {}
        profiles = []
        for name,allow,tag in [("rows-a",True,"qa-tag-alpha"),("rows-b",True,"qa-tag-beta"),
                                ("empty",True,None),("denied",False,"qa-tag-denied")]:
            profile, count = self.fixture(name,allow,tag)
            profiles.append(profile)
            counts_by_profile[name] = count
        self.write_tcp_profiles(profiles)
        store = self.store.read_bytes()
        for profile in profiles:
            self.assertFalse(profile["password"].encode() in store, "fixture secret persisted in plaintext")
        narrow_coords = None
        if SIZE == "960x640":
            # Measure both the scrolled tab and its clipping boundary; a keyed
            # tap can target a mounted tab that is physically offscreen.
            base = [tap(.65,"conn-open-rows-a"),tap(2.8,"native-kv-overview-browse")]
            raw = sup.settled(self.replay(base,until=4,size=SIZE,theme="light"))
            rx, ry, rw, rh = raw["native-kv-section-tabs"]["rect"]
            ox, oy = rx+30, ry+rh/2
            picker = raw["native-kv-db-picker"]["rect"][0]
            self.report("narrow-before", {k:raw[k]["rect"] for k in ("native-kv-tab-slowlog","native-kv-section-tabs","native-kv-db-picker")})
            for dx in (-400,400):
                wheel = dict(t=4.25,type="wheel",x=ox,y=oy,dx=dx,dy=0)
                cut = sup.settled(self.replay(base+[wheel],until=5,size=SIZE,theme="light"))
                x,y,w,h = cut["native-kv-tab-slowlog"]["rect"]
                lo, hi = max(rx,x), min(picker,x+w)
                if hi-lo>4:
                    narrow_coords = (ox,oy,dx,(lo+hi)/2,y+h/2)
                    self.report("narrow-after", {k:cut[k]["rect"] for k in ("native-kv-tab-slowlog","native-kv-section-tabs","native-kv-db-picker")})
                    break
            self.assertIsNotNone(narrow_coords,"Slow log tab not reachable through physical horizontal scroll")
        def open_tape(scroll_at, tap_at):
            if narrow_coords:
                ox,oy,dx,x,y = narrow_coords
                return [dict(t=scroll_at,type="wheel",x=ox,y=oy,dx=dx,dy=0),dict(t=tap_at,type="tap",x=x,y=y)]
            return [tap(tap_at,"native-kv-tab-slowlog")]
        for name, expected, foreign in [("rows-a","PING","ECHO"),
                ("rows-b","ECHO","PING"),("empty",None,None),("denied",None,"qa-tag-denied")]:
            with self.subTest(name=name, size=SIZE):
                count = counts_by_profile[name]
                actual = {}
                callbacks = {label:lambda label=label:actual.update({label:count()})
                             for label in ["before-open","after-open","before-refresh","after-refresh"]}
                tape = [tap(.65,"conn-open-"+name), tap(2.8,"native-kv-overview-browse"),
                        marker(4.8,"before-open"),
                        *open_tape(4.25,5.3), marker(7,"after-open"),
                        marker(7.3,"before-refresh"),tap(7.8,"native-kv-slowlog-refresh"),
                        marker(9.5,"after-refresh")]
                tree = self.replay(tape,until=10,size=SIZE,theme="light",marker_callbacks=callbacks)
                self.report(name, actual)
                nodes = sup.settled(tree)
                self.assertEqual(tree["viewport"],[int(x) for x in SIZE.split("x")])
                self.assertFalse(tree["dark_system"])
                self.assertIn("native-kv-slowlog-panel",nodes)
                rows = [k for k in nodes if k.startswith("native-kv-slowlog-row-")]
                text = {n.get("text") for n in tree["elements"] if "native-kv-slowlog-row-" in (n.get("path") or "")}
                if expected:
                    self.assertTrue(rows)
                    self.assertIn(expected,text)
                else:
                    self.assertFalse(rows)
                    self.assertIn("native-kv-slowlog-"+("unavailable" if name=="denied" else "empty"),nodes)
                if foreign:
                    self.assertNotIn(foreign,text)
                idx = int(name == "denied")
                self.assertEqual(actual["after-open"][idx],actual["before-open"][idx]+1)
                self.assertEqual(actual["after-refresh"][idx],actual["before-refresh"][idx]+1)
        self.assertTrue(self.store.read_bytes() == store, "fixture profiles changed")
        if sup.run.ARTIFACTS:
            for path in sup.run.ARTIFACTS.iterdir():
                for profile in profiles:
                    self.assertFalse(profile["password"].encode() in path.read_bytes(), "fixture secret present in artifact")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    sup.add_redis_arguments(p)
    p.add_argument("--binary", type=Path, required=True)
    p.add_argument("--sha256", required=True)
    p.add_argument("--artifacts",type=Path)
    p.add_argument("--size",choices=("960x640","1440x900"),default="960x640")
    args = p.parse_args()
    sup.REDIS = sup.configure_redis(p, args)
    SIZE = args.size
    if sup.REDIS is None:
        p.error("provide both private Redis fixture executables")
    sup.run.BINARY = args.binary.resolve(strict=True)
    with sup.run.BINARY.open("rb") as f:
        if hashlib.file_digest(f, "sha256").hexdigest() != args.sha256:
            p.error("native binary SHA-256 mismatch")
    sup.run.ARTIFACTS = args.artifacts
    if args.artifacts:
        args.artifacts.mkdir()
    suite = unittest.TestSuite([SlowLog("test_mounted")])
    raise SystemExit(not unittest.TextTestRunner(verbosity=2).run(suite).wasSuccessful())
