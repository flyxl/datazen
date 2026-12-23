#!/usr/bin/env python3
"""Headless Native Redis Home geometry and DB routing against loopback Redis."""
import argparse
import contextlib
import json
from pathlib import Path
import shutil
import tempfile

from rune_standalone import element, tap
from rune_tools_common import Lab, OPEN_CONNECTION


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--server", default=shutil.which("redis-server"))
    parser.add_argument("--cli", default=shutil.which("redis-cli"))
    parser.add_argument("--artifacts", type=Path)
    parser.add_argument("--theme", choices=("light", "dark"), default="light")
    args = parser.parse_args()
    if not args.server or not args.cli:
        parser.error("Redis server and CLI executables are required.")
    args.binary = args.binary.resolve(strict=True)
    args.server = str(Path(args.server).resolve(strict=True))
    args.cli = str(Path(args.cli).resolve(strict=True))
    if args.artifacts:
        args.artifacts.mkdir(parents=True, exist_ok=True)

    with contextlib.ExitStack() as stack:
        lab = Lab(
            args,
            stack,
            Path(stack.enter_context(tempfile.TemporaryDirectory(prefix="rune-redis-home-"))),
        )
        (lab.root / "settings.json").write_text(json.dumps({
            "ui": {"language": "en", "themeMode": args.theme},
            "onboarding": {"completed": True, "version": 1},
        }), encoding="utf-8")
        port = lab.port()
        lab.start(port)
        lab.store(port)
        assert lab.cli(port, "SET", "db0-key", "zero", db=0) == "OK"
        assert lab.cli(port, "SET", "db2-key", "two", db=2) == "OK"
        snapshots = {}
        for size in ("1440x900", "960x640"):
            suffix = size.replace("x", "-")
            screenshot = (
                args.artifacts / f"native-redis-home-{args.theme}-{suffix}.png"
                if args.artifacts else None
            )
            tree = lab.replay(
                f"redis-home-{args.theme}-{suffix}",
                OPEN_CONNECTION,
                5,
                size=size,
                snap=screenshot,
            )
            assert element(tree, "nav-conn-recent-tools")["expanded"] is False
            assert element(tree, "nav-conn-tools")["expanded"] is True
            page = element(tree, "native-kv-overview-page")
            actions = {
                key: element(tree, key)
                for key in (
                    "native-kv-overview-browse",
                    "native-kv-overview-console",
                    "native-kv-overview-pubsub",
                    "native-kv-overview-import-export",
                    "native-kv-overview-create-collection",
                )
            }
            assert element(tree, "native-kv-overview-summary")["text"] == "8.4.0"
            assert element(tree, "native-kv-overview-big-key-1")["label"] == "Open db0-key in DB 0"
            snapshots[size] = {
                "viewport": tree["viewport"],
                "overview": page["rect"],
                "server": element(tree, "native-kv-overview-server-card")["rect"],
                "performance": element(tree, "native-kv-overview-performance-card")["rect"],
                "actions": element(tree, "native-kv-overview-workbench-card")["rect"],
                "actionRects": {key: node["rect"] for key, node in actions.items()},
                "actionCount": len(actions),
                "version": "8.4.0",
                "database": "db0",
            }
        browse = lab.replay(
            "redis-home-dark-browse-db0",
            [*OPEN_CONNECTION, tap(4.0, "native-kv-overview-browse")],
            7.0,
            size="960x640",
        )
        assert element(browse, "native-kv-db-picker")["label"].startswith("DB 0,")
        keys = [node.get("label", "") for node in browse["elements"]
                if node.get("key", "").startswith("native-kv-key-")]
        assert "db0-key" in keys, keys
        assert "db2-key" not in keys, keys
        assert lab.cli(port, "GET", "db0-key", db=0) == "zero"
        assert lab.cli(port, "GET", "db2-key", db=2) == "two"
        if args.artifacts:
            (args.artifacts / f"native-redis-home-{args.theme}-geometry.json").write_text(
                json.dumps(snapshots, ensure_ascii=False, indent=2) + "\n",
                encoding="utf-8",
            )
        print(json.dumps({"theme": args.theme, "snapshots": snapshots, "db0Browse": keys}, ensure_ascii=False))


if __name__ == "__main__":
    main()
