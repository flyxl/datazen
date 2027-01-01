use super::render_bars;
use rune::{Cx, Env, Runtime};

#[test]
fn narrow_report_shares_a_baseline_and_scrolls_to_the_last_label() {
    let bars = (0..12)
        .map(|i| (format!("order-{i}"), i * 100))
        .collect::<Vec<_>>();
    let view = |data: &Vec<(String, u32)>, _: &mut Cx<Vec<(String, u32)>>| {
        render_bars(
            data,
            7,
            format_args!("manual-2"),
            crate::ui::theme::app_theme(false),
            120.0,
        )
    };
    let mut rt = Runtime::new(bars, view, (280.0, 120.0), Env::new(false, 1.0));
    rt.frame(0.0);
    let rect = |rt: &Runtime<Vec<(String, u32)>>, key| rt.presented(key).unwrap().0;
    let first = rect(&rt, "widget-block-7-manual-2-0");
    let next = rect(&rt, "widget-block-7-manual-2-1");
    assert!((first[1] + first[3] - next[1] - next[3]).abs() < 1.0);
    let last = "widget-bar-7-manual-2-11";
    let [left, _, width, _] = rect(&rt, "widget-chart-7");
    assert!(rect(&rt, last)[0] > left + width);
    let (x, y) = rt.find("widget-chart-7").unwrap();
    rt.wheel_xy(x, y, -1500.0, 0.0);
    rt.frame(0.2);
    let [x, _, w, _] = rect(&rt, last);
    assert!(x >= left && x + w <= left + width + 1.0);
    assert!(w > 46.0, "long labels need their natural width");
}

#[test]
fn repeated_labels_keep_distinct_bars_until_the_next_authoritative_report() {
    struct Frame {
        generation: u32,
        rows: Vec<(String, u32)>,
    }
    let view = |frame: &Frame, _: &mut Cx<Frame>| {
        render_bars(
            &frame.rows,
            7,
            format_args!("manual-{}", frame.generation),
            crate::ui::theme::app_theme(false),
            120.0,
        )
    };
    let mut rt = Runtime::new(
        Frame {
            generation: 2,
            rows: vec![("Same".into(), 1), ("Same".into(), 2)],
        },
        view,
        (300.0, 120.0),
        Env::new(false, 1.0),
    );
    let drawn = |rt: &Runtime<Frame>, generation: u32| {
        let elements = rt.elements();
        (0..2)
            .map(|i| {
                let key = format!("widget-bar-7-manual-{generation}-{i}");
                let row = elements
                    .iter()
                    .find(|el| el.key.as_deref() == Some(&key) && !el.exiting)
                    .expect("each original row mounts with its own key");
                let text = elements
                    .iter()
                    .find(|el| el.path.starts_with(&format!("{}/", row.path)) && el.text.is_some())
                    .and_then(|el| el.text.clone())
                    .expect("each value is still visible");
                let height = rt
                    .presented(&format!("widget-block-7-manual-{generation}-{i}"))
                    .expect("each value has a painted bar")
                    .0[3];
                (row.path.clone(), text, height)
            })
            .collect::<Vec<_>>()
    };
    rt.frame(0.0);
    let original = drawn(&rt, 2);
    assert_ne!(original[0].0, original[1].0);
    assert_eq!((&*original[0].1, &*original[1].1), ("Same 1", "Same 2"));
    assert!(original[0].2 < original[1].2);
    rt.frame(0.2);
    assert_eq!(drawn(&rt, 2), original);

    rt.state.generation = 3;
    rt.state.rows.reverse();
    rt.settle_all();
    rt.frame(0.2);
    let refreshed = drawn(&rt, 3);
    assert_ne!(refreshed[0].0, original[0].0);
    assert_ne!(refreshed[1].0, original[1].0);
    assert_eq!((&*refreshed[0].1, &*refreshed[1].1), ("Same 2", "Same 1"));
    assert!(refreshed[0].2 > refreshed[1].2);
}
