//! Extracted scalar preview functions from before/after git refs; wrappers
//! reproduce the removed owned per-paint projection vs borrowed owner.
//! This is not a substitute for actual mounted Owner/Tx regression tests.
mod ask_new;
mod ask_old;
mod favorite_new;
mod favorite_old;

use rune_edit::TextEdit;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    hint::black_box,
    ops::Range,
    sync::atomic::{AtomicU64, Ordering::Relaxed},
    time::Instant,
};

include!("display_lines.rs");

struct Alloc;
static N: AtomicU64 = AtomicU64::new(0);
static B: AtomicU64 = AtomicU64::new(0);
unsafe impl GlobalAlloc for Alloc {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        N.fetch_add(1, Relaxed);
        B.fetch_add(l.size() as u64, Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        N.fetch_add(1, Relaxed);
        B.fetch_add(n as u64, Relaxed);
        unsafe { System.realloc(p, l, n) }
    }
}
#[global_allocator]
static ALLOC: Alloc = Alloc;
fn take() -> (u64, u64) {
    (N.swap(0, Relaxed), B.swap(0, Relaxed))
}
fn measure<T: Eq + std::fmt::Debug>(label: &str, old: impl Fn() -> T, new: impl Fn() -> T) {
    assert_eq!(old(), new());
    let mut times = [vec![], vec![]];
    let mut allocated = [(0, 0); 2];
    for t in 0..34 {
        for m in [t % 2, 1 - t % 2] {
            take();
            let start = Instant::now();
            let out = if m == 0 { old() } else { new() };
            let time = start.elapsed().as_nanos();
            let stats = take();
            black_box(&out);
            drop(out);
            if t >= 6 {
                times[m].push(time);
                allocated[m] = stats;
            }
        }
    }
    for m in 0..2 {
        times[m].sort_unstable();
        println!(
            "{label} {} alloc={} bytes={} p50_us={:.3}",
            if m == 0 { "owned" } else { "borrowed" },
            allocated[m].0,
            allocated[m].1,
            times[m][14] as f64 / 1_000.
        );
    }
}

type FavoritePreview = (String, usize, usize, bool, bool, String, String);
fn favorite(name: &TextEdit, sql: &str, paint: fn(&str) -> String) -> FavoritePreview {
    // Common owned visible title/selection, disabled state, collapsed visual
    // text and original accessible label. Only the removed VM copies differ.
    (
        name.text.clone(),
        name.anchor,
        name.focus,
        name.focused,
        name.text.trim().is_empty(),
        paint(sql),
        sql.to_owned(),
    )
}
fn favorite_old(name: &TextEdit, sql: &str) -> FavoritePreview {
    let copied_name = black_box(name.clone());
    let copied_sql = black_box(sql.to_owned());
    favorite(&copied_name, &copied_sql, favorite_old::preview_paint)
}
fn favorite_new(name: &TextEdit, sql: &str) -> FavoritePreview {
    favorite(name, sql, favorite_new::preview_paint)
}

type AskPreview = (Option<((u32, u32), String)>, u32, String);
fn ask_old(doc: &str, range: Option<Range<usize>>, count: u32) -> AskPreview {
    let current = range.and_then(|r| {
        let lines = display_lines(doc, r.clone())?;
        Some((lines, doc[r].trim().to_owned()))
    });
    let all = black_box(doc.trim().to_owned());
    (
        current.map(|(lines, sql)| (lines, ask_old::preview(&sql))),
        count,
        ask_old::preview(&all),
    )
}
fn ask_new(doc: &str, range: Option<Range<usize>>, count: u32) -> AskPreview {
    let current = range.and_then(|r| {
        let lines = display_lines(doc, r.clone())?;
        Some((lines, doc[r].trim()))
    });
    (
        current.map(|(lines, sql)| (lines, ask_new::preview(sql))),
        count,
        ask_new::preview(doc.trim()),
    )
}

fn main() {
    for title in ["", "   ", "中文 title  ", "valid favorite"] {
        let mut name = TextEdit::new(title.to_owned());
        name.focused = true;
        name.anchor = title.len();
        for sql in [
            "",
            " SELECT 'first',\r\n\t'別の行'; ",
            "a\u{00a0}b  c",
            "SELECT 999",
        ] {
            assert_eq!(favorite_old(&name, sql), favorite_new(&name, sql));
            assert_eq!(favorite_new(&name, sql).6, sql);
        }
    }
    println!("Favorite 16 exact output cases");
    let mut name = TextEdit::new("Actual favorite 标题".to_owned());
    name.focused = true;
    for size in [64usize, 64 * 1024, 1024 * 1024] {
        let sql = format!(
            "SELECT '{}';\r\n  SELECT 'unicode 日本語';",
            "x".repeat(size)
        );
        measure(
            &format!("Favorite {} bytes", sql.len()),
            || favorite_old(&name, &sql),
            || favorite_new(&name, &sql),
        );
    }

    let mut cases = 0;
    for n in 0..=250 {
        for pattern in ["x", "é", "𐐷", "界", "e\u{0301}", "\r\n", "  ", "2027"] {
            let s = pattern.repeat(n);
            assert_eq!(ask_old::preview(&s), ask_new::preview(&s));
            cases += 1;
        }
    }
    for doc in [
        "",
        "   ",
        "SELECT 1;",
        "\r\nSELECT '日本';\r\n SELECT 'é';  ",
        " SELECT '𐐷';  ",
    ] {
        for range in [
            None,
            Some(0..doc.len()),
            Some(0..0),
            Some(doc.len()..doc.len()),
            Some(0..doc.len() + 1),
        ] {
            assert_eq!(ask_old(doc, range.clone(), 2), ask_new(doc, range, 2));
            cases += 1;
        }
    }
    println!("Ask {cases} exact scalar preview/current-line output cases");
    for n in [64usize, 64 * 1024, 1024 * 1024] {
        let prefix = "SELECT 1;\r\n";
        let doc = format!("{prefix}SELECT '{}';", "x".repeat(n));
        for (label, range) in [
            ("first short", Some(0..prefix.len())),
            ("last long", Some(prefix.len()..doc.len())),
            ("no current", None),
        ] {
            measure(
                &format!("Ask {label}, {} bytes", doc.len()),
                || ask_old(&doc, range.clone(), 2),
                || ask_new(&doc, range.clone(), 2),
            );
        }
    }
    println!("Local preparation only; no renderer, query, DB, ownership checks or whole-app latency measured.");
}
