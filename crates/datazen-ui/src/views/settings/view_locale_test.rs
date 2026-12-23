//! Test the real scoped render callsites with isolated immutable snapshots.

use super::view_locale::ViewLocale;
use datazen_ui_api::{BuiltinLanguage, LanguagePackMessages};

use rune::{col, Cx, El, Env, Runtime};
use std::sync::Arc;

use super::install_language_pack_dialog::{
    InstallLanguagePackDialog, InstallLanguagePackDialogState,
};
use super::settings_content::SettingsContent;
use super::settings_content_state::SettingsContentState;

fn sample() -> LanguagePackMessages {
    // Same three exact strings as the checked-in ja.zip; no I/O in the view.
    LanguagePackMessages {
        code: "ja".into(),
        label: "日本語".into(),
        messages: [
            ("settings.general", "全般"),
            ("settings.language", "言語"),
            ("common.cancel", "キャンセル"),
        ]
        .into_iter()
        .map(|(key, text)| (key.into(), text.into()))
        .collect(),
    }
}

#[test]
fn opt_in_locale_requires_matching_verified_inventory() {
    use super::view_locale::match_catalog_entry;
    use datazen_ui_api::{NativeInstalledLanguagePack, NativeInstalledLanguagePacksError};

    let pack = sample();
    let row = NativeInstalledLanguagePack {
        code: pack.code.clone(),
        label: pack.label.clone(),
        version: "1.0.0".into(),
        message_count: 3,
        author: None,
        removal_revision: None,
    };
    let found = Ok(vec![row.clone()]);
    assert!(std::ptr::eq(
        match_catalog_entry(Some(&pack), Some(&found)).unwrap(),
        &pack
    ));
    assert!(match_catalog_entry(None, Some(&found)).is_none());
    assert!(match_catalog_entry(Some(&pack), None).is_none());
    assert!(match_catalog_entry(Some(&pack), Some(&Ok(vec![]))).is_none());
    assert!(match_catalog_entry(
        Some(&pack),
        Some(&Err(NativeInstalledLanguagePacksError::Unsupported))
    )
    .is_none());
    let mut mismatched = row;
    mismatched.label = "different".into();
    assert!(match_catalog_entry(Some(&pack), Some(&Ok(vec![mismatched]))).is_none());
}

#[test]
fn opt_in_locale_fails_closed_and_keeps_protected_copy_builtin() {
    let mut pack = sample();
    let protected_key = "settings.languagePacks.install.description";
    pack.messages
        .insert(protected_key.into(), "untrusted protected copy".into());
    for builtin in [BuiltinLanguage::English, BuiltinLanguage::SimplifiedChinese] {
        let builtin_text =
            |key: &'static str| crate::i18n::with_language(builtin, || crate::i18n::t(key));
        let locale = ViewLocale {
            builtin,
            verified: Some(&pack),
        };
        assert_eq!(locale.label(protected_key), builtin_text(protected_key));
        let mut missing = pack.clone();
        missing.messages.remove("settings.language");
        missing.messages.remove("common.cancel");
        let missing = ViewLocale {
            builtin,
            verified: Some(&missing),
        };
        assert_eq!(
            missing.label("settings.language"),
            builtin_text("settings.language")
        );
        assert_eq!(
            missing.label("common.cancel"),
            builtin_text("common.cancel")
        );

        for bad in [
            "",
            "  ",
            "{name}",
            "bad {",
            "}",
            "line\nwrap",
            "\u{202e}spoof",
            &"x".repeat(257),
        ] {
            let mut invalid = pack.clone();
            invalid
                .messages
                .insert("settings.language".into(), bad.into());
            let locale = ViewLocale {
                builtin,
                verified: Some(&invalid),
            };
            assert_eq!(
                locale.label("settings.language"),
                builtin_text("settings.language")
            );
            assert_eq!(locale.label("settings.general"), "全般");
        }
        let mut reserved = pack.clone();
        reserved.code = "EN".into();
        let locale = ViewLocale {
            builtin,
            verified: Some(&reserved),
        };
        assert_eq!(
            locale.label("settings.general"),
            builtin_text("settings.general")
        );
    }
}

struct Scene {
    builtin: BuiltinLanguage,
    pack: Option<Arc<LanguagePackMessages>>,
    settings: SettingsContentState,
    dialog: InstallLanguagePackDialogState,
    open: bool,
}

fn scene_view(s: &Scene, _cx: &mut Cx<Scene>) -> El {
    crate::i18n::with_language(s.builtin, || {
        let local = ViewLocale {
            builtin: s.builtin,
            verified: s.pack.as_deref(),
        };
        let mut layers = Vec::new();
        if s.open {
            // The real Dialog builder declines to mount without a close
            // handler. Use the same dismissible path as the stock dialog.
            InstallLanguagePackDialog::<Scene>::new(&s.dialog, true)
                .with_locale_witness(local)
                .on_close(|state: &mut Scene| state.open = false)
                .build(false, &mut layers);
            col().w_full().h_full().children(layers)
        } else {
            SettingsContent::<Scene>::new(&s.settings, false, false)
                .builtin_language(s.builtin)
                .with_locale_witness(local)
                .build()
        }
    })
}

fn mounted(
    builtin: BuiltinLanguage,
    pack: Option<Arc<LanguagePackMessages>>,
    open: bool,
    width: f32,
) -> Runtime<Scene> {
    let mut scene = Runtime::new(
        Scene {
            builtin,
            pack,
            settings: SettingsContentState::new(),
            dialog: InstallLanguagePackDialogState::new(),
            open,
        },
        scene_view,
        (width, if width < 1000.0 { 640.0 } else { 900.0 }),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    scene.frame(0.0);
    scene
}

#[test]
fn opt_in_locale_mounts_real_general_and_dialog_and_does_not_cross_render_owners() {
    let ja = Arc::new(sample());
    let mut peer = sample();
    peer.messages
        .insert("settings.general".into(), "設定二".into());
    peer.messages
        .insert("settings.language".into(), "言語二".into());
    let peer = Arc::new(peer);
    for (width, builtin) in [
        (960.0, BuiltinLanguage::English),
        (1440.0, BuiltinLanguage::SimplifiedChinese),
    ] {
        let mut first = mounted(builtin, Some(ja.clone()), false, width);
        let second = mounted(builtin, Some(peer.clone()), false, width);
        let mut dialog = mounted(builtin, Some(ja.clone()), true, width);
        let inspect = |stage: &str, scene: &Runtime<Scene>, title: &str, language: &str| {
            let elements = scene.elements();
            let visible_text_under = |key: &str| {
                let root = elements
                    .iter()
                    .find(|e| !e.exiting && e.key.as_deref() == Some(key))
                    .unwrap_or_else(|| panic!("{stage} ({width}, {builtin:?}): missing {key}"));
                let prefix = format!("{}/", root.path);
                elements
                    .iter()
                    .filter(|e| !e.exiting && e.path.starts_with(&prefix))
                    .filter_map(|e| e.text.as_deref())
                    .collect::<Vec<_>>()
            };
            assert_eq!(
                visible_text_under("settings-general-title"),
                vec![title],
                "{stage} ({width}, {builtin:?}): visible General heading"
            );
            assert_eq!(
                visible_text_under("settings-language-row-label"),
                vec![language],
                "{stage} ({width}, {builtin:?}): visible Language label"
            );
            let trigger = elements.iter().find(|e| {
                !e.exiting && e.key.as_deref() == Some("settings-language-select-trigger")
            });
            assert_eq!(
                trigger.and_then(|e| e.label.as_deref()),
                Some(language),
                "{stage} ({width}, {builtin:?}): accessible Language label"
            );
        };
        inspect("first snapshot", &first, "全般", "言語");
        inspect("independent peer", &second, "設定二", "言語二");
        let cancel_key = "install-language-pack-cancel";
        let elements = dialog.elements();
        let cancel = elements
            .iter()
            .find(|entry| !entry.exiting && entry.key.as_deref() == Some(cancel_key))
            .expect("select step has a real Cancel control");
        assert_eq!(cancel.role, "button");
        assert!(cancel.focusable);
        assert_eq!(cancel.label.as_deref(), Some("キャンセル"));
        let cancel_child = format!("{}/", cancel.path);
        assert!(elements.iter().any(|entry| !entry.exiting
            && entry.path.starts_with(&cancel_child)
            && entry.text.as_deref() == Some("キャンセル")));
        let point = dialog
            .find(cancel_key)
            .expect("Cancel is laid out for a real press");
        dialog.pointer_move(point.0, point.1);
        dialog.frame(1.0 / 60.0);
        dialog.pointer_down(point.0, point.1);
        dialog.pointer_up(point.0, point.1);
        for _ in 0..24 {
            dialog.frame(1.0 / 60.0);
        }
        assert!(
            !dialog.state.open,
            "the localized Cancel still dismisses the dialog"
        );
        assert!(!dialog
            .elements()
            .iter()
            .any(|entry| !entry.exiting && entry.key.as_deref() == Some(cancel_key)));
        // Simulate a refresh from the render owner's authority through the
        // runtime update API. A direct out-of-handler write does not ask
        // Rune to rebuild this scene on its next frame.
        first.update(|scene, _| scene.pack = None);
        first.frame(0.016);
        let title = crate::i18n::with_language(builtin, || {
            crate::i18n::t("settings.general").to_uppercase()
        });
        let language = crate::i18n::with_language(builtin, || crate::i18n::t("settings.language"));
        inspect("first snapshot retired", &first, &title, language);
        inspect(
            "peer after other snapshot retired",
            &second,
            "設定二",
            "言語二",
        );
    }
}
