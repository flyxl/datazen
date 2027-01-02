use super::{build_surface, read_only_sql_code_block};
use crate::sql_editor::SqlEditor;
use datazen_ui_api::SqlSyntaxTheme;
use rune::{col, Cx, El, Env, PaintCommand, Runtime};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::hint::black_box;

fn previous_read_only_block(doc: &str, preset: Option<SqlSyntaxTheme>, dark: bool) -> El {
    let editor = SqlEditor::from_doc(doc);
    let preset = preset.map(SqlSyntaxTheme::id).map(str::to_owned);
    build_surface(
        editor.doc(),
        preset.as_deref().and_then(SqlSyntaxTheme::from_id),
        Some(&editor),
        dark,
    )
}

fn element<S: 'static>(rt: &Runtime<S>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("{key}: is laid out"))
}

struct Scene {
    doc: String,
    preset: Option<SqlSyntaxTheme>,
    previous: bool,
}

fn view(scene: &Scene, cx: &mut Cx<Scene>) -> El {
    let dark = cx.system_dark();
    let block = if scene.previous {
        previous_read_only_block(&scene.doc, scene.preset, dark)
    } else {
        read_only_sql_code_block(&scene.doc, scene.preset, dark)
    };
    col()
        .key("read-only-page")
        .w_full()
        .h_full()
        .padding(24.0)
        .child(block)
}

fn runtime(
    doc: &str,
    preset: Option<SqlSyntaxTheme>,
    dark: bool,
    size: (f32, f32),
    previous: bool,
) -> Runtime<Scene> {
    Runtime::new(
        Scene {
            doc: doc.to_owned(),
            preset,
            previous,
        },
        view,
        size,
        Env {
            system_dark: dark,
            scale: 1.0,
        },
    )
}

fn assert_same_frame(old: &mut Runtime<Scene>, new: &mut Runtime<Scene>) {
    let old_frame = old.frame_snapshot(0.0).snapshot;
    let new_frame = new.frame_snapshot(0.0).snapshot;
    assert!(old_frame
        .commands
        .iter()
        .any(|command| matches!(command, PaintCommand::Text(_))));
    assert_eq!(old_frame.viewport, new_frame.viewport);
    assert_eq!(old_frame.commands.len(), new_frame.commands.len());
    for (index, (a, b)) in old_frame
        .commands
        .iter()
        .zip(&new_frame.commands)
        .enumerate()
    {
        assert_eq!(a, b, "semantic paint command {index}");
    }
    assert_eq!(old_frame, new_frame);

    let old_elements = old.elements();
    let new_elements = new.elements();
    assert_eq!(old_elements.len(), new_elements.len());
    for (a, b) in old_elements.iter().zip(&new_elements) {
        assert_eq!(
            (&a.key, &a.path, a.role, &a.text),
            (&b.key, &b.path, b.role, &b.text)
        );
        assert_eq!(
            (a.rect, a.visible, a.scroll_axes, a.clips),
            (b.rect, b.visible, b.scroll_axes, b.clips),
            "geometry of {}",
            a.path
        );
        assert_eq!(
            (a.focusable, a.focused, &a.selected),
            (b.focusable, b.focused, &b.selected),
            "input state of {}",
            a.path
        );
    }
    let root = new_elements
        .iter()
        .find(|element| element.key.as_deref() == Some("sql-code-block"))
        .expect("the real read-only surface is mounted");
    assert!(!root.focusable);
    assert_eq!(root.scroll_axes, [true, true]);
}

#[test]
fn borrowed_block_keeps_the_fresh_editor_tree_spans_and_clipping() {
    const MIXED: &str = "-- 表\nCREATE TABLE \"t.name\" (id INTEGER, title TEXT);\n\nSELECT 1.5, '你好' FROM \"t.name\";\n";
    for dark in [false, true] {
        for size in [(960.0, 640.0), (1440.0, 816.0)] {
            for preset in [
                None,
                Some(SqlSyntaxTheme::DEFAULT),
                Some(SqlSyntaxTheme::from_id("monokai").unwrap()),
            ] {
                for doc in ["", "\n", MIXED] {
                    let mut old = runtime(doc, preset, dark, size, true);
                    let mut new = runtime(doc, preset, dark, size, false);
                    assert_same_frame(&mut old, &mut new);
                }
            }
        }
    }
}

#[test]
fn borrowed_block_keeps_actual_scroll_and_sticky_gutter_geometry() {
    let doc = (0..60)
        .map(|index| format!("SELECT '{index} {}';", "长内容".repeat(80)))
        .collect::<Vec<_>>()
        .join("\n");
    let preset = Some(SqlSyntaxTheme::DEFAULT);
    let mut old = runtime(&doc, preset, false, (960.0, 640.0), true);
    let mut new = runtime(&doc, preset, false, (960.0, 640.0), false);
    assert_same_frame(&mut old, &mut new);
    let first_rect = element(&new, "sql-line-0").rect;
    for rt in [&mut old, &mut new] {
        let (x, y) = rt.find("sql-code-block").expect("viewport");
        rt.wheel_xy(x, y, -240.0, -400.0);
        for _ in 0..40 {
            rt.frame(1.0 / 60.0);
        }
    }
    assert_same_frame(&mut old, &mut new);
    assert!(element(&new, "sql-line-0").rect[1] < first_rect[1]);
    let gutter = element(&new, "sql-code-block-gutters");
    let viewport = element(&new, "sql-code-block");
    assert!(gutter.rect[0] >= viewport.rect[0]);
}

thread_local! {
    static MEASURED: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
}

struct CountingAllocator;

fn record(bytes: usize) {
    let _ = MEASURED.try_with(|counter| {
        if let Some((count, total)) = counter.get() {
            counter.set(Some((count.saturating_add(1), total.saturating_add(bytes))));
        }
    });
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(layout.size());
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record(layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        record(size);
        unsafe { System.realloc(ptr, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

pub(crate) fn measure<T>(run: impl FnOnce() -> T) -> (T, (usize, usize)) {
    struct Stop;
    impl Drop for Stop {
        fn drop(&mut self) {
            MEASURED.with(|counter| counter.set(None));
        }
    }
    MEASURED.with(|counter| {
        assert!(counter.get().is_none());
        counter.set(Some((0, 0)));
    });
    let stop = Stop;
    let output = black_box(run());
    let result = MEASURED.with(|counter| counter.get().unwrap());
    drop(stop);
    (output, result)
}

fn measured(run: impl FnOnce() -> El) -> (usize, usize) {
    let (tree, result) = measure(run);
    drop(tree);
    result
}

#[test]
fn borrowed_block_does_not_clone_the_read_only_document_or_build_selection_edges() {
    let doc = (0..200)
        .map(|i| {
            format!(
                "CREATE TABLE t{i} (id INTEGER, value TEXT DEFAULT '{}');",
                "text".repeat(20)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let theme = Some(SqlSyntaxTheme::DEFAULT);
    drop(previous_read_only_block(&doc, theme, false));
    drop(read_only_sql_code_block(&doc, theme, false));
    let before = measured(|| previous_read_only_block(black_box(&doc), theme, false));
    let after = measured(|| read_only_sql_code_block(black_box(&doc), theme, false));
    eprintln!("actual read-only SQL tree ({} bytes, 200 lines): old={} allocations/{}B new={} allocations/{}B", doc.len(), before.0, before.1, after.0, after.1);
    assert!(
        before.0 > after.0 && before.1 >= after.1 + doc.len(),
        "the fresh editor should have copied the prior source and built otherwise unused selection edges"
    );
}
