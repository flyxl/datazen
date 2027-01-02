
use crate::ui::prelude::*;
use std::rc::Rc;

use rune::Color;

use crate::components::ai::ai_egress_notice::{AiEgressNotice, ContextItem, ContextKind};
use crate::components::ai::ai_input::{AiInput, AiInputState};
use crate::components::ai::chat_bubble::AiMemoryReference;
use crate::components::ai::context_picker::{ContextPicker, ContextPickerState, PickerPosition};
use crate::components::sql_code_block::read_only_sql_code_block;
use crate::icons::{ICON_BOOK_OPEN, ICON_CHECK, ICON_COPY, ICON_SPARKLES, ICON_SQUARE, ICON_TRASH};
use crate::ui::spinner::{Spinner, SpinnerSize, SpinnerTone};

pub const COPIED_FEEDBACK_MS: u64 = 2000;

#[derive(Clone, Debug, Default)]
pub struct Nl2SqlPanelVm {
    pub input: String,
    pub is_generating: bool,
    pub streaming_preview: String,
    pub generated_sql: String,
    pub memory_used: Vec<AiMemoryReference>,
    pub request_id: Option<String>,
    pub error: Option<String>,
    pub is_configured: bool,
    pub copied: bool,
    pub memory_open: bool,
    pub memory_focused: Option<String>,
}

pub fn can_generate(input: &str, is_generating: bool, database: &str) -> bool {
    !input.trim().is_empty() && !is_generating && !database.is_empty()
}

pub fn sql_write_action(
    is_generating: bool,
    generated_sql: &str,
    last_written: &str,
) -> Option<String> {
    if is_generating || generated_sql.is_empty() || generated_sql == last_written {
        return None;
    }
    Some(generated_sql.to_owned())
}

pub fn split_context_items(items: &[ContextItem]) -> (Vec<String>, Vec<String>) {
    let mut context_files: Vec<String> = Vec::new();
    let mut context_tables: Vec<String> = Vec::new();
    for item in items {
        match item.kind {
            ContextKind::Table => {
                context_tables.push(item.id.clone());
            }
            ContextKind::File | ContextKind::Dir => {
                context_files.push(item.id.clone());
            }
        }
    }
    (context_files, context_tables)
}

pub fn preview_sql(vm: &Nl2SqlPanelVm) -> Option<String> {
    preview_sql_borrowed(vm).map(str::to_owned)
}

fn preview_sql_borrowed(vm: &Nl2SqlPanelVm) -> Option<&str> {
    let sql = if vm.is_generating {
        &vm.streaming_preview
    } else {
        &vm.generated_sql
    };
    (!sql.is_empty()).then_some(sql.as_str())
}

pub struct Nl2SqlPanel<'a, S: 'static> {
    vm: &'a Nl2SqlPanelVm,
    input: &'a AiInputState,
    database: String,
    dark: bool,
    input_state_access: Option<Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut AiInputState>>,
    on_items_change: Option<Rc<dyn Fn(&mut S, Vec<ContextItem>)>>,
    picker_state: Option<&'a ContextPickerState>,
    picker_query: Option<String>,
    picker_has_tables: bool,
    picker_state_access: Option<Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut ContextPickerState>>,
    picker_on_select: Option<Rc<dyn Fn(&mut S, ContextItem, &mut Tx)>>,
    picker_on_close: Option<Rc<dyn Fn(&mut S)>>,
    on_picker_key: Option<Rc<dyn Fn(&mut S, &rune::KeyEvent) -> bool>>,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for Nl2SqlPanel<'_, S> {
        on_generate(&mut S);
        on_stop(&mut S);
        on_copy(&mut S);
        on_copy_tx(&mut S, &mut Tx);
        on_clear(&mut S);
        on_open_ai_settings(&mut S);
        on_toggle_memory(&mut S);
        on_focus_memory(&mut S, String);
    }
}

impl<'a, S: 'static> Nl2SqlPanel<'a, S> {
    pub fn new(vm: &'a Nl2SqlPanelVm, input: &'a AiInputState, database: &str) -> Self {
        Self {
            vm,
            input,
            database: database.to_owned(),
            dark: true,
            callbacks: Default::default(),
            input_state_access: None,
            on_items_change: None,
            picker_state: None,
            picker_query: None,
            picker_has_tables: false,
            picker_state_access: None,
            picker_on_select: None,
            picker_on_close: None,
            on_picker_key: None,
        }
    }

    crate::ui::setters! {
        pub dark: bool;
    }

    pub fn input_state_access(
        mut self,
        access: impl for<'b> Fn(&'b mut S) -> &'b mut AiInputState + Clone + 'static,
    ) -> Self {
        self.input_state_access = Some(Rc::new(access));
        self
    }

    crate::ui::callbacks! {
        on_items_change(&mut S, Vec<ContextItem>);
    }

    pub fn context_picker(
        mut self,
        picker: &'a ContextPickerState,
        query: impl Into<String>,
        has_tables: bool,
        state_access: impl for<'b> Fn(&'b mut S) -> &'b mut ContextPickerState + 'static,
        on_select: impl Fn(&mut S, ContextItem, &mut Tx) + 'static,
        on_close: impl Fn(&mut S) + 'static,
        on_key: impl Fn(&mut S, &rune::KeyEvent) -> bool + 'static,
    ) -> Self {
        self.picker_state = Some(picker);
        self.picker_query = Some(query.into());
        self.picker_has_tables = has_tables;
        self.picker_state_access = Some(Rc::new(state_access));
        self.picker_on_select = Some(Rc::new(on_select));
        self.picker_on_close = Some(Rc::new(on_close));
        self.on_picker_key = Some(Rc::new(on_key));
        self
    }

    pub fn build(self, k: &Kit, _dialect: &str) -> El {
        if !self.vm.is_configured {
            return self.not_configured_bar(k);
        }
        let mut panel = layout::full_column("nl2sql-panel")
            .shrink()
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
            .fill(k.c.layer_01)
            .child(self.egress_row(k))
            .child(self.input_row(k));
        if let (Some(picker), Some(query), Some(state_access)) = (
            self.picker_state,
            self.picker_query.as_ref(),
            self.picker_state_access.clone(),
        ) {
            let mut context_picker = ContextPicker::<S>::new(picker)
                .query(query.clone())
                .position(PickerPosition::Below)
                .show_tables(self.picker_has_tables)
                .state_access(move |state| state_access(state));
            if let Some(on_select) = self.picker_on_select.clone() {
                context_picker = context_picker.on_select_tx(move |state, item, tx| {
                    on_select(state, item, tx);
                });
            }
            if let Some(on_close) = self.picker_on_close.clone() {
                context_picker = context_picker.on_close(move |state| on_close(state));
            }
            panel = panel.child(context_picker.build(self.dark));
        }
        panel.push_some(preview_sql_borrowed(self.vm), |sql| {
            self.preview_card(k, sql)
        });
        panel.push_if(!self.vm.memory_used.is_empty(), || self.memory_card(k));
        if let Some(error) = self.vm.error.clone().filter(|e| !e.is_empty()) {
            panel = panel.child(self.error_bar(k, error));
        }
        panel
    }

    fn not_configured_bar(&self, k: &Kit) -> El {
        let mut settings = button::small(t("settings.ai.goToConfigure"), ButtonVariant::Submit)
            .icon(&crate::icons::ICON_SETTINGS);
        if let Some(on_open) = &self.callbacks.on_open_ai_settings {
            let action = Rc::clone(on_open);
            settings = settings.on_press(move |s: &mut S| action(s));
        }
        layout::aligned_row("nl2sql-panel-not-configured", 8.0)
            .px(12.0)
            .py(8.0)
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
            .fill(k.c.layer_01)
            .child(
                rune::icon(&ICON_SPARKLES, 14.0)
                    .key("nl2sql-panel-not-configured-icon")
                    .color(k.c.text_muted),
            )
            .child(
                typography::caption(k, t("common.aiNotConfigured"))
                    .key("nl2sql-panel-not-configured-text")
                    .flex_width()
                    .wrap(),
            )
            .child(settings.build_keyed(k, "nl2sql-panel-open-settings"))
    }

    fn egress_row(&self, k: &Kit) -> El {
        let notice =
            AiEgressNotice::new(self.input.items(), None, Some(&self.database)).build(self.dark);
        let mut row = layout::full_column("nl2sql-panel-egress-row")
            .px(8.0)
            .pt(8.0);
        row.extend_children(notice);
        let _ = k;
        row
    }

    fn input_row(&self, k: &Kit) -> El {
        let vm = self.vm;
        let mut buttons = row().key("nl2sql-panel-actions").shrink().gap(4.0);
        if vm.is_generating {
            let mut stop =
                button::regular(t("common.stop"), ButtonVariant::Danger).icon(&ICON_SQUARE);
            if let Some(on_stop) = &self.callbacks.on_stop {
                let action = Rc::clone(on_stop);
                stop = stop.on_press(move |s: &mut S| action(s));
            }
            buttons = buttons.child(stop.build_keyed(k, "nl2sql-stop"));
        } else {
            let mut generate = button::regular(t("nl2sql.generate"), ButtonVariant::Submit)
                .icon(&ICON_SPARKLES)
                .disabled(!can_generate(&vm.input, vm.is_generating, &self.database));
            if let Some(on_generate) = &self.callbacks.on_generate {
                let action = Rc::clone(on_generate);
                generate = generate.on_press(move |s: &mut S| action(s));
            }
            buttons = buttons.child(generate.build_keyed(k, "nl2sql-generate"));
            if !vm.generated_sql.is_empty() {
                let mut copy = button::regular(t("common.copy"), ButtonVariant::Ghost)
                    .icon(if vm.copied { &ICON_CHECK } else { &ICON_COPY })
                    .help(t("common.copy"));
                if let Some(on_copy_tx) = &self.callbacks.on_copy_tx {
                    let action = Rc::clone(on_copy_tx);
                    copy = copy.on_press(move |s: &mut S, tx: &mut Tx| action(s, tx));
                } else if let Some(on_copy) = &self.callbacks.on_copy {
                    let action = Rc::clone(on_copy);
                    copy = copy.on_press(move |s: &mut S| action(s));
                }
                if vm.copied {
                    copy = copy.state(rune_kit::State::Rest);
                }
                buttons = buttons.child(copy.build_keyed(k, "nl2sql-copy"));
                let mut clear =
                    button::regular(t("nl2sql.clear"), ButtonVariant::Ghost).icon(&ICON_TRASH);
                if let Some(on_clear) = &self.callbacks.on_clear {
                    let action = Rc::clone(on_clear);
                    clear = clear.on_press(move |s: &mut S| action(s));
                }
                buttons = buttons.child(clear.build_keyed(k, "nl2sql-clear"));
            }
        }
        let mut input = AiInput::<S>::new(self.input)
            .placeholder(t("nl2sql.selectDatabaseFirst"))
            .disabled(self.database.is_empty() || self.vm.is_generating)
            .loading(self.vm.is_generating)
            .hide_submit(true);
        if let Some(access) = &self.input_state_access {
            let access = Rc::clone(access);
            input = input.state_access(move |s: &mut S| access(s));
        }
        if let Some(on_items_change) = &self.on_items_change {
            let on_items_change = Rc::clone(on_items_change);
            input = input.on_items_change(move |s: &mut S, items| on_items_change(s, items));
        }
        if let Some(on_picker_key) = &self.on_picker_key {
            let on_picker_key = Rc::clone(on_picker_key);
            input = input.on_picker_key(move |s: &mut S, event| on_picker_key(s, event));
        }
        if let Some(on_generate) = &self.callbacks.on_generate {
            let action = Rc::clone(on_generate);
            input = input.on_submit(move |s: &mut S| action(s));
        }
        let input_el = input.build(self.dark);
        layout::full_row("nl2sql-panel-input-row")
            .shrink()
            .items_center()
            .gap(8.0)
            .padding(8.0)
            .child(layout::split_column("nl2sql-panel-input-slot").child(input_el))
            .child(buttons)
    }

    fn preview_card(&self, k: &Kit, sql: &str) -> El {
        let vm = self.vm;
        let mut header = layout::full_row("nl2sql-preview-header")
            .items_center()
            .justify_between()
            .px(8.0)
            .py(4.0)
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
            .fill(k.c.layer_01)
            .child(
                text(if vm.is_generating {
                    t("nl2sql.preview")
                } else {
                    t("nl2sql.result")
                })
                .key("nl2sql-preview-label")
                .font(TextStyle {
                    size: 10.0,
                    ..k.ty.small
                })
                .color(k.c.text_muted),
            );
        header.push_if(vm.is_generating, || {
            Spinner::new("nl2sql-preview-spinner")
                .size(SpinnerSize::Sm)
                .tone(SpinnerTone::Accent)
                .build(self.dark)
        });
        col()
            .key("nl2sql-preview-card")
            .mx(8.0)
            .mb(8.0)
            .framed(k, k.radius.sm, k.c.surface_base)
            .clip_rounded(k.radius.sm)
            .child(header)
            .child(
                col()
                    .key("nl2sql-preview-body")
                    .max_h(240.0)
                    .child(read_only_sql_code_block(sql, None, self.dark)),
            )
    }

    fn memory_card(&self, k: &Kit) -> El {
        let vm = self.vm;
        let count = vm.memory_used.len();
        let label = t("chat.memory.used").replacen("{count}", &count.to_string(), 1);
        let mut chip = button::small(label, ButtonVariant::GhostMuted)
            .icon(&ICON_BOOK_OPEN)
            .expanded(vm.memory_open);
        if let Some(on_toggle) = &self.callbacks.on_toggle_memory {
            let action = Rc::clone(on_toggle);
            chip = chip.on_press(move |s: &mut S| action(s));
        }
        let mut chips = layout::full_row("nl2sql-memory-chips")
            .flex_wrap()
            .items_center()
            .gap(6.0)
            .child(chip.build_keyed(k, "ai-memory-chip"));
        for memory in &vm.memory_used {
            let citation =
                button::small(format!("[{}]", memory.reference), ButtonVariant::GhostMuted);
            let mut citation = citation;
            if let Some(on_focus) = &self.callbacks.on_focus_memory {
                let action = Rc::clone(on_focus);
                let reference = memory.reference.clone();
                citation = citation.on_press(move |s: &mut S| action(s, reference.clone()));
            }
            chips = chips
                .child(citation.build_keyed(k, format!("ai-memory-citation-{}", memory.reference)));
        }
        let mut card = col()
            .key("nl2sql-memory-card")
            .mx(8.0)
            .mb(8.0)
            .framed(k, k.radius.sm, k.c.surface_base)
            .px(8.0)
            .py(6.0)
            .child(chips);
        if vm.memory_open {
            let mut list = layout::stack("ai-memory-expanded", 2.0).mt(4.0);
            for memory in &vm.memory_used {
                let focused = vm.memory_focused.as_deref() == Some(memory.reference.as_str());
                let reference = format!("[{}]", memory.reference);
                let detail = format!("{} · {}", memory.kind, memory.scope);
                list = list.child(
                    layout::control_group(format!("ai-memory-item-{}", memory.reference), 4.0)
                        .min_w(0.0)
                        .px(6.0)
                        .py(4.0)
                        .radius(k.radius.sm)
                        .focus_selected(focused)
                        .fill(if focused {
                            k.alpha(k.c.text_accent, 0.15)
                        } else {
                            Color::TRANSPARENT
                        })
                        .child(
                            text(reference)
                                .key(format!("ai-memory-item-{}-reference", memory.reference))
                                .font(TextStyle {
                                    size: 10.0,
                                    ..k.ty.mono
                                })
                                .color(k.c.text_muted),
                        )
                        .child(
                            text(memory.subject.clone())
                                .key(format!("ai-memory-item-{}-subject", memory.reference))
                                .font(TextStyle {
                                    size: 10.0,
                                    ..k.ty.small
                                })
                                .color(k.c.text_base)
                                .wrap()
                                .min_w(0.0)
                                .shrink(),
                        )
                        .child(
                            text(detail)
                                .key(format!("ai-memory-item-{}-detail", memory.reference))
                                .font(TextStyle {
                                    size: 10.0,
                                    ..k.ty.small
                                })
                                .color(k.c.text_faint),
                        ),
                );
            }
            card = card.child(list);
        }
        card
    }

    fn error_bar(&self, k: &Kit, error: String) -> El {
        layout::full_row("nl2sql-error")
            .shrink()
            .mx(8.0)
            .mb(8.0)
            .radius(k.radius.sm)
            .border(1.0, k.alpha(k.c.danger.fg, 0.2))
            .fill(k.alpha(k.c.danger.fg, 0.1))
            .px(12.0)
            .py(8.0)
            .child(
                typography::error_caption(k, error)
                    .key("nl2sql-error-text")
                    .wrap()
                    .min_w(0.0),
            )
    }
}
