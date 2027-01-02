

use super::chat_actions::{activate, wire_button};
use crate::ui::prelude::*;
use std::collections::HashMap;
use std::rc::Rc;

use rune::{Color, TextEdit};
use rune_kit::{IconButton, IconButtonVariant};

use crate::icons::{ICON_SEND, ICON_X};

pub fn format_mcp_tool_display_name(qualified_name: &str) -> String {
    let parts: Vec<&str> = qualified_name.split('/').collect();
    if parts.len() >= 3 {
        parts[2..].join("/")
    } else {
        qualified_name.to_owned()
    }
}

pub use datazen_ui_api::{AiChatContextSnapshot, AiChatResultPreview};

pub fn has_snapshot_content(snapshot: Option<&AiChatContextSnapshot>) -> bool {
    let Some(snapshot) = snapshot else {
        return false;
    };
    snapshot
        .editor_sql
        .as_deref()
        .is_some_and(|value| !value.trim().is_empty())
        || snapshot
            .selection
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty())
        || snapshot
            .last_error
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty())
        || snapshot
            .result_preview
            .as_ref()
            .is_some_and(|preview| !preview.columns.is_empty() || !preview.rows.is_empty())
}

pub struct AutoContextChip<S: 'static> {
    label: String,
    test_id: String,
    on_remove: Option<Rc<dyn Fn(&mut S, &str)>>,
}

impl<S: 'static> AutoContextChip<S> {
    pub fn new(label: impl Into<String>, test_id: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            test_id: test_id.into(),
            on_remove: None,
        }
    }

    crate::ui::callbacks! {
        on_remove(&mut S, &str);
    }

    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        let label = self.label.clone();
        let remove_label = format!("remove {label}");
        let mut remove = IconButton::new(&ICON_X)
            .variant(IconButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .label(remove_label.clone())
            .help(remove_label)
            .build_keyed(k, format!("{}-remove", self.test_id));
        if let Some(on_remove) = &self.on_remove {
            let id = self.test_id.clone();
            let on_remove = Rc::clone(on_remove);
            remove = activate(remove, move |s, _| on_remove(s, &id));
        }
        crate::ui::layout::control_group(self.test_id, 2.0)
            .framed(k, 999.0, k.c.layer_01)
            .pl(6.0)
            .pr(2.0)
            .py(2.0)
            .max_w(560.0)
            .min_w(0.0)
            .child(typography::caption(k, label).key("label").truncate())
            .child(remove)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiQuestionOption {
    pub id: String,
    pub label: String,
}

impl AiQuestionOption {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiQuestion {
    pub id: String,
    pub prompt: String,
    pub options: Vec<AiQuestionOption>,
    pub allow_multiple: bool,
}

impl AiQuestion {
    pub fn new(id: impl Into<String>, prompt: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            prompt: prompt.into(),
            options: Vec::new(),
            allow_multiple: false,
        }
    }

    pub fn option(mut self, id: impl Into<String>, label: impl Into<String>) -> Self {
        self.options.push(AiQuestionOption::new(id, label));
        self
    }

    crate::ui::setters! {
        pub allow_multiple: bool;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Single(String),
    Multiple(Vec<String>),
}

#[derive(Clone, Debug, Default)]
pub struct QuestionBlockState {
    answers: HashMap<String, Answer>,
    submitted: bool,
    payload: Option<String>,
    custom: HashMap<String, TextEdit>,
    custom_synced: HashMap<String, String>,
}

impl QuestionBlockState {
    pub fn new(questions: &[AiQuestion]) -> Self {
        let mut state = Self::default();
        for question in questions {
            state.answers.insert(
                question.id.clone(),
                if question.allow_multiple {
                    Answer::Multiple(Vec::new())
                } else {
                    Answer::Single(String::new())
                },
            );
            state
                .custom
                .insert(question.id.clone(), TextEdit::new(String::new()));
            state
                .custom_synced
                .insert(question.id.clone(), String::new());
        }
        state
    }

    pub fn answer(&self, question_id: &str) -> Option<&Answer> {
        self.answers.get(question_id)
    }

    pub fn submitted(&self) -> bool {
        self.submitted
    }

    pub fn payload(&self) -> Option<&str> {
        self.payload.as_deref()
    }

    pub fn custom_text(&self, question_id: &str) -> &str {
        self.custom
            .get(question_id)
            .map(|edit| edit.text.as_str())
            .unwrap_or("")
    }

    pub fn toggle(&mut self, question_id: &str, option_id: &str, allow_multiple: bool) {
        if allow_multiple {
            match self.answers.entry(question_id.to_string()) {
                std::collections::hash_map::Entry::Occupied(mut entry) => match entry.get_mut() {
                    Answer::Multiple(ids) => {
                        if let Some(position) = ids.iter().position(|id| id == option_id) {
                            ids.remove(position);
                        } else {
                            ids.push(option_id.to_string());
                        }
                    }
                    answer @ Answer::Single(_) => {
                        *answer = Answer::Multiple(vec![option_id.to_string()]);
                    }
                },
                std::collections::hash_map::Entry::Vacant(entry) => {
                    entry.insert(Answer::Multiple(vec![option_id.to_string()]));
                }
            }
        } else {
            let already = matches!(
                self.answers.get(question_id),
                Some(Answer::Single(current)) if current == option_id
            );
            self.answers.insert(
                question_id.to_string(),
                Answer::Single(if already {
                    String::new()
                } else {
                    option_id.to_string()
                }),
            );
        }
        self.custom
            .insert(question_id.to_string(), TextEdit::new(String::new()));
        self.custom_synced
            .insert(question_id.to_string(), String::new());
    }

    fn sync_custom(&mut self, question_id: &str) {
        let current = self
            .custom
            .get(question_id)
            .map(|edit| edit.text.clone())
            .unwrap_or_default();
        if self.custom_synced.get(question_id).map(String::as_str) != Some(current.as_str()) {
            self.answers
                .insert(question_id.to_string(), Answer::Single(current.clone()));
            self.custom_synced.insert(question_id.to_string(), current);
        }
    }

    pub fn custom_edit(&mut self, question_id: &str) -> &mut TextEdit {
        self.sync_custom(question_id);
        self.custom
            .entry(question_id.to_string())
            .or_insert_with(|| TextEdit::new(String::new()))
    }

    pub fn submit(&mut self, questions: &[AiQuestion]) -> Option<String> {
        for question in questions {
            self.sync_custom(&question.id);
        }
        let payload = Self::format_submission(questions, &self.answers)?;
        self.submitted = true;
        self.payload = Some(payload.clone());
        Some(payload)
    }

    pub fn format_submission(
        questions: &[AiQuestion],
        answers: &HashMap<String, Answer>,
    ) -> Option<String> {
        let mut lines: Vec<String> = Vec::new();
        for question in questions {
            match answers.get(&question.id) {
                Some(Answer::Multiple(ids)) if question.allow_multiple && !ids.is_empty() => {
                    let labels: Vec<String> = ids
                        .iter()
                        .map(|id| {
                            question
                                .options
                                .iter()
                                .find(|option| &option.id == id)
                                .map(|option| option.label.clone())
                                .unwrap_or_else(|| id.clone())
                        })
                        .collect();
                    lines.push(format!(
                        "[{}] {}\n{}",
                        question.id,
                        question.prompt,
                        labels.join(", ")
                    ));
                }
                Some(Answer::Single(text)) if !text.trim().is_empty() => {
                    let shown = question
                        .options
                        .iter()
                        .find(|option| &option.id == text)
                        .map(|option| option.label.clone())
                        .unwrap_or_else(|| text.clone());
                    lines.push(format!("[{}] {}\n{}", question.id, question.prompt, shown));
                }
                _ => {}
            }
        }
        if lines.is_empty() {
            None
        } else {
            Some(lines.join("\n\n"))
        }
    }
}

pub struct QuestionBlock<'a, S: 'static> {
    questions: Vec<AiQuestion>,
    state: &'a QuestionBlockState,
    on_toggle: Option<Rc<dyn Fn(&mut S, &str, &str, bool)>>,
    on_custom_edit: Option<Rc<dyn for<'b, 'c> Fn(&'b mut S, &'c str) -> &'b mut TextEdit>>,
    on_submit: Option<Rc<dyn Fn(&mut S)>>,
}

impl<'a, S: 'static> QuestionBlock<'a, S> {
    pub fn new(questions: Vec<AiQuestion>, state: &'a QuestionBlockState) -> Self {
        Self {
            questions,
            state,
            on_toggle: None,
            on_custom_edit: None,
            on_submit: None,
        }
    }

    crate::ui::callbacks! {
        on_toggle(&mut S, &str, &str, bool);
        on_custom_edit<'b, 'c>(&'b mut S, &'c str) -> &'b mut TextEdit;
        on_submit(&mut S);
    }

    fn option_selected(&self, question: &AiQuestion, option_id: &str) -> bool {
        match self.state.answers.get(&question.id) {
            Some(Answer::Multiple(ids)) => ids.iter().any(|id| id == option_id),
            Some(Answer::Single(current)) => current == option_id,
            None => false,
        }
    }

    pub fn build(self, dark: bool) -> El {
        if self.state.submitted {
            return crate::ui::layout::flexible_column("question-block");
        }
        let k = kit(dark);
        let accent = k.c.text_accent;
        let muted = k.c.text_muted;

        let mut block = crate::ui::layout::flexible_stack("question-block", 12.0)
            .padding(10.0)
            .border(1.0, k.alpha(accent, 0.20))
            .fill(k.alpha(k.c.bg_accent, 0.05))
            .radius(k.radius.md);

        for question in &self.questions {
            let mut item = crate::ui::layout::flexible_stack(
                format!("question-block-item-{}", question.id),
                6.0,
            );
            item = item.child(
                k.muted_text(question.prompt.clone(), k.ty.text_small_medium)
                    .key(format!("question-block-item-{}-prompt", question.id))
                    .wrap(),
            );

            if !question.options.is_empty() {
                let mut options = row()
                    .key(format!("question-block-item-{}-options", question.id))
                    .gap(6.0)
                    .flex_wrap()
                    .min_w(0.0);
                for option in &question.options {
                    let selected = self.option_selected(question, &option.id);
                    let option_label = option.label.clone();
                    let mut button = button::small(option.label.clone(), ButtonVariant::Ghost)
                        .label_with(move |font, _ink| {
                            text(option_label.clone()).font(font).color(if selected {
                                accent
                            } else {
                                muted
                            })
                        })
                        .build(k)
                        .focus_selected(selected)
                        .key(format!("question-option-{}-{}", question.id, option.id))
                        .fill(if selected {
                            k.alpha(accent, 0.15)
                        } else {
                            Color::TRANSPARENT
                        })
                        .border(1.0, if selected { accent } else { k.c.border_base });
                    if let Some(on_toggle) = &self.on_toggle {
                        let qid = question.id.clone();
                        let oid = option.id.clone();
                        let allow_multiple = question.allow_multiple;
                        let on_toggle = Rc::clone(on_toggle);
                        button =
                            activate(button, move |s, _| on_toggle(s, &qid, &oid, allow_multiple));
                    }
                    options = options.child(button);
                }
                item = item.child(options);
            }

            let input = match self.state.custom.get(&question.id) {
                Some(edit) => {
                    let mut field =
                        TextField::standard(format!("question-custom-input-{}", question.id), edit)
                            .pad_x(8.0)
                            .placeholder(t("chat.questions.customAnswer"));
                    if let Some(accessor) = &self.on_custom_edit {
                        let accessor = Rc::clone(accessor);
                        let question_id = question.id.clone();
                        field = field.on_edit(move |state: &mut S| accessor(state, &question_id));
                    }
                    field.build(dark)
                }
                None => row()
                    .key(format!("question-custom-input-{}", question.id))
                    .h(28.0)
                    .fit_width()
                    .child(typography::faint_caption(
                        k,
                        t("chat.questions.customAnswer"),
                    )),
            };
            item = item.child(input);
            block = block.child(item);
        }

        let submit = button::small(t("chat.questions.submit"), ButtonVariant::Contrast)
            .icon(&ICON_SEND)
            .help(t("chat.questions.submit"))
            .build_keyed(k, "question-submit");
        block.child(wire_button(submit, &self.on_submit))
    }
}
