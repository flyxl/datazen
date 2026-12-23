#!/usr/bin/env python3
"""Replay Column Stats from a read-only SQLite Navigator table at one viewport."""
import argparse
import json
import os
import sqlite3
import subprocess
import tempfile
from threading import Event, Timer
from pathlib import Path

from scenarios import fixture, tap, type_text, visible

DIALOG = "column-stats-dialog"
GRID = "data-grid-scroll"
MENU = "table-column-freeze"
ITEM = f"{MENU}-item5"


def key(at, name):
    return {"t": at, "type": "key", "name": name}


def right_click(at, raw):
    return {"t": at, "type": "secondary-click", "key": f"head-{raw}"}


def element(tree, name):
    nodes = [node for node in tree["elements"] if node.get("key") == name
             and not node.get("exiting") and node["opacity"] > 0]
    assert len(nodes) == 1, (name, len(nodes))
    return nodes[0]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--size", choices=["960x640", "700x560"], required=True)
    parser.add_argument("--theme", choices=("light", "dark"), default="light")
    args = parser.parse_args()
    binary, out = args.binary.resolve(strict=True), args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)

    with tempfile.TemporaryDirectory(prefix="datazen-r40-") as directory:
        root = Path(directory)
        store, database = root / "connections.json", root / "fixture.sqlite"
        fixture(store, database)
        profiles = json.loads(store.read_text())
        profiles["connections"][0]["readOnly"] = True
        store.write_text(json.dumps(profiles))
        with sqlite3.connect(database) as db:
            db.executescript('''
                ALTER TABLE customers ADD COLUMN "score ""value""" INTEGER;
                UPDATE customers SET "score ""value""" = CASE id WHEN 1 THEN 5 ELSE 15 END;
                INSERT INTO customers VALUES (3, 'fixture-many', NULL);
                WITH RECURSIVE numbers(id) AS (
                    VALUES(4) UNION ALL SELECT id + 1 FROM numbers WHERE id < 503
                )
                INSERT INTO customers SELECT id, 'fixture-many', 10 FROM numbers;
            ''')
        (root / "settings.json").write_text(json.dumps({
            "ui": {"language": "en", "themeMode": args.theme, "tablePageSize": 25},
        }))
        before = database.read_bytes()
        env = {name: value for name, value in os.environ.items() if not name.startswith("DATAZEN_")}
        runtime = root / "xdg-runtime"
        runtime.mkdir(mode=0o700)
        env.update({
            "DATAZEN_NATIVE_KEYRING": "file",
            "DATAZEN_NATIVE_CONNECTIONS": str(store),
            "XDG_DATA_HOME": str(root / "xdg-data"),
            "XDG_CONFIG_HOME": str(root / "xdg-config"),
            "XDG_CACHE_HOME": str(root / "xdg-cache"),
            "XDG_RUNTIME_DIR": str(runtime),
        })

        def replay(name, actions, at, change=None, release=None):
            script = out / f"{name}.input.json"
            tree = out / f"{name}.tree.json"
            image = out / f"{name}.png"
            script.write_text(json.dumps(actions))
            command = [str(binary), "--script", str(script), "--tree", str(tree),
                       "--snap", str(image), "--at", str(at), "--theme", "light",
                       "--size", args.size, "--scale", "1", "--realtime"]
            mutation = Timer(4.35, change) if change else None
            if mutation:
                mutation.start()
            try:
                result = subprocess.run(command, cwd=root, env=env, capture_output=True,
                                        text=True, timeout=60)
            finally:
                if release is not None:
                    release.set()
                if mutation:
                    mutation.join()
            (out / f"{name}.log").write_text(result.stdout + result.stderr)
            assert result.returncode == 0, (name, result.stderr[-2000:])
            assert image.read_bytes().startswith(b"\x89PNG\r\n\x1a\n")
            return json.loads(tree.read_bytes())

        open_table = [tap(.5, "conn-open-e2e-sqlite"), tap(3, "tree-table-customers")]
        popup = open_table + [right_click(4.8, 2)]
        menu = replay("header-menu", popup, 5.4)
        assert visible(menu, text="Column Stats", within=ITEM)
        assert not visible(menu, text="Import Data", within=f"{MENU}-menu")

        numeric = popup + [key(5.4, "End"), key(5.75, "Enter")]
        ready = replay("numeric", numeric, 7)
        assert visible(ready, key=DIALOG)
        assert element(ready, f"{DIALOG}-title")["text"] == 'Column Stats — score "value"'
        value_edges = []
        for index, value in enumerate(["503", "502", "1", "3", "5", "15", "10"]):
            metric = element(ready, f"{DIALOG}-cell-{index}-value")
            assert metric["text"] == value
            assert metric["rect"][0] > element(ready, f"{DIALOG}-cell-{index}-label")["rect"][0]
            value_edges.append(metric["rect"][0] + metric["rect"][2])
        assert max(value_edges) - min(value_edges) < 1
        assert not visible(ready, key=f"{DIALOG}-avg-note")
        x, y, w, h = element(ready, DIALOG)["rect"]
        width, height = ready["viewport"]
        assert x >= 0 and y >= 0 and x + w <= width and y + h <= height

        filtered = open_table + [
            tap(4.5, "filter-column"),
            tap(5.0, "filter-input"),
            type_text(5.45, "ada"),
            key(6.1, "Enter"),
        ]
        filtered_grid = replay("filtered-grid", filtered, 7.15)
        assert visible(filtered_grid, text="fixture-ada", within=GRID)
        assert not visible(filtered_grid, text="fixture-lin", within=GRID)
        filtered_stats = replay("filtered-stats", filtered + [
            right_click(7.35, 2),
            tap(7.85, ITEM),
        ], 9)
        assert element(filtered_stats, f"{DIALOG}-cell-0-value")["text"] == "503"

        escaped = replay("escape", numeric + [key(7.1, "Escape")], 7.8)
        assert not visible(escaped, key=DIALOG)
        assert element(escaped, GRID).get("focused")

        strings = open_table + [right_click(4.8, 1), tap(5.4, ITEM)]
        ready = replay("text", strings, 6.8)
        assert visible(ready, key=f"{DIALOG}-avg-note")
        assert not visible(ready, key=f"{DIALOG}-cell-6-value")
        assert element(ready, f"{DIALOG}-cell-4-value")["text"] == "fixture-ada"
        assert element(ready, f"{DIALOG}-cell-5-value")["text"] == "fixture-many"
        closed = replay("keyboard-close", strings + [key(7.1, "Enter")], 7.8)
        assert not visible(closed, key=DIALOG)
        assert element(closed, GRID).get("focused")
        def hold_exclusive_lock(release):
            with sqlite3.connect(database) as db:
                db.execute("BEGIN EXCLUSIVE")
                release.wait(timeout=20)
                db.rollback()

        release = Event()
        loading = replay("loading", numeric, 6.4,
                         change=lambda: hold_exclusive_lock(release), release=release)
        assert visible(loading, key=f"{DIALOG}-spinner")
        assert not visible(loading, key=f"{DIALOG}-stats")

        release = Event()
        cancelled = replay("cancel-loading", numeric + [key(6.4, "Escape")], 7.1,
                           change=lambda: hold_exclusive_lock(release), release=release)
        assert not visible(cancelled, key=DIALOG)
        assert element(cancelled, GRID).get("focused")
        assert database.read_bytes() == before

        def drop_selected_column():
            with sqlite3.connect(database) as db:
                db.execute('ALTER TABLE customers DROP COLUMN "score ""value"""')

        failure = replay("removed-column", numeric, 7, change=drop_selected_column)
        assert visible(failure, key=f"{DIALOG}-error")
        assert not visible(failure, key=f"{DIALOG}-stats")

    print(f"{args.size}: read-only table stats, quoted identifiers, modal and focus passed")


if __name__ == "__main__":
    main()
