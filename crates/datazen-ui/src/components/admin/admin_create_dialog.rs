

use rune::TextEdit;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdminCreateDialogConfig {
    pub db_session_id: String,
    pub command: String,
    pub title_key: String,
    pub name_label_key: String,
    pub name_placeholder: String,
    pub field_labels: Vec<(String, String)>,
    pub field_label_keys: Vec<(String, String)>,
    pub database: Option<String>,
    pub keep_open_while_running: bool,
}

impl AdminCreateDialogConfig {
    pub fn new(
        db_session_id: impl Into<String>,
        command: impl Into<String>,
        title_key: impl Into<String>,
        name_label_key: impl Into<String>,
        name_placeholder: impl Into<String>,
    ) -> Self {
        Self {
            db_session_id: db_session_id.into(),
            command: command.into(),
            title_key: title_key.into(),
            name_label_key: name_label_key.into(),
            name_placeholder: name_placeholder.into(),
            field_labels: Vec::new(),
            field_label_keys: Vec::new(),
            database: None,
            keep_open_while_running: false,
        }
    }

    crate::ui::setters! {
        pub database: impl Into<String> => Into::into => Some;
    }

    pub fn keep_open_while_running(mut self) -> Self {
        self.keep_open_while_running = true;
        self
    }

    pub fn field_label(mut self, field: impl Into<String>, label: impl Into<String>) -> Self {
        self.field_labels.push((field.into(), label.into()));
        self
    }

    pub fn field_label_key(mut self, field: impl Into<String>, key: impl Into<String>) -> Self {
        self.field_label_keys.push((field.into(), key.into()));
        self
    }

    pub fn label_override(&self, field: &str) -> Option<&str> {
        self.field_labels
            .iter()
            .find(|(name, _)| name == field)
            .map(|(_, label)| label.as_str())
    }

    pub fn label_key_override(&self, field: &str) -> Option<&str> {
        self.field_label_keys
            .iter()
            .find(|(name, _)| name == field)
            .map(|(_, key)| key.as_str())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AdminSchemaField {
    pub name: String,
    pub schema_type: Option<String>,
    pub title: Option<String>,
    pub description: Option<String>,
    pub example: Option<String>,
    pub examples: Vec<String>,
}

impl AdminSchemaField {
    pub fn string_field(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            schema_type: Some("string".to_string()),
            ..Self::default()
        }
    }

    pub fn renders_input(&self) -> bool {
        self.schema_type.as_deref().map_or(true, |t| t == "string")
    }

    pub fn label(&self) -> &str {
        self.title
            .as_deref()
            .filter(|s| !s.is_empty())
            .or_else(|| self.description.as_deref().filter(|s| !s.is_empty()))
            .unwrap_or(&self.name)
    }

    pub fn placeholder(&self) -> Option<&str> {
        self.examples
            .first()
            .map(String::as_str)
            .or(self.example.as_deref())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdminCreateExecuteRequest {
    pub db_session_id: String,
    pub command: String,
    pub input: Vec<(String, String)>,
    pub database: Option<String>,
}

#[derive(Clone, Debug)]
pub struct AdminCreateDialogState {
    config: AdminCreateDialogConfig,
    open: bool,
    open_epoch: u64,
    name: TextEdit,
    optional: Vec<(String, TextEdit)>,
    definition: Vec<AdminSchemaField>,
    running: bool,
    error: Option<String>,
    error_copied: bool,
    focus_name_pending: bool,
    execute_requests: Vec<AdminCreateExecuteRequest>,
    created_names: Vec<String>,
}

impl AdminCreateDialogState {
    pub fn new(config: AdminCreateDialogConfig) -> Self {
        Self {
            config,
            open: false,
            open_epoch: 0,
            name: TextEdit::new(String::new()),
            optional: Vec::new(),
            definition: Vec::new(),
            running: false,
            error: None,
            error_copied: false,
            focus_name_pending: false,
            execute_requests: Vec::new(),
            created_names: Vec::new(),
        }
    }

    pub fn config(&self) -> &AdminCreateDialogConfig {
        &self.config
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open_epoch(&self) -> u64 {
        self.open_epoch
    }

    pub fn name_text(&self) -> &str {
        &self.name.text
    }

    pub fn name_edit(&mut self) -> &mut TextEdit {
        &mut self.name
    }

    pub fn name_edit_ref(&self) -> &TextEdit {
        &self.name
    }

    pub fn optional_edit(&mut self, field: &str) -> &mut TextEdit {
        if let Some(index) = self.optional.iter().position(|(name, _)| name == field) {
            return &mut self.optional[index].1;
        }
        self.optional
            .push((field.to_string(), TextEdit::new(String::new())));
        let index = self.optional.len() - 1;
        &mut self.optional[index].1
    }

    pub fn optional_edit_ref(&self, field: &str) -> Option<&TextEdit> {
        self.optional
            .iter()
            .find(|(name, _)| name == field)
            .map(|(_, edit)| edit)
    }

    pub fn optional_value(&self, field: &str) -> &str {
        self.optional_edit_ref(field).map_or("", |edit| &edit.text)
    }

    pub fn visible_fields(&self) -> Vec<&AdminSchemaField> {
        self.definition
            .iter()
            .filter(|field| field.name != "name" && field.renders_input())
            .collect()
    }

    pub fn field_label(&self, field: &AdminSchemaField) -> String {
        self.config
            .label_key_override(&field.name)
            .map(crate::i18n::t)
            .map(str::to_string)
            .or_else(|| self.config.label_override(&field.name).map(str::to_string))
            .unwrap_or_else(|| field.label().to_string())
    }

    crate::state_macros::getters! {
        pub running: bool;
        pub error: Option<&str> => as_deref;
        pub error_copied: bool;
    }

    pub fn set_error_copied(&mut self, copied: bool) {
        self.error_copied = copied;
    }

    pub fn set_error_message(&mut self, message: impl Into<String>) {
        self.error = Some(message.into());
    }

    pub fn execute_requests(&self) -> &[AdminCreateExecuteRequest] {
        &self.execute_requests
    }

    pub fn created_names(&self) -> &[String] {
        &self.created_names
    }

    pub fn can_create(&self) -> bool {
        !self.name.text.trim().is_empty() && !self.running
    }

    pub fn open_dialog(&mut self) {
        self.open = true;
        self.open_epoch += 1;
        self.focus_name_pending = true;
    }

    pub fn take_focus_name_request(&mut self) -> bool {
        std::mem::replace(&mut self.focus_name_pending, false)
    }

    pub fn reset_form(&mut self) {
        self.name = TextEdit::new(String::new());
        for (_, edit) in &mut self.optional {
            *edit = TextEdit::new(String::new());
        }
        self.error = None;
    }

    pub fn close(&mut self) {
        if self.running && self.config.keep_open_while_running {
            return;
        }
        self.reset_form();
        self.open = false;
    }

    pub fn set_definition(&mut self, fields: Vec<AdminSchemaField>) {
        let mut old = std::mem::take(&mut self.optional);
        let mut next: Vec<(String, TextEdit)> = Vec::new();
        for field in fields
            .iter()
            .filter(|f| f.name != "name" && f.renders_input())
        {
            let edit = old
                .iter()
                .position(|(name, _)| name == &field.name)
                .map(|index| old.remove(index).1)
                .unwrap_or_else(|| TextEdit::new(String::new()));
            next.push((field.name.clone(), edit));
        }
        self.optional = next;
        self.definition = fields;
    }

    pub fn set_name(&mut self, name: impl Into<String>) {
        self.name = TextEdit::new(name.into());
    }

    pub fn set_optional(&mut self, field: &str, value: impl Into<String>) {
        let edit = self.optional_edit(field);
        *edit = TextEdit::new(value.into());
    }

    pub fn create(&mut self) {
        if !self.can_create() {
            return;
        }
        let mut input: Vec<(String, String)> =
            vec![("name".to_string(), self.name.text.trim().to_string())];
        for field in self.visible_fields() {
            let value = self.optional_value(&field.name);
            if !value.trim().is_empty() {
                input.push((field.name.clone(), value.trim().to_string()));
            }
        }
        self.running = true;
        self.error = None;
        self.execute_requests.push(AdminCreateExecuteRequest {
            db_session_id: self.config.db_session_id.clone(),
            command: self.config.command.clone(),
            input,
            database: self.config.database.clone(),
        });
    }

    pub fn execute_succeeded(&mut self) {
        let created = self.name.text.trim().to_string();
        self.reset_form();
        self.created_names.push(created);
        self.open = false;
        self.running = false;
    }

    pub fn execute_failed(&mut self, message: impl Into<String>) {
        self.error = Some(message.into());
        self.running = false;
    }
}
