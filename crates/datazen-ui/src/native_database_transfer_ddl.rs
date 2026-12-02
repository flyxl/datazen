use std::collections::BTreeMap;

use datazen_ui_api::native_database_transfer::{Reviewed, StatementKind};
use rune::TextEdit;

#[derive(Default)]
pub(crate) struct DdlDrafts {
    editors: BTreeMap<String, DdlDraft>,
    pub dirty: bool,
    pub execute_after_review: bool,
    pub last_edited: Option<String>,
    pub rejected_source: Option<String>,
}

struct DdlDraft {
    target: String,
    generated: Option<String>,
    edit: TextEdit,
}

impl DdlDrafts {
    pub fn seed(&mut self, review: &Reviewed) {
        self.dirty = false;
        for statement in &review.statements {
            if statement.kind != StatementKind::CreateTable {
                continue;
            }
            let draft = self
                .editors
                .entry(statement.source.clone())
                .or_insert_with(|| DdlDraft {
                    target: statement.target.clone(),
                    generated: Some(statement.sql.clone()),
                    edit: TextEdit::new(&statement.sql),
                });
            if draft.target != statement.target
                || draft.generated.as_ref() == Some(&draft.edit.text)
            {
                *draft = DdlDraft {
                    target: statement.target.clone(),
                    generated: Some(statement.sql.clone()),
                    edit: TextEdit::new(&statement.sql),
                };
            } else {
                draft.generated = Some(statement.sql.clone());
                self.dirty |= draft.generated.as_ref() != Some(&draft.edit.text);
            }
        }
    }

    pub fn load(&mut self, source: &str, target: &str, ddl: &str) {
        self.editors.insert(
            source.to_owned(),
            DdlDraft {
                target: target.to_owned(),
                generated: None,
                edit: TextEdit::new(ddl),
            },
        );
    }

    pub fn discard(&mut self, source: &str) {
        self.editors.remove(source);
    }

    pub fn editor(&self, source: &str) -> Option<&TextEdit> {
        self.editors.get(source).map(|draft| &draft.edit)
    }

    pub fn editor_mut(&mut self, source: &str) -> &mut TextEdit {
        &mut self
            .editors
            .entry(source.to_owned())
            .or_insert_with(|| DdlDraft {
                target: String::new(),
                generated: None,
                edit: TextEdit::new(""),
            })
            .edit
    }

    pub fn override_for(&self, source: &str, target: &str) -> Option<&str> {
        let draft = self.editors.get(source)?;
        (draft.target == target && draft.generated.as_ref() != Some(&draft.edit.text))
            .then_some(draft.edit.text.as_str())
    }
}

pub(crate) fn editor_key(source: &str) -> String {
    format!("data-transfer-ddl-editor-{source}")
}
