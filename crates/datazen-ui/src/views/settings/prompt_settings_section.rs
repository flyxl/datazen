//! Port of `packages/frontend/src/windows/settings/PromptSettingsSection.tsx`
//! (T369) — Settings → AI → 提示词.
//!
//! The AI prompt template editor: the driver filter (all drivers plus
//! the DB_REGISTRY members — a host seam, the `driver_settings_section`
//! ruling: the generated artifact stays host-supplied), the scenario
//! cards (the label + the variables hint + the source badge default/
//! driver/user, the 260-char preview, the edit form with its mono
//! template field), the override save, and the user-source reset with
//! its confirm dialog.
//!
//! ## What maps where
//!
//! - `aiCommands.promptList / promptSetOverride / promptRemoveOverride`
//!   are host action slots; the requests are the `commands::ai::wire`
//!   shapers ([`prompt_list_request`] and friends, T278's port).
//! - `useConfirmDialog` is the [`ConfirmDialogState`] /
//!   [`ConfirmDialogHost`] pair (the hook's own port): the reset's
//!   warning confirm gates the removal.
//! - The mount/`[driverType]` effect is
//!   [`PromptSettingsSectionState::load_due`]: the host re-calls
//!   [`Self::begin_load`] when the driver filter changes and delivers
//!   through [`Self::deliver_prompts`] (which closes any open edit —
//!   React's `setEditingIdx(null)` in `loadPrompts`).
//! - `handleEdit` / `handleSave` / `handleReset` are the state's
//!   `begin_edit` / `begin_save` (the entry build + the 2s feedback
//!   window) / `begin_reset` (the confirm gate) plans.
//! - `SCENARIO_VARIABLES` is the table, verbatim (the variables hint's
//!   `{{var}}` list).
//! - The 2s feedback (`setTimeout(() => setFeedback(''), 2000)`) is
//!   the `feedback_until` deadline.
//! - `SectionTitle` / `SettingRow` are the `settingsUi.tsx` port; the
//!   driver filter is the kit [`Select`] (the open state in
//!   [`PromptSettingsSectionState::open_driver_select`], the kit's
//!   one-open rule); React `Button` variants map per T022
//!   (`secondary` → `Outline`, `primary` → `Submit`).
//!
//! ## Keys
//!
//! Derived from the section base: the root `prompt-settings-section`,
//! the driver row `prompt-settings-driver` (the select's trigger
//! `-trigger` per the kit), the feedback line `prompt-settings-feedback`,
//! one card `prompt-card-{scenario}` (label `prompt-card-{scenario}-label`,
//! badge `prompt-card-{scenario}-source`, edit `prompt-card-{scenario}-edit`,
//! reset `prompt-card-{scenario}-reset`, preview `prompt-card-{scenario}-preview`,
//! the form `prompt-card-{scenario}-form` with the field
//! `prompt-edit-system`, save `prompt-edit-save`, cancel
//! `prompt-edit-cancel`), and the confirm dialog the
//! [`ConfirmDialogHost`]'s own keys.
//!
//! The multi-line editor and its vertical size belong to the current draft;
//! resizing does not modify the text or its persisted override.

#![allow(dead_code)]

use std::rc::Rc;

use rune::{
    col, el, icon, row, text, text_input, Cursor, El, Icon, Phase, ScrollSpec, TextEdit, TextStyle,
    Tx,
};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, State};

use crate::commands::ai::wire::{
    prompt_list_request, prompt_remove_override_request, prompt_set_override_request, PromptInfo,
    PromptOverrideEntry, PromptScenario, PromptSource,
};
use crate::hooks::confirm_dialog::{ConfirmDialogHost, ConfirmDialogState, ConfirmOptionsVm};
use crate::i18n::t;
use crate::ui::confirm_dialog::ConfirmKind;
use crate::ui::dialog::focused_enter;
use crate::ui::kit::kit;
use crate::ui::select::Select;
use crate::views::settings::setting_hint::SettingHint;
use crate::views::settings::settings_ui::{section_title, setting_row};

/// `SCENARIO_VARIABLES`, verbatim (the `{{var}}` names each scenario's
/// template may reference; the hint lists them).
pub fn scenario_variables(scenario: PromptScenario) -> &'static [&'static str] {
    use PromptScenario as P;
    match scenario {
        P::Nl2sql => &["db_type", "version", "schema", "recent"],
        P::Diagnose => &["db_type", "schema"],
        P::NlFilter => &["db_type", "columns"],
        P::SchemaDocSelectTables => &["db_type", "table_names"],
        P::SchemaDoc => &["db_type", "schema"],
        P::ConnectionDiagnose => &[],
        P::QuerySummary => &[],
        P::ExplainAnalysis => &["db_type"],
        P::Chat => &[],
        P::WorkflowGenerate => &["db_type", "schema", "connections"],
    }
}

/// The preview's cut (`p.system.slice(0, 260)` plus the ellipsis).
pub const PROMPT_PREVIEW_CUT: usize = 260;
/// The feedback window (`setTimeout(…, 2000)`), in seconds.
pub const PROMPT_FEEDBACK_WINDOW: f64 = 2.0;
/// The all-drivers sentinel (the select's `*` value).
pub const PROMPT_ALL_DRIVERS: &str = "*";

// The original textarea is rows={8}, text-xs (16px leading), py-2 and
// one CSS border at either end; the resize lower bound is min-h-[120px].
const PROMPT_EDIT_DEFAULT_HEIGHT: f32 = 8.0 * 16.0 + 2.0 * 8.0 + 2.0;
const PROMPT_EDIT_MIN_HEIGHT: f32 = 120.0;
static PROMPT_RESIZE_GRIP: Icon = Icon {
    name: "prompt-template-resize-grip",
    view: 12.0,
    body: r#"<path d="M2 10L10 2M6 10L10 6" fill="none" stroke="currentColor" stroke-width="1"/>"#,
};

/// The section's state.
#[derive(Clone, Debug, Default)]
pub struct PromptSettingsSectionState {
    /// `driverType` (the `*` sentinel reads as "all").
    pub driver_type: String,
    /// `prompts` (the loaded list).
    pub prompts: Vec<PromptInfo>,
    /// Native host identifies exact resettable scopes. The standalone
    /// legacy-shaped component accepts its original source-only default.
    pub(super) resettable: Option<Vec<PromptScenario>>,
    /// `editingIdx`.
    pub editing_idx: Option<usize>,
    /// `editSystem`.
    pub edit_system: TextEdit,
    edit_height: Option<f32>,
    /// `feedback` — the window's deadline (the saved / resetDone line).
    pub feedback_until: Option<f64>,
    /// The feedback line's KEY (the render translates; a locale switch
    /// mid-window cannot show the wrong language).
    pub feedback_key: Option<&'static str>,
    /// The driver select's open flag (the kit's one-open rule).
    pub open_driver_select: bool,
    /// The reset confirm's dialog state.
    pub confirm: ConfirmDialogState,
    /// The reset awaiting the confirm's answer (the request
    /// `begin_reset` armed).
    pub pending_reset: Option<crate::commands::ai::AiRequest>,
}

impl PromptSettingsSectionState {
    /// React's start: the all-drivers sentinel.
    pub fn new() -> Self {
        Self {
            driver_type: PROMPT_ALL_DRIVERS.to_owned(),
            ..Default::default()
        }
    }

    /// `loadPrompts`'s request: `promptList(dt)` with the `*` sentinel
    /// as `None`.
    pub fn list_request(&self) -> crate::commands::ai::AiRequest {
        let dt = if self.driver_type == PROMPT_ALL_DRIVERS {
            None
        } else {
            Some(self.driver_type.as_str())
        };
        prompt_list_request(dt)
    }

    /// The load's answer: the list replaces and any open edit closes
    /// (`setEditingIdx(null)`).
    pub fn deliver_prompts(&mut self, prompts: Vec<PromptInfo>) {
        self.prompts = prompts;
        self.cancel_edit();
    }

    /// The driver filter changed (`setDriverType`): the reload's
    /// trigger is the host's (React's `useEffect [loadPrompts]`).
    pub fn set_driver_type(&mut self, value: &str) {
        self.driver_type = value.to_owned();
    }

    /// `handleEdit(idx)`: open the form seeded with the row's system.
    pub fn begin_edit(&mut self, idx: usize) {
        if let Some(prompt) = self.prompts.get(idx) {
            self.editing_idx = Some(idx);
            self.edit_height = None;
            self.edit_system = TextEdit::new(prompt.system.clone());
        }
    }

    /// The edit's cancel.
    pub fn cancel_edit(&mut self) {
        self.editing_idx = None;
        self.edit_height = None;
    }

    /// The text area resize is transient and scoped to the open card.
    pub fn resize_draft(&mut self, idx: usize, height: f32) {
        if self.editing_idx == Some(idx) && !self.confirm.is_open() && height.is_finite() {
            self.edit_height = Some(height.max(PROMPT_EDIT_MIN_HEIGHT));
        }
    }

    /// `handleSave`'s entry build (`{ driverType, scenario, system }`)
    /// — the CURRENT driver filter rides (the `*` sentinel verbatim,
    /// React sends it as-is) — plus the 2s feedback window.
    pub fn begin_save(
        &mut self,
        now: f64,
    ) -> Option<(PromptOverrideEntry, crate::commands::ai::AiRequest)> {
        let idx = self.editing_idx?;
        let prompt = self.prompts.get(idx)?;
        let entry = PromptOverrideEntry {
            driver_type: self.driver_type.clone(),
            scenario: prompt.scenario,
            system: self.edit_system.text.clone(),
        };
        let request = prompt_set_override_request(&entry);
        self.feedback_key = Some("settings.prompts.saved");
        self.feedback_until = Some(now + PROMPT_FEEDBACK_WINDOW);
        self.cancel_edit();
        Some((entry, request))
    }

    pub(super) fn can_reset(&self, scenario: PromptScenario) -> bool {
        self.resettable.as_ref().map_or_else(
            || {
                self.prompts
                    .iter()
                    .any(|p| p.scenario == scenario && p.source == PromptSource::User)
            },
            |scoped| scoped.contains(&scenario),
        )
    }

    /// `handleReset(p)`: the warning confirm's gate — `None` refuses
    /// (the dialog opened), `Some(request)` proceeds.
    pub fn begin_reset(&mut self, idx: usize) -> Option<crate::commands::ai::AiRequest> {
        let prompt = self.prompts.get(idx)?;
        // Only a user source may reset (the button's own rule; the
        // guard here keeps the plan total).
        if !self.can_reset(prompt.scenario) {
            return None;
        }
        let request = prompt_remove_override_request(&self.driver_type, prompt.scenario);
        let _ = self.confirm.open(ConfirmOptionsVm {
            title: t("settings.prompts.reset").to_owned(),
            message: t("settings.prompts.resetConfirm").to_owned(),
            confirm_label: None,
            cancel_label: None,
            kind: ConfirmKind::Warning,
            badge: None,
            code_preview: None,
            description: None,
        });
        self.pending_reset = Some(request);
        None
    }

    /// The confirm answered: `true` proceeds with the removal (the
    /// resetDone feedback arms), `false` cancels. Either way the
    /// dialog closes (the `handleClose` both buttons run).
    pub fn resolve_reset(&mut self, ok: bool, now: f64) -> Option<crate::commands::ai::AiRequest> {
        let answered = self.confirm.answer_pending(ok);
        if answered != Some(ok) {
            // A stale answer (a superseded request): nothing.
            return None;
        }
        if !ok {
            self.pending_reset = None;
            return None;
        }
        let request = self.pending_reset.take()?;
        self.feedback_key = Some("settings.prompts.resetDone");
        self.feedback_until = Some(now + PROMPT_FEEDBACK_WINDOW);
        Some(request)
    }

    /// Whether the feedback line shows.
    pub fn feedback(&self, now: f64) -> Option<&'static str> {
        if self.feedback_until.is_some_and(|until| now < until) {
            self.feedback_key
        } else {
            None
        }
    }
}

/// `PromptSettingsSection()`: the section over the state, the host's
/// driver registry, and the action slots.
pub struct PromptSettingsSection<'a, S: 'static> {
    state: &'a PromptSettingsSectionState,
    dark: bool,
    now: f64,
    /// The DB_REGISTRY entries (the host seam: `(value, label)` pairs;
    /// the all-drivers option rides first).
    driver_options: &'a [(String, String)],
    // the edit field's lens
    edit_system_edit: Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit>,
    // host actions
    on_set_driver_type: Option<Rc<dyn Fn(&mut S, String)>>,
    on_toggle_driver_select: Option<Rc<dyn Fn(&mut S)>>,
    on_close_driver_select: Option<Rc<dyn Fn(&mut S)>>,
    on_begin_edit: Option<Rc<dyn Fn(&mut S, usize)>>,
    on_save: Option<Rc<dyn Fn(&mut S)>>,
    on_cancel: Option<Rc<dyn Fn(&mut S)>>,
    on_resize_draft: Option<Rc<dyn Fn(&mut S, usize, f32)>>,
    busy: bool,
    inline_reset_confirmation: bool,
    on_begin_reset: Option<Rc<dyn Fn(&mut S, usize)>>,
    on_reset_resolved: Option<Rc<dyn Fn(&mut S, bool)>>,
}

impl<'a, S: 'static> PromptSettingsSection<'a, S> {
    /// The section over the state, the clock, the driver options and
    /// the edit lens.
    pub fn new(
        state: &'a PromptSettingsSectionState,
        dark: bool,
        now: f64,
        driver_options: &'a [(String, String)],
        edit_system_edit: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
    ) -> Self {
        Self {
            state,
            dark,
            now,
            driver_options,
            edit_system_edit: Rc::new(edit_system_edit),
            on_set_driver_type: None,
            on_toggle_driver_select: None,
            on_close_driver_select: None,
            on_begin_edit: None,
            on_save: None,
            on_cancel: None,
            on_resize_draft: None,
            busy: false,
            inline_reset_confirmation: true,
            on_begin_reset: None,
            on_reset_resolved: None,
        }
    }

    /// The driver filter's choose (`setDriverType`).
    pub fn on_set_driver_type(mut self, f: impl Fn(&mut S, String) + 'static) -> Self {
        self.on_set_driver_type = Some(Rc::new(f));
        self
    }
    /// The driver select's open toggle.
    pub fn on_toggle_driver_select(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_toggle_driver_select = Some(Rc::new(f));
        self
    }
    /// The driver select's close.
    pub fn on_close_driver_select(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_close_driver_select = Some(Rc::new(f));
        self
    }
    /// One card's edit button.
    pub fn on_begin_edit(mut self, f: impl Fn(&mut S, usize) + 'static) -> Self {
        self.on_begin_edit = Some(Rc::new(f));
        self
    }
    /// The edit form's save.
    pub fn on_save(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_save = Some(Rc::new(f));
        self
    }
    pub(super) fn on_cancel(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_cancel = Some(Rc::new(f));
        self
    }

    /// The current draft's local height, not a save or an adapter operation.
    pub fn on_resize_draft(mut self, f: impl Fn(&mut S, usize, f32) + 'static) -> Self {
        self.on_resize_draft = Some(Rc::new(f));
        self
    }

    pub(super) fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    /// The real Settings page uses the window-level modal route. Keep the
    /// standalone port's inline host for its other callers.
    pub(super) fn without_inline_reset_confirmation(mut self) -> Self {
        self.inline_reset_confirmation = false;
        self
    }

    /// One card's reset button (opens the confirm).
    pub fn on_begin_reset(mut self, f: impl Fn(&mut S, usize) + 'static) -> Self {
        self.on_begin_reset = Some(Rc::new(f));
        self
    }
    /// The confirm dialog's answer.
    pub fn on_reset_resolved(mut self, f: impl Fn(&mut S, bool) + 'static) -> Self {
        self.on_reset_resolved = Some(Rc::new(f));
        self
    }

    /// The section body (the confirm dialog lands in `layer`).
    pub fn build(self, layer: &mut Vec<El>) -> El {
        let dark = self.dark;
        let k = kit(dark);
        let state = self.state;

        let mut body = col().key("prompt-settings-section").w_full().gap(20.0);

        body = body.child(section_title(
            &k,
            layer,
            "prompt-settings-title".to_owned(),
            t("settings.prompts"),
            Some(&format!(
                "{}\n\n{}",
                t("settings.prompts.description"),
                t("settings.prompts.langNotice")
            )),
        ));

        // The driver filter.
        let mut labels = vec![t("settings.prompts.allDrivers").to_owned()];
        let mut values = vec![PROMPT_ALL_DRIVERS.to_owned()];
        for (value, label) in self.driver_options {
            labels.push(label.clone());
            values.push(value.clone());
        }
        let current = self
            .driver_options
            .iter()
            .find(|(value, _)| *value == state.driver_type)
            .map(|(_, label)| label.clone())
            .unwrap_or_else(|| t("settings.prompts.allDrivers").to_owned());
        let mut select = Select::new("prompt-settings-driver", &labels)
            .values(&values)
            .current(Some(&current))
            .label(t("settings.prompts.driver"))
            .disabled(self.busy)
            .open(state.open_driver_select);
        if let Some(f) = &self.on_toggle_driver_select {
            let f = Rc::clone(f);
            select = select.on_toggle(move |s: &mut S| f(s));
        }
        if let Some(f) = &self.on_close_driver_select {
            let f = Rc::clone(f);
            select = select.on_close(move |s: &mut S| f(s));
        }
        if let Some(f) = &self.on_set_driver_type {
            let f = Rc::clone(f);
            select = select.on_choose(move |s: &mut S, value: &str, _tx: &mut rune::Tx| {
                f(s, value.to_owned());
            });
        }
        let mut select_el = super::editor_syntax_live::stock_select_trigger(select, &k, layer);
        // The stock combobox handles Space and Up/Down; the reference
        // closed Select also opens with Return. Leave list activation to Rune.
        if !self.busy && !state.open_driver_select {
            if let Some(toggle) = self.on_toggle_driver_select.as_ref() {
                let toggle = Rc::clone(toggle);
                select_el = select_el.on_key(move |s: &mut S, event, tx| {
                    if event.key != rune::Key::Enter
                        || event.mods != rune::Mods::default()
                        || tx.focused() != Some("prompt-settings-driver-trigger")
                    {
                        return false;
                    }
                    if !tx.key_repeat() {
                        toggle(s);
                    }
                    true
                });
            }
        }
        body = body.child(setting_row(
            &k,
            layer,
            "prompt-settings-driver-row".to_owned(),
            t("settings.prompts.driver"),
            None,
            select_el,
        ));

        // The feedback line.
        if let Some(key) = state.feedback(self.now) {
            body = body.child(
                text(t(key))
                    .key("prompt-settings-feedback")
                    .font(TextStyle::new(12.0, 400.0))
                    .color(k.c.success.fg),
            );
        }

        // The scenario cards.
        let mut list = col().key("prompt-settings-list").w_full().gap(8.0);
        for (idx, prompt) in state.prompts.iter().enumerate() {
            list = list.child(self.card(&k, layer, dark, idx, prompt));
        }
        body = body.child(list);

        if self.inline_reset_confirmation {
            let mut dialog = ConfirmDialogHost::<S>::new(&state.confirm);
            if let Some(f) = &self.on_reset_resolved {
                let f = Rc::clone(f);
                dialog = dialog.on_resolved(move |s: &mut S, ok| f(s, ok));
            }
            dialog.build(dark, layer);
        }

        body
    }

    /// One scenario card.
    fn card(
        &self,
        k: &Kit,
        layer: &mut Vec<El>,
        dark: bool,
        idx: usize,
        prompt: &PromptInfo,
    ) -> El {
        let state = self.state;
        let scenario = scenario_key(prompt.scenario);
        let is_editing = state.editing_idx == Some(idx);
        let vars = scenario_variables(prompt.scenario);

        let mut card = col()
            .key(format!("prompt-card-{scenario}"))
            .w_full()
            // CSS p-3 is measured inside its 1px border; Rune's border
            // paints without adding to the element's layout insets.
            .padding(13.0)
            .gap(8.0)
            .radius(k.radius.md)
            .border(1.0, k.c.border_base)
            .fill(k.c.surface_base);

        // The head: label + variables hint + the source badge; the
        // actions right.
        let mut head = row()
            .key(format!("prompt-card-{scenario}-head"))
            .w_full()
            .gap(8.0)
            .center_y()
            .justify_between();
        let mut meta = row().gap(8.0).center_y().child(
            row().gap(4.0).center_y().child(
                text(prompt.label.clone())
                    .font(TextStyle {
                        weight: 500.0,
                        ..TextStyle::new(14.0, 400.0)
                    })
                    .color(k.c.text_base),
            ),
        );
        if !vars.is_empty() {
            let list = vars
                .iter()
                .map(|v| format!("{{{{{v}}}}}"))
                .collect::<Vec<_>>()
                .join(", ");
            meta = meta.child(
                SettingHint::new(
                    format!("prompt-card-{scenario}-vars"),
                    prompt.label.clone(),
                    format!("{}: {}", t("settings.prompts.variables"), list),
                )
                .build(k, layer),
            );
        }
        meta = meta.child(prompt_source_badge(k, scenario, prompt.source));
        head = head.child(meta);

        let mut actions = row().gap(4.0).center_y();
        if !is_editing {
            actions = actions.child(prompt_button(
                k,
                format!("prompt-card-{scenario}-edit"),
                t("settings.prompts.edit"),
                ButtonVariant::Outline,
                self.busy,
                self.on_begin_edit.clone().map(|edit| {
                    move |s: &mut S, tx: &mut Tx| {
                        edit(s, idx);
                        if tx.by_keys() {
                            tx.focus("prompt-edit-system", true);
                        }
                    }
                }),
            ));
            if state.can_reset(prompt.scenario) {
                actions = actions.child(prompt_button(
                    k,
                    format!("prompt-card-{scenario}-reset"),
                    t("settings.prompts.reset"),
                    ButtonVariant::Outline,
                    self.busy,
                    self.on_begin_reset
                        .clone()
                        .map(|reset| move |s: &mut S, _: &mut Tx| reset(s, idx)),
                ));
            }
        }
        head = head.child(actions);
        card = card.child(head);

        // The body: the edit form, or the 260-char preview.
        if is_editing {
            let height = state.edit_height.unwrap_or(PROMPT_EDIT_DEFAULT_HEIGHT);
            let mut field = text_input(
                &state.edit_system,
                TextStyle {
                    size: 12.0,
                    line_height: 16.0,
                    ..k.ty.mono
                },
            )
            .key("prompt-edit-system")
            .label(t("settings.prompts.template"))
            .w_full()
            .min_h(height)
            .px(13.0)
            .py(9.0)
            .no_focus_ring()
            .color(k.c.text_base);
            if !self.busy {
                let lens = Rc::clone(&self.edit_system_edit);
                let line_break_lens = Rc::clone(&self.edit_system_edit);
                field = field.on_edit::<S>(move |s: &mut S| lens(s)).on_submit::<S>(
                    move |s: &mut S, _| {
                        line_break_lens(s).insert("\n");
                    },
                );
            }
            // Keep Rune's editor-aware nested scrolling/caret path. Only
            // the viewport height is controlled by the grip; its field still
            // lays out every line so it can be scrolled into view.
            let viewport = rune::auto_grow(field, 8, 8)
                .key("prompt-edit-system-scroll")
                .h(height)
                .min_h(height)
                .max_h(height);
            let mut frame = col()
                .key("prompt-edit-system-frame")
                .w_full()
                .h(height)
                .min_h(height)
                .radius(k.radius.md)
                .clip_rounded(k.radius.md)
                .fill(k.c.surface_base)
                .border(1.0, k.c.border_base)
                .focus_within_ring(2.0, 0.0, k.alpha(k.c.bg_accent, 0.25))
                .child(viewport);
            if let Some(resize) = self
                .on_resize_draft
                .as_ref()
                .filter(|_| !self.busy && !state.confirm.is_open())
            {
                let resize = Rc::clone(resize);
                frame = frame.child(
                    el().key("prompt-edit-system-resize")
                        .size(14.0, 14.0)
                        .pin(None, None, Some(1.0), Some(1.0))
                        .center()
                        .a11y_hidden()
                        .cursor(Cursor::ResizeRow)
                        .preserve_focus_on_press(true)
                        .child(icon(&PROMPT_RESIZE_GRIP, 12.0).color(k.c.text_faint))
                        .on_drag(move |s: &mut S, drag, _| match drag.phase {
                            Phase::Down => drag.data = height,
                            Phase::Move => resize(s, idx, drag.data + drag.dy),
                            Phase::Up if drag.cancelled() => resize(s, idx, drag.data),
                            Phase::Up => {}
                        }),
                );
            }
            let mut primary = k.clone();
            primary.c.bg_icon_button_contrast = k.c.bg_accent;
            primary.c.submit_highlight = k.c.bg_accent.alpha(0.0);
            let save = prompt_button(
                &primary,
                "prompt-edit-save".into(),
                t("common.save"),
                ButtonVariant::Submit,
                self.busy,
                self.on_save
                    .clone()
                    .map(|save| move |s: &mut S, _: &mut Tx| save(s)),
            );
            let cancel = prompt_button(
                k,
                "prompt-edit-cancel".into(),
                t("common.cancel"),
                ButtonVariant::Outline,
                self.busy,
                self.on_cancel.clone().map(|cancel| {
                    move |s: &mut S, tx: &mut Tx| {
                        cancel(s);
                        tx.return_focus(
                            format!("prompt-card-{scenario}-edit"),
                            tx.by_keys() || tx.focus_visible(),
                        );
                    }
                }),
            );
            card = card.child(
                col()
                    .key(format!("prompt-card-{scenario}-form"))
                    .w_full()
                    .gap(8.0)
                    .child(
                        col()
                            .gap(4.0)
                            .child(
                                text(t("settings.prompts.template"))
                                    .font(TextStyle::new(12.0, 400.0))
                                    .color(k.c.text_muted),
                            )
                            .child(frame),
                    )
                    .child(row().gap(8.0).child(save).child(cancel)),
            );
        } else {
            let mut preview: String = prompt.system.chars().take(PROMPT_PREVIEW_CUT).collect();
            if prompt.system.chars().count() > PROMPT_PREVIEW_CUT {
                preview.push('…');
            }
            let key = format!("prompt-card-{scenario}-preview-box");
            let content = format!("prompt-card-{scenario}-preview-content");
            let overflow = rune::memo::layout_with(&content, |r| r[3] > 96.0).unwrap_or(false);
            let viewport = col()
                .key(key.clone())
                .w_full()
                .max_h(96.0)
                .radius(k.radius.sm)
                .fill(k.c.surface_weak)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(
                    // Put the padding inside the scrolling content so the
                    // final line can be scrolled fully into view.
                    col()
                        .key(content)
                        .w_full()
                        .padding(8.0)
                        .pr(if overflow { 17.0 } else { 8.0 })
                        .child(
                            text(preview)
                                .key(format!("prompt-card-{scenario}-preview"))
                                .w_full()
                                .font(TextStyle {
                                    size: 11.0,
                                    line_height: 16.5,
                                    ..k.ty.mono
                                })
                                .color(k.c.text_faint)
                                .wrap()
                                .selectable(true),
                        ),
                );
            card = card.child(super::settings_content::with_preview_scrollbar(
                viewport, &key, k,
            ));
        }

        card
    }
}

/// The scenario's wire spelling (the card keys).
fn prompt_button<S: 'static>(
    k: &Kit,
    key: String,
    label: &str,
    variant: ButtonVariant,
    disabled: bool,
    action: Option<impl Fn(&mut S, &mut Tx) + 'static>,
) -> El {
    let button = Button::new(label)
        .variant(variant)
        .control_size(ControlSize::ExtraLarge)
        .disabled(disabled);
    let Some(action) = action.filter(|_| !disabled) else {
        return button.build(k).key(key);
    };
    let action = Rc::new(action);
    let press = action.clone();
    let el = button
        .on_press_tx(move |state, tx| press(state, tx))
        .build(k)
        .key(key.clone());
    focused_enter(el, key, move |state, tx| action(state, tx))
}

pub(super) fn scenario_key(scenario: PromptScenario) -> &'static str {
    use PromptScenario as P;
    match scenario {
        P::Nl2sql => "nl2sql",
        P::Diagnose => "diagnose",
        P::NlFilter => "nl_filter",
        P::SchemaDocSelectTables => "schema_doc_select_tables",
        P::SchemaDoc => "schema_doc",
        P::ConnectionDiagnose => "connection_diagnose",
        P::QuerySummary => "query_summary",
        P::ExplainAnalysis => "explain_analysis",
        P::Chat => "chat",
        P::WorkflowGenerate => "workflow_generate",
    }
}

/// `sourceLabel`'s key.
fn source_label(source: PromptSource) -> &'static str {
    match source {
        PromptSource::Default => "settings.prompts.source.default",
        PromptSource::Driver => "settings.prompts.source.driver",
        PromptSource::User => "settings.prompts.source.user",
    }
}

/// React uses a local borderless source pill, not the shared outlined Badge.
fn prompt_source_badge(k: &Kit, scenario: &str, source: PromptSource) -> El {
    let key = format!("prompt-card-{scenario}-source");
    let label = t(source_label(source));
    let (fill, fg) = match source {
        PromptSource::Default => (k.c.border_base, k.c.text_faint),
        PromptSource::Driver => (k.alpha(k.c.text_accent, 0.15), k.c.text_accent),
        PromptSource::User => (k.alpha(k.c.success.fg, 0.15), k.c.success.fg),
    };
    row()
        .key(key.clone())
        .role("status")
        .label(label)
        .center_y()
        .shrink()
        .min_w(0.0)
        .px(8.0)
        .py(2.0)
        .radius(999.0)
        .fill(fill)
        .child(
            text(label)
                .key(format!("{key}-text"))
                .font(TextStyle::new(10.0, 500.0).lh(15.0))
                .color(fg)
                .grow(1.0)
                .min_w(0.0)
                .truncate()
                .a11y_hidden(),
        )
}
