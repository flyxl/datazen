use super::*;
use crate::ui::layout;
use crate::ui::typography::KitText;
use crate::views::settings::settings_ui::{plain_row, plain_title};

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
            "dataBrowsing" => self.data_browsing_section(k, &mut layer),
            "editor" => self.editor_section(k, &mut layer),
            "behavior" => self.behavior_section(k, &mut layer, sections),
            "logging" => self
                .logging_section(k, &mut layer)
                .children(self.native_startup_diagnostics.take()),
            "appearance" => self.appearance_section_body(k, &mut layer),
            _ => self
                .section
                .take()
                .unwrap_or_else(|| Self::empty_section(k, active)),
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

    fn empty_section(k: &Kit, id: &str) -> El {
        let label = SETTINGS_SECTIONS
            .iter()
            .find(|section| section.id == id)
            .map(|section| section.label_key)
            .unwrap_or("settings.title");
        layout::full_column(format!("settings-section-{id}"))
            .child(k.base_text(t(label).to_owned(), tok::type_::TITLE))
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
        let current = self
            .builtin_language
            .map(|locale| locale.code())
            .unwrap_or(&self.state.mirror.language);
        let mut body = layout::stack("settings-section-general", 20.0).child(plain_title(
            k,
            "settings-general-title",
            general_title,
        ));

        // The language select.
        let select = self.field_select(
            Select::from_pairs(
                LANGUAGE_SELECT,
                self.language_options
                    .iter()
                    .map(|(code, label)| (code, label)),
            )
            .selected(current)
            .label(language_label),
            SettingsSelect::Language,
            |v| Some(SettingsField::Language(v.to_owned())),
        );
        let mut select_el = language_select(select, k, layer);
        if self.state.open_select.is_none() {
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

        // An empty optional contribution should not consume a 20pt flex gap.
        if self
            .contributions
            .iter()
            .any(|entry| entry.target == ContributionTarget::General)
        {
            body = body.child(self.contributions_block(k, layer, ContributionTarget::General));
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

    /// The data browsing section.
    pub(super) fn data_browsing_section(&mut self, k: &Kit, layer: &mut Vec<El>) -> El {
        let mirror = &self.state.mirror;
        let mut body = layout::stack("settings-section-dataBrowsing", 20.0).child(plain_title(
            k,
            "settings-dataBrowsing-title",
            t("settings.dataBrowsing"),
        ));

        // The default page size select.
        let select = self.field_select(
            Select::from_pairs(
                "settings-default-page-size",
                PAGE_SIZE_OPTIONS.map(|v| (v.to_string(), format!("{v} {}", t("common.rows")))),
            )
            .selected(&mirror.default_page_size.to_string())
            .width(160.0),
            SettingsSelect::PageSize,
            |v| v.parse().ok().map(SettingsField::DefaultPageSize),
        );
        let select_el = select.build(k, layer);
        body = body.child(plain_row(
            k,
            "settings-default-page-size-row",
            t("settings.defaultPageSize"),
            select_el,
        ));

        body = body.children(self.section.take());

        // The connection pool size input (the lens + the per-edit
        // clamp commit).
        if let Some(lens) = &self.callbacks.pool_size_edit {
            let edit = Rc::clone(lens);
            let mut field =
                TextField::new("settings-connection-pool-size", &self.state.pool_size_edit)
                    .height(36.0)
                    .width(96.0)
                    .on_edit::<S>(move |s: &mut S| edit(s));
            if let Some(f) = &self.callbacks.on_update_field {
                let f = Rc::clone(f);
                let read = Rc::clone(lens);
                field = field.on_change(move |s: &mut S, _tx| {
                    // Number(v); NaN guard; min(100, max(1, round(n))).
                    let text = read(s).text.trim().to_owned();
                    if let Ok(n) = text.parse::<f64>() {
                        if n.is_finite() {
                            let clamped = (n.round() as i64).clamp(1, 100) as u32;
                            f(s, SettingsField::ConnectionPoolSize(clamped));
                        }
                    }
                });
            }
            body = body.child(setting_row(
                k,
                layer,
                "settings-connection-pool-size-row".to_owned(),
                t("settings.connectionPoolSize"),
                Some(t("settings.connectionPoolSizeHint")),
                field.build(self.dark),
            ));
        }

        body = body.child(self.field_toggle(
            k,
            layer,
            ToggleRowSpec {
                key: "settings-limit-select".to_owned(),
                label: t("settings.limitSelect"),
                hint: None,
                checked: mirror.limit_select_results,
                disabled: false,
            },
            SettingsField::LimitSelectResults,
        ));

        // `{settings.limitSelectResults && <SettingRow …maxRows select…>}`
        if mirror.limit_select_results {
            let options = RESULT_LIMIT_OPTIONS.map(|v| {
                let label = format!(
                    "{} {}",
                    SettingsContentState::formatted_rows(v),
                    t("common.rows")
                );
                (v.to_string(), label)
            });
            let select = self.field_select(
                Select::from_pairs("settings-query-result-limit", options)
                    .selected(&mirror.query_result_limit.to_string())
                    .width(160.0),
                SettingsSelect::ResultLimit,
                |v| v.parse().ok().map(SettingsField::QueryResultLimit),
            );
            let select_el = select.build(k, layer);
            body = body.child(plain_row(
                k,
                "settings-max-rows-row",
                t("settings.maxRows"),
                select_el,
            ));
        }

        body = body.child(self.field_toggle(
            k,
            layer,
            ToggleRowSpec {
                key: "settings-auto-chart".to_owned(),
                label: t("settings.autoChartOnQuery"),
                hint: Some(t("settings.autoChartOnQueryHint")),
                checked: mirror.auto_chart_on_query,
                disabled: false,
            },
            SettingsField::AutoChartOnQuery,
        ));

        // The workflow step result order select.
        use datazen_ui_api::types::WorkflowStepResultOrder::{Asc, Desc};
        let order = if mirror.workflow_step_result_order_asc {
            Asc
        } else {
            Desc
        };
        let select = self.field_select(
            super::super::settings_ui::workflow_order_select(order).width(160.0),
            SettingsSelect::WorkflowOrder,
            |v| Some(SettingsField::WorkflowStepResultOrderAsc(v == Asc.as_str())),
        );
        let select_el = select.build(k, layer);
        body = body.child(setting_row(
            k,
            layer,
            "settings-workflow-step-order-row".to_owned(),
            t("settings.workflowStepResultOrder"),
            Some(t("settings.workflowStepResultOrderHint")),
            select_el,
        ));

        body
    }

    /// The behavior section.
    pub(super) fn behavior_section(
        &mut self,
        k: &Kit,
        layer: &mut Vec<El>,
        sections: &[&crate::settings_state::SettingsSectionDef],
    ) -> El {
        let mirror = &self.behavior;
        let mut body = layout::stack("settings-section-behavior", 20.0).child(plain_title(
            k,
            "settings-behavior-title",
            t("settings.behavior"),
        ));

        let toggles: [(&str, &str, Option<&str>, bool, fn(bool) -> SettingsField); 4] = [
            (
                "settings-confirm-delete",
                "settings.confirmDelete",
                None,
                mirror.confirm_on_delete,
                SettingsField::ConfirmOnDelete,
            ),
            (
                "settings-auto-commit",
                "settings.autoCommit",
                None,
                mirror.auto_commit,
                SettingsField::AutoCommit,
            ),
            (
                "settings-safe-mode",
                "settings.safeMode",
                Some("settings.safeModeHint"),
                mirror.safe_mode,
                SettingsField::SafeMode,
            ),
            (
                "settings-confirm-dangerous",
                "settings.confirmDangerousExecution",
                Some("settings.confirmDangerousExecutionHint"),
                // `confirmDangerousExecution !== false`
                mirror.confirm_dangerous_execution,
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
    let trigger = select
        .build(&language_field_kit(kit), &mut overlays)
        .h(36.0)
        .radius(9.0)
        .border(1.0, kit.c.border_base)
        // CSS px-2.5 plus its inset edge places the text 11px in. The
        // kit already contributes 8pt and a wider chevron frame.
        .pl(3.0)
        .pr(8.0);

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

fn language_field_kit(kit: &Kit) -> Kit {
    let mut field = (*kit).clone();
    // Empty input elevation falls back to a neutral button shadow; clear
    // both locally without changing the floating listbox or shared kit.
    field.elevation = field.elevation.with_input(Vec::<rune::Shadow>::new());
    field.elevation.button_neutral.clear();
    field.ty.ui_compact = TEXT_SM.lh(20.0);
    field.c.icon_muted = kit.c.text_faint;
    field
}

#[cfg(test)]
mod general_language_field_tests {
    use super::*;

    #[test]
    fn language_field_replaces_the_kit_fallback_shadow_only_locally() {
        for dark in [false, true] {
            let shared = kit(dark);
            let field = language_field_kit(shared);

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
