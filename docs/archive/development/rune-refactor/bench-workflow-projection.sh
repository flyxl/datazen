#!/usr/bin/env bash
# Focused, offline comparison of the actual old and new Workflow projection code.
set -euo pipefail

root=$(git -C "$(dirname -- "${BASH_SOURCE[0]}")" rev-parse --show-toplevel)
baseline=${1:-3dd7d2ad69ad404da3dbfba1028a2d8735f18155}
source=crates/datazen-ui/src/views/workflow/step_result_utils.rs
scratch=$(mktemp -d "${TMPDIR:-/tmp}/datazen-workflow-projection.XXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
mkdir "$scratch/src"
git -C "$root" show "$baseline:$source" >"$scratch/src/old.rs"
cp "$root/$source" "$scratch/src/new.rs"
cp "$root/Cargo.lock" "$scratch/Cargo.lock"

python3 - "$scratch" "$root" <<'PY'
import json
import pathlib
import sqlite3
import sys

base, root = map(pathlib.Path, sys.argv[1:])
ui_api = json.dumps(str(root / "crates/datazen-ui-api"), ensure_ascii=False)
(base / "Cargo.toml").write_text(f'''
[package]
name = "workflow-typed-view-probe"
version = "0.0.0"
edition = "2021"

[dependencies]
serde_json = "1"
datazen-ui-api = {{ path = {ui_api} }}
''', encoding="utf-8")

with sqlite3.connect(base / "fixture.sqlite") as db:
    columns = [f"c{i:02d}" for i in range(20)]
    db.execute(f"create table workflow_rows({','.join(columns)})")
    db.executemany(
        f"insert into workflow_rows values ({','.join('?' for _ in columns)})",
        ((i, *(None if (i + j) % 17 == 0 else f"sample-{i:05d}-{j:02d}-{'x'*24}"
                for j in range(1, 20))) for i in range(10_000)),
    )
    db.row_factory = sqlite3.Row
    for count in (100, 1000, 10_000):
        rows = [dict(row) for row in db.execute(
            "select * from workflow_rows order by c00 limit ?", (count,))]
        assert len(rows) == count and rows[-1]["c00"] == count - 1
        with (base / f"fixture-{count}.json").open("w", encoding="utf-8") as f:
            json.dump({"rows_count": 123, "rows": {
                "columns": [{"name": c, **({"dataType": "int8"} if i == 0 else {})}
                            for i, c in enumerate(columns)],
                "rows": rows, "rows_count": count + 7,
            }}, f)
PY

# Only the unused status-color adapter is stubbed. Both projection modules
# above are verbatim source; the report DTO comes from the unchanged API crate.
cat >"$scratch/src/main.rs" <<'RS'
#![allow(dead_code)]
extern crate self as rune;
#[derive(Clone, Copy)]
pub struct Color;
mod ui {
    pub mod kit {
        pub struct Ink {
            pub fg: crate::Color,
        }
        pub struct Palette {
            pub success: Ink,
            pub warning: Ink,
            pub danger: Ink,
        }
        pub struct Kit {
            pub c: Palette,
        }
        pub fn kit(_: bool) -> Kit {
            Kit {
                c: Palette {
                    success: Ink { fg: crate::Color },
                    warning: Ink { fg: crate::Color },
                    danger: Ink { fg: crate::Color },
                },
            }
        }
    }
}
mod new;
mod old;

use serde_json::Value;
use std::{hint::black_box, time::Instant};

fn old_step(result: Value) -> old::StepExecutionResult {
    old::StepExecutionResult {
        step_id: "report".into(),
        step_type: Some("query".into()),
        status: old::WorkflowStepStatus::Success,
        result: Some(result),
        execution_time_ms: 7,
        error: None,
        connection_name: None,
        sql_executed: Some("SELECT * FROM workflow_rows".into()),
    }
}
fn new_step(result: Value) -> new::StepExecutionResult {
    new::StepExecutionResult {
        step_id: "report".into(),
        step_type: Some("query".into()),
        status: new::WorkflowStepStatus::Success,
        result: Some(result),
        execution_time_ms: 7,
        error: None,
        connection_name: None,
        sql_executed: Some("SELECT * FROM workflow_rows".into()),
    }
}
fn legacy(step: &old::StepExecutionResult) {
    let statement = old::step_to_statement_result(step).unwrap();
    let preview = old::step_to_statement_preview(step).unwrap();
    black_box((&statement, &preview));
    black_box((
        old::is_chartable_preview(&preview),
        preview.rows_count,
        statement.rows.len(),
    ));
}
fn candidate(step: &new::StepExecutionResult) {
    let detail = new::step_statement(step).unwrap();
    black_box(&detail);
    black_box((
        detail.is_chartable(),
        detail.rows_count,
        detail.statement.rows.len(),
    ));
}
fn quantiles(times: &mut [f64]) -> (f64, f64) {
    times.sort_unstable_by(f64::total_cmp);
    (
        times[times.len() / 2],
        times[(times.len() * 95).div_ceil(100) - 1],
    )
}
fn cells(rows: &[Vec<Option<Value>>]) -> usize {
    rows.iter().map(Vec::len).sum()
}
fn main() {
    let files: Vec<_> = std::env::args().skip(1).collect();
    for file in files {
        let payload: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
        let old = old_step(payload.clone());
        let new = new_step(payload);
        let old_result = old::step_to_statement_result(&old).unwrap();
        let old_preview = old::step_to_statement_preview(&old).unwrap();
        let new_result = new::step_statement(&new).unwrap();
        assert_eq!(new_result.statement.rows, old_result.rows);
        assert_eq!(new_result.statement.rows, old_preview.rows);
        assert_eq!(new_result.statement.columns, old_result.columns);
        assert_eq!(new_result.rows_count, old_preview.rows_count);
        assert_eq!(
            new_result.is_chartable(),
            old::is_chartable_preview(&old_preview)
        );
        let row_count = new_result.statement.rows.len();
        let projected_old = cells(&old_result.rows) + cells(&old_preview.rows);
        let projected_new = cells(&new_result.statement.rows);
        assert_eq!(projected_old, 2 * row_count * 20);
        assert_eq!(projected_new, row_count * 20);
        drop((old_result, old_preview, new_result));
        for _ in 0..7 {
            legacy(&old);
            candidate(&new);
        }
        let (mut before, mut after) = (vec![], vec![]);
        for i in 0..41 {
            if i % 2 == 0 {
                let t = Instant::now();
                legacy(&old);
                before.push(t.elapsed().as_secs_f64() * 1000.0);
                let t = Instant::now();
                candidate(&new);
                after.push(t.elapsed().as_secs_f64() * 1000.0);
            } else {
                let t = Instant::now();
                candidate(&new);
                after.push(t.elapsed().as_secs_f64() * 1000.0);
                let t = Instant::now();
                legacy(&old);
                before.push(t.elapsed().as_secs_f64() * 1000.0);
            }
        }
        let (p50a, p95a) = quantiles(&mut before);
        let (p50b, p95b) = quantiles(&mut after);
        println!("{row_count}x20 cells {projected_old}->{projected_new}; p50 {p50a:.3}->{p50b:.3} ms p95 {p95a:.3}->{p95b:.3} ms (41 paired runs)");
    }
}
RS

cd "$scratch"
CARGO_TARGET_DIR="$scratch/target" CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-1}" \
    cargo run --offline --release -- fixture-100.json fixture-1000.json fixture-10000.json
