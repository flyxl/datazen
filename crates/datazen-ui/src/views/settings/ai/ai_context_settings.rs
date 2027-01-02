
use crate::ui::prelude::*;
use std::rc::Rc;
use std::time::Duration;

use rune::{text_input, TextEdit};
use rune_kit::{IconButton, IconButtonVariant};

use crate::icons::{ICON_PENCIL, ICON_PLUS, ICON_TRASH};
use crate::ui::toggle::Checkbox;
use crate::ui::tooltip::Tooltip;

pub const MAX_GLOBAL_BYTES: usize = 4 * 1024;
pub const MAX_TEMPLATE_BYTES: usize = 8 * 1024;
pub const MAX_TOTAL_TEMPLATE_BYTES: usize = 16 * 1024;
pub const SAVED_FEEDBACK: Duration = Duration::from_millis(2000);

const TEXT_9: TextStyle = TextStyle::new(9.0, 400.0);
const TEXT_10: TextStyle = TextStyle::new(10.0, 400.0);
const TEXT_11: TextStyle = TextStyle::new(11.0, 400.0).lh(16.0);
const TEXT_12: TextStyle = crate::ui::typography::SMALL;

pub fn byte_len(value: &str) -> usize {
    value.len()
}

pub fn parse_types(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect()
}

pub use datazen_ui_api::PromptTemplate as PromptTemplateVm;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorError {
    NameRequired,
    ContentRequired,
    ContentTooLarge,
}

impl EditorError {
    pub fn message(&self) -> String {
        match self {
            EditorError::NameRequired => t("settings.ai.templateNameRequired").to_owned(),
            EditorError::ContentRequired => t("settings.ai.templateContentRequired").to_owned(),
            EditorError::ContentTooLarge => {
                t("settings.ai.templateTooLarge").replace("{max}", &MAX_TEMPLATE_BYTES.to_string())
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct TemplateEditor {
    pub template: PromptTemplateVm,
    pub name: TextEdit,
    pub types: TextEdit,
    pub content: TextEdit,
}

impl TemplateEditor {
    fn blank(id: impl Into<String>) -> Self {
        Self {
            template: PromptTemplateVm {
                id: id.into(),
                ..Default::default()
            },
            name: TextEdit::new(String::new()),
            types: TextEdit::new(String::new()),
            content: TextEdit::new(String::new()),
        }
    }

    fn from_template(template: PromptTemplateVm) -> Self {
        let types = template.database_types.join(", ");
        Self {
            name: TextEdit::new(template.name.clone()),
            types: TextEdit::new(types),
            content: TextEdit::new(template.content.clone()),
            template,
        }
    }
}

crate::state_macros::state_with_defaults! {
    #[derive(Clone, Debug)]
    pub struct AiContextState {
        pub instructions: TextEdit = TextEdit::new(String::new()),
        pub templates: Vec<PromptTemplateVm>,
        pub editing: Option<TemplateEditor>,
        pub editing_is_new: bool,
        pub editor_error: Option<EditorError>,
        pub saved_until: Option<f64>,
    }
}

impl AiContextState {
    pub fn from_config(instructions: &str, templates: &[PromptTemplateVm]) -> Self {
        Self {
            instructions: TextEdit::new(instructions.to_owned()),
            templates: templates.to_vec(),
            ..Self::default()
        }
    }

    pub fn resync_from_config(&mut self, instructions: &str, templates: &[PromptTemplateVm]) {
        self.instructions = TextEdit::new(instructions.to_owned());
        self.templates = templates.to_vec();
    }

    pub fn instruction_bytes(&self) -> usize {
        byte_len(&self.instructions.text)
    }

    pub fn template_bytes(template: &PromptTemplateVm) -> usize {
        byte_len(&template.content)
    }

    pub fn total_template_bytes(&self) -> usize {
        self.templates.iter().map(|t| byte_len(&t.content)).sum()
    }

    pub fn over_limit(&self) -> bool {
        self.instruction_bytes() > MAX_GLOBAL_BYTES
            || self.total_template_bytes() > MAX_TOTAL_TEMPLATE_BYTES
            || self
                .templates
                .iter()
                .any(|t| byte_len(&t.content) > MAX_TEMPLATE_BYTES)
    }

    pub fn saved(&self, now: f64) -> bool {
        self.saved_until.is_some_and(|until| until > now)
    }

    pub fn begin_create(&mut self, id: impl Into<String>) {
        self.editing = Some(TemplateEditor::blank(id));
        self.editing_is_new = true;
        self.editor_error = None;
    }

    pub fn begin_edit(&mut self, id: &str) {
        if let Some(template) = self.templates.iter().find(|t| t.id == id).cloned() {
            self.editing = Some(TemplateEditor::from_template(template));
            self.editing_is_new = false;
            self.editor_error = None;
        }
    }

    pub fn cancel_editor(&mut self) {
        self.editing = None;
    }

    pub fn apply_editor(&mut self) -> bool {
        let Some(editor) = self.editing.as_ref() else {
            return false;
        };
        let name = editor.name.text.trim().to_owned();
        if name.is_empty() {
            self.editor_error = Some(EditorError::NameRequired);
            return false;
        }
        if editor.content.text.trim().is_empty() {
            self.editor_error = Some(EditorError::ContentRequired);
            return false;
        }
        if byte_len(&editor.content.text) > MAX_TEMPLATE_BYTES {
            self.editor_error = Some(EditorError::ContentTooLarge);
            return false;
        }
        let mut template = editor.template.clone();
        template.name = name;
        template.database_types = parse_types(&editor.types.text);
        template.content = editor.content.text.clone();
        if self.editing_is_new {
            self.templates.push(template);
        } else if let Some(slot) = self.templates.iter_mut().find(|t| t.id == template.id) {
            *slot = template;
        }
        self.editing = None;
        self.editor_error = None;
        true
    }

    pub fn remove_template(&mut self, id: &str) {
        self.templates.retain(|t| t.id != id);
    }

    pub fn toggle_default(&mut self) {
        if let Some(editor) = self.editing.as_mut() {
            editor.template.is_default = !editor.template.is_default;
        }
    }

    pub fn save_payload(&self) -> Option<(&str, &[PromptTemplateVm])> {
        if self.over_limit() {
            return None;
        }
        Some((&self.instructions.text, &self.templates))
    }
}

type IdAct<S> = Rc<dyn Fn(&mut S, String) + 'static>;
type Field<S> = Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static>;

pub struct AiContextSettings<'a, S: 'static> {
    key: &'a str,
    state: &'a AiContextState,
    saving: bool,
    saved: bool,
    instructions_edit: Option<Field<S>>,
    editor_name: Option<Field<S>>,
    editor_types: Option<Field<S>>,
    editor_content: Option<Field<S>>,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for AiContextSettings<'_, S> {
        on_begin_create(&mut S);
        on_begin_edit(&mut S, String);
        on_remove_template(&mut S, String);
        on_apply_editor(&mut S);
        on_cancel_editor(&mut S);
        on_toggle_default(&mut S);
        on_save(&mut S, &mut Tx);
    }
}

impl<'a, S: 'static> AiContextSettings<'a, S> {
    pub fn new(key: &'a str, state: &'a AiContextState) -> Self {
        Self {
            callbacks: Callbacks::default(),
            key,
            state,
            saving: false,
            saved: false,
            instructions_edit: None,
            editor_name: None,
            editor_types: None,
            editor_content: None,
        }
    }

    crate::ui::setters! {
        pub saving: bool;
        pub saved: bool;
    }

    pub fn instructions_edit(
        mut self,
        f: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + Clone + 'static,
    ) -> Self {
        self.instructions_edit = Some(Rc::new(f));
        self
    }

    pub fn editor_name(
        mut self,
        f: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + Clone + 'static,
    ) -> Self {
        self.editor_name = Some(Rc::new(f));
        self
    }

    pub fn editor_types(
        mut self,
        f: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + Clone + 'static,
    ) -> Self {
        self.editor_types = Some(Rc::new(f));
        self
    }

    pub fn editor_content(
        mut self,
        f: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + Clone + 'static,
    ) -> Self {
        self.editor_content = Some(Rc::new(f));
        self
    }

    pub fn build(self, dark: bool, layer: &mut Vec<El>) -> El {
        let k = crate::ui::kit::kit(dark);
        let state = self.state;
        let over_limit = state.over_limit();

        let instructions = crate::ui::layout::stack("ai-context-instructions", 8.0)
            .child(section_title(
                &k,
                layer,
                "ai-context-instructions-title",
                t("settings.ai.instructionsTitle"),
                t("settings.ai.instructionsHint"),
            ))
            .child(textarea(
                "ai-global-instructions",
                &state.instructions,
                rune::tok::type_::BODY,
                t("settings.ai.instructionsPlaceholder"),
                88.0,
                self.instructions_edit.as_ref(),
                &k,
            ))
            .child(
                counter_line(
                    "ai-global-instructions-count",
                    state.instruction_bytes(),
                    MAX_GLOBAL_BYTES,
                    true,
                    &k,
                )
                .mt(6.0),
            );

        let add = button::large(t("settings.ai.addTemplate"), ButtonVariant::Neutral)
            .icon(&ICON_PLUS)
            .on_optional_press(&self.callbacks.on_begin_create);
        let mut templates = crate::ui::layout::stack("ai-context-templates", 8.0).child(
            crate::ui::layout::full_row("ai-context-templates-head")
                .justify_between()
                .center_y()
                .child(section_title(
                    &k,
                    layer,
                    "ai-context-templates-title",
                    t("settings.ai.templatesTitle"),
                    t("settings.ai.templatesHint"),
                ))
                .child(add.build_keyed(&k, "ai-context-add-template")),
        );
        templates.push_if(state.templates.is_empty(), || {
            k.muted_text(t("settings.ai.templatesEmpty"), TEXT_12)
                .key("ai-templates-empty")
        });
        let mut list = crate::ui::layout::stack("ai-context-template-list", 6.0);
        for template in &state.templates {
            list = list.child(template_row(
                self.key,
                template,
                &k,
                &self.callbacks.on_begin_edit,
                &self.callbacks.on_remove_template,
            ));
        }
        templates.push_if(!state.templates.is_empty(), || list);
        templates = templates.child(counter_line(
            "ai-templates-total-count",
            state.total_template_bytes(),
            MAX_TOTAL_TEMPLATE_BYTES,
            true,
            &k,
        ));

        let editor = state
            .editing
            .as_ref()
            .map(|editor| editor_box(self.key, state, editor, &self, &k));

        let save_label = if self.saving {
            t("settings.ai.saving")
        } else if self.saved {
            t("common.success")
        } else {
            t("settings.ai.saveContext")
        };
        let mut save =
            button::large(save_label, ButtonVariant::Submit).disabled(self.saving || over_limit);
        if let Some(save_act) = &self.callbacks.on_save {
            let save_act = Rc::clone(save_act);
            save = save.on_press(move |s: &mut S, tx: &mut Tx| save_act(s, tx));
        }
        let mut save_row = crate::ui::layout::aligned_row("ai-context-save-row", 8.0)
            .child(save.build(&k).min_h(32.0).key("ai-context-save"));
        save_row.push_if(over_limit, || {
            k.error_text(t("settings.ai.overLimitHint"), TEXT_11)
                .key("ai-context-over-limit")
        });

        let mut root = crate::ui::layout::stack(self.key, 20.0)
            .child(instructions)
            .child(templates);
        root.extend_children(editor);
        root.child(save_row)
    }
}

#[path = "ai_context_layout.rs"]
mod layout;

use layout::{counter_line, editor_box, section_title, template_row, textarea};
