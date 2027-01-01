//! Independent checks of the actual retained read-only definition and UI.
#[path = "object_definition_fixture/mod.rs"]
mod fixture;
use datazen_ui::i18n::t;
use datazen_ui_api::ObjectKind;
use fixture::*;
use std::rc::Rc;

#[test]
fn begin_load_hides_the_prior_definition_without_cloning_it() {
    let mut s = scene(ObjectKind::Trigger, None);
    let prior = Rc::clone(&s.definition.ddl);
    s.definition.begin_load();
    let rt = object_rt(s, DESIGN, true);
    assert!(Rc::ptr_eq(&prior, &rt.state.definition.ddl));
    assert!(has_key(&rt, "db-object-loading"));
    assert!(!has_key(&rt, "db-object-ddl"));
}
#[test]
fn a_successful_ddl_load_replaces_an_error_comment() {
    let mut s = scene(ObjectKind::Trigger, None);
    s.definition.apply_ddl(Err("first error".into()));
    assert_eq!(s.definition.ddl.as_str(), "-- first error");
    let sql = SQL.to_owned();
    let ptr = sql.as_ptr();
    s.definition.apply_ddl(Ok(sql));
    assert!(!s.definition.loading);
    assert_eq!(s.definition.ddl.as_str(), SQL);
    assert_eq!(s.definition.ddl.as_ptr(), ptr);
}
#[test]
fn the_read_only_execute_is_guarded_even_with_a_loaded_definition() {
    let mut rt = object_rt(scene(ObjectKind::Trigger, None), DESIGN, true);
    assert!(!element(&rt, "db-object-execute").focusable);
    click(&mut rt, "db-object-execute");
    assert_eq!(rt.state.refreshes, 0);
    assert_eq!(rt.state.definition.ddl.as_str(), SQL);
}
#[test]
fn execute_remains_disabled_for_all_real_definition_states() {
    for ddl in ["", "   ", SQL] {
        for loading in [true, false] {
            let mut s = scene(ObjectKind::Trigger, None);
            s.definition.apply_ddl(Ok(ddl.into()));
            s.definition.loading = loading;
            assert!(!element(&object_rt(s, DESIGN, true), "db-object-execute").focusable);
        }
    }
}
#[test]
fn an_empty_schema_string_falls_back_to_the_bare_object_name() {
    let rt = object_rt(scene(ObjectKind::Trigger, Some("")), DESIGN, true);
    assert_eq!(
        text_of(&rt, "db-object-title"),
        format!("{} · preserved", t("objects.trigger"))
    );
}
#[test]
fn absent_schema_preserves_the_real_read_only_identity_and_exact_definition() {
    let rt = object_rt(scene(ObjectKind::Trigger, None), DESIGN, true);
    assert!(rt.state.object.schema.is_none());
    assert_eq!(text_of(&rt, "db-object-ddl-ddl"), SQL);
    assert!(!element(&rt, "db-object-execute").focusable);
}
#[test]
fn long_ddl_and_error_comment_stay_inside_via_visible_rects() {
    for size in [MIN, DESIGN] {
        for dark in [true, false] {
            for error in [true, false] {
                let mut s = scene(ObjectKind::Trigger, None);
                let long = "x".repeat(400);
                s.definition
                    .apply_ddl(if error { Err(long) } else { Ok(long) });
                let rt = object_rt(s, size, dark);
                inside(&rt, size, "db-object-view");
            }
        }
    }
}
