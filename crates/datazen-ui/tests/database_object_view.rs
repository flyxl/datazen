//! The actual Navigator read-only renderer. The removed migration-only
//! inline Execute fixture never had an authorized host. Writable object DDL
//! uses the real Browser Edit SQL route (object_browser E2E).
#[path = "object_definition_fixture/mod.rs"]
mod fixture;
use datazen_ui::{i18n::t, views::database_object_view::ObjectDefinition, AppState};
use datazen_ui_api::ObjectKind;
use fixture::*;
use rune::Runtime;

#[test]
fn header_pins_kind_label_and_object_name_with_both_actions() {
    let mut s = scene(ObjectKind::Function, Some("public"));
    s.definition.begin_load();
    let rt = object_rt(s, DESIGN, true);
    for key in [
        "db-object-view",
        "db-object-header",
        "db-object-title",
        "db-object-refresh",
        "db-object-execute",
        "db-object-loading",
    ] {
        assert!(has_key(&rt, key), "{key}");
    }
    assert_eq!(
        text_of(&rt, "db-object-title"),
        format!("{} · public.preserved", t("objects.function"))
    );
    assert!(!has_key(&rt, "db-object-ddl"));
    assert!(!element(&rt, "db-object-execute").focusable);
}

#[test]
fn procedure_trigger_and_untranslated_kinds_are_labelled() {
    for (kind, label) in [
        (ObjectKind::Procedure, t("objects.procedure")),
        (ObjectKind::Trigger, t("objects.trigger")),
        (ObjectKind::Sequence, "sequence"),
        (ObjectKind::Type, "type"),
    ] {
        let rt = object_rt(scene(kind, None), DESIGN, true);
        assert_eq!(
            text_of(&rt, "db-object-title"),
            format!("{label} · preserved")
        );
    }
}

#[test]
fn refresh_routes_to_the_real_read_owner_and_execute_never_dispatches() {
    let mut rt = object_rt(scene(ObjectKind::Function, Some("public")), DESIGN, true);
    click(&mut rt, "db-object-execute");
    assert_eq!(rt.state.refreshes, 0);
    assert!(!rt.state.definition.loading);
    click(&mut rt, "db-object-refresh");
    assert_eq!(rt.state.refreshes, 1);
    assert!(rt.state.definition.loading);
    assert!(!has_key(&rt, "db-object-ddl"));
}

#[test]
fn ddl_failure_is_shown_as_a_sql_comment_and_execute_is_guarded() {
    let mut s = scene(ObjectKind::Function, None);
    s.definition.apply_ddl(Err("missing definition".into()));
    let rt = object_rt(s, DESIGN, true);
    assert_eq!(text_of(&rt, "db-object-ddl-ddl"), "-- missing definition");
    assert!(!element(&rt, "db-object-execute").focusable);
}

#[test]
fn an_empty_or_loading_ddl_disables_execute() {
    for (loading, ddl) in [(false, ""), (false, "  "), (true, SQL)] {
        let mut s = scene(ObjectKind::Function, None);
        s.definition = ObjectDefinition::default();
        s.definition.apply_ddl(Ok(ddl.into()));
        s.definition.loading = loading;
        let rt = object_rt(s, DESIGN, true);
        assert!(!element(&rt, "db-object-execute").focusable);
    }
}

#[test]
fn successful_definition_is_not_a_fake_execution_message() {
    let rt = object_rt(scene(ObjectKind::Function, None), DESIGN, true);
    assert!(!has_key(&rt, "db-object-message"));
    assert!(!element(&rt, "db-object-execute").focusable);
    assert_eq!(text_of(&rt, "db-object-ddl-ddl"), SQL);
}

#[test]
fn loading_and_definition_states_fit_both_sizes_and_both_palettes() {
    for loading in [true, false] {
        for size in [MIN, DESIGN] {
            for dark in [true, false] {
                let mut s = scene(ObjectKind::Trigger, Some("public"));
                s.definition.loading = loading;
                let rt = object_rt(s, size, dark);
                inside(&rt, size, "db-object-view");
            }
        }
    }
}

#[test]
fn the_connection_page_does_not_mount_a_fake_object_slot() {
    let mut rt = Runtime::new(AppState::default(), datazen_ui::view, DESIGN, env(true));
    rt.frame(0.0);
    assert!(!has_key(&rt, "db-object-view"));
    assert!(!has_key(&rt, "db-object-host"));
}

#[test]
fn the_actual_read_only_editor_composes_the_shared_definition() {
    let rt = object_rt(scene(ObjectKind::Function, Some("public")), DESIGN, true);
    for key in [
        "db-object-editor",
        "db-object-ddl",
        "db-object-ddl-copy",
        "db-object-ddl-ddl",
    ] {
        assert!(has_key(&rt, key));
    }
}

#[test]
fn long_definition_error_wraps_inside_both_windows_and_palettes() {
    for size in [MIN, DESIGN] {
        for dark in [true, false] {
            let mut s = scene(ObjectKind::Trigger, None);
            s.definition.apply_ddl(Err("x".repeat(400)));
            let rt = object_rt(s, size, dark);
            inside(&rt, size, "db-object-view");
            assert_eq!(
                text_of(&rt, "db-object-ddl-ddl"),
                format!("-- {}", "x".repeat(400))
            );
        }
    }
}
