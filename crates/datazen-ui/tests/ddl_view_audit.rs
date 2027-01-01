//! Timing and clipping of production DDL leaves, not the removed fixture VM.
#[path = "object_definition_fixture/mod.rs"]
mod fixture;
use datazen_ui::{i18n::t, views::home_copy_tick};
use datazen_ui_api::ObjectKind;
use fixture::*;
use std::rc::Rc;

#[test]
fn copy_wake_is_exactly_2000ms_not_merely_within_500ms() {
    let mut rt = object_rt(scene(ObjectKind::Trigger, None), DESIGN, true);
    let clip = rune::clipboard::memory();
    rt.use_clipboard(&clip);
    rt.frame(0.0);
    click(&mut rt, "db-object-ddl-copy");
    let deadline = rt.wake_deadline().expect("copy schedules a wake");
    assert!((deadline - 2.0 - 1.0 / 60.0).abs() <= 0.02);
    assert_eq!(clip.text().as_deref().map(String::as_str), Some(SQL));
}
#[test]
fn copied_flag_reverts_at_the_real_table_deadline() {
    let mut rt = table_rt(DESIGN, true, false, None);
    let clip = rune::clipboard::memory();
    rt.use_clipboard(&clip);
    rt.frame(0.0);
    click(&mut rt, "table-ddl-copy");
    let deadline = rt.state.home_copied_until.expect("table copy deadline");
    assert_eq!(
        element(&rt, "table-ddl-copy").label.as_deref(),
        Some(t("common.copied"))
    );
    assert!(!home_copy_tick(&mut rt.state, deadline - 0.001));
    assert!(home_copy_tick(&mut rt.state, deadline));
    assert!(!home_copy_tick(&mut rt.state, deadline + 1.0));
}
#[test]
fn all_actual_branches_stay_inside_via_visible_rects() {
    for size in [MIN, DESIGN] {
        for dark in [true, false] {
            for (loading, error) in [(true, None), (false, Some("x")), (false, None)] {
                let rt = table_rt(size, dark, loading, error);
                inside(&rt, size, "table-ddl-pane");
            }
            let mut s = scene(ObjectKind::Trigger, None);
            s.definition.apply_ddl(Ok("DDL ".repeat(200)));
            let owned = Rc::clone(&s.definition.ddl);
            let rt = object_rt(s, size, dark);
            assert!(Rc::ptr_eq(&owned, &rt.state.definition.ddl));
            assert!(
                Rc::strong_count(&owned) >= 3,
                "the mounted Copy closure shares the actual owner"
            );
            inside(&rt, size, "db-object-view");
        }
    }
}
