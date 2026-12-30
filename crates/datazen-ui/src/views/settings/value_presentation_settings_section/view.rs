//! Native display preferences, preview and editable rule list.
use super::ValuePresentationSettingsSectionState as Section;
use super::*;
use crate::ui::button::{self, KeyedButton};
use crate::ui::kit::KitBorder;
use crate::ui::layout;
use crate::ui::typography;
use crate::ui::typography::KitText;
use crate::views::settings::settings_ui::input;
use crate::views::settings::value_presentation_controls::{
    save_button, MenuRows, Menus, TEXT_SM, TEXT_SM_MEDIUM, TEXT_SM_SEMIBOLD,
};
use crate::views::settings::value_presentation_rule_editor::ValuePresentationRuleEditor;
use crate::views::settings::value_presentation_section_helpers::format_preview_sample;
use rune::{El, TextStyle};
use rune_kit::{ButtonVariant, Kit};

use crate::views::settings::settings_ui::{plain_row, toggle_row, ToggleRow};
/// `text-xs` — the descriptions and the mono rule match.
const TEXT_XS: TextStyle = TextStyle::new(12.0, 400.0);
/// `ValuePresentationSettingsSection()`: the panel over the state,
/// the state lens and the host's save slot.
pub struct ValuePresentationSettingsSection<'a, S: 'static> {
    state: &'a ValuePresentationSettingsSectionState,
    dark: bool,
    section_edit: Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut ValuePresentationSettingsSectionState>,
    /// The registered contribution (absent → the degraded preview).
    contribution: Option<Rc<dyn ValuePresentationContribution>>,
    /// The environment snapshot (the app locale + the machine
    /// zone).
    environment: PresentationEnvironment<'a>,
    /// The save rail: the host applies the plan against the fresh
    /// authoritative read and answers `note_save_ok` /
    /// `note_save_error`.
    on_save: Option<Rc<dyn Fn(&mut S, SavePlan)>>,
}

impl<'a, S: 'static> ValuePresentationSettingsSection<'a, S> {
    pub fn new(
        state: &'a ValuePresentationSettingsSectionState,
        dark: bool,
        section_edit: impl for<'b> Fn(&'b mut S) -> &'b mut ValuePresentationSettingsSectionState
            + 'static,
        contribution: Option<Rc<dyn ValuePresentationContribution>>,
        environment: PresentationEnvironment<'a>,
    ) -> Self {
        Self {
            state,
            dark,
            section_edit: Rc::new(section_edit),
            contribution,
            environment,
            on_save: None,
        }
    }

    /// `updateValuePresentationSettings(updater)` — the host runs
    /// the rail.
    pub fn on_save(mut self, f: impl Fn(&mut S, SavePlan) + 'static) -> Self {
        self.on_save = Some(Rc::new(f));
        self
    }

    /// The section (the border-top tail fragment).
    pub fn build(self, k: &Kit, layer: &mut Vec<El>) -> El {
        let state = self.state;
        let section_edit = &self.section_edit;
        let dark = self.dark;

        // `space-y-4 border-t border-edge pt-4` — the divider is a
        // 1pt filled rule (the kit border is four-sided).
        let mut section = layout::stack("value-presentation-settings", 16.0) // space-y-4
            .child(
                layout::full_row("value-presentation-divider")
                    .h(1.0)
                    .fill(k.c.border_base),
            )
            .pt(16.0);

        // The header.
        section = section.child(
            layout::stack("value-presentation-header", 4.0)
                .child(k.base_text(
                    t("settings.valuePresentation.title").to_owned(),
                    TEXT_SM_SEMIBOLD,
                ))
                .child(k.muted_text(
                    t("settings.valuePresentation.description").to_owned(),
                    TEXT_XS,
                )),
        );

        // The external-update prompt (T11).
        if state.external_update {
            let reload = self.command(
                k,
                "value-presentation-reload-saved",
                t("settings.valuePresentation.reloadSaved"),
                false,
                Section::reset_to_stored,
            );
            section = section.child(
                layout::full_column("value-presentation-external-update")
                    .px(12.0)
                    .py(8.0)
                    .framed(k, 6.0, k.c.surface_weak) // bg-surface-alt
                    .gap(8.0)
                    .child(k.muted_text(
                        t("settings.valuePresentation.externalUpdate").to_owned(),
                        TEXT_SM,
                    ))
                    .child(reload),
            );
        }

        // The missing-contribution notice (the preview degrades, the
        // configuration stays savable).
        if self.contribution.is_none() {
            section = section.child(
                k.muted_text(
                    t("settings.valuePresentation.contributionMissing").to_owned(),
                    TEXT_SM,
                )
                .key("value-presentation-contribution-missing")
                .px(12.0)
                .py(8.0)
                .framed(k, 6.0, k.c.surface_weak),
            );
        }

        // The enable switch.
        {
            let on_change: Rc<dyn Fn(&mut S, bool)> = {
                let section_edit = Rc::clone(section_edit);
                Rc::new(move |s: &mut S, next: bool| section_edit(s).set_enabled(next))
            };
            section = section.child(toggle_row::<S>(
                k,
                layer,
                ToggleRow {
                    key: "value-presentation-enable".to_owned(),
                    label: t("settings.valuePresentation.enable"),
                    hint: Some(t("settings.valuePresentation.enableHint")),
                    checked: state.draft.enabled,
                    disabled: false,
                },
                on_change,
            ));
        }

        let mut rows = MenuRows {
            kit: k,
            layer,
            menus: Menus {
                edit: section_edit,
                active: state.open_select,
                open: |s| &mut s.open_select,
            },
        };
        section = section.child(rows.row(
            "value-presentation-format",
            "settings.valuePresentation.format",
            SectionSelect::Format,
            state.draft.options.format,
            ValuePresentationSettingsSectionState::set_format,
        ));
        let zone = TimeZoneKindChoice::from(&state.draft.options.display_time_zone);
        section = section.child(rows.row(
            "value-presentation-timezone",
            "settings.valuePresentation.displayTimeZone",
            SectionSelect::TimeZone,
            zone,
            ValuePresentationSettingsSectionState::set_time_zone_kind,
        ));

        if zone == TimeZoneKindChoice::Iana {
            let field = input(
                k,
                "value-presentation-iana-name",
                "settings.valuePresentation.ianaName",
                &state.iana_name,
            )
            .placeholder("Asia/Shanghai")
            .on_edit::<S>({
                let edit = section_edit.clone();
                move |s: &mut S| &mut edit(s).iana_name
            })
            .on_change::<S>({
                let section_edit = Rc::clone(section_edit);
                move |s: &mut S, _tx: &mut rune::Tx| section_edit(s).iana_edit_landed()
            })
            .build(dark);
            let mut block = layout::stack("value-presentation-iana-block", 4.0);
            block = block.child(field);
            for (invalid, label) in [
                (
                    state.iana_format_invalid(),
                    "settings.valuePresentation.ianaInvalid",
                ),
                (
                    state.iana_unknown(),
                    "settings.valuePresentation.ianaUnknown",
                ),
            ] {
                if invalid {
                    block = block.child(
                        k.error_text(t(label).to_owned(), TEXT_XS)
                            .key("value-presentation-iana-error"),
                    );
                }
            }
            section = section.child(plain_row(
                k,
                "value-presentation-iana-row",
                t("settings.valuePresentation.ianaName"),
                block,
            ));
        }

        let source = rows.row(
            "value-presentation-preview-source",
            "settings.valuePresentation.preview.source",
            SectionSelect::PreviewSource,
            state.preview_interpretation,
            Section::set_preview_interpretation,
        );
        let preview = state.preview(self.contribution.clone(), self.environment);
        let mut preview_head = layout::aligned_row("value-presentation-preview-sample", 8.0)
            .child(k.muted_text(
                t("settings.valuePresentation.preview.original").to_owned(),
                TEXT_SM,
            ))
            .child(typography::code(
                k,
                format_preview_sample(match &preview {
                    TimestampPreviewResult::Unavailable { sample }
                    | TimestampPreviewResult::Invalid { sample, .. }
                    | TimestampPreviewResult::Text { sample, .. }
                    | TimestampPreviewResult::Unchanged { sample, .. } => sample,
                }),
            ));
        let badge = match state.preview_interpretation {
            InterpretationChoice::UnixSeconds => {
                Some("settings.valuePresentation.preview.unixSeconds")
            }
            InterpretationChoice::UnixMilliseconds => {
                Some("settings.valuePresentation.preview.unixMilliseconds")
            }
            InterpretationChoice::Native | InterpretationChoice::Text => None,
        };
        if let Some(label) = badge {
            preview_head = preview_head.child(
                k.accent_text(t(label).to_owned(), TEXT_XS)
                    .key("value-presentation-preview-unix-badge"),
            );
        }
        let result_line = match &preview {
            TimestampPreviewResult::Text { text: hit, .. } => typography::code(k, hit.clone()),
            TimestampPreviewResult::Unchanged { reason, .. } => {
                let mut line = t("settings.valuePresentation.preview.unchanged").to_owned();
                if let Some(reason) = reason {
                    line.push_str(": ");
                    line.push_str(reason);
                }
                k.muted_text(line, TEXT_SM)
            }
            TimestampPreviewResult::Invalid { problems, .. } => {
                let joined = problems
                    .iter()
                    .map(|(path, message)| format!("{path}: {message}"))
                    .collect::<Vec<_>>()
                    .join("; ");
                k.error_text(
                    format!(
                        "{}: {joined}",
                        t("settings.valuePresentation.preview.invalid")
                    ),
                    TEXT_SM,
                )
            }
            TimestampPreviewResult::Unavailable { .. } => k.muted_text(
                t("settings.valuePresentation.preview.unavailable").to_owned(),
                TEXT_SM,
            ),
        };
        let preview_box = layout::stack("value-presentation-preview", 6.0)
            .padding(12.0)
            .framed(k, 6.0, k.c.surface_weak) // bg-surface-alt
            .child(preview_head)
            .child(result_line.key("value-presentation-preview-result"));
        section = section.child(
            layout::stack("value-presentation-preview-block", 8.0)
                .child(source)
                .child(preview_box),
        );

        section = section.child(self.rules_card(k, layer));

        // The error.
        if let Some(error) = &state.error {
            section = section.child(
                k.error_text(error.clone(), TEXT_SM)
                    .key("value-presentation-error"),
            );
        }

        // The footer.
        let label = if state.saving {
            "settings.valuePresentation.saving"
        } else {
            "settings.valuePresentation.save"
        };
        let reset = self.command(
            k,
            "value-presentation-reset",
            t("settings.valuePresentation.reset"),
            !state.is_dirty(),
            Section::reset_to_stored,
        );
        let edit = self.section_edit;
        let contribution = self.contribution;
        let save = save_button(
            k,
            "value-presentation-save",
            label,
            !state.is_dirty() || state.saving,
            move |s: &mut S| edit(s).begin_save(contribution.as_ref()),
            self.on_save,
        );
        let mut footer = layout::aligned_row("value-presentation-footer", 8.0)
            .child(save)
            .child(reset);
        if state.shows_saved() {
            footer = footer.child(
                k.success_text(t("settings.valuePresentation.saved").to_owned(), TEXT_XS)
                    .key("value-presentation-saved"),
            );
        }
        section.child(footer)
    }

    fn command(
        &self,
        k: &Kit,
        key: &str,
        label: impl Into<String>,
        disabled: bool,
        apply: impl Fn(&mut Section) + 'static,
    ) -> El {
        let edit = self.section_edit.clone();
        button::small(label, ButtonVariant::Ghost)
            .disabled(disabled)
            .on_press(move |s: &mut S| apply(edit(s)))
            .build_keyed(k, key)
    }

    fn rule_item(&self, k: &Kit, index: usize, rule: &ValuePresentationRule) -> El {
        let expected = Rc::new(rule.clone());
        let action =
            |id: &str, label: &str, style, available: bool, apply: fn(&mut Section, usize)| {
                let edit = self.section_edit.clone();
                let expected = expected.clone();
                button::small(t(label), style)
                    .disabled(self.state.editing_rule.is_some() || !available)
                    .on_press(move |s: &mut S| edit(s).apply_rule_action(index, &expected, apply))
                    .build_keyed(k, format!("value-presentation-rule-{id}-{index}"))
            };
        let (status, toggle) = if rule.enabled {
            (
                "settings.valuePresentation.rules.enabled",
                "settings.valuePresentation.rules.disable",
            )
        } else {
            (
                "settings.valuePresentation.rules.disabled",
                "settings.valuePresentation.rules.enable",
            )
        };
        let header = layout::full_row(format!("value-presentation-rule-{index}-head"))
            .justify_between()
            .center_y()
            .child(k.base_text(rule.name.clone(), TEXT_SM_MEDIUM))
            .child(k.muted_text(t(status), TEXT_XS));
        let can_move = |direction| self.state.rule_destination(index, direction).is_some();
        use ButtonVariant::{Danger, Ghost};
        let actions = layout::aligned_row(format!("value-presentation-rule-{index}-actions"), 4.0)
            .children([
                action(
                    "edit",
                    "settings.valuePresentation.rules.edit",
                    Ghost,
                    true,
                    |s, i| s.set_editing_rule(Some(EditingRule::Index(i))),
                ),
                action(
                    "delete",
                    "settings.valuePresentation.rules.delete",
                    Danger,
                    true,
                    Section::delete_rule,
                ),
                action(
                    "up",
                    "settings.valuePresentation.rules.moveUp",
                    Ghost,
                    can_move(-1),
                    |s, i| s.move_rule(i, -1),
                ),
                action(
                    "down",
                    "settings.valuePresentation.rules.moveDown",
                    Ghost,
                    can_move(1),
                    |s, i| s.move_rule(i, 1),
                ),
                action("toggle", toggle, Ghost, true, Section::toggle_rule_enabled),
            ]);
        layout::stack(format!("value-presentation-rule-{index}"), 6.0)
            .px(12.0)
            .py(8.0)
            .framed(k, 6.0, k.c.surface_weak)
            .child(header)
            .child(typography::muted_code(
                k,
                describe_rule_match(&rule.r#match),
            ))
            .child(actions)
    }

    fn rules_card(&self, k: &Kit, layer: &mut Vec<El>) -> El {
        let state = self.state;
        let section_edit = &self.section_edit;
        let chevron = if state.rules_open { "▾" } else { "▸" };
        let label = format!(
            "{} ({}) {chevron}",
            t("settings.valuePresentation.rules.title"),
            state.rule_drafts.len()
        );
        let toggle = self.command(
            k,
            "value-presentation-rules-toggle",
            label,
            false,
            Section::toggle_rules_open,
        );
        let card = layout::full_column("value-presentation-rules")
            .outlined(k, 6.0)
            .child(
                layout::full_row("value-presentation-rules-row")
                    .px(12.0)
                    .py(8.0)
                    .child(toggle),
            );
        if !state.rules_open {
            return card;
        }
        let list = if state.rule_drafts.is_empty() {
            k.muted_text(t("settings.valuePresentation.rules.empty"), TEXT_SM)
                .key("value-presentation-rules-empty")
        } else {
            layout::stack("value-presentation-rules-list", 8.0).children(
                state
                    .rule_drafts
                    .iter()
                    .enumerate()
                    .map(|(index, rule)| self.rule_item(k, index, rule)),
            )
        };
        let mut body = layout::stack("value-presentation-rules-body", 8.0).child(list);
        if state.editing_rule.is_some() {
            let edit = section_edit.clone();
            let save = section_edit.clone();
            let cancel = section_edit.clone();
            let editor = ValuePresentationRuleEditor::<S>::new(
                &state.editor,
                self.dark,
                move |s| &mut edit(s).editor,
                self.contribution.clone(),
                self.environment,
            )
            .with_other_names(state.editing_other_names())
            .on_save(move |s, rule| save(s).save_rule_draft(rule))
            .on_cancel(move |s| cancel(s).set_editing_rule(None));
            body = body.child(editor.build(k, layer));
        }
        let add = self.command(
            k,
            "value-presentation-rule-add",
            t("settings.valuePresentation.rules.add"),
            !state.rules_add_gate(),
            |s| s.set_editing_rule(Some(EditingRule::New)),
        );
        let limits = t("settings.valuePresentation.rules.limits")
            .replace("{maxRules}", &MAX_VALUE_PRESENTATION_RULES.to_string())
            .replace("{maxPattern}", &MAX_PATTERN_LENGTH.to_string());
        body = body
            .child(
                layout::full_row("value-presentation-rule-add-row")
                    .gap(8.0)
                    .child(add),
            )
            .child(k.muted_text(limits, TEXT_XS));
        card.child(
            layout::full_column("value-presentation-rules-open-body")
                .px(12.0)
                .py(8.0)
                .child(
                    layout::full_row("value-presentation-rules-open-divider")
                        .h(1.0)
                        .fill(k.c.border_base),
                )
                .child(body),
        )
    }
}
