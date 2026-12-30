use super::render_bars;
use rune::{Cx, Env, Runtime};

#[test]
fn narrow_report_shares_a_baseline_and_scrolls_to_the_last_label() {
    let bars = (0..12)
        .map(|i| (format!("order-{i}"), i * 100))
        .collect::<Vec<_>>();
    let view = |data: &Vec<(String, u32)>, _: &mut Cx<Vec<(String, u32)>>| {
        render_bars(data, 7, crate::ui::theme::app_theme(false), 120.0)
    };
    let mut rt = Runtime::new(bars, view, (280.0, 120.0), Env::new(false, 1.0));
    rt.frame(0.0);
    let rect = |rt: &Runtime<Vec<(String, u32)>>, key| rt.presented(key).unwrap().0;
    let first = rect(&rt, "widget-block-7-order-0");
    let next = rect(&rt, "widget-block-7-order-1");
    assert!((first[1] + first[3] - next[1] - next[3]).abs() < 1.0);
    let last = "widget-bar-7-order-11";
    let [left, _, width, _] = rect(&rt, "widget-chart-7");
    assert!(rect(&rt, last)[0] > left + width);
    let (x, y) = rt.find("widget-chart-7").unwrap();
    rt.wheel_xy(x, y, -1500.0, 0.0);
    rt.frame(0.2);
    let [x, _, w, _] = rect(&rt, last);
    assert!(x >= left && x + w <= left + width + 1.0);
    assert!(w > 46.0, "long labels need their natural width");
}
