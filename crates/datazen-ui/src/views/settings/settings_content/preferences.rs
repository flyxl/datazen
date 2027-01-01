use super::*;
use crate::ui::layout;
use crate::ui::typography::KitText;
use crate::views::settings::settings_ui::{field_kit, plain_row, select_trigger};

impl<'a, S: 'static> SettingsContent<'a, S> {
    /// The content pane (`data-testid="settings-content"`).
    pub(super) fn build_content(
        &mut self,
        k: &Kit,
        sections: &[&crate::settings_state::SettingsSectionDef],
        active: &str,
    ) -> El {
        let mut layer = Vec::new();
        let body = match active {
            "general" => self.general_section(k, &mut layer, sections),
            "behavior" => self.behavior_section(k, &mut layer, sections),
            "logging" => self
                .logging_section(k, &mut layer)
                .children(self.native_startup_diagnostics.take()),
            _ => unreachable!("Settings section {active} requires its live body"),
        };
        // The selects' open listboxes ride the overlay layer (the
        // section convention: the pane carries the layer's elements
        // as trailing children).
        settings_content_pane(
            k,
            active,
            layout::stack(format!("settings-section-{active}"), 20.0).child(body),
            layer,
        )
    }

    /// The general section.
    pub(super) fn general_section(
        &mut self,
        k: &Kit,
        layer: &mut Vec<El>,
        _sections: &[&crate::settings_state::SettingsSectionDef],
    ) -> El {
        let general_title = t("settings.general");
        let language_label = t("settings.language");
        #[cfg(any(
            test,
            all(target_os = "linux", feature = "native-settings-locale-render-witness")
        ))]
        let (general_title, language_label) =
            self.locale_witness
                .as_ref()
                .map_or((general_title, language_label), |locale| {
                    (
                        locale.label("settings.general"),
                        locale.label("settings.language"),
                    )
                });
        use datazen_ui_api::ports::LanguagePreferencePhase as Phase;
        let ready = self
            .async_language
            .is_none_or(|status| status.phase == Phase::Ready);
        let mut body = Self::section_stack(k, "general", general_title);

        // The Native field is unchanged. An asynchronous owner may have no
        // confirmed built-in locale (loading or a custom stored locale).
        let select = Select::from_pairs(
            LANGUAGE_SELECT,
            self.language_options
                .iter()
                .map(|(code, label)| (code, label)),
        );
        let select = match self.async_language {
            Some(status) if status.observed.is_none() => {
                select.current(Some(t(if status.phase == Phase::Reading {
                    "settings.webLanguageLoading"
                } else if matches!(status.phase, Phase::ReadFailed | Phase::WriteFailed) {
                    "settings.webLanguageUnavailable"
                } else {
                    "settings.webLanguageUnsupportedChoice"
                })))
            }
            _ => select.selected(self.builtin_language.code()),
        };
        let select = self
            .field_select(
                select.label(language_label).disabled(!ready),
                SettingsSelect::Language,
                |v| Some(SettingsField::Language(v.to_owned())),
            )
            .open(ready && self.state.open_select == Some(SettingsSelect::Language));
        let mut select_el = language_select(select, k, layer);
        if ready && self.state.open_select.is_none() {
            if let Some(toggle) = &self.callbacks.on_select_toggle {
                let toggle = Rc::clone(toggle);
                select_el = select_el.on_key(move |state: &mut S, event, tx| {
                    if event.key != Key::Enter
                        || event.mods != Mods::default()
                        || tx.focused() != Some(LANGUAGE_TRIGGER)
                    {
                        return false;
                    }
                    if !tx.key_repeat() {
                        toggle(state, SettingsSelect::Language);
                    }
                    true
                });
            }
        }
        body = body.child(plain_row(
            k,
            "settings-language-row",
            language_label,
            select_el,
        ));

        body = body.children(self.language_packs_card.take());

        // `{(capabilities?.updater ?? true) && <UpdateSection />}`
        if updater_enabled(self.capabilities) {
            body = body.children(self.update_section.take());
        }

        // `{appVersion && <p>DataZen v{appVersion}</p>}` — a rejected
        // (or skipped — the `build-constant` gate) read never lands,
        // so the About line simply stays hidden.
        if let Some(version) = &self.state.app_version {
            body = body.child(
                layout::full_column("settings-app-version")
                    .pt(16.0)
                    .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_muted)
                    .child(k.muted_text(format!("DataZen v{version}"), TEXT_XS)),
            );
        }
        body = body.children(self.general_footer.take());
        body
    }

    /// The behavior section.
    pub(super) fn behavior_section(
        &mut self,
        k: &Kit,
        layer: &mut Vec<El>,
        sections: &[&crate::settings_state::SettingsSectionDef],
    ) -> El {
        let behavior = self.behavior.as_ref().expect("Behavior requires live preference facts");
        let mut body = Self::section_stack(k, "behavior", t("settings.behavior"));

        let toggles: [(&str, &str, Option<&str>, bool, fn(bool) -> SettingsField); 4] = [
            (
                "settings-confirm-delete",
                "settings.confirmDelete",
                None,
                behavior.confirm_on_delete,
                SettingsField::ConfirmOnDelete,
            ),
            (
                "settings-auto-commit",
                "settings.autoCommit",
                None,
                behavior.auto_commit,
                SettingsField::AutoCommit,
            ),
            (
                "settings-safe-mode",
                "settings.safeMode",
                Some("settings.safeModeHint"),
                behavior.safe_mode,
                SettingsField::SafeMode,
            ),
            (
                "settings-confirm-dangerous",
                "settings.confirmDangerousExecution",
                Some("settings.confirmDangerousExecutionHint"),
                // `confirmDangerousExecution !== false`
                behavior.confirm_dangerous_execution,
                SettingsField::ConfirmDangerousExecution,
            ),
        ];

        for (key, label, hint, checked, field) in toggles {
            body = body.child(self.field_toggle(
                k,
                layer,
                ToggleRowSpec {
                    key: key.to_owned(),
                    label: t(label),
                    hint: hint.map(t),
                    checked,
                    disabled: false,
                },
                field,
            ));
        }

        // `{availableSections.some(s => s.id === 'logging') &&
        // <DataCleanupSection />}`
        if sections.iter().any(|section| section.id == "logging") {
            body = body.children(self.section.take());
        }

        body
    }
}

const LANGUAGE_SELECT: &str = "settings-language-select";
const LANGUAGE_TRIGGER: &str = "settings-language-select-trigger";

/// Keep Rune's listbox, selection, dismissal and focus restoration. Only
/// the two General language surfaces use the original Select's geometry.
fn language_select(select: Select, kit: &Kit, layer: &mut Vec<El>) -> El {
    let mut overlays = Vec::new();
    let trigger = select_trigger(select, &field_kit(kit), &mut overlays);

    // An opened kit Select mounts its dismissal scrim first and then its
    // anchored surface. Match the live trigger width, not the kit's 160pt
    // menu minimum (or a hardcoded desktop width); subscribe only to width.
    if let Some(surface) = overlays.pop() {
        let surface = surface
            .anchored_fit(
                LANGUAGE_TRIGGER,
                rune::Side::Bottom,
                rune::Align::Start,
                4.0,
            )
            .radius(10.0)
            .fill(kit.c.layer_02)
            .border(1.0, kit.c.border_base);
        let width = rune::memo::layout_with(LANGUAGE_TRIGGER, |rect| rect[2]);
        let surface = if let Some(width) = width.filter(|width| *width > 0.0) {
            surface.w(width).min_w(width).max_w(width)
        } else {
            surface
        };
        overlays.push(surface);
    }
    layer.extend(overlays);
    trigger
}

#[cfg(test)]
mod general_language_field_tests {
    use super::*;

    #[test]
    fn language_field_replaces_the_kit_fallback_shadow_only_locally() {
        for dark in [false, true] {
            let shared = kit(dark);
            let field = field_kit(shared);

            assert!(field.elevation.input().is_empty());
            assert!(!shared.elevation.input().is_empty());
            assert!(!shared.elevation.button_neutral.is_empty());
            assert_eq!(
                field.elevation.floating.len(),
                shared.elevation.floating.len()
            );
            assert_eq!(field.c.border_base, shared.c.border_base);
            assert_eq!(field.c.border_focus, shared.c.border_focus);
            assert_eq!(field.c.icon_muted, shared.c.text_faint);
        }
    }
}
