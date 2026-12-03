#!/usr/bin/env python3
"""Build and independently verify synthetic SQLite ER prediction fixtures.

  python3 e2e/rune/er_prediction.py ROOT
  python3 e2e/rune/er_prediction.py ROOT --outcomes OUTCOMES.json

ROOT must be new when generating fixtures. The second command is read-only
and compares a real adapter's semantic output against the sealed manifest.
No product predictor, application, timers, network, or user database is used
here. Expected inference is specified by scenario, never derived from SQL or
a reimplementation of the production scoring algorithm.
"""

from __future__ import annotations

import argparse
from collections import defaultdict
from contextlib import closing
import hashlib
import json
from pathlib import Path
import sqlite3

CATALOG = "synthetic-primary"
DECOY = "synthetic-other"
SMALL_TARGET = "Org.Units"
SMALL_SOURCE = 'Line."Detail'
AMBIGUOUS = ("Team.Ref", "Team_Ref")
MANIFEST_VERSION = 1


def ident(s):
    return '"' + s.replace('"', '""') + '"'


def relation(table, catalog=CATALOG):
    # The logical catalog labels distinguish two separate SQLite files, both
    # with physical schema "main". Never split a literal table name on dots.
    return [catalog, "main", table]


def edge(source, target, pairs, *, source_catalog=CATALOG, target_catalog=CATALOG):
    return [relation(source, source_catalog), relation(target, target_catalog),
            [list(pair) for pair in pairs]]


def json_bytes(value):
    return (json.dumps(value, ensure_ascii=False, indent=2, sort_keys=True) + "\n").encode()


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def table(name, columns, *, unique=(), references=()):
    fields = [f"{ident(c)} {kind}" for c, kind in columns]
    for key in unique:
        fields.append("UNIQUE (" + ", ".join(map(ident, key)) + ")")
    for target, pairs in references:
        source_cols, target_cols = zip(*pairs)
        fields.append(
            "FOREIGN KEY(" + ", ".join(map(ident, source_cols)) + ") REFERENCES "
            + ident(target) + "(" + ", ".join(map(ident, target_cols)) + ")"
        )
    return f"CREATE TABLE {ident(name)} (" + ", ".join(fields) + ");"


def small():
    key = (("id", "INTEGER PRIMARY KEY"), ("number", "INTEGER NOT NULL"),
           ("tenant", "INTEGER NOT NULL"))
    # Target column order (tenant, number) differs from both physical column
    # order and alphabetical order. Do not sort or split the composite pair.
    pairs = (("org_units_tenant", "tenant"), ("org_units_number", "number"))
    cols = (("id", "INTEGER PRIMARY KEY"), ("org_units_id", "INTEGER"),
            ("team_ref_id", "INTEGER"), ("org_units_number", "INTEGER"),
            ("org_units_tenant", "INTEGER"), ('Note "text".', "TEXT"))
    ddl = [table(SMALL_TARGET, key, unique=(("tenant", "number"),)),
           *(table(t, (("id", "INTEGER PRIMARY KEY"),)) for t in AMBIGUOUS),
           table(SMALL_SOURCE, cols, references=((SMALL_TARGET, pairs),))]
    composite = edge(SMALL_SOURCE, SMALL_TARGET, pairs)
    wanted = {
        "declared": [composite],
        "inferred": [edge(SMALL_SOURCE, SMALL_TARGET, (("org_units_id", "id"),))],
        "forbidden_inferred": [
            *[{"edge": edge(SMALL_SOURCE, t, (("team_ref_id", "id"),)),
               "why": "tie between two physically distinct normalized identifiers"}
              for t in AMBIGUOUS],
            {"edge": composite, "why": "declared composite is not duplicated as predicted"},
            *[{"edge": edge(SMALL_SOURCE, SMALL_TARGET, (pair,)),
               "why": "neither source column in the declared composite may be guessed"}
              for pair in pairs],
            {"edge": edge(SMALL_SOURCE, SMALL_TARGET, (("org_units_id", "id"),),
                          target_catalog=DECOY),
             "why": "identical bare table in a different physical database"},
        ],
    }
    expected_tables = dict(zip((SMALL_TARGET, *AMBIGUOUS, SMALL_SOURCE),
                               (key, (("id", "INTEGER PRIMARY KEY"),),
                                (("id", "INTEGER PRIMARY KEY"),), cols)))
    return ddl, expected_tables, wanted


def large():
    ddl, expected_tables = [], {}
    wanted = {"declared": [], "inferred": [], "forbidden_inferred": []}
    id_key = (("id", "INTEGER PRIMARY KEY"),)
    key = id_key + (("number", "INTEGER NOT NULL"), ("tenant", "INTEGER NOT NULL"))
    # Five disjoint 20-line cohorts: declared single, declared composite,
    # inferable single, wrong affinity, and unrelated name. Distinct literal
    # stems prevent accidental cross-cohort table-name matches.
    for i in range(100):
        parent, source = f"parent{i:03}", f"line{i:03}"
        expected_tables[parent] = key
        ddl.append(table(parent, key, unique=(("tenant", "number"),)))
        ordinary = ((f"{parent}_id", "id"),)
        group = i // 20
        if group == 1:
            pairs = ((f"{parent}_tenant", "tenant"), (f"{parent}_number", "number"))
            cols = id_key + tuple((left, "INTEGER") for left, _ in reversed(pairs))
        else:
            pairs = ordinary
            flavor = "TEXT" if group == 3 else "INTEGER"
            column = f"unrelated{i:03}_value" if group == 4 else ordinary[0][0]
            cols = id_key + ((column, flavor),)
        expected_tables[source] = cols
        ddl.append(table(source, cols, references=((parent, pairs),) if group < 2 else ()))
        if group < 2:
            declared = edge(source, parent, pairs)
            wanted["declared"].append(declared)
            wanted["forbidden_inferred"].append(
                {"edge": declared, "why": "declared identity must not be duplicated"})
            if group == 1:
                wanted["forbidden_inferred"].extend(
                    {"edge": edge(source, parent, (pair,)),
                     "why": "individual declared-composite source column is covered"}
                    for pair in pairs)
        elif group == 2:
            wanted["inferred"].append(edge(source, parent, ordinary))
        else:
            candidate = ordinary if group == 3 else ((column, "id"),)
            wanted["forbidden_inferred"].append(
                {"edge": edge(source, parent, candidate),
                 "why": "type family mismatch" if group == 3 else "unrelated names"})
    return ddl, expected_tables, wanted


def require(condition, detail):
    if not condition:
        raise ValueError(detail)


def key_set(edges):
    encoded = [json.dumps(e, ensure_ascii=False, separators=(",", ":")) for e in edges]
    require(len(set(encoded)) == len(encoded), "duplicate full qualified edge identity")
    return set(encoded)


def verify_sets(observed, expected, context):
    actual, want = key_set(observed), key_set(expected)
    require(actual == want,
            f"{context}: missing={sorted(want - actual)}; extra={sorted(actual - want)}")


def write_sqlite(path, statements):
    require(not path.exists(), f"refusing an existing database: {path.name}")
    with closing(sqlite3.connect(path)) as db:
        db.execute("PRAGMA journal_mode = DELETE")
        db.execute("PRAGMA foreign_keys = ON")
        db.executescript("BEGIN;\n" + "\n".join(statements) + "\nCOMMIT;")
        require(db.execute("PRAGMA foreign_key_check").fetchall() == [], "invalid fixture FK")


def observe(path, catalog):
    before = sha(path)
    with closing(sqlite3.connect(path.resolve().as_uri() + "?mode=ro", uri=True)) as db:
        db.execute("PRAGMA query_only = ON")
        db.execute("BEGIN")
        names = [name for (name,) in db.execute(
            "SELECT name FROM main.sqlite_schema WHERE type='table' ORDER BY name COLLATE BINARY"
        )]
        columns, unique_keys, declared = {}, {}, []
        name_set = set(names)
        for name in names:
            rows = db.execute(
                'SELECT cid, name, type, "notnull", pk, hidden '
                "FROM pragma_table_xinfo(?, 'main') ORDER BY cid", (name,)
            ).fetchall()
            columns[name] = rows
            unique_keys[name] = []
            for index_name, unique, origin, partial in db.execute(
                'SELECT name, "unique", origin, partial '
                "FROM pragma_index_list(?, 'main') ORDER BY name COLLATE BINARY", (name,)
            ):
                if unique and origin != "pk" and not partial:
                    index_columns = [col for (col,) in db.execute(
                        "SELECT name FROM pragma_index_info(?, 'main') ORDER BY seqno",
                        (index_name,)
                    )]
                    require(all(col is not None for col in index_columns),
                            "unexpected expression in the controlled fixture key")
                    unique_keys[name].append(index_columns)
            groups = defaultdict(list)
            for fk_id, seq, target, left, right in db.execute(
                'SELECT id, seq, "table", "from", "to" '
                "FROM pragma_foreign_key_list(?, 'main') ORDER BY id, seq", (name,)
            ):
                groups[fk_id].append((seq, target, left, right))
            for parts in groups.values():
                require([p[0] for p in parts] == list(range(len(parts))), "missing FK ordinal")
                targets = {p[1] for p in parts}
                require(len(targets) == 1 and targets <= name_set, "fixture FK target missing")
                declared.append(edge(name, parts[0][1], [(p[2], p[3]) for p in parts],
                                     source_catalog=catalog, target_catalog=catalog))
        db.rollback()
    require(before == sha(path), f"{path.name} changed during read-only oracle")
    for suffix in ("-wal", "-journal", "-shm"):
        require(not path.with_name(path.name + suffix).exists(), f"unexpected {suffix} file")
    return columns, unique_keys, declared


def generate(root):
    root.mkdir(mode=0o700)
    manifest = {"manifest_version": MANIFEST_VERSION, "synthetic": True,
                "scope": "SQLite fixture/PRAGMA oracle; no predictor or UI execution",
                "scenarios": {}}
    for label, factory, counts in (("four", small, (4, 11, 1, 1, 6)),
                                   ("two_hundred", large, (200, 520, 40, 20, 120))):
        statements, expected_tables, wanted = factory()
        db_path = root / f"{label}.sqlite"
        write_sqlite(db_path, statements)
        columns, keys, declared = observe(db_path, CATALOG)
        require(set(columns) == set(expected_tables), "table identity mismatch")
        exact_columns = []
        for name, rows in columns.items():
            expected = [(i, col, spec.split()[0], int(spec.endswith(" NOT NULL")),
                         int(spec.endswith(" PRIMARY KEY")), 0)
                        for i, (col, spec) in enumerate(expected_tables[name])]
            require(rows == expected, f"literal column/type/nullability/PK differs: {name!r}")
            expected_keys = [["tenant", "number"]] if len(expected) == 3 and (
                expected[1][1], expected[2][1]) == ("number", "tenant") else []
            require(keys[name] == expected_keys, f"unique-key identity/order differs: {name!r}")
            exact_columns.append({"relation": relation(name), "table_xinfo": rows,
                                  "ordered_unique_keys": keys[name]})
        verify_sets(declared, wanted["declared"], f"{label} SQLite FK oracle")
        positives = key_set(wanted["inferred"])
        negatives = key_set([n["edge"] for n in wanted["forbidden_inferred"]])
        require(not positives & negatives, "a case is both expected and forbidden")
        actual_counts = (len(columns), sum(map(len, columns.values())),
                         len(declared), len(positives), len(negatives))
        require(actual_counts == counts, f"{label}: wrong fixture counts {actual_counts}")
        manifest["scenarios"][label] = {
            **wanted, "tables": exact_columns, "database": db_path.name,
            "database_sha256": sha(db_path),
            "counts": dict(zip(("tables", "columns", "declared", "expected_inferred",
                                "explicit_forbidden_inferred"), actual_counts)),
        }

    decoy = root / "other_catalog.sqlite"
    write_sqlite(decoy, [table(SMALL_TARGET, (("id", "INTEGER PRIMARY KEY"),)),
                         table(SMALL_SOURCE, (("id", "INTEGER PRIMARY KEY"),))])
    cols, keys, declared = observe(decoy, DECOY)
    require(set(cols) == {SMALL_SOURCE, SMALL_TARGET} and not any(keys.values()) and not declared,
            "other-catalog identity control not isolated")
    manifest["other_catalog"] = {
        "database": decoy.name, "database_sha256": sha(decoy),
        "identities": [relation(t, DECOY) for t in sorted(cols)],
    }
    (root / "manifest.json").write_bytes(json_bytes(manifest))
    return manifest


def compare_outcomes(manifest, outcomes):
    """External adapter report: per scenario {'declared': [...], 'inferred': [...]}.
    The key format is [[catalog,schema,table],[catalog,schema,table],[[left,right],...]].
    Input order of edges is immaterial; order within an edge is exact.
    """
    expected = manifest["scenarios"]
    require(outcomes.keys() == expected.keys(), "missing or unexpected scenario")
    for name, observed in outcomes.items():
        require(observed.keys() == {"declared", "inferred"}, f"{name}: wrong result shape")
        for kind in ("declared", "inferred"):
            verify_sets(observed[kind], expected[name][kind], f"{name} {kind}")
        explicit_negatives = key_set([n["edge"] for n in expected[name]["forbidden_inferred"]])
        require(not key_set(observed["inferred"]) & explicit_negatives,
                f"{name}: emitted an explicitly forbidden inference")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--outcomes", type=Path)
    args = parser.parse_args()
    if args.outcomes is None:
        m = generate(args.root)
        print(json_bytes({name: s["counts"] for name, s in m["scenarios"].items()}).decode(),
              end="")
    else:
        m = json.loads((args.root / "manifest.json").read_text(encoding="utf-8"))
        require(m["manifest_version"] == MANIFEST_VERSION and m["synthetic"] is True,
                "unexpected fixture format")
        for record in (*m["scenarios"].values(), m["other_catalog"]):
            require(sha(args.root / record["database"]) == record["database_sha256"],
                    "database differs from the published fixture manifest")
        compare_outcomes(m, json.loads(args.outcomes.read_text(encoding="utf-8")))
        print("External semantic edge report matches both synthetic fixture manifests.")


if __name__ == "__main__":
    main()
