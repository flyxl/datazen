
use crate::ui::field::FieldFrame;
use std::rc::Rc;

use crate::ui::prelude::*;
use rune::{el, text_input, Cursor, Phase, ScrollSpec, TextEdit};

use datazen_ui_api::native_prompts::{
    NativePromptChange, NativePromptRequest, NativePromptView, PromptInfo, PromptScenario,
    PromptSource,
};

use crate::hooks::confirm_dialog::{ConfirmDialogState, ConfirmOptionsVm};
use crate::icons::ICON_RESIZE_GRIP;
use crate::ui::confirm_dialog::ConfirmKind;
use crate::ui::select::Select;
use crate::views::settings::setting_hint::SettingHint;
use crate::views::settings::settings_ui::{plain_row, section_title};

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

pub const PROMPT_PREVIEW_CUT: usize = 260;
pub const PROMPT_FEEDBACK_WINDOW: f64 = 2.0;
pub const PROMPT_ALL_DRIVERS: &str = "*";

const PROMPT_EDIT_DEFAULT_HEIGHT: f32 = 8.0 * 16.0 + 2.0 * 8.0 + 2.0;
const PROMPT_EDIT_MIN_HEIGHT: f32 = 120.0;

#[derive(Clone, Debug, Default)]
pub struct PromptSettingsSectionState {
    pub driver_type: String,
    pub prompts: Vec<PromptInfo>,
    resettable: Vec<PromptScenario>,
    pub editing_idx: Option<usize>,
    pub edit_system: TextEdit,
    edit_height: Option<f32>,
    pub feedback_until: Option<f64>,
    pub feedback_key: Option<&'static str>,
    pub open_driver_select: bool,
    pub confirm: ConfirmDialogState,
    pub pending_reset: Option<NativePromptRequest>,
}

impl PromptSettingsSectionState {
    pub fn new() -> Self {
        Self {
            driver_type: PROMPT_ALL_DRIVERS.to_owned(),
            ..Default::default()
        }
    }

    pub fn accept_delivery(
        &mut self,
        answer: NativePromptView,
        feedback: Option<&'static str>,
        now: f64,
    ) {
        self.prompts = answer.prompts;
        self.resettable = answer.resettable;
        self.cancel_edit();
        self.edit_system = TextEdit::new("");
        self.feedback_key = feedback;
        self.feedback_until = feedback.map(|_| now + PROMPT_FEEDBACK_WINDOW);
    }

    pub fn set_driver_type(&mut self, value: &str) {
        self.driver_type = value.to_owned();
    }

    pub fn begin_edit(&mut self, idx: usize) {
        if let Some(prompt) = self.prompts.get(idx) {
            self.editing_idx = Some(idx);
            self.edit_height = None;
            self.edit_system = TextEdit::new(prompt.system.clone());
        }
    }

    pub fn cancel_edit(&mut self) {
        self.editing_idx = None;
        self.edit_height = None;
    }

    pub fn resize_draft(&mut self, idx: usize, height: f32) {
        if self.editing_idx == Some(idx) && !self.confirm.is_open() && height.is_finite() {
            self.edit_height = Some(height.max(PROMPT_EDIT_MIN_HEIGHT));
        }
    }

    pub fn save_request(&self) -> Option<NativePromptRequest> {
        let prompt = self.prompts.get(self.editing_idx?)?;
        Some(self.native_request(NativePromptChange::Save {
            scenario: prompt.scenario,
            system: self.edit_system.text.clone(),
        }))
    }

    fn can_reset(&self, scenario: PromptScenario) -> bool {
        self.resettable.contains(&scenario)
    }

    pub fn begin_reset(&mut self, idx: usize) -> bool {
        let Some(prompt) = self.prompts.get(idx) else {
            return false;
        };
        if !self.can_reset(prompt.scenario) {
            return false;
        }
        self.pending_reset = Some(self.native_request(NativePromptChange::Reset {
            scenario: prompt.scenario,
        }));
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
        true
    }

    pub fn native_request(&self, change: NativePromptChange) -> NativePromptRequest {
        NativePromptRequest {
            driver: self.driver_type.clone(),
            change,
        }
    }

    pub fn answer_reset_plan(&mut self, id: u64, ok: bool) -> Option<NativePromptRequest> {
        self.confirm.answer(id, ok)?;
        self.pending_reset.take().filter(|_| ok)
    }

    pub fn feedback(&self, now: f64) -> Option<&'static str> {
        if self.feedback_until.is_some_and(|until| now < until) {
            self.feedback_key
        } else {
            None
        }
    }
}

pub struct PromptSettingsSection<'a, S: 'static> {
    state: &'a PromptSettingsSectionState,
    dark: bool,
    now: f64,
    driver_options: &'a [(String, String)],
    edit_system_edit: Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit>,
    on_cancel: Option<Rc<dyn Fn(&mut S)>>,
    on_resize_draft: Option<Rc<dyn Fn(&mut S, usize, f32)>>,
    busy: bool,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for PromptSettingsSection<'_, S> {
        on_set_driver_type(&mut S, String);
        on_toggle_driver_select(&mut S);
        on_close_driver_select(&mut S);
        on_begin_edit(&mut S, usize);
        on_save(&mut S);
        on_begin_reset(&mut S, usize);
    }
}

impl<'a, S: 'static> PromptSettingsSection<'a, S> {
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
            callbacks: Default::default(),
            on_cancel: None,
            on_resize_draft: None,
            busy: false,
        }
    }

    pub(super) fn on_cancel(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_cancel = Some(Rc::new(f));
        self
    }

    crate::ui::callbacks! {
        on_resize_draft(&mut S, usize, f32);
    }

    crate::ui::setters! {
        pub(super) busy: bool;
    }

    pub fn build(self, layer: &mut Vec<El>) -> El {
        let dark = self.dark;
        let k = kit(dark);
        let state = self.state;

        let mut body = layout::stack("prompt-settings-section", 20.0);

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

        let mut select = Select::with_default_choice(
            "prompt-settings-driver",
            (PROMPT_ALL_DRIVERS, t("settings.prompts.allDrivers")),
            self.driver_options
                .iter()
                .map(|(value, label)| (value, label)),
            Some(&state.driver_type),
        )
        .label(t("settings.prompts.driver"))
        .disabled(self.busy)
        .open(state.open_driver_select);
        if let Some(f) = &self.callbacks.on_toggle_driver_select {
            let f = Rc::clone(f);
            select = select.on_toggle(move |s: &mut S| f(s));
        }
        if let Some(f) = &self.callbacks.on_close_driver_select {
            let f = Rc::clone(f);
            select = select.on_close(move |s: &mut S| f(s));
        }
        if let Some(f) = &self.callbacks.on_set_driver_type {
            let f = Rc::clone(f);
            select = select.on_choose(move |s: &mut S, value: &str, _tx: &mut rune::Tx| {
                f(s, value.to_owned());
            });
        }
        let mut select_el = super::editor_syntax_live::stock_select_trigger(select, &k, layer);
        if !self.busy && !state.open_driver_select {
            if let Some(toggle) = self.callbacks.on_toggle_driver_select.as_ref() {
                let toggle = Rc::clone(toggle);
                select_el = crate::ui::select::open_on_enter(
                    select_el,
                    "prompt-settings-driver-trigger",
                    |_: &S| true,
                    |_: &S| false,
                    move |s: &mut S| toggle(s),
                );
            }
        }
        body = body.child(plain_row(
            &k,
            "prompt-settings-driver-row",
            t("settings.prompts.driver"),
            select_el,
        ));

        body.push_some(state.feedback(self.now), |key| {
            k.success_text(t(key), TextStyle::new(12.0, 400.0))
                .key("prompt-settings-feedback")
        });

        let cards = state
            .prompts
            .iter()
            .enumerate()
            .map(|(idx, prompt)| self.card(&k, layer, idx, prompt));
        body = body.child(layout::stack("prompt-settings-list", 8.0).children(cards));

        body
    }

    fn card(&self, k: &Kit, layer: &mut Vec<El>, idx: usize, prompt: &PromptInfo) -> El {
        let scenario = scenario_key(prompt.scenario);
        let head = layout::aligned_row(format!("prompt-card-{scenario}-head"), 8.0)
            .justify_between()
            .child(Self::metadata(k, layer, scenario, prompt))
            .child(self.actions(k, scenario, idx, prompt));
        let body = if self.state.editing_idx == Some(idx) {
            self.form(k, scenario, self.editor(k, idx))
        } else {
            Self::preview(k, scenario, &prompt.system)
        };
        layout::stack(format!("prompt-card-{scenario}"), 8.0)
            .padding(13.0)
            .framed(k, k.radius.md, k.c.surface_base)
            .child(head)
            .child(body)
    }

    fn metadata(k: &Kit, layer: &mut Vec<El>, scenario: &str, prompt: &PromptInfo) -> El {
        let vars = scenario_variables(prompt.scenario);
        let title = k.base_text(prompt.label.clone(), TextStyle::new(14.0, 500.0));
        let mut meta = row()
            .gap(8.0)
            .center_y()
            .child(row().gap(4.0).center_y().child(title));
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

        meta.child(prompt_source_badge(k, scenario, prompt.source))
    }

    fn actions(&self, k: &Kit, scenario: &str, idx: usize, prompt: &PromptInfo) -> El {
        let mut actions = row().gap(4.0).center_y();
        if self.state.editing_idx != Some(idx) {
            actions = actions.child(prompt_button(
                k,
                format!("prompt-card-{scenario}-edit"),
                t("settings.prompts.edit"),
                ButtonVariant::Outline,
                self.busy,
                self.callbacks.on_begin_edit.clone().map(|edit| {
                    move |s: &mut S, tx: &mut Tx| {
                        edit(s, idx);
                        if tx.by_keys() {
                            tx.focus("prompt-edit-system", true);
                        }
                    }
                }),
            ));
            if self.state.can_reset(prompt.scenario) {
                actions = actions.child(prompt_button(
                    k,
                    format!("prompt-card-{scenario}-reset"),
                    t("settings.prompts.reset"),
                    ButtonVariant::Outline,
                    self.busy,
                    self.callbacks
                        .on_begin_reset
                        .clone()
                        .map(|reset| move |s: &mut S, _: &mut Tx| reset(s, idx)),
                ));
            }
        }

        actions
    }

    fn editor(&self, k: &Kit, idx: usize) -> El {
        let state = self.state;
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
            field =
                field
                    .on_edit::<S>(move |s: &mut S| lens(s))
                    .on_submit::<S>(move |s: &mut S, _| {
                        line_break_lens(s).insert("\n");
                    });
        }
        let viewport = rune::auto_grow(field, 8, 8)
            .key("prompt-edit-system-scroll")
            .h(height)
            .min_h(height)
            .max_h(height);
        let mut frame = layout::full_column("prompt-edit-system-frame")
            .h(height)
            .min_h(height)
            .field_frame(k, state.edit_system.focused)
            .clip_rounded(crate::ui::field::FIELD_RADIUS)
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
                    .child(icon(&ICON_RESIZE_GRIP, 12.0).color(k.c.text_faint))
                    .on_drag(move |s: &mut S, drag, _| match drag.phase {
                        Phase::Down => drag.data = height,
                        Phase::Move => resize(s, idx, drag.data + drag.dy),
                        Phase::Up if drag.cancelled() => resize(s, idx, drag.data),
                        Phase::Up => {}
                    }),
            );
        }

        frame
    }

    fn form(&self, k: &Kit, scenario: &'static str, frame: El) -> El {
        let save = prompt_button(
            k,
            "prompt-edit-save".into(),
            t("common.save"),
            ButtonVariant::Submit,
            self.busy,
            self.callbacks
                .on_save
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
        layout::stack(format!("prompt-card-{scenario}-form"), 8.0)
            .child(
                col()
                    .gap(4.0)
                    .child(
                        k.muted_text(t("settings.prompts.template"), TextStyle::new(12.0, 400.0)),
                    )
                    .child(frame),
            )
            .child(row().gap(8.0).child(save).child(cancel))
    }

    fn preview(k: &Kit, scenario: &str, system: &str) -> El {
        let mut chars = system.chars();
        let mut preview: String = chars.by_ref().take(PROMPT_PREVIEW_CUT).collect();
        if chars.next().is_some() {
            preview.push('…');
        }
        let key = format!("prompt-card-{scenario}-preview-box");
        let content = format!("prompt-card-{scenario}-preview-content");
        let overflow = rune::memo::layout_with(&content, |r| r[3] > 96.0).unwrap_or(false);
        let viewport = layout::full_column(key.clone())
            .max_h(96.0)
            .radius(k.radius.sm)
            .fill(k.c.surface_weak)
            .scroll(ScrollSpec::default())
            .child(
                layout::full_column(content)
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
        super::settings_content::with_preview_scrollbar(viewport, &key, k)
    }
}

fn prompt_button<S: 'static>(
    k: &Kit,
    key: String,
    label: &str,
    variant: ButtonVariant,
    disabled: bool,
    action: Option<impl Fn(&mut S, &mut Tx) + Clone + 'static>,
) -> El {
    let button = button::extra_large(label, variant).disabled(disabled);
    match action.filter(|_| !disabled) {
        Some(action) => button::activated(button, k, key, action),
        None => button.build_keyed(k, key),
    }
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

fn source_label(source: PromptSource) -> &'static str {
    match source {
        PromptSource::Default => "settings.prompts.source.default",
        PromptSource::Driver => "settings.prompts.source.driver",
        PromptSource::User => "settings.prompts.source.user",
    }
}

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
            styled_text(label, TextStyle::new(10.0, 500.0).lh(15.0), fg)
                .key(format!("{key}-text"))
                .flex_width()
                .truncate()
                .a11y_hidden(),
        )
}
