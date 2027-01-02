
use crate::ui::field::FieldFrame;
use std::rc::Rc;

use crate::ui::prelude::*;
use rune::{Key, KeyEvent, TextEdit};

use super::ai_egress_notice::{ContextItem, ContextKind};
use crate::icons::{ICON_FILE, ICON_FOLDER, ICON_TABLE};

pub fn item_key(item: &ContextItem) -> String {
    format!("{:?}:{}", item.kind, item.id)
}

pub fn at_query(text: &str, caret: usize) -> Option<String> {
    let head = &text[..caret.min(text.len())];
    let mut word = String::new();
    for ch in head.chars().rev() {
        if ch == '@' {
            return Some(word);
        }
        if ch.is_whitespace() {
            return None;
        }
        word.insert(0, ch);
    }
    None
}

#[derive(Clone, Debug, Default)]
pub struct AiInputState {
    input: TextEdit,
    items: Vec<ContextItem>,
    picker_open: bool,
}

impl AiInputState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn input(&self) -> &TextEdit {
        &self.input
    }

    pub fn input_edit(&mut self) -> &mut TextEdit {
        &mut self.input
    }

    pub fn text(&self) -> &str {
        &self.input.text
    }

    pub fn set_text(&mut self, value: impl Into<String>) {
        self.input = TextEdit::new(value.into());
    }

    pub fn set_caret(&mut self, byte: usize) {
        self.input.anchor = byte;
        self.input.focus = byte;
    }

    pub fn items(&self) -> &[ContextItem] {
        &self.items
    }

    pub fn set_items(&mut self, items: Vec<ContextItem>) {
        self.items = items;
    }

    pub fn picker_open(&self) -> bool {
        self.picker_open
    }

    pub fn picker_query(&self) -> Option<String> {
        self.picker_open
            .then(|| at_query(&self.input.text, self.input.focus))
            .flatten()
    }

    pub fn close_picker(&mut self) {
        self.picker_open = false;
    }

    pub fn sync_picker(&mut self) -> Option<String> {
        let query = at_query(&self.input.text, self.input.focus);
        self.picker_open = query.is_some();
        query
    }

    pub fn pop_token_conditions(&self) -> bool {
        !self.items.is_empty() && self.input.anchor == 0 && self.input.focus == 0
    }

    pub fn pop_token(&mut self) -> Option<Vec<ContextItem>> {
        if self.items.is_empty() {
            return None;
        }
        self.items.pop();
        Some(self.items.clone())
    }

    pub fn apply_pick(&mut self, item: ContextItem) {
        if !self
            .items
            .iter()
            .any(|existing| item_key(existing) == item_key(&item))
        {
            self.items.push(item);
        }
        let caret = self.input.focus.min(self.input.text.len());
        let before = &self.input.text[..caret];
        let after = &self.input.text[caret..];
        if let Some(at) = before.rfind('@') {
            let trimmed_after = after.trim_start();
            let joined = format!("{}{}", &before[..at], trimmed_after);
            let value = if joined.trim_start().is_empty() {
                String::new()
            } else {
                joined
            };
            self.input = TextEdit::new(value);
        }
        self.picker_open = false;
    }
}

pub struct AiInput<'a, S: 'static> {
    state: &'a AiInputState,
    placeholder: Option<String>,
    disabled: bool,
    hide_submit: bool,
    loading: bool,
    state_access: Option<Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut AiInputState>>,
    on_submit: Option<Rc<dyn Fn(&mut S) + 'static>>,
    on_stop: Option<Rc<dyn Fn(&mut S) + 'static>>,
    on_items_change: Option<Rc<dyn Fn(&mut S, Vec<ContextItem>) + 'static>>,
    on_picker_key: Option<Rc<dyn Fn(&mut S, &KeyEvent) -> bool + 'static>>,
}

impl<'a, S: 'static> AiInput<'a, S> {
    pub fn new(state: &'a AiInputState) -> Self {
        Self {
            state,
            placeholder: None,
            disabled: false,
            hide_submit: false,
            loading: false,
            state_access: None,
            on_submit: None,
            on_stop: None,
            on_items_change: None,
            on_picker_key: None,
        }
    }

    crate::ui::setters! {
        pub placeholder: impl Into<String> => Into::into => Some;
        pub disabled: bool;
        pub loading: bool;
        pub hide_submit: bool;
    }

    pub fn state_access(
        mut self,
        access: impl for<'b> Fn(&'b mut S) -> &'b mut AiInputState + Clone + 'static,
    ) -> Self {
        self.state_access = Some(Rc::new(access));
        self
    }

    crate::ui::callbacks! {
        on_submit(&mut S);
        on_stop(&mut S);
        on_items_change(&mut S, Vec<ContextItem>);
        on_picker_key(&mut S, &KeyEvent) -> bool;
    }

    fn can_send(&self) -> bool {
        !self.state.text().trim().is_empty() && !self.loading
    }

    pub fn placeholder_text(&self) -> Option<String> {
        let has_context = self.on_items_change.is_some();
        if !self.state.items.is_empty() || !self.state.text().is_empty() {
            return None;
        }
        match (&self.placeholder, has_context) {
            (Some(placeholder), _) => Some(placeholder.clone()),
            (None, true) => Some(t("context.placeholder").to_owned()),
            (None, false) => None,
        }
    }

    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        let state = self.state;
        let accessible_label = self
            .placeholder_text()
            .unwrap_or_else(|| t("ai.input.label").to_owned());

        let mut wrap = row()
            .key("ai-input-wrap")
            .flex_wrap()
            .items_center()
            .gap(6.0)
            .flex_width();

        for item in state.items() {
            wrap = wrap.child(chip(item, &k));
        }

        let inert = self.disabled || self.state_access.is_none();
        let mut field_text = TextField::new("ai-input-text", state.input())
            .grow()
            .min_width(96.0)
            .label(accessible_label)
            .disabled(inert);
        if let Some(placeholder) = self.placeholder_text() {
            field_text = field_text.placeholder(placeholder);
        }
        if let Some(access) = self.state_access.clone() {
            let edit_access = Rc::clone(&access);
            field_text = field_text.on_edit(move |s: &mut S| edit_access(s).input_edit());
            let sync_access = Rc::clone(&access);
            field_text = field_text.on_change(move |s: &mut S, _tx: &mut Tx| {
                sync_access(s).sync_picker();
            });
            let on_items_change = self.on_items_change.clone();
            let on_picker_key = self.on_picker_key.clone();
            let empty_draft = state.text().is_empty();
            let key_access = Rc::clone(&access);
            field_text = field_text.on_key(move |s: &mut S, event: &KeyEvent, _tx: &mut Tx| {
                if on_picker_key
                    .as_ref()
                    .is_some_and(|forward| forward(s, event))
                {
                    return true;
                }
                if event.key != Key::Backspace && (event.key != Key::Delete || !empty_draft) {
                    return false;
                }
                let input = key_access(s);
                if !input.pop_token_conditions() {
                    return false;
                }
                if let Some(popped) = input.pop_token() {
                    if let Some(on_items_change) = &on_items_change {
                        on_items_change(s, popped);
                    }
                }
                true
            });
        }
        wrap = wrap.child(field_text.build(dark));

        let mut field = crate::ui::layout::flexible_row("ai-input-field")
            .center_y()
            .gap(6.0)
            .px(12.0)
            .py(8.0)
            .field_frame(k, state.input().focused)
            .child(wrap);
        if self.disabled {
            field = field.opacity(0.5);
        }

        field.push_if(!self.hide_submit, || {
            super::chat_actions::send_or_stop(
                k,
                self.loading,
                &self.on_stop,
                &self.on_submit,
                || self.can_send(),
            )
        });

        crate::ui::layout::flexible_column("ai-input").child(field)
    }
}

fn chip(item: &ContextItem, k: &rune_kit::Kit) -> El {
    let key = format!("context-token-{}", item_key(item));
    let source = match item.kind {
        ContextKind::Table => &ICON_TABLE,
        ContextKind::Dir => &ICON_FOLDER,
        ContextKind::File => &ICON_FILE,
    };
    crate::ui::layout::control_group(key.clone(), 4.0)
        .px(6.0)
        .py(2.0)
        .radius(k.radius.md)
        .fill(k.alpha(k.c.bg_accent, 0.15))
        .child(
            icon(source, 12.0)
                .key(format!("{key}-icon"))
                .color(k.c.text_accent)
                .opacity(0.8),
        )
        .child(
            k.accent_text(format!("@{}", item.name), k.ty.text_xsmall)
                .key(format!("{key}-name"))
                .truncate(),
        )
}
