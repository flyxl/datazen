use super::*;

#[test]
fn gap_surface_is_pinned() {
    assert_eq!(THEME_PACK_APPLY_GAP.len(), 8);
    assert!(THEME_PACK_APPLY_GAP.contains(&"emitCrossWindow"));
    assert_eq!(crate::THEME_PACK_APPLY_GAP.len(), 8);
    assert_eq!(THEME_PACK_CHANGED_EVENT, "datazen:theme-pack-changed");
}

#[test]
fn pack_ids_classify_into_wapp_none_and_unknown() {
    assert_eq!(classify_theme_pack(None), ThemePackSelection::None);
    assert_eq!(
        classify_theme_pack(Some("wapp:pub.name:dark")),
        ThemePackSelection::Wapp {
            wapp_id: "pub.name".to_owned(),
            theme_id: "dark".to_owned()
        }
    );
    assert_eq!(
        classify_theme_pack(Some("native-dark")),
        ThemePackSelection::Unknown("native-dark".to_owned())
    );
    assert_eq!(
        classify_theme_pack(Some("wapp::dark")),
        ThemePackSelection::Unknown("wapp::dark".to_owned())
    );
}

#[test]
fn error_literals_are_pinned() {
    assert_eq!(unknown_theme_pack_error("x"), "unknown theme pack: x");
    assert_eq!(invalid_wapp_theme_id_error("x"), "invalid wapp theme id: x");
}

#[test]
fn native_theme_pack_setting_accepts_only_bounded_wapp_ids() {
    assert!(crate::Setting::ThemePack {
        pack_id: Some("wapp:acme.theme:night".to_owned()),
    }
    .validate()
    .is_ok());
    assert!(crate::Setting::ThemePack { pack_id: None }
        .validate()
        .is_ok());
    assert!(crate::Setting::ThemePack {
        pack_id: Some("builtin-night".to_owned()),
    }
    .validate()
    .is_err());
    assert!(crate::Setting::ThemePack {
        pack_id: Some(format!("wapp:acme.theme:{}", "x".repeat(250))),
    }
    .validate()
    .is_err());
}

#[test]
fn clearing_the_pack_resets_syncs_notifies_and_broadcasts_null() {
    let plan = plan_theme_pack_apply(None, true, None);
    assert_eq!(plan.selection, ThemePackSelection::None);
    assert!(plan.reset);
    assert!(plan.sync_background);
    assert!(plan.notify);
    assert_eq!(plan.broadcast_payload, Some(None));
    assert_eq!(plan.result, ThemePackApplyResult::Ok);
}

#[test]
fn unknown_packs_reset_only_and_report_an_error() {
    let plan = plan_theme_pack_apply(Some("native"), true, None);
    assert!(plan.reset);
    assert!(!plan.sync_background);
    assert!(!plan.notify);
    assert_eq!(plan.broadcast_payload, None);
    assert_eq!(
        plan.result,
        ThemePackApplyResult::Err("unknown theme pack: native".to_owned())
    );
}

#[test]
fn wapp_success_broadcasts_the_id_and_failure_broadcasts_null() {
    let success = plan_theme_pack_apply(Some("wapp:pub:dark"), true, None);
    assert!(success.reset);
    assert!(success.sync_background);
    assert_eq!(
        success.broadcast_payload,
        Some(Some("wapp:pub:dark".to_owned()))
    );
    assert_eq!(success.result, ThemePackApplyResult::Ok);

    let failure = plan_theme_pack_apply(
        Some("wapp:pub:dark"),
        true,
        Some("tokens.css missing".to_owned()),
    );
    assert!(failure.reset);
    assert_eq!(failure.broadcast_payload, Some(None));
    assert_eq!(
        failure.result,
        ThemePackApplyResult::Err("tokens.css missing".to_owned())
    );
}

#[test]
fn broadcast_can_be_suppressed() {
    let plan = plan_theme_pack_apply(None, false, None);
    assert_eq!(plan.broadcast_payload, None);
    let plan = plan_theme_pack_apply(Some("wapp:p:t"), false, None);
    assert_eq!(plan.broadcast_payload, None);
}
