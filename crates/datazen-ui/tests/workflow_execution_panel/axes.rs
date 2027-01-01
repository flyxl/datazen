use super::*;

#[test]
fn the_narrow_chart_starts_hittable_and_keeps_axis_focus_and_fullscreen() {
    fn sidebar_view(state: &PanelState, _cx: &mut Cx<PanelState>) -> El {
        let mut layer = Vec::new();
        let report = state.result.as_ref().expect("mounted history report");
        let panel = WorkflowExecutionResultPanel::<PanelState>::new(report, slots())
            .build(state, true, &mut layer);
        col()
            .w_full()
            .h_full()
            .child(col().w(272.0).child(panel))
            .children(layer)
    }
    fn key(rt: &mut Runtime<PanelState>, key: rune::Key) {
        rt.key(rune::KeyEvent {
            key,
            mods: rune::Mods::default(),
        });
        rt.settle_all();
        rt.frame(0.0);
    }
    let report = run(vec![data_step(
        json!([
            {"category": "A", "amount": 10},
            {"category": "B", "amount": 20},
        ]),
        None,
    )]);
    let mut rt = Runtime::new(
        PanelState {
            result: Some(report),
            ..PanelState::default()
        },
        sidebar_view,
        (960.0, 760.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    let chart = format!("{PREFIX}-step-0-chart");
    click(&mut rt, &format!("{PREFIX}-step-0-row"));
    click(&mut rt, &format!("{PREFIX}-step-0-view-chart"));
    click(&mut rt, "chart-type-bar");
    assert!(has_key(&rt, "chart-axis-config-toggle"));
    assert!(element(&rt, "bar-chart-hit-0").visible[2] > 15.0);

    let [left, top, width, height] = element(&rt, "chart-toolbar").rect;
    for action in [
        "chart-type-bar",
        "chart-type-line",
        "chart-type-pie",
        "chart-type-scatter",
        "chart-type-area",
        "chart-toolbar-legend",
        "chart-toolbar-grid",
        "chart-toolbar-values",
        "chart-toolbar-expand",
    ] {
        let control = element(&rt, action);
        let [x, y, w, h] = control.rect;
        assert!(w > 0.0 && h > 0.0, "{action} has a hit box");
        assert!(
            x >= left - 1.0
                && x + w <= left + width + 1.0
                && y >= top - 1.0
                && y + h <= top + height + 1.0,
            "{action} remains within the visible toolbar: {:?}",
            control.rect
        );
        assert!(
            control.visible[2] >= w - 1.0 && control.visible[3] >= h - 1.0,
            "{action} must not be clipped by the sidebar"
        );
    }

    click(&mut rt, "chart-toolbar-expand");
    assert!(has_key(&rt, "chart-view-expand"));
    assert!(has_key(
        &rt,
        "chart-view-expand-chart-axis-x-select-trigger"
    ));
    key(&mut rt, rune::Key::Escape);
    assert!(!has_key(&rt, "chart-view-expand"));
    assert!(has_key(&rt, "chart-axis-config-toggle"));

    rt.focus_by_role_in(&chart, "button", t("chart.configPanel"));
    assert!(element(&rt, "chart-axis-config-toggle").focused);
    key(&mut rt, rune::Key::Enter);
    assert!(element(&rt, "chart-axis-config-collapse").focused);
    key(&mut rt, rune::Key::Enter);
    assert!(element(&rt, "chart-axis-config-toggle").focused);

    click(&mut rt, "bar-chart-hit-0");
    assert!(has_key(&rt, &format!("{PREFIX}-step-0-table")));
}

fn inside(rt: &Runtime<PanelState>, chart: &str, key: &str) -> String {
    let path = element(rt, chart).path + "/";
    rt.elements()
        .into_iter()
        .find(|e| e.path.starts_with(&path) && e.key.as_deref() == Some(key) && !e.exiting)
        .expect("the chart owns that control")
        .path
}

#[test]
fn the_second_chart_axis_menu_uses_its_own_trigger_and_options() {
    let first = data_step(
        json!([{"category": "A", "amount": 10}, {"category": "B", "amount": 20}]),
        None,
    );
    let second = data_step(
        json!([
            {"surname": "C", "secondary_amount": 100},
            {"surname": "D", "secondary_amount": 200},
        ]),
        None,
    );
    let mut rt = Runtime::new(
        PanelState {
            result: Some(run(vec![first, second])),
            ..PanelState::default()
        },
        panel_view,
        (960.0, 1200.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    for i in 0..2 {
        click(&mut rt, &format!("{PREFIX}-step-{i}-row"));
        click(&mut rt, &format!("{PREFIX}-step-{i}-view-chart"));
        let path = inside(
            &rt,
            &format!("{PREFIX}-step-{i}-chart"),
            "chart-axis-config-toggle",
        );
        click(&mut rt, &path);
    }

    let xs = |i| format!("{PREFIX}-step-{i}-chart-chart-axis-x-select");
    let trigger = |i| format!("{}-trigger", xs(i));
    let menu = |i| format!("{}-content", xs(i));
    let first_x = element(&rt, &trigger(0));
    let second_x = element(&rt, &trigger(1));
    assert!(second_x.rect[1] - first_x.rect[1] > 160.0);
    click(&mut rt, &trigger(1));
    let popup = element(&rt, &menu(1));
    assert!(!has_key(&rt, &menu(0)));
    let axis_distance = |trigger: &[f32; 4]| {
        (popup.rect[1] - trigger[1] - trigger[3])
            .abs()
            .min((trigger[1] - popup.rect[1] - popup.rect[3]).abs())
    };
    assert!(axis_distance(&second_x.rect) < 14.0, "{:?}", popup.rect);
    assert!(axis_distance(&first_x.rect) > 100.0, "{:?}", popup.rect);

    let popup_path = popup.path + "/";
    let option_texts: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.path.starts_with(&popup_path))
        .filter_map(|e| e.text)
        .collect();
    assert!(option_texts
        .iter()
        .any(|label| label == "secondary_amount (numeric)"));
    assert!(!option_texts.iter().any(|label| label == "amount (numeric)"));
    let trigger_labels = |rt: &Runtime<PanelState>, key: &str| {
        let path = element(rt, key).path + "/";
        rt.elements()
            .into_iter()
            .filter(|e| !e.exiting && e.path.starts_with(&path))
            .filter_map(|e| e.text)
            .collect::<Vec<_>>()
    };
    let first_labels = trigger_labels(&rt, &trigger(0));
    let option = rt
        .elements()
        .into_iter()
        .find(|e| {
            e.path.starts_with(&popup_path)
                && e.role == "option"
                && e.accessible_name.as_deref() == Some("secondary_amount (numeric)")
        })
        .expect("the second chart has its own numeric column option");
    click(&mut rt, &option.path);
    assert!(!has_key(&rt, &menu(1)));
    assert_eq!(trigger_labels(&rt, &trigger(0)), first_labels);
    assert!(trigger_labels(&rt, &trigger(1))
        .iter()
        .any(|label| label == "secondary_amount (numeric)"));
}
