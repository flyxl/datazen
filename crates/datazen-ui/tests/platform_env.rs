
use datazen_ui::platform::env::IS_DESKTOP_BUILD;
use datazen_ui::platform::capabilities::{DESKTOP_CAPABILITIES, WEB_CAPABILITIES};

#[test]
fn the_native_build_is_the_desktop_form() {
    assert!(IS_DESKTOP_BUILD);
    assert!(DESKTOP_CAPABILITIES.updater);
    assert!(!WEB_CAPABILITIES.updater);
}
