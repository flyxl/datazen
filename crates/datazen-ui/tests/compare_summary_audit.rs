//! T286 audit (tester): independent checks of the summary. Fresh
//! observation channels: the explain button's disabled flag through the
//! element's disabled channel, geometry at both window sizes and the light
//! theme build path.

use rune::{col, Cx, El, Env, Runtime};

use datazen_ui::views::data_sync::compare_summary::CompareSummary;
use datazen_ui::views::data_sync::mapping_view::CompareSummaryStats;

fn env(dark: bool) -> Env {
    Env {
        system_dark: dark,
        scale: 1.0,
    }
}

fn audit_stats() -> CompareSummaryStats {
    CompareSummaryStats {
        inserts: 5,
        updates: 6,
        deletes: 7,
        unchanged_tables: 8,
        incompatible: 1,
    }
}

#[derive(Default)]
struct AuditHost {
    explains: usize,
}

fn audit_view(host: &AuditHost, _cx: &mut Cx<AuditHost>) -> El {
    col().w_full().h_full().child(
        CompareSummary::<AuditHost>::new(audit_stats())
            .on_explain_diff(|s: &mut AuditHost| s.explains += 1)
            .on_copy_report(|_s: &mut AuditHost| {})
            .explain_loading(host.explains > 0)
            .build(true),
    )
}

fn audit_mount(host: AuditHost, size: (f32, f32)) -> Runtime<AuditHost> {
    let mut rt = Runtime::new(host, audit_view, size, env(true));
    rt.frame(0.0);
    rt
}


#[test]
fn audit_the_explain_button_is_disabled_while_loading() {
    // Not loading: the press reaches the host.
    let mut rt = audit_mount(AuditHost::default(), (960.0, 640.0));
    let (x, y) = rt.find("data-sync-explain-diff").expect("mounted");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.explains, 1, "the idle explain is pressable");

    // Loading: the disabled button never fires (the kit's disabled gate).
    let mut rt = audit_mount(AuditHost { explains: 1 }, (960.0, 640.0));
    let (x, y) = rt.find("data-sync-explain-diff").expect("mounted");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.explains, 1, "the loading explain stays silent");
}

#[test]
fn audit_geometry_both_sizes() {
    for (w, h) in [(960.0, 640.0), (1440.0, 816.0)] {
        let rt = audit_mount(AuditHost::default(), (w, h));
        let mut outside = Vec::new();
        for e in rt.elements() {
            let Some(key) = e.key.as_deref() else { continue };
            if !key.starts_with("data-sync-summary") {
                continue;
            }
            let [x, _y, ew, _eh] = e.rect;
            if x < -0.5 || x + ew > w + 0.5 {
                outside.push(format!("{key} {:?}", e.rect));
            }
        }
        assert!(outside.is_empty(), "{w}x{h}: {}", outside.join("; "));
    }
}

#[test]
fn audit_small_action_padding_matches_react_button_box_model() {
    // React sm Button uses px-2, h-7; the secondary outline also occupies
    // one point of border. The measured label rect must retain these
    // insets for either action binding and either copy/copy-confirm label.
    struct GeometryHost {
        tx_path: bool,
        copied: bool,
    }
    fn view(host: &GeometryHost, _cx: &mut Cx<GeometryHost>) -> El {
        let summary = CompareSummary::<GeometryHost>::new(audit_stats())
            .copied(host.copied)
            .on_explain_diff(|_host| {});
        let summary = if host.tx_path {
            summary.on_copy_report_tx(|_host, _tx| {})
        } else {
            summary.on_copy_report(|_host| {})
        };
        col().w_full().h_full().child(summary.build(false))
    }
    for tx_path in [false, true] {
        for copied in [false, true] {
            for size in [(960.0, 640.0), (1440.0, 816.0)] {
                let mut rt = Runtime::new(GeometryHost { tx_path, copied }, view, size, env(false));
                rt.frame(0.0);
                let nodes = rt.elements();
                let action = |key: &str, inset: f32| {
                    let outer = nodes
                        .iter()
                        .find(|node| !node.exiting && node.key.as_deref() == Some(key))
                        .expect("action");
                    let prefix = format!("{}/", outer.path);
                    let label = nodes
                        .iter()
                        .find(|node| {
                            !node.exiting && node.path.starts_with(&prefix) && node.role == "text"
                        })
                        .expect("label");
                    let near = |actual: f32, expected: f32| {
                        assert!(
                            (actual - expected).abs() < 0.1,
                            "{size:?} {key}: actual {actual}, expected {expected}"
                        );
                    };
                    near(label.rect[0] - outer.rect[0], inset);
                    near(
                        outer.rect[0] + outer.rect[2] - label.rect[0] - label.rect[2],
                        inset,
                    );
                    near(outer.rect[3], 28.0);
                    near(
                        label.rect[1] - outer.rect[1],
                        outer.rect[1] + outer.rect[3] - label.rect[1] - label.rect[3],
                    );
                    assert!(outer.focusable);
                    outer.rect
                };
                let copy = action("data-sync-copy-report", 8.0);
                let explain = action("data-sync-explain-diff", 9.0);
                assert!((explain[0] - copy[0] - copy[2] - 8.0).abs() < 0.1);
            }
        }
    }
}
