//! Port of `packages/frontend/src/windows/settings/MemorySection.tsx`
//! (T360, split) — Settings → AI → 记忆.
//!
//! The AI memory administration surface: the settings card (the opt-in
//! enable with its first-use privacy acknowledgement card, auto-learn
//! with its token-cost line, the cloud policy select), the read-only
//! organization list, and the personal entries list — the search box,
//! the connection/kind/status filters, the candidates bar (confirm-all,
//! show-candidates when the page has none but the stats do,
//! merge-selected), the rows with their stale/conflict badges and
//! candidate confirm/reject, the inline edit form, the select-all bar
//! with delete-selected, the export pair, and the privacy footer.
//!
//! ## What maps where
//!
//! - `useAiStore.saveSettingsConfig` is the host seam: the persist is
//!   optimistic with the revert-on-failure through
//!   [`MemorySectionState::note_persist_result`].
//! - The debounced load effect (`setTimeout(200)` + `refreshToken`)
//!   is [`MemorySectionState::load_deadline`] + `load_plan` (the host
//!   wakes on the deadline, runs the plan, answers through
//!   `begin_load`/`apply_loaded`/`deliver_stats`/`deliver_org`); the
//!   search face's client-side connection/kind filters (T12's IPC
//!   predates them) ride [`MemorySectionState::apply_loaded`].
//! - `deletedIds` (the ref) is the state's `deleted_ids` tombstone set
//!   — a deleted row never flashes back on a racing refresh.
//! - `toggleEnabled`'s first-use gate, `confirmEnable`, and
//!   `setCloudPolicy` are the state's plan methods; the export notice
//!   arms at [`MemorySectionState::begin_export`] (the file download
//!   itself is the host's — React's `downloadText` is browser DOM).
//! - `SectionTitle` / `ToggleRow` are the `settingsUi.tsx` port; the
//!   selects are the kit [`Select`]; the checkboxes are the kit
//!   [`Checkbox`]; the icon buttons ride the icons registry. React
//!   `Button` variants map per T022 (`secondary` → `Outline`,
//!   `primary` → `Submit`, `ghost` → `Ghost`).
//! - `normalizeMemorySettings` (lib/aiMemorySettings): the typed
//!   struct makes it the identity; the host normalizes JSON-level
//!   partials before delivery (the state module's header note).
//!
//! ## Keys
//!
//! React `data-testid` values stay verbatim: `ai-memory-settings`,
//! `ai-memory-enabled`, `ai-memory-auto-learn`,
//! `ai-memory-auto-learn-cost`, `ai-memory-cloud-policy`,
//! `ai-memory-first-use` (confirm `-confirm`, cancel `-cancel`),
//! `ai-memory-disabled-note`, `ai-org-memory-section`,
//! `ai-org-memory-note`, `ai-org-memory-empty`, `ai-org-memory-list`,
//! `ai-org-memory-row-{id}`, `ai-memory-export-json`,
//! `ai-memory-export-markdown`, `ai-memory-export-notice`,
//! `ai-memory-search`, `ai-memory-filter-connection`,
//! `ai-memory-filter-kind`, `ai-memory-filter-status`,
//! `ai-memory-refresh`, `ai-memory-candidates-title`,
//! `ai-memory-candidate-count`, `ai-memory-confirm-all`,
//! `ai-memory-show-candidates`, `ai-memory-merge-selected`,
//! `ai-memory-notice`, `ai-memory-empty`, `ai-memory-list`,
//! `ai-memory-select-all`, `ai-memory-delete-selected`,
//! `ai-memory-row-{id}`, `ai-memory-select-{id}`,
//! `ai-memory-edit-form-{id}`, `ai-memory-edit-subject`,
//! `ai-memory-edit-content`, `ai-memory-edit-save`,
//! `ai-memory-edit-cancel`, `ai-memory-stale-{id}`,
//! `ai-memory-conflict-{id}`, `ai-memory-review-stale-{id}`,
//! `ai-memory-confirm-{id}`, `ai-memory-reject-{id}`,
//! `ai-memory-edit-{id}`, `ai-memory-delete-{id}`.
//!
//! Known deltas: the edit form's content `<textarea>` renders as the
//! kit's single-line [`TextField`] (the value keeps the multi-line
//! form); the search box and the edit fields are `TextField`s over
//! the state's `TextEdit`s (the host wires the lenses); the `Select`
//! listboxes' open state is the host's (the `open_select` slot).

// Mounted by the Native Settings → AI view; the same migrated surface is
// exercised by the focused component audit in `tests/memory_section_audit.rs`.

use crate::ui::button::{self, KeyedButton};
use crate::ui::layout;
use crate::ui::typography::KitText;
use std::rc::Rc;

use datazen_ui_api::AiMemoryEntry;
use rune::{col, row, El, TextEdit, TextStyle, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, State};

use super::memory_section_state::{
    MemoryExportFormat, MemorySectionState, MemorySelect, MEMORY_CLOUD_POLICIES,
    MEMORY_EXTRACTION_TOKEN_ESTIMATE, MEMORY_KINDS, MEMORY_STATUSES,
};
use crate::hooks::use_i18n::UseI18n;
use crate::i18n::t;
use crate::icons::{ICON_CHECK, ICON_DOWNLOAD, ICON_PENCIL, ICON_REFRESH, ICON_TRASH, ICON_X};
use crate::ui::badge::{Badge, BadgeTone};
use crate::ui::field::TextField;
use crate::ui::kit::kit;
use crate::ui::select::Select;
use crate::ui::toggle::Checkbox;
use crate::views::settings::settings_ui::{section_title, toggle_row, ToggleRow as ToggleRowSpec};

/// React `text-xs` / `text-[11px]` / `text-[9px]` / `text-[10px]`.
const TEXT_XS: TextStyle = TextStyle::new(12.0, 400.0)
    .family(rune::tok::Family::Named(
        "SF Pro Display, SF Pro Text, Segoe UI, PingFang SC, Hiragino Sans GB, Microsoft YaHei, Arial, Liberation Sans, sans-serif",
    ))
    .lh(16.0);
const TEXT_11: TextStyle = TextStyle::new(11.0, 400.0)
    .family(rune::tok::Family::Named(
        "SF Pro Display, SF Pro Text, Segoe UI, PingFang SC, Hiragino Sans GB, Microsoft YaHei, Arial, Liberation Sans, sans-serif",
    ))
    .lh(16.0);
const TEXT_9: TextStyle = TextStyle::new(9.0, 400.0);
const TEXT_10: TextStyle = TextStyle::new(10.0, 400.0);

/// `MemorySection({ config })`: the section over the state, the host's
/// connection list, and the action slots.
pub struct MemorySection<'a, S: 'static> {
    state: &'a MemorySectionState,
    dark: bool,
    /// The connection store's list (`id`, `name`) — the filter's known
    /// connections.
    connections: &'a [(String, String)],
    // the text inputs' lenses
    search_edit: Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit>,
    edit_subject_edit: Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit>,
    edit_content_edit: Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit>,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for MemorySection<'_, S> {
        /// `toggleEnabled(next)` — the host runs the first-use gate then
        /// persists when it answers true.
        on_toggle_enabled(&mut S, bool);
        /// `confirmEnable`.
        on_confirm_enable(&mut S);
        /// The first-use card's cancel.
        on_cancel_enable(&mut S);
        /// The auto-learn toggle's write.
        on_set_auto_learn(&mut S, bool);
        /// `setCloudPolicy`.
        on_set_cloud_policy(&mut S, &'static str);
        /// The search box's debounced commit (the host notes the filter
        /// change).
        on_search_commit(&mut S);
        on_set_connection_filter(&mut S, String);
        on_set_kind_filter(&mut S, String);
        on_set_status_filter(&mut S, String);
        /// `refresh`.
        on_refresh(&mut S);
        on_toggle_selected(&mut S, String);
        /// `toggleAll`.
        on_toggle_all(&mut S);
        /// The edit form's save (`updateRow`).
        on_update_row(&mut S, String);
        /// `confirmAll`.
        on_confirm_all(&mut S);
        on_delete_one(&mut S, String);
        /// `deleteSelected`.
        on_delete_selected(&mut S);
        /// `mergeSelected`.
        on_merge_selected(&mut S);
        /// One candidate's check button.
        on_confirm_entry(&mut S, String);
        /// One candidate's X button.
        on_reject_entry(&mut S, String);
        /// A stale row's mark-reviewed.
        on_mark_reviewed(&mut S, String);
        /// The pencil press.
        on_begin_edit(&mut S, String);
        /// The edit form's cancel.
        on_cancel_edit(&mut S);
        /// The export pair.
        on_export(&mut S, &mut Tx, MemoryExportFormat);
        /// A select's trigger press (the one-open-listbox rule).
        on_select_toggle(&mut S, MemorySelect);
        /// Close the open listbox.
        on_select_close(&mut S);
    }
}

impl<'a, S: 'static> MemorySection<'a, S> {
    /// The section over the state and the three text lenses.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        state: &'a MemorySectionState,
        dark: bool,
        _now: f64,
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

    /// The section body.
    pub fn build(self, layer: &mut Vec<El>) -> El {
        let dark = self.dark;
        let k = kit(dark);

        let mut body = layout::stack("ai-memory-settings", 20.0);

        // The heading + the privacy summary.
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

        // The settings card.
        body = body.child(self.settings_card(&k, layer));

        // The org list.
        body = body.child(self.org_block(&k));

        // The entries list.
        body = body.child(self.list_block(&k, layer, dark));

        // The privacy footer.
        body = body.child(
            col()
                .key("ai-memory-privacy")
                .padding(12.0)
                .gap(4.0)
                .radius(k.radius.md)
                .border(1.0, k.c.border_muted)
                .fill(k.c.layer_01.alpha(0.4))
                .child(
                    k.muted_text(t("settings.ai.memory.privacyTitle"), TextStyle::new(11.0, 500.0)
                                .family(rune::tok::Family::Named(
                                    "SF Pro Display, SF Pro Text, Segoe UI, PingFang SC, Hiragino Sans GB, Microsoft YaHei, Arial, Liberation Sans, sans-serif",
                                ))
                                .lh(16.0))
                        .key("ai-memory-privacy-title"),
                )
                .child(
                    k.muted_text(t("settings.ai.memory.privacyBody"), TEXT_11).key("ai-memory-privacy-body")
                        .wrap(),
                ),
        );

        body
    }

    /// The settings card: the two toggles, the cost line, the policy
    /// select, the first-use card, the disabled note.
    fn settings_card(&self, k: &Kit, layer: &mut Vec<El>) -> El {
        let state = self.state;

        let mut card = layout::full_column("ai-memory-settings-card")
            .padding(12.0)
            .gap(12.0)
            .radius(k.radius.xl)
            .border(1.0, k.c.border_base.alpha(0.8))
            .fill(k.c.surface_base);

        let no_write: Rc<dyn Fn(&mut S, bool)> = Rc::new(|_s: &mut S, _v: bool| {});
        // The enable toggle (the first-use gate rides the host slot).
        card = card.child(toggle_row::<S>(
            k,
            layer,
            ToggleRowSpec {
                key: "ai-memory-enabled".to_owned(),
                label: t("settings.ai.memory.enable"),
                hint: Some(t("settings.ai.memory.enableHint")),
                checked: state.memory.enabled,
                disabled: false,
            },
            self.callbacks
                .on_toggle_enabled
                .clone()
                .unwrap_or_else(|| Rc::clone(&no_write)),
        ));

        // Auto-learn.
        card = card.child(toggle_row::<S>(
            k,
            layer,
            ToggleRowSpec {
                key: "ai-memory-auto-learn".to_owned(),
                label: t("settings.ai.memory.autoLearn"),
                hint: Some(t("settings.ai.memory.autoLearnHint")),
                checked: state.memory.auto_learn,
                disabled: false,
            },
            self.callbacks
                .on_set_auto_learn
                .clone()
                .unwrap_or_else(|| no_write),
        ));

        // The cost line, only while auto-learn is on.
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

        // The cloud policy row.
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
                // The slot hands the host the POLICY VALUE (the wire
                // spelling), matching the closed list first.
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
                    .child(
                        k.muted_text(t("settings.ai.memory.cloudPolicy"), TextStyle::new(14.0, 400.0)
                                    .family(rune::tok::Family::Named(
                                        "SF Pro Display, SF Pro Text, Segoe UI, PingFang SC, Hiragino Sans GB, Microsoft YaHei, Arial, Liberation Sans, sans-serif",
                                    ))
                                    .lh(20.0)),
                    )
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

        // The first-use card.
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
            let mut confirm = Button::new(t("settings.ai.memory.firstUseConfirm"))
                .variant(ButtonVariant::Submit) // React primary
                .control_size(ControlSize::Large);
            if let Some(f) = &self.callbacks.on_confirm_enable {
                let f = Rc::clone(f);
                confirm = confirm.on_press(move |s: &mut S| f(s));
            }
            let mut cancel = button::large(t("common.cancel"), ButtonVariant::Ghost);
            if let Some(f) = &self.callbacks.on_cancel_enable {
                let f = Rc::clone(f);
                cancel = cancel.on_press(move |s: &mut S| f(s));
            }
            first_use = first_use.child(
                row()
                    .key("ai-memory-first-use-buttons")
                    .gap(8.0)
                    .child(confirm.build_keyed(k, "ai-memory-first-use-confirm"))
                    .child(cancel.build_keyed(k, "ai-memory-first-use-cancel")),
            );
            card = card.child(first_use);
        }

        if !state.memory.enabled {
            card = card.child(
                k.muted_text(t("settings.ai.memory.disabledNote"), TEXT_11)
                    .key("ai-memory-disabled-note"),
            );
        }

        card
    }
}

mod list;

/// One org row (the read-only shape).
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

/// One `bg-surface-alt` mini badge — the Badge atom, Neutral tone.
/// `cloud_policy_key`: the label key of one policy.
fn cloud_policy_key(policy: datazen_ui_api::AiMemoryCloudPolicy) -> &'static str {
    use datazen_ui_api::AiMemoryCloudPolicy as P;
    match policy {
        P::NormalOnly => "settings.ai.memory.cloudNormalOnly",
        P::AllowInternal => "settings.ai.memory.cloudAllowInternal",
        P::DisableCloud => "settings.ai.memory.cloudDisable",
    }
}

/// `kind_key`.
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

/// `status_key`.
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

/// The delete-selected label (`{ count }` param).
fn delete_selected_label(state: &MemorySectionState) -> String {
    let i18n = UseI18n::new();
    i18n.t_with_params(
        "settings.ai.memory.deleteSelected",
        &[("count", &state.selected.len().to_string())],
    )
}

/// The kit's dark flag (the badge atom takes it, not the kit).
fn dark_of(k: &Kit) -> bool {
    k.dark
}

/// Always installs a select's toggle/close pair (the kit's guard
/// panics on an enabled select with no on_toggle at all): the host's
/// slots run when wired, a no-op rides when not.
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
