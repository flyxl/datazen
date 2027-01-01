//! T177: the Data Sync objects step — the three branches (inspecting,
//! mapping, empty) and the pass-through callbacks.

use std::collections::HashSet;

use rune::{col, Cx, El, Env, Runtime};

use datazen_ui::views::data_sync::data_sync_compare_step::DataSyncMappingStatus;
use datazen_ui::views::data_sync::data_sync_objects_step::DataSyncObjectsStep;
use datazen_ui_api::native_data_sync::{MappingInspection, TablePair};

fn env(dark: bool) -> Env {
    Env {
        system_dark: dark,
        scale: 1.0,
    }
}

fn table(source: &str) -> MappingInspection {
    MappingInspection {
        table: TablePair {
            source_table: source.to_owned(),
            target_table: format!("tgt_{source}"),
        },
        status: DataSyncMappingStatus::Matched,
        incompatible_reason: None,
    }
}

#[derive(Default)]
struct StepState {
    inspecting: bool,
    rows: Vec<MappingInspection>,
    disabled: HashSet<String>,
    toggled: Vec<String>,
    schema_diff_opens: usize,
    transfer_opens: usize,
}

fn view(state: &StepState, _cx: &mut Cx<StepState>) -> El {
    col().w_full().h_full().child(
        DataSyncObjectsStep::<StepState>::new(
            state.inspecting,
            state.rows.iter().collect(),
            &state.disabled,
            |s, _tx| s.schema_diff_opens += 1,
            |s, _tx| s.transfer_opens += 1,
        )
        .on_toggle_disabled(|s: &mut StepState, t| s.toggled.push(t))
        .scope_editor(|_| None, |_s: &mut StepState, _t| {})
        .build(true),
    )
}

fn mount(state: StepState) -> Runtime<StepState> {
    let mut rt = Runtime::new(state, view, (960.0, 640.0), env(true));
    rt.frame(0.0);
    rt
}

fn has_key(rt: &Runtime<StepState>, key: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn text_of(rt: &Runtime<StepState>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .and_then(|e| e.text)
        .unwrap_or_default()
}

fn click(rt: &mut Runtime<StepState>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is laid out"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

#[test]
fn the_inspecting_branch_replaces_the_mapping() {
    let state = StepState {
        inspecting: true,
        rows: vec![table("users")],
        ..StepState::default()
    };
    let rt = mount(state);
    assert!(has_key(&rt, "data-sync-objects-step"));
    assert!(has_key(&rt, "data-sync-objects-step-inspecting"));
    assert!(has_key(&rt, "data-sync-objects-step-spinner"));
    assert_eq!(
        text_of(&rt, "data-sync-objects-step-text"),
        datazen_ui::i18n::t("sync.inspecting").to_owned()
    );
    // The mapping branch does not mount while inspecting — not even with
    // rows present.
    assert!(!has_key(&rt, "data-sync-mapping-panel"));
}

#[test]
fn the_mapping_branch_mounts_with_rows() {
    let state = StepState {
        inspecting: false,
        rows: vec![table("users"), table("logs")],
        ..StepState::default()
    };
    let rt = mount(state);
    assert!(has_key(&rt, "data-sync-mapping-panel"));
    assert!(has_key(&rt, "data-sync-mapping-summary"));
    // The pre-comparison title, not the after-compare one.
    assert_eq!(
        text_of(&rt, "data-sync-mapping-panel-title"),
        datazen_ui::i18n::t("sync.mappingTitle").to_owned()
    );
    assert!(!has_key(&rt, "data-sync-objects-step-empty"));
    assert!(!has_key(&rt, "data-sync-objects-step-inspecting"));
}

#[test]
fn the_empty_branch_mounts_without_rows() {
    let state = StepState {
        inspecting: false,
        ..StepState::default()
    };
    let rt = mount(state);
    assert!(has_key(&rt, "data-sync-objects-step-empty"));
    assert_eq!(
        text_of(&rt, "data-sync-objects-step-empty-text"),
        datazen_ui::i18n::t("sync.noTablesFound").to_owned()
    );
    assert!(!has_key(&rt, "data-sync-mapping-panel"));
}

#[test]
fn completing_the_inspection_reveals_the_mapping_in_the_same_runtime() {
    let mut rt = mount(StepState {
        inspecting: true,
        rows: vec![table("users")],
        ..StepState::default()
    });
    assert!(has_key(&rt, "data-sync-objects-step-inspecting"));
    assert!(!has_key(&rt, "data-sync-mapping-panel"));
    rt.state.inspecting = false;
    rt.invalidate();
    rt.frame(1.0);
    assert!(has_key(&rt, "data-sync-mapping-panel"));
    assert!(!has_key(&rt, "data-sync-objects-step-inspecting"));
}

#[test]
fn pass_through_callbacks_reach_the_step() {
    let state = StepState {
        inspecting: false,
        rows: vec![table("users"), table("legacy_incompatible")],
        ..StepState::default()
    };
    // One matched row and one incompatible row so both button kinds exist.
    let mut state = state;
    state.rows[1].status = DataSyncMappingStatus::Incompatible;
    state.rows[1].incompatible_reason = Some("r".to_owned());
    let mut rt = mount(state);

    // The include checkbox reaches the step's callback through the panel.
    click(&mut rt, "data-sync-mapping-row-users->tgt_users-include");
    assert_eq!(rt.state.toggled, vec!["users".to_owned()]);
    // The incompatible row's buttons reach the step's callbacks.
    click(
        &mut rt,
        "data-sync-mapping-row-legacy_incompatible->tgt_legacy_incompatible-schema-diff",
    );
    assert_eq!(rt.state.schema_diff_opens, 1);
    click(
        &mut rt,
        "data-sync-mapping-row-legacy_incompatible->tgt_legacy_incompatible-data-sync-open-transfer",
    );
    assert_eq!(rt.state.transfer_opens, 1);
}

/// Reproduce only the borrowed verdict ordering stage, not a whole frame.
#[test]
#[ignore]
fn receipt_mapping_object_projection_borrows_actual_verdicts() {
    let rows: Vec<_> = (0..200)
        .map(|index| MappingInspection {
            table: TablePair {
                source_table: format!("source_{index:03}"),
                target_table: format!("target_{index:03}"),
            },
            status: DataSyncMappingStatus::Matched,
            incompatible_reason: None,
        })
        .collect();
    let borrowed: Vec<_> = rows.iter().collect();
    assert!(borrowed
        .iter()
        .zip(&rows)
        .all(|(&row, source)| std::ptr::eq(row, source)));
    println!(
        "200 borrowed verdict references occupy {}B (no strings copied)",
        borrowed.capacity() * std::mem::size_of::<&MappingInspection>()
    );
}
