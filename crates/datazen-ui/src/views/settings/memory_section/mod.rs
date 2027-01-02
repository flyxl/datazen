

use crate::ui::prelude::*;
use std::rc::Rc;

use datazen_ui_api::AiMemoryEntry;
use rune::TextEdit;
use rune_kit::State;

use super::memory_section_state::{
    MemoryExportFormat, MemorySectionState, MemorySelect, MEMORY_CLOUD_POLICIES,
    MEMORY_EXTRACTION_TOKEN_ESTIMATE, MEMORY_KINDS, MEMORY_STATUSES,
};
use crate::hooks::use_i18n::UseI18n;
use crate::icons::{ICON_CHECK, ICON_DOWNLOAD, ICON_PENCIL, ICON_REFRESH, ICON_TRASH, ICON_X};
use crate::ui::badge::{Badge, BadgeTone};
use crate::ui::select::Select;
use crate::ui::toggle::Checkbox;
use crate::views::settings::settings_ui::{section_title, toggle_row, ToggleRow as ToggleRowSpec};

const TEXT_XS: TextStyle = crate::ui::typography::SMALL;
const TEXT_11: TextStyle = TextStyle::new(11.0, 400.0).lh(16.0);
const TEXT_9: TextStyle = TextStyle::new(9.0, 400.0);
const TEXT_10: TextStyle = TextStyle::new(10.0, 400.0);

pub struct MemorySection<'a, S: 'static> {
    state: &'a MemorySectionState,
    dark: bool,
    connections: &'a [(String, String)],
    search_edit: Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit>,
    edit_subject_edit: Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit>,
    edit_content_edit: Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit>,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for MemorySection<'_, S> {
        on_toggle_enabled(&mut S, bool);
        on_confirm_enable(&mut S);
        on_cancel_enable(&mut S);
        on_set_auto_learn(&mut S, bool);
        on_set_cloud_policy(&mut S, &'static str);
        on_search_commit(&mut S);
        on_set_connection_filter(&mut S, String);
        on_set_kind_filter(&mut S, String);
        on_set_status_filter(&mut S, String);
        on_refresh(&mut S);
        on_toggle_selected(&mut S, String);
        on_toggle_all(&mut S);
        on_update_row(&mut S, String);
        on_confirm_all(&mut S);
        on_delete_one(&mut S, String);
        on_delete_selected(&mut S);
        on_merge_selected(&mut S);
        on_confirm_entry(&mut S, String);
        on_reject_entry(&mut S, String);
        on_mark_reviewed(&mut S, String);
        on_begin_edit(&mut S, String);
        on_cancel_edit(&mut S);
        on_export(&mut S, &mut Tx, MemoryExportFormat);
        on_select_toggle(&mut S, MemorySelect);
        on_select_close(&mut S);
    }
}

impl<'a, S: 'static> MemorySection<'a, S> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        state: &'a MemorySectionState,
        dark: bool,
        connections: &'a [(String, String)],
        search_edit: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
        edit_subject_edit: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
        edit_content_edit: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
    ) -> Self {
        Self {
            state,
            dark,
            connections,
            search_edit: Rc::new(search_edit),
            edit_subject_edit: Rc::new(edit_subject_edit),
            edit_content_edit: Rc::new(edit_content_edit),
            callbacks: Default::default(),
        }
    }

    pub fn build(self, layer: &mut Vec<El>) -> El {
        let dark = self.dark;
        let k = kit(dark);

        let mut body = layout::stack("ai-memory-settings", 20.0);

        let mut head = col().key("ai-memory-heading").gap(4.0);
        head = head.child(section_title(
            &k,
            layer,
            "ai-memory-title".to_owned(),
            t("settings.ai.memory.title"),
            Some(t("settings.ai.memory.description")),
        ));
        head = head.child(k.muted_text(t("settings.ai.memory.privacySummary"), TEXT_XS));
        body = body.child(head);

        body = body.child(self.settings_card(&k, layer));

        body = body.child(self.org_block(&k));

        body = body.child(self.list_block(&k, layer, dark));

        body = body.child(
            col()
                .key("ai-memory-privacy")
                .padding(12.0)
                .gap(4.0)
                .radius(k.radius.md)
                .border(1.0, k.c.border_muted)
                .fill(k.c.layer_01.alpha(0.4))
                .child(
                    k.muted_text(
                        t("settings.ai.memory.privacyTitle"),
                        TextStyle::new(11.0, 500.0).lh(16.0),
                    )
                    .key("ai-memory-privacy-title"),
                )
                .child(
                    k.muted_text(t("settings.ai.memory.privacyBody"), TEXT_11)
                        .key("ai-memory-privacy-body")
                        .wrap(),
                ),
        );

        body
    }

    fn settings_card(&self, k: &Kit, layer: &mut Vec<El>) -> El {
        let state = self.state;

        let mut card = layout::full_column("ai-memory-settings-card")
            .padding(12.0)
            .gap(12.0)
            .radius(k.radius.xl)
            .border(1.0, k.c.border_base.alpha(0.8))
            .fill(k.c.surface_base);

        for (spec, callback) in [
            (
                ToggleRowSpec::new(
                    "ai-memory-enabled",
                    t("settings.ai.memory.enable"),
                    state.memory.enabled,
                )
                .hint(t("settings.ai.memory.enableHint")),
                &self.callbacks.on_toggle_enabled,
            ),
            (
                ToggleRowSpec::new(
                    "ai-memory-auto-learn",
                    t("settings.ai.memory.autoLearn"),
                    state.memory.auto_learn,
                )
                .hint(t("settings.ai.memory.autoLearnHint")),
                &self.callbacks.on_set_auto_learn,
            ),
        ] {
            let change = callback.clone().unwrap_or_else(|| Rc::new(|_, _| {}));
            card.push_child(toggle_row(k, layer, spec, change));
        }

        if state.memory.auto_learn {
            let i18n = UseI18n::new();
            card = card.child(
                k.muted_text(
                    i18n.t_with_params(
                        "settings.ai.memory.autoLearnCost",
                        &[("tokens", &MEMORY_EXTRACTION_TOKEN_ESTIMATE.to_string())],
                    ),
                    TEXT_11,
                )
                .key("ai-memory-auto-learn-cost"),
            );
        }

        let options = MEMORY_CLOUD_POLICIES.map(|p| (p.as_str(), t(cloud_policy_key(p))));
        let mut select = Select::from_pairs("ai-memory-cloud-policy", options)
            .current(Some(t(cloud_policy_key(state.memory.cloud_policy))))
            .label(t("settings.ai.memory.cloudPolicy"))
            .height(36.0)
            .shrink()
            .open(state.open_select == Some(MemorySelect::CloudPolicy))
            .disabled(!state.memory.enabled);
        select = wire_select_toggle(
            select,
            MemorySelect::CloudPolicy,
            &self.callbacks.on_select_toggle,
            &self.callbacks.on_select_close,
        );
        if let Some(f) = &self.callbacks.on_set_cloud_policy {
            let f = Rc::clone(f);
            select = select.on_choose(move |s: &mut S, value: &str, _tx: &mut rune::Tx| {
                if let Some(policy) = MEMORY_CLOUD_POLICIES.iter().find(|p| p.as_str() == value) {
                    f(s, policy.as_str());
                }
            });
        }
        let policy_row = layout::aligned_row("ai-memory-policy-row", 16.0)
            .child(
                layout::split_column("ai-memory-policy-meta")
                    .shrink()
                    .gap(2.0)
                    .child(k.muted_text(
                        t("settings.ai.memory.cloudPolicy"),
                        crate::ui::typography::BODY,
                    ))
                    .child(
                        k.muted_text(t("settings.ai.memory.cloudPolicyHint"), TEXT_11)
                            .wrap(),
                    ),
            )
            .child(
                col()
                    .key("ai-memory-policy-control")
                    .min_w(144.0)
                    .grow(4.0)
                    .shrink()
                    .child(select.build(k, layer)),
            );
        card = card.child(policy_row);

        if state.pending_enable {
            let mut first_use = col()
                .key("ai-memory-first-use")
                .padding(12.0)
                .gap(8.0)
                .radius(k.radius.md)
                .border(1.0, k.c.border_focus.alpha(0.3))
                .fill(k.alpha(k.c.border_focus, 0.05));
            first_use = first_use.child(k.base_text(
                t("settings.ai.memory.firstUseTitle"),
                TextStyle {
                    weight: 500.0,
                    ..TEXT_XS
                },
            ));
            first_use =
                first_use.child(k.muted_text(t("settings.ai.memory.firstUseBody"), TEXT_XS));
            let confirm = Button::new(t("settings.ai.memory.firstUseConfirm"))
                .variant(ButtonVariant::Submit)
                .control_size(ControlSize::Large)
                .on_optional_press(&self.callbacks.on_confirm_enable);
            let cancel = button::large(t("common.cancel"), ButtonVariant::Ghost)
                .on_optional_press(&self.callbacks.on_cancel_enable);
            first_use = first_use.child(
                row()
                    .key("ai-memory-first-use-buttons")
                    .gap(8.0)
                    .child(confirm.build_keyed(k, "ai-memory-first-use-confirm"))
                    .child(cancel.build_keyed(k, "ai-memory-first-use-cancel")),
            );
            card = card.child(first_use);
        }

        card.push_if(!state.memory.enabled, || {
            k.muted_text(t("settings.ai.memory.disabledNote"), TEXT_11)
                .key("ai-memory-disabled-note")
        });

        card
    }
}

mod list;

fn org_row(k: &Kit, entry: &AiMemoryEntry) -> El {
    let dark = k.dark;
    layout::full_column(format!("ai-org-memory-row-{}", entry.id))
        .padding(8.0)
        .gap(4.0)
        .radius(k.radius.md)
        .border(1.0, k.c.border_muted.alpha(0.7))
        .fill(k.c.surface_base)
        .child(
            layout::control_group(format!("ai-org-memory-meta-{}", entry.id), 6.0)
                .flex_wrap()
                .child(k.base_text(
                    entry.subject.clone(),
                    TextStyle {
                        weight: 500.0,
                        ..TEXT_XS
                    },
                ))
                .child(
                    Badge::new(
                        format!("ai-org-badge-{}", entry.id),
                        t("settings.ai.memory.orgBadge").to_owned(),
                    )
                    .build(dark),
                )
                .child(
                    Badge::new(
                        format!("ai-org-kind-{}", entry.id),
                        entry.kind.as_str().to_owned(),
                    )
                    .build(dark),
                ),
        )
        .child(k.muted_text(entry.content.clone(), TEXT_11))
}

fn cloud_policy_key(policy: datazen_ui_api::AiMemoryCloudPolicy) -> &'static str {
    use datazen_ui_api::AiMemoryCloudPolicy as P;
    match policy {
        P::NormalOnly => "settings.ai.memory.cloudNormalOnly",
        P::AllowInternal => "settings.ai.memory.cloudAllowInternal",
        P::DisableCloud => "settings.ai.memory.cloudDisable",
    }
}

fn kind_key(kind: datazen_ui_api::AiMemoryKind) -> &'static str {
    use datazen_ui_api::AiMemoryKind as K;
    match kind {
        K::Preference => "settings.ai.memory.kind.preference",
        K::Glossary => "settings.ai.memory.kind.glossary",
        K::Relationship => "settings.ai.memory.kind.relationship",
        K::Pattern => "settings.ai.memory.kind.pattern",
        K::Correction => "settings.ai.memory.kind.correction",
        K::Environment => "settings.ai.memory.kind.environment",
        K::Negative => "settings.ai.memory.kind.negative",
        K::SchemaNote => "settings.ai.memory.kind.schema_note",
    }
}

fn status_key(status: datazen_ui_api::AiMemoryStatus) -> &'static str {
    use datazen_ui_api::AiMemoryStatus as T;
    match status {
        T::Candidate => "settings.ai.memory.status.candidate",
        T::Active => "settings.ai.memory.status.active",
        T::Rejected => "settings.ai.memory.status.rejected",
        T::Archived => "settings.ai.memory.status.archived",
        T::Stale => "settings.ai.memory.status.stale",
    }
}

fn delete_selected_label(state: &MemorySectionState) -> String {
    let i18n = UseI18n::new();
    i18n.t_with_params(
        "settings.ai.memory.deleteSelected",
        &[("count", &state.selected.len().to_string())],
    )
}

fn dark_of(k: &Kit) -> bool {
    k.dark
}

fn wire_select_toggle<S: 'static>(
    select: Select,
    which: MemorySelect,
    toggle_slot: &Option<Rc<dyn Fn(&mut S, MemorySelect)>>,
    close_slot: &Option<Rc<dyn Fn(&mut S)>>,
) -> Select {
    let toggle = toggle_slot.clone();
    let mut select = select.on_toggle(move |s: &mut S| {
        if let Some(f) = &toggle {
            f(s, which);
        }
    });
    let close = close_slot.clone();
    select = select.on_close(move |s: &mut S| {
        if let Some(f) = &close {
            f(s);
        }
    });
    select
}
