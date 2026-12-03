#!/usr/bin/env python3
"""Stock Linux Rune Filter > SQL journey with an isolated, real SQLite table.

Usage: python3 filter_sql_preview.py --binary /path/to/datazen-native \
  --out /path/to/new-evidence-directory --theme light
Repeat for dark. It never queries saved user connections or runs SQL from a
user database. Compare the displayed driver SQL against the fixture's values.
"""
import argparse
import hashlib
import json
import os
import sqlite3
import subprocess
import tempfile
from pathlib import Path

from scenarios import fixture, tap, type_text, visible


def key(t, name, cmd=False):
    return {"t": t, "type": "key", "name": name, "cmd": cmd}


def sha(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def nodes(tree, key):
    return [n for n in tree["elements"] if n.get("key") == key and not n.get("exiting")
            and n["rect"][2] > 0 and n["rect"][3] > 0 and n.get("opacity", 0) > 0]


def text_at(tree, key):
    found = nodes(tree, key)
    assert len(found) == 1, (key, len(found))
    return found[0]["text"]


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--binary", required=True, type=Path)
    p.add_argument("--out", required=True, type=Path)
    p.add_argument("--theme", required=True, choices=("light", "dark"))
    p.add_argument("--size", choices=("1440x900", "960x640"),
                   help="override the default viewport for the selected theme")
    args = p.parse_args()
    exe, out = args.binary.resolve(strict=True), args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    size = args.size or ("1440x900" if args.theme == "light" else "960x640")
    receipts = {"theme": args.theme, "size": size, "binarySha256": sha(exe), "cases": {}}
    with tempfile.TemporaryDirectory(prefix="datazen-r41-") as folder:
        root = Path(folder)
        store, db, settings = root/"connections.json", root/"fixture.sqlite", root/"settings.json"
        fixture(store, db)
        profiles = json.loads(store.read_text())
        profiles["connections"][0]["readOnly"] = True
        store.write_text(json.dumps(profiles))
        settings.write_text(json.dumps({"ui": {"language": "en", "themeMode": args.theme},
                                       "rowCountMode": "exact", "defaultTableSort": "primaryKeyAsc"}))
        orig = [sha(x) for x in (store, db, settings)]
        with sqlite3.connect(db.as_uri()+"?mode=ro", uri=True) as oracle:
            oracle.execute("PRAGMA query_only=ON")
            expected = oracle.execute("SELECT * FROM customers ORDER BY id").fetchall()
            assert len(expected) == 2
            (root/"xdg-runtime").mkdir(mode=0o700)
            env = {k: v for k, v in os.environ.items() if not k.startswith("DATAZEN_")}
            env.update(DATAZEN_NATIVE_KEYRING="file", DATAZEN_NATIVE_CONNECTIONS=str(store),
                       XDG_DATA_HOME=str(root/"xdg-data"), XDG_CONFIG_HOME=str(root/"xdg-config"),
                       XDG_CACHE_HOME=str(root/"xdg-cache"), XDG_RUNTIME_DIR=str(root/"xdg-runtime"))
            def capture(name, seq, at):
                script, tree, png = [out/(name+x) for x in (".input.json", ".tree.json", ".png")]
                script.write_text(json.dumps(seq))
                cmd = [str(exe), "--script", str(script), "--tree", str(tree), "--snap", str(png),
                       "--theme", args.theme, "--size", size, "--scale", "1", "--realtime",
                       "--at", str(at)]
                result = subprocess.run(cmd, env=env, cwd=root, capture_output=True, text=True, timeout=90)
                (out/(name+".log")).write_text(result.stdout+result.stderr)
                assert result.returncode == 0, (name, result.returncode, result.stderr[-1500:])
                assert png.read_bytes()[:8] == b"\x89PNG\r\n\x1a\n"
                parsed = json.loads(tree.read_bytes())
                receipts["cases"][name] = {"screenshotSha256": sha(png), "treeSha256": sha(tree)}
                return parsed
            T = "filter-preview-sql"
            open_table = [tap(.5, "conn-open-e2e-sqlite"), tap(3, "tree-table-customers")]
            root_tree = capture("closed", open_table, 4.35)
            assert visible(root_tree, key="table-filter-toggle") and not visible(root_tree, key=T)
            manual = open_table + [tap(4.5, "table-filter-toggle")]
            first = manual + [tap(5.05, T)]
            initial = capture("initial", first, 5.65)
            a = manual + [tap(5.05, "filter-condition-column-trigger"), tap(5.29, "option1"), tap(5.5, "filter-condition-value"),
                          type_text(5.9, "ada"), tap(6.35, "filter-apply")]
            a_tree = capture("applied-a", a+[tap(7.25, T)], 7.9)
            dirty = a+[tap(7.25, "filter-condition-value"), key(7.6, "a", True), type_text(7.92, "lin")]
            dirty_tree = capture("dirty-b", dirty+[tap(8.45, T)], 9.1)
            b = dirty+[tap(8.45, "filter-apply"), tap(9.35, T)]
            b_tree = capture("applied-b", b, 10.0)
            def statements(tree):
                assert visible(tree, key="filter-sql-preview-dialog")
                data = text_at(tree, "filter-sql-preview-data-text")
                exact = text_at(tree, "filter-sql-preview-exact-count-text")
                count_key = "filter-sql-preview-count-text"
                return (data, exact, text_at(tree,count_key) if nodes(tree,count_key) else None)
            sa, sb = statements(a_tree), statements(b_tree)
            assert statements(dirty_tree) == sa and sa != sb, "preview must use applied, not typed, predicate"
            for name, sql, expect in [("initial", statements(initial), expected),
                                      ("applied-a", sa, expected[:1]), ("dirty-b", statements(dirty_tree), expected[:1]),
                                      ("applied-b", sb, expected[1:])]:
                for statement in filter(None, sql):
                    assert statement.lstrip().upper().startswith("SELECT "), statement
                assert oracle.execute(sql[0]).fetchall() == expect, (name, sql[0], expect)
                assert oracle.execute(sql[1]).fetchone() == (len(expect),), (name, sql[1])
                if sql[2]: assert oracle.execute(sql[2]).fetchone() == (len(expect),)
                receipts["cases"][name]["sql"] = sql
            copy = b+[tap(10.15, "filter-sql-preview-copy")]
            copied = capture("copy-feedback", copy, 10.65)
            assert visible(copied, text="Copied", within="filter-sql-preview-copy")
            escaped = capture("escape", copy+[key(10.85, "Escape")], 11.45)
            assert not visible(escaped,key="filter-sql-preview-dialog")
            assert nodes(escaped, T)[0].get("focused"), "Escape must restore the SQL action"
            assert visible(escaped, key="filter-body") and visible(escaped, text="fixture-lin")
            assert [sha(x) for x in (store, db, settings)] == orig
        (out/"receipt.json").write_text(json.dumps(receipts, indent=2, ensure_ascii=False)+"\n")
        print(f"{args.theme}: {len(receipts['cases'])} stock mounted states passed; evidence: {out}")


if __name__ == "__main__":
    main()
