use super::*;

#[test]
fn constants_surfaces_and_gaps_are_pinned() {
    assert_eq!(SETTINGS_THEME_STORAGE_KEY, "datazen-theme");
    assert_eq!(SETTINGS_CHANGED_EVENT, "datazen:settings-changed");
    assert_eq!(THEME_CHANGED_EVENT, "datazen:theme-changed");
    assert_eq!(DEFAULT_CONNECTION_POOL_SIZE, 10);
    assert_eq!(SETTINGS_STORE_SURFACE.len(), 10);
    assert_eq!(SETTINGS_STORE_GAP.len(), 9);
    assert_eq!(crate::SETTINGS_STORE_SURFACE.len(), 10);
    assert_eq!(crate::SETTINGS_STORE_GAP.len(), 9);
}
