//! DDL contracts now mount the actual Table DDL and Navigator definition.
#[path = "object_definition_fixture/mod.rs"]
mod fixture;
use datazen_ui::{i18n::t, views::home_copy_tick};
use datazen_ui_api::ObjectKind;
use fixture::*;
use std::rc::Rc;

#[test]
fn loading_branch_shows_spinner_and_the_localized_generating_text() {
    let rt = table_rt(DESIGN, true, true, None);
    assert!(has_key(&rt, "table-ddl-loading"));
    assert!(rt
        .elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(t("ddl.generating"))));
    assert!(!has_key(&rt, "table-ddl-copy"));
    assert!(!has_key(&rt, "table-ddl-error"));
}
#[test]
fn error_branch_shows_a_copyable_error_only() {
    let rt = table_rt(DESIGN, true, false, Some("boom"));
    assert!(has_key(&rt, "table-ddl-error"));
    assert!(!has_key(&rt, "table-ddl-copy"));
    assert!(!has_key(&rt, "table-ddl"));
}
#[test]
fn loaded_branch_pins_title_copy_and_ddl_keys() {
    let rt = object_rt(scene(ObjectKind::Trigger, None), DESIGN, true);
    for key in [
        "db-object-ddl",
        "db-object-ddl-header",
        "db-object-ddl-title",
        "db-object-ddl-copy",
        "db-object-ddl-code",
        "db-object-ddl-ddl",
    ] {
        assert!(has_key(&rt, key), "{key}");
    }
    assert_eq!(text_of(&rt, "db-object-ddl-title"), "DDL");
    assert_eq!(text_of(&rt, "db-object-ddl-ddl"), SQL);
}
#[test]
fn copy_writes_the_ddl_and_schedules_a_real_2000ms_wake() {
    let mut rt = object_rt(scene(ObjectKind::Trigger, None), DESIGN, true);
    let clip = rune::clipboard::memory();
    rt.use_clipboard(&clip);
    rt.frame(0.0);
    click(&mut rt, "db-object-ddl-copy");
    assert_eq!(clip.text().as_deref().map(String::as_str), Some(SQL));
    let deadline = rt.wake_deadline().expect("actual copy wake");
    assert!((deadline - 2.0).abs() <= 0.5);
}
#[test]
fn copied_label_uses_the_actual_table_deadline_and_empty_definition_never_copies() {
    let mut rt = table_rt(DESIGN, true, false, None);
    let clip = rune::clipboard::memory();
    rt.use_clipboard(&clip);
    rt.frame(0.0);
    click(&mut rt, "table-ddl-copy");
    let deadline = rt
        .state
        .home_copied_until
        .expect("actual table copied deadline");
    assert_eq!(
        element(&rt, "table-ddl-copy").label.as_deref(),
        Some(t("common.copied"))
    );
    assert!(!home_copy_tick(&mut rt.state, deadline - 0.001));
    assert!(home_copy_tick(&mut rt.state, deadline));
    assert!(rt.state.home_copied_until.is_none());
    let mut s = scene(ObjectKind::Trigger, None);
    s.definition.apply_ddl(Ok(String::new()));
    let mut rt = object_rt(s, DESIGN, true);
    rt.use_clipboard(&clip);
    clip.set_text("previous");
    rt.frame(0.0);
    click(&mut rt, "db-object-ddl-copy");
    assert_eq!(clip.text().as_deref().map(String::as_str), Some("previous"));
}
#[test]
fn loading_and_answer_rules_follow_the_real_owned_definition() {
    let mut s = scene(ObjectKind::Trigger, None);
    let original = Rc::clone(&s.definition.ddl);
    s.definition.begin_load();
    assert!(s.definition.loading);
    assert!(Rc::ptr_eq(&s.definition.ddl, &original));
    let result = String::from("CREATE TRIGGER t");
    let ptr = result.as_ptr();
    s.definition.apply_ddl(Ok(result));
    assert!(!s.definition.loading);
    assert_eq!(s.definition.ddl.as_ptr(), ptr);
    s.definition.apply_ddl(Err("raw failure".into()));
    assert_eq!(s.definition.ddl.as_str(), "-- raw failure");
}
#[test]
fn all_three_actual_table_branches_fit_both_sizes_and_both_palettes() {
    for size in [MIN, DESIGN] {
        for dark in [true, false] {
            for (loading, error) in [(true, None), (false, Some("x")), (false, None)] {
                let rt = table_rt(size, dark, loading, error);
                inside(&rt, size, "table-ddl-pane");
            }
        }
    }
}
#[test]
fn the_object_editor_composes_the_real_ddl_view() {
    let rt = object_rt(scene(ObjectKind::Trigger, None), DESIGN, true);
    assert!(has_key(&rt, "db-object-editor"));
    assert!(has_key(&rt, "db-object-ddl-copy"));
    assert_eq!(text_of(&rt, "db-object-ddl-ddl"), SQL);
}
#[test]
fn the_renderer_does_not_trim_definition_bytes() {
    // The real driver rejects an unavailable definition; the display leaf
    // still never trims any supplied definition bytes.
    let mut s = scene(ObjectKind::Trigger, None);
    s.definition.apply_ddl(Ok("  \n ".into()));
    let rt = object_rt(s, DESIGN, true);
    assert_eq!(text_of(&rt, "db-object-ddl-ddl"), "  \n ");
}
