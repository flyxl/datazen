//! Remaining pure reference contracts for the legacy Drawer logic.
//! Rendering, owner and geometry assertions now use the live workspace test
//! and real DB E2E routes rather than the removed disconnected renderer.
use datazen_ui::views::content_view_drawers::logic;

#[test]
fn parse_reason_accepts_both_wire_cases_and_falls_back_to_unknown() {
    use logic::ReadOnlyReason as R;
    for (raw, expected) in [
        ("unknownOrigin", R::UnknownOrigin),
        ("ambiguous_origin", R::AmbiguousOrigin),
        ("multiTable", R::MultiTable),
        ("no_primary_key", R::NoPrimaryKey),
        ("keyValueNull", R::KeyValueNull),
        ("row_not_found", R::RowNotFound),
        ("somethingNew", R::UnknownOrigin),
    ] {
        assert_eq!(
            logic::parse_reason(Some(raw)),
            Some(expected),
            "reason {raw}"
        );
    }
    assert_eq!(logic::parse_reason(None), None);
    assert_eq!(R::MultiTable.message_key(), "query.gridReadOnly.multiTable");
}

#[test]
fn sidebar_width_is_clamped_to_the_react_bounds() {
    assert_eq!(logic::clamp_sidebar_width(100.0), 240.0);
    assert_eq!(logic::clamp_sidebar_width(800.0), 600.0);
    assert_eq!(logic::clamp_sidebar_width(320.0), 320.0);
}
