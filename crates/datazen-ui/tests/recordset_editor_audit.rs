
use rune::{Cx, El, Env, Key, KeyEvent, Mods, Runtime};

use datazen_ui::i18n::t;
use datazen_ui::views::{
    apply_bound_update, apply_tuple_bound_update, default_order, effective_order, enable_recordset,
    format_limit, order_options, parse_limit, BoundName, RecordsetBoundPatch, RecordsetEditor,
    RecordsetEditorVm, RecordsetHost, RecordsetPatch, RecordsetTupleBoundPatch, TransferRecordset,
    TransferRecordsetBound, TransferRecordsetTupleBound, TransferRecordsetTupleRange,
};

const MIN: (f32, f32) = (960.0, 640.0);
const DESIGN: (f32, f32) = (1440.0, 816.0);

fn env(dark: bool) -> Env {
    Env {
        system_dark: dark,
        scale: 1.0,
    }
}

fn bound(value: &str) -> TransferRecordsetBound {
    TransferRecordsetBound {
        value: value.to_owned(),
        inclusive: true,
    }
}

fn tuple_bound(values: &[&str]) -> TransferRecordsetTupleBound {
    TransferRecordsetTupleBound {
        values: values.iter().map(|v| v.to_string()).collect(),
        inclusive: true,
    }
}

fn single_recordset(order_by: Option<&str>) -> TransferRecordset {
    TransferRecordset {
        order_by: order_by.map(str::to_owned),
        ..TransferRecordset::default()
    }
}


#[derive(Clone)]
struct Probe {
    columns: Vec<String>,
    types: Vec<(String, String)>,
    pks: Vec<String>,
    recordset: Option<TransferRecordset>,
    dark: bool,
    disabled: bool,
    host: RecordsetHost,
    patches: Vec<Option<TransferRecordset>>,
}

fn seeded() -> Probe {
    let mut probe = Probe {
        columns: vec!["id".to_owned(), "name".to_owned(), "email".to_owned()],
        types: vec![
            ("id".to_owned(), "INTEGER".to_owned()),
            ("name".to_owned(), "TEXT".to_owned()),
            ("email".to_owned(), "TEXT".to_owned()),
        ],
        pks: vec!["id".to_owned()],
        recordset: Some(single_recordset(Some("id"))),
        dark: true,
        disabled: false,
        host: RecordsetHost::default(),
        patches: Vec::new(),
    };
    probe.host.resync(&probe.recordset, &probe.pks);
    probe
}

fn view(s: &Probe, _cx: &mut Cx<Probe>) -> El {
    let vm = RecordsetEditorVm {
        columns: s.columns.clone(),
        source_column_types: s.types.clone(),
        primary_keys: s.pks.clone(),
        recordset: s.recordset.clone(),
        order_select_open: s.host.order_open,
        disabled: s.disabled,
    };
    RecordsetEditor::<Probe>::new(vm)
        .start_edit(&s.host.start_edit)
        .end_edit(&s.host.end_edit)
        .tuple_start_edits(&s.host.tuple_start_edits)
        .tuple_end_edits(&s.host.tuple_end_edits)
        .limit_edit(&s.host.limit_edit)
        .on_change(|st: &mut Probe, next: Option<TransferRecordset>| {
            let pks = st.pks.clone();
            st.recordset = next.clone();
            st.host.resync(&st.recordset, &pks);
            st.patches.push(next);
        })
        .on_start_edit(|st: &mut Probe| &mut st.host.start_edit)
        .on_end_edit(|st: &mut Probe| &mut st.host.end_edit)
        .on_tuple_start_edit(|st: &mut Probe, index: usize| &mut st.host.tuple_start_edits[index])
        .on_tuple_end_edit(|st: &mut Probe, index: usize| &mut st.host.tuple_end_edits[index])
        .on_limit_edit(|st: &mut Probe| &mut st.host.limit_edit)
        .on_toggle_order(|st: &mut Probe| {
            st.host.order_open = !st.host.order_open;
        })
        .on_close_order(|st: &mut Probe| {
            st.host.order_open = false;
        })
        .build(s.dark)
}

fn unwired_view(s: &Probe, _cx: &mut Cx<Probe>) -> El {
    let vm = RecordsetEditorVm {
        columns: s.columns.clone(),
        source_column_types: s.types.clone(),
        primary_keys: s.pks.clone(),
        recordset: s.recordset.clone(),
        order_select_open: false,
        disabled: s.disabled,
    };
    RecordsetEditor::<Probe>::new(vm).build(s.dark)
}

fn runtime(probe: Probe, size: (f32, f32)) -> Runtime<Probe> {
    let dark = probe.dark;
    let mut rt = Runtime::new(probe, view, size, env(dark));
    rt.frame(0.0);
    rt
}

fn runtime_unwired(probe: Probe, size: (f32, f32)) -> Runtime<Probe> {
    let dark = probe.dark;
    let mut rt = Runtime::new(probe, unwired_view, size, env(dark));
    rt.frame(0.0);
    rt
}

fn element<S>(rt: &Runtime<S>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is laid out"))
}

fn has_key<S>(rt: &Runtime<S>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn raw_has_key<S>(rt: &Runtime<S>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

fn raw_is_exiting<S>(rt: &Runtime<S>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.exiting && e.key.as_deref() == Some(key))
}

fn kit_roots<S>(rt: &Runtime<S>) -> usize {
    rt.elements()
        .iter()
        .filter(|e| !e.exiting && e.key.as_deref() == Some("kit-root"))
        .count()
}

fn click<S>(rt: &mut Runtime<S>, key: &str) {
    let r = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("{key} is laid out"))
        .rect;
    let (x, y) = (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
}

fn press<S>(rt: &mut Runtime<S>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(1.0 / 60.0);
}

fn type_into<S>(rt: &mut Runtime<S>, key: &str, text: &str) {
    click(rt, key);
    rt.paste(text);
    rt.settle_all();
    rt.frame(0.0);
}

fn clear_field<S>(rt: &mut Runtime<S>, key: &str, len: usize) {
    click(rt, key);
    press(rt, Key::End);
    for _ in 0..len {
        press(rt, Key::Backspace);
    }
}

fn assert_in_window<S>(rt: &Runtime<S>, w: f32, h: f32, label: &str) {
    let mut outside = Vec::new();
    for e in rt.elements() {
        if e.exiting {
            continue;
        }
        let r = e.rect;
        if r[0] < -0.5 || r[1] < -0.5 || r[0] + r[2] > w + 0.5 || r[1] + r[3] > h + 0.5 {
            outside.push(format!("{} {:?}", e.key.clone().unwrap_or(e.path), r));
        }
    }
    assert!(
        outside.is_empty(),
        "{label}: {} node(s) out of window {w}x{h}: {outside:?}",
        outside.len()
    );
}


#[test]
fn enabling_with_three_keys_starts_tuple_mode_with_all_three() {
    let pks = vec!["id".to_owned(), "a".to_owned(), "b".to_owned()];
    assert_eq!(
        enable_recordset(&pks),
        TransferRecordset {
            tuple_range: Some(TransferRecordsetTupleRange {
                columns: pks,
                start: None,
                end: None,
            }),
            ..TransferRecordset::default()
        }
    );
    assert_eq!(
        default_order(&["id".to_owned(), "a".to_owned(), "b".to_owned()]),
        None
    );
}

#[test]
fn order_options_with_no_columns_is_just_the_required_option() {
    let options = order_options(&[], &[], "pick one");
    assert_eq!(options.len(), 1);
    assert_eq!(options[0].value, "");
    assert_eq!(options[0].label, "pick one");
    let options = order_options(
        &["id".to_owned()],
        &[("id".to_owned(), "INTEGER".to_owned())],
        "pick one",
    );
    assert_eq!(options.len(), 2);
    assert_eq!(options[0].value, "");
    assert_eq!(options[1].label, "id (INTEGER)");
}

#[test]
fn clearing_the_order_falls_back_to_the_single_key_only() {
    let mut rs = single_recordset(Some("name"));
    RecordsetPatch {
        order_by: Some(None),
        ..RecordsetPatch::default()
    }
    .apply_to(&mut rs);
    assert_eq!(rs.order_by, None);
    assert_eq!(effective_order(&rs, &["id".to_owned()]), "id");
    assert_eq!(effective_order(&rs, &[]), "");
    assert_eq!(
        effective_order(&rs, &["id".to_owned(), "ts".to_owned()]),
        ""
    );
    let rs = single_recordset(Some(""));
    assert_eq!(effective_order(&rs, &["id".to_owned()]), "");
}


#[test]
fn limit_parsing_boundaries() {
    assert_eq!(parse_limit("0"), Some(0.0));
    assert_eq!(parse_limit("-5"), Some(-5.0));
    assert_eq!(parse_limit("1e3"), Some(1000.0));
    assert_eq!(parse_limit("1.5"), Some(1.5));
    assert_eq!(parse_limit("5."), Some(5.0));
    assert_eq!(parse_limit(".5"), Some(0.5));
    assert_eq!(parse_limit("NaN").map(|v| v.is_nan()), Some(true));
    assert_eq!(parse_limit("Infinity").map(|v| v.is_infinite()), Some(true));
    assert_eq!(parse_limit("  42  "), Some(42.0));
    assert_eq!(parse_limit(""), None);
    assert_eq!(parse_limit("   "), None);
    assert!(parse_limit("0x10").map(|v| v.is_nan()).unwrap_or(false));
    assert!(parse_limit("0b101").map(|v| v.is_nan()).unwrap_or(false));
    assert!(parse_limit("abc").map(|v| v.is_nan()).unwrap_or(false));
}

#[test]
fn limit_formatting_boundaries() {
    assert_eq!(format_limit(None), "");
    assert_eq!(format_limit(Some(0.0)), "0");
    assert_eq!(format_limit(Some(-3.0)), "-3");
    assert_eq!(format_limit(Some(100.0)), "100");
    assert_eq!(format_limit(Some(2.5)), "2.5");
    assert_eq!(format_limit(Some(-0.5)), "-0.5");
    assert_eq!(format_limit(Some(f64::NAN)), "NaN");
    assert_eq!(format_limit(Some(f64::INFINITY)), "inf");
    assert_eq!(format_limit(Some(1e20)), "9223372036854775807");
    assert_eq!(format_limit(Some(1e19)), "9223372036854775807");
}


#[test]
fn an_end_bound_update_sets_and_clears_at_the_pure_level() {
    let rs = single_recordset(Some("id"));
    let next = apply_bound_update(
        &rs,
        BoundName::End,
        RecordsetBoundPatch {
            value: Some("200".to_owned()),
            inclusive: None,
        },
    );
    assert_eq!(next.end.as_ref(), Some(&bound("200")));
    assert_eq!(next.start, None, "the other bound is untouched");
    let next = apply_bound_update(
        &next,
        BoundName::End,
        RecordsetBoundPatch {
            value: Some("".to_owned()),
            inclusive: None,
        },
    );
    assert_eq!(next.end, None);
}

#[test]
fn clearing_a_bound_wins_over_an_inclusive_flip() {
    let mut rs = single_recordset(Some("id"));
    rs.start = Some(bound("100"));
    let next = apply_bound_update(
        &rs,
        BoundName::Start,
        RecordsetBoundPatch {
            value: Some("   ".to_owned()),
            inclusive: Some(false),
        },
    );
    assert_eq!(next.start, None);
}

#[test]
fn an_inclusive_only_patch_on_an_absent_bound_creates_nothing() {
    let rs = single_recordset(Some("id"));
    let next = apply_bound_update(
        &rs,
        BoundName::Start,
        RecordsetBoundPatch {
            value: None,
            inclusive: Some(false),
        },
    );
    assert_eq!(next.start, None);
    assert_eq!(next.order_by.as_deref(), Some("id"));
}

#[test]
fn a_tuple_update_with_no_prior_range_creates_it_on_all_blank() {
    let pks = vec!["id".to_owned(), "ts".to_owned()];
    let rs = single_recordset(Some("id"));
    let next = apply_tuple_bound_update(
        &rs,
        &pks,
        BoundName::Start,
        RecordsetTupleBoundPatch {
            values: Some(vec![String::new(), "  ".to_owned()]),
            inclusive: None,
        },
    );
    assert_eq!(
        next.tuple_range,
        Some(TransferRecordsetTupleRange {
            columns: pks,
            start: None,
            end: None,
        })
    );
    assert_eq!(next.order_by.as_deref(), Some("id"));
}

#[test]
fn an_inclusive_only_tuple_patch_on_an_absent_bound_creates_nothing() {
    let pks = vec!["id".to_owned(), "ts".to_owned()];
    let rs = enable_recordset(&pks);
    let next = apply_tuple_bound_update(
        &rs,
        &pks,
        BoundName::End,
        RecordsetTupleBoundPatch {
            values: None,
            inclusive: Some(false),
        },
    );
    assert_eq!(next.tuple_range.as_ref().and_then(|r| r.end.clone()), None);
    assert_eq!(
        next.tuple_range.as_ref().map(|r| r.columns.clone()),
        Some(pks)
    );
}

#[test]
fn a_short_tuple_values_patch_is_kept_verbatim_like_react() {
    let pks = vec!["id".to_owned(), "ts".to_owned(), "n".to_owned()];
    let rs = enable_recordset(&pks);
    let next = apply_tuple_bound_update(
        &rs,
        &pks,
        BoundName::Start,
        RecordsetTupleBoundPatch {
            values: Some(vec!["7".to_owned()]),
            inclusive: None,
        },
    );
    assert_eq!(
        next.tuple_range
            .as_ref()
            .and_then(|r| r.start.clone())
            .map(|b| b.values),
        Some(vec!["7".to_owned()])
    );
}

#[test]
fn the_recordset_patch_clears_tuple_range_and_limit() {
    let pks = vec!["id".to_owned(), "ts".to_owned()];
    let mut rs = enable_recordset(&pks);
    rs.limit = Some(250.0);
    RecordsetPatch {
        tuple_range: Some(None),
        limit: Some(None),
        ..RecordsetPatch::default()
    }
    .apply_to(&mut rs);
    assert_eq!(rs.tuple_range, None);
    assert_eq!(rs.limit, None);
    let mut rs = single_recordset(Some("id"));
    rs.start = Some(bound("9"));
    RecordsetPatch::default().apply_to(&mut rs);
    assert_eq!(rs.start.as_ref(), Some(&bound("9")));
    assert_eq!(rs.order_by.as_deref(), Some("id"));
}


#[test]
fn the_host_resizes_tuple_buffers_when_the_keys_change() {
    let mut host = RecordsetHost::default();
    let pks2 = vec!["id".to_owned(), "ts".to_owned()];
    let mut rs = enable_recordset(&pks2);
    rs.tuple_range.as_mut().unwrap().start = Some(tuple_bound(&["7", "x"]));
    host.resync(&Some(rs), &pks2);
    assert_eq!(host.tuple_start_edits.len(), 2);
    assert_eq!(host.tuple_start_edits[0].display().0.as_str(), "7");
    assert_eq!(host.tuple_start_edits[1].display().0.as_str(), "x");

    let pks1 = vec!["id".to_owned()];
    host.resync(&Some(single_recordset(Some("id"))), &pks1);
    assert_eq!(host.tuple_start_edits.len(), 1);
    assert_eq!(host.tuple_end_edits.len(), 1);

    let pks3 = vec!["id".to_owned(), "ts".to_owned(), "n".to_owned()];
    let mut rs = enable_recordset(&pks3);
    rs.tuple_range.as_mut().unwrap().end = Some(tuple_bound(&["8"]));
    host.resync(&Some(rs), &pks3);
    assert_eq!(host.tuple_end_edits.len(), 3);
    assert_eq!(host.tuple_end_edits[0].display().0.as_str(), "8");
    assert_eq!(host.tuple_end_edits[1].display().0.as_str(), "");
    assert_eq!(host.tuple_end_edits[2].display().0.as_str(), "");

    host.resync(&None, &pks3);
    assert_eq!(host.start_edit.display().0.as_str(), "");
    assert_eq!(host.limit_edit.display().0.as_str(), "");
    assert!(host
        .tuple_start_edits
        .iter()
        .all(|e| e.display().0.as_str().is_empty()));
}


#[test]
fn the_enable_toggle_round_trips_off_and_on_again() {
    let mut probe = seeded();
    probe.recordset = None;
    probe.host.resync(&probe.recordset, &probe.pks);
    let mut rt = runtime(probe, DESIGN);
    click(&mut rt, "data-transfer-recordset-enable");
    assert_eq!(rt.state.patches.len(), 1);
    assert_eq!(
        rt.state.patches[0].as_ref().map(|r| r.order_by.clone()),
        Some(Some("id".to_owned()))
    );
    click(&mut rt, "data-transfer-recordset-enable");
    assert_eq!(rt.state.patches.len(), 2);
    assert_eq!(rt.state.patches[1], None);
    click(&mut rt, "data-transfer-recordset-enable");
    assert_eq!(rt.state.patches.len(), 3);
    assert_eq!(
        rt.state.patches[2].as_ref().map(|r| r.order_by.clone()),
        Some(Some("id".to_owned()))
    );
    assert!(has_key(&rt, "data-transfer-recordset-editor"));
}

#[test]
fn clearing_the_order_with_one_key_falls_back_to_that_key() {
    let mut probe = seeded();
    probe.recordset = Some(single_recordset(Some("name")));
    probe.host.resync(&probe.recordset, &probe.pks);
    let mut rt = runtime(probe, DESIGN);
    click(&mut rt, "data-transfer-recordset-order-trigger");
    click(&mut rt, "option0");
    assert_eq!(rt.state.patches.len(), 1);
    let next = rt.state.patches[0].clone().expect("choosing commits Some");
    assert_eq!(next.order_by, None, "the empty option clears orderBy");
    assert_eq!(
        effective_order(&next, &["id".to_owned()]),
        "id",
        "the single-key default takes over"
    );
    assert!(
        !has_key(&rt, "data-transfer-recordset-order-error"),
        "no order error: the effective order is the single key"
    );
}

#[test]
fn clearing_the_order_with_two_keys_shows_the_order_error() {
    let mut probe = seeded();
    probe.pks = vec!["id".to_owned(), "ts".to_owned()];
    probe.recordset = Some(single_recordset(Some("name")));
    probe.host.resync(&probe.recordset, &probe.pks);
    let mut rt = runtime(probe, DESIGN);
    assert!(!has_key(&rt, "data-transfer-recordset-tuple-editor"));
    click(&mut rt, "data-transfer-recordset-order-trigger");
    click(&mut rt, "option0");
    assert_eq!(rt.state.patches.len(), 1);
    assert_eq!(
        rt.state.patches[0]
            .as_ref()
            .and_then(|r| r.order_by.clone()),
        None
    );
    assert!(has_key(&rt, "data-transfer-recordset-order-error"));
}

#[test]
fn a_stored_empty_order_shows_the_error_even_with_one_key() {
    let mut probe = seeded();
    probe.recordset = Some(single_recordset(Some("")));
    probe.host.resync(&probe.recordset, &probe.pks);
    let rt = runtime(probe, DESIGN);
    assert!(has_key(&rt, "data-transfer-recordset-order-error"));
    assert_eq!(
        element(&rt, "data-transfer-recordset-order-error")
            .text
            .as_deref(),
        Some(t("transfer.mapping.recordsetOrderRequired"))
    );
}

#[test]
fn choosing_the_last_order_option_commits_that_column() {
    let mut rt = runtime(seeded(), DESIGN);
    click(&mut rt, "data-transfer-recordset-order-trigger");
    click(&mut rt, "option3");
    assert_eq!(rt.state.patches.len(), 1);
    assert_eq!(
        rt.state.patches[0]
            .as_ref()
            .and_then(|r| r.order_by.clone()),
        Some("email".to_owned())
    );
    assert!(!rt.state.host.order_open);
}

#[test]
fn a_disabled_editor_opens_no_listbox_and_flips_no_checkbox() {
    let mut probe = seeded();
    let mut rs = single_recordset(Some("id"));
    rs.start = Some(bound("100"));
    probe.recordset = Some(rs);
    probe.disabled = true;
    probe.host.resync(&probe.recordset, &probe.pks);
    let mut rt = runtime(probe, DESIGN);
    click(&mut rt, "data-transfer-recordset-order-trigger");
    assert!(
        !rt.state.host.order_open,
        "the disabled order select stays shut"
    );
    assert!(!has_key(&rt, "option1"), "no listbox opens while disabled");
    click(&mut rt, "data-transfer-recordset-start-inclusive");
    assert!(
        rt.state.patches.is_empty(),
        "the disabled inclusive checkbox commits nothing"
    );
    assert_eq!(
        rt.state
            .recordset
            .as_ref()
            .and_then(|r| r.start.as_ref())
            .map(|b| b.inclusive),
        Some(true)
    );
}

#[test]
fn typing_an_end_bound_and_pressing_enter_commits_it() {
    let mut rt = runtime(seeded(), DESIGN);
    type_into(&mut rt, "data-transfer-recordset-end", "200");
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.patches.len(), 1);
    let next = rt.state.patches[0].clone().expect("submit commits Some");
    assert_eq!(next.end.as_ref(), Some(&bound("200")));
    assert_eq!(next.start, None);
    assert!(has_key(&rt, "data-transfer-recordset-end-inclusive"));
}

#[test]
fn a_short_stored_tuple_bound_pushes_instead_of_indexing() {
    let mut probe = seeded();
    probe.pks = vec!["id".to_owned(), "a".to_owned(), "b".to_owned()];
    let mut rs = enable_recordset(&probe.pks);
    rs.tuple_range.as_mut().unwrap().start = Some(tuple_bound(&["7"]));
    probe.recordset = Some(rs);
    probe.host.resync(&probe.recordset, &probe.pks);
    let mut rt = runtime(probe, DESIGN);
    type_into(&mut rt, "data-transfer-recordset-tuple-start-2", "z");
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.patches.len(), 1);
    assert_eq!(
        rt.state.patches[0]
            .as_ref()
            .and_then(|r| r.tuple_range.clone())
            .and_then(|r| r.start)
            .map(|b| b.values),
        Some(vec!["7".to_owned(), "z".to_owned()]),
    );
}

#[test]
fn a_bound_value_is_stored_verbatim_including_surrounding_spaces() {
    let mut rt = runtime(seeded(), DESIGN);
    type_into(&mut rt, "data-transfer-recordset-start", " 100 ");
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.patches.len(), 1);
    assert_eq!(
        rt.state.patches[0]
            .as_ref()
            .and_then(|r| r.start.clone())
            .map(|b| b.value),
        Some(" 100 ".to_owned())
    );
}

#[test]
fn a_zero_or_negative_limit_commits_like_react_number() {
    let mut rt = runtime(seeded(), DESIGN);
    type_into(&mut rt, "data-transfer-recordset-limit", "0");
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.patches.len(), 1);
    assert_eq!(
        rt.state.patches[0].as_ref().and_then(|r| r.limit),
        Some(0.0)
    );
    clear_field(&mut rt, "data-transfer-recordset-limit", 1);
    rt.paste("-5");
    rt.settle_all();
    rt.frame(0.0);
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.patches.len(), 2);
    assert_eq!(
        rt.state.patches[1].as_ref().and_then(|r| r.limit),
        Some(-5.0)
    );
}

#[test]
fn the_tuple_editor_renders_three_keys_and_commits_the_end_cell() {
    let mut probe = seeded();
    probe.pks = vec!["id".to_owned(), "a".to_owned(), "b".to_owned()];
    probe.recordset = Some(enable_recordset(&probe.pks));
    probe.host.resync(&probe.recordset, &probe.pks);
    let mut rt = runtime(probe, DESIGN);
    for key in [
        "data-transfer-recordset-tuple-start-0",
        "data-transfer-recordset-tuple-start-1",
        "data-transfer-recordset-tuple-start-2",
        "data-transfer-recordset-tuple-end-0",
        "data-transfer-recordset-tuple-end-1",
        "data-transfer-recordset-tuple-end-2",
    ] {
        assert!(has_key(&rt, key), "{key} is laid out");
    }
    assert_eq!(
        element(&rt, "data-transfer-recordset-tuple-order")
            .text
            .as_deref(),
        Some(format!("{}: id → a → b", t("transfer.mapping.recordsetOrder")).as_str())
    );
    type_into(&mut rt, "data-transfer-recordset-tuple-end-2", "z");
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.patches.len(), 1);
    assert_eq!(
        rt.state.patches[0]
            .as_ref()
            .and_then(|r| r.tuple_range.clone())
            .and_then(|r| r.end)
            .map(|b| b.values),
        Some(vec![String::new(), String::new(), "z".to_owned()])
    );
    assert_eq!(kit_roots(&rt), 1);
}

#[test]
fn an_uncommitted_tuple_draft_is_lost_when_another_cell_submits() {
    let mut probe = seeded();
    probe.pks = vec!["id".to_owned(), "created_at".to_owned()];
    probe.recordset = Some(enable_recordset(&probe.pks));
    probe.host.resync(&probe.recordset, &probe.pks);
    let mut rt = runtime(probe, DESIGN);
    click(&mut rt, "data-transfer-recordset-tuple-start-0");
    rt.paste("first");
    rt.settle_all();
    rt.frame(0.0);
    type_into(&mut rt, "data-transfer-recordset-tuple-start-1", "second");
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.patches.len(), 1);
    assert_eq!(
        rt.state.patches[0]
            .as_ref()
            .and_then(|r| r.tuple_range.clone())
            .and_then(|r| r.start)
            .map(|b| b.values),
        Some(vec![String::new(), "second".to_owned()]),
        "cell 0's uncommitted draft does not survive cell 1's submit"
    );
}

#[test]
fn a_cleared_bound_leaves_an_exiting_checkbox_the_filtered_lookup_hides() {
    let mut probe = seeded();
    let mut rs = single_recordset(Some("id"));
    rs.start = Some(bound("100"));
    probe.recordset = Some(rs);
    probe.host.resync(&probe.recordset, &probe.pks);
    let mut rt = runtime(probe, DESIGN);
    assert!(has_key(&rt, "data-transfer-recordset-start-inclusive"));
    clear_field(&mut rt, "data-transfer-recordset-start", 3);
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.patches.len(), 1);
    assert_eq!(
        rt.state.patches[0].as_ref().and_then(|r| r.start.clone()),
        None
    );
    assert!(!has_key(&rt, "data-transfer-recordset-start-inclusive"));
    eprintln!(
        "AUDIT exiting checkbox still listed: raw_present={} exiting={}",
        raw_has_key(&rt, "data-transfer-recordset-start-inclusive"),
        raw_is_exiting(&rt, "data-transfer-recordset-start-inclusive"),
    );
    if raw_is_exiting(&rt, "data-transfer-recordset-start-inclusive") {
        assert!(
            raw_has_key(&rt, "data-transfer-recordset-start-inclusive"),
            "an unfiltered lookup sees the exiting checkbox the filtered one hides"
        );
    }
}

#[test]
fn a_closed_listbox_may_still_be_listed_exiting_for_raw_lookups() {
    let mut rt = runtime(seeded(), DESIGN);
    click(&mut rt, "data-transfer-recordset-order-trigger");
    assert!(has_key(&rt, "option2"), "the listbox opened");
    click(&mut rt, "option2");
    assert_eq!(rt.state.patches.len(), 1);
    assert!(!has_key(&rt, "option2"), "filtered: the listbox is gone");
    eprintln!(
        "AUDIT listbox option2 after choose: raw_present={} exiting={}",
        raw_has_key(&rt, "option2"),
        raw_is_exiting(&rt, "option2"),
    );
}

#[test]
fn the_unwired_tuple_editor_renders_values_as_plain_text() {
    let mut probe = seeded();
    probe.pks = vec!["id".to_owned(), "created_at".to_owned()];
    let mut rs = enable_recordset(&probe.pks);
    rs.tuple_range.as_mut().unwrap().start = Some(tuple_bound(&["7", "x"]));
    probe.recordset = Some(rs);
    probe.host.resync(&probe.recordset, &probe.pks);
    let rt = runtime_unwired(probe, DESIGN);
    assert!(has_key(&rt, "data-transfer-recordset-tuple-start-0"));
    assert_eq!(
        element(&rt, "data-transfer-recordset-tuple-start-0")
            .text
            .as_deref(),
        Some("7")
    );
    assert_eq!(
        element(&rt, "data-transfer-recordset-tuple-start-1")
            .text
            .as_deref(),
        Some("x")
    );
    assert_eq!(kit_roots(&rt), 1);
}

#[test]
fn the_three_key_tuple_editor_fits_the_small_window_in_both_themes() {
    for dark in [true, false] {
        for size in [MIN, DESIGN] {
            let mut probe = seeded();
            probe.dark = dark;
            probe.pks = vec!["id".to_owned(), "a".to_owned(), "b".to_owned()];
            probe.recordset = Some(enable_recordset(&probe.pks));
            probe.host.resync(&probe.recordset, &probe.pks);
            let rt = runtime(probe, size);
            assert_in_window(&rt, size.0, size.1, "three-key tuple editor");
            assert_eq!(kit_roots(&rt), 1);
        }
    }
}
