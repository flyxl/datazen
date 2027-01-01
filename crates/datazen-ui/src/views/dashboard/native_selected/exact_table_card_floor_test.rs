use super::*;
use std::cell::RefCell;
thread_local! { static TILE_RECTS: RefCell<[Option<[f32; 4]>; 2]> = const { RefCell::new([None, None]) }; }

fn view(state: &AppState, cx: &mut rune::Cx<AppState>) -> El {
    let (a, b) = (
        cx.layout("dashboard-exact-widget-a"),
        cx.layout("dashboard-exact-widget-b"),
    );
    TILE_RECTS.with(|v| *v.borrow_mut() = [a, b]);
    let board = NativeDashboardBoard {
        id: "default".into(),
        name: "Synthetic".into(),
    };
    let k = kit(false);
    let make = |id: &str, source| NativeDashboardWidgetIdentity {
        id: id.into(),
        title: id.into(),
        workflow_id: format!("wf-{id}"),
        source,
        captured_run_id: None,
        layout: datazen_ui_api::native_dashboard_layout::WidgetLayout {
            x: 0,
            y: 0,
            w: 6,
            h: 4,
        },
    };
    let theme = crate::ui::theme::app_theme(false);
    let a = make("a", NativeDashboardWidgetSource::IdleSqlTable);
    let b = make("b", NativeDashboardWidgetSource::UnsupportedWidget);
    let a_tile = tile(state, &board, &a, theme, false, k)
        .0
        .min_h((a.layout.h.clamp(2, 12) as f32) * 80.0);
    let b_tile = tile(state, &board, &b, theme, false, k)
        .0
        .min_h((b.layout.h.clamp(2, 12) as f32) * 80.0);
    col().w_full().scroll(ScrollSpec::default()).child(
        col()
            .w_full()
            .gap(12.0)
            .equal_columns(2)
            .child(a_tile)
            .child(b_tile),
    )
}

#[test]
fn exact_table_status_cards_keep_equal_height_and_spacing() {
    for size in [(960.0, 640.0), (1440.0, 900.0)] {
        let mut rt =
            rune::Runtime::new(AppState::default(), view, size, rune::Env::new(false, 1.0));
        for _ in 0..12 {
            rt.frame(1.0 / 60.0);
        }
        let [a, b] = TILE_RECTS.with(|v| *v.borrow());
        let (a, b) = (a.unwrap(), b.unwrap());
        assert_eq!((a[1], a[3]), (b[1], b[3]));
        assert_eq!(a[3], super::super::dashboard_panel::DASHBOARD_CARD_MIN_H);
        assert!((b[0] - (a[0] + a[2]) - 12.0).abs() < 0.01);
    }
}
