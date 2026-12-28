//! Snippet prefix and template validation for add, edit and duplicate operations.

use rune::TextEdit;

use crate::components::sql_editor::snippets::types::SqlSnippetItem;
use crate::i18n::t;

pub use datazen_ui_api::native_legacy_snippets::valid_settings_prefix as prefix_valid;

/// The three validation errors (the React message keys).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnippetSaveError {
    PrefixInvalid,
    PrefixDuplicate,
    TemplateRequired,
}

impl SnippetSaveError {
    /// The message key the React `setError(t(...))` spells.
    pub fn message_key(self) -> &'static str {
        match self {
            Self::PrefixInvalid => "query.snippets.prefixInvalid",
            Self::PrefixDuplicate => "query.snippets.prefixDuplicate",
            Self::TemplateRequired => "query.snippets.templateRequired",
        }
    }
}

/// The dialog's state: the open flag, the three-field draft and the
/// validation error.
#[derive(Clone, Default, PartialEq)]
pub struct SnippetEditDialogState {
    pub open: bool,
    pub prefix: TextEdit,
    pub description: TextEdit,
    pub template: TextEdit,
    pub error: Option<SnippetSaveError>,
}

impl std::fmt::Debug for SnippetEditDialogState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SnippetEditDialogState")
            .field("open", &self.open)
            .field("prefix", &self.prefix.text)
            .field("description", &self.description.text)
            .field("template", &self.template.text)
            .field("error", &self.error)
            .finish()
    }
}

impl SnippetEditDialogState {
    pub fn new() -> Self {
        Self::default()
    }

    /// The `useEffect` seed: open (re)seeds the draft; the error
    /// always resets.
    pub fn seed(&mut self, open: bool, snippet: Option<&SqlSnippetItem>, is_duplicate: bool) {
        self.open = open;
        if !open {
            return;
        }
        match snippet {
            Some(snippet) => {
                let prefix = if is_duplicate {
                    format!("{}_copy", snippet.prefix)
                } else {
                    snippet.prefix.clone()
                };
                self.prefix = TextEdit::new(prefix);
                // `resolvedDesc === descriptionKey ? descriptionKey :
                // resolvedDesc` — a key that resolves seeds the
                // resolved text; one that does not seeds the key
                // itself (a raw imported snippet).
                let resolved = t(&snippet.description_key);
                self.description = TextEdit::new(resolved.to_owned());
                self.template = TextEdit::new(snippet.template.clone());
            }
            None => {
                self.prefix = TextEdit::default();
                self.description = TextEdit::default();
                self.template = TextEdit::default();
            }
        }
        self.error = None;
    }

    /// The validation chain alone (the same three errors in the
    /// same order; the error lands in the draft either way) — the
    /// host's gate before it mints a fresh id.
    pub fn validate(
        &mut self,
        edited_id: Option<&str>,
        existing_prefixes: &[String],
    ) -> Result<(), SnippetSaveError> {
        let _ = edited_id;
        let trimmed_prefix = self.prefix.text.trim().to_owned();
        let trimmed_template = self.template.text.trim().to_owned();

        if trimmed_prefix.is_empty() || !prefix_valid(&trimmed_prefix) {
            self.error = Some(SnippetSaveError::PrefixInvalid);
            return Err(SnippetSaveError::PrefixInvalid);
        }
        let lower = trimmed_prefix.to_lowercase();
        if existing_prefixes.iter().any(|p| p.to_lowercase() == lower) {
            self.error = Some(SnippetSaveError::PrefixDuplicate);
            return Err(SnippetSaveError::PrefixDuplicate);
        }
        if trimmed_template.is_empty() {
            self.error = Some(SnippetSaveError::TemplateRequired);
            return Err(SnippetSaveError::TemplateRequired);
        }
        Ok(())
    }

    /// `handleSave`'s validation chain and the item build. The
    /// `edited_id` is the snippet being edited's id (kept); the
    /// `fresh_id` mints the new identity an add/duplicate takes
    /// (React's `crypto.randomUUID`) and only runs once the
    /// validation has passed — a refused save never consumes one.
    pub fn save(
        &mut self,
        edited_id: Option<&str>,
        fresh_id: impl FnOnce() -> String,
        existing_prefixes: &[String],
    ) -> Result<SqlSnippetItem, SnippetSaveError> {
        self.validate(edited_id, existing_prefixes)?;
        let trimmed_prefix = self.prefix.text.trim().to_owned();
        let trimmed_template = self.template.text.trim().to_owned();

        let item = SqlSnippetItem {
            id: edited_id.map(str::to_owned).unwrap_or_else(fresh_id),
            prefix: trimmed_prefix.clone(),
            description_key: {
                let trimmed = self.description.text.trim().to_owned();
                if trimmed.is_empty() {
                    trimmed_prefix
                } else {
                    trimmed
                }
            },
            template: trimmed_template,
        };
        // React never clears the error on success — the dialog closes
        // (unmounts) and the next open's seed resets it; the port
        // keeps the same survival (unobserved while closed).
        Ok(item)
    }

    /// An edit clears the error (the prefix/template onChange arms).
    pub fn clear_error(&mut self) {
        self.error = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snippet() -> SqlSnippetItem {
        SqlSnippetItem {
            id: "snip-1".to_owned(),
            prefix: "sel*".to_owned(),
            description_key: "query.editor.snippet.selectAll".to_owned(),
            template: "SELECT * FROM ${1:t};".to_owned(),
        }
    }

    #[test]
    fn the_prefix_regex_is_the_react_one() {
        assert!(prefix_valid("sel*"));
        assert!(prefix_valid("a"));
        assert!(prefix_valid("_under_score9"));
        assert!(!prefix_valid(""), "empty");
        assert!(!prefix_valid("1abc"), "starts with a digit");
        assert!(!prefix_valid("a-b"), "hyphen not allowed");
        assert!(!prefix_valid("a b"), "space not allowed");
        assert!(!prefix_valid("*abc"), "leading star not allowed");
    }

    #[test]
    fn the_seed_follows_the_mode() {
        let mut state = SnippetEditDialogState::new();
        // An add clears.
        state.seed(true, None, false);
        assert!(state.open);
        assert_eq!(state.prefix.text, "");
        assert!(state.error.is_none());
        // An edit seeds verbatim.
        state.seed(true, Some(&snippet()), false);
        assert_eq!(state.prefix.text, "sel*");
        assert_eq!(state.template.text, "SELECT * FROM ${1:t};");
        // A duplicate gets the _copy prefix.
        state.seed(true, Some(&snippet()), true);
        assert_eq!(state.prefix.text, "sel*_copy");
        // Closing keeps the draft (the dialog unmounts; the next open
        // reseeds).
        state.seed(false, Some(&snippet()), false);
        assert!(!state.open);
    }

    #[test]
    fn the_save_validates_in_order() {
        let mut state = SnippetEditDialogState::new();
        state.seed(true, None, false);
        // Empty prefix.
        assert_eq!(
            state.save(None, || "fresh".to_owned(), &[]),
            Err(SnippetSaveError::PrefixInvalid)
        );
        assert_eq!(state.error, Some(SnippetSaveError::PrefixInvalid));
        // An invalid shape.
        state.prefix = TextEdit::new("1bad".to_owned());
        assert_eq!(
            state.save(None, || "fresh".to_owned(), &[]),
            Err(SnippetSaveError::PrefixInvalid)
        );
        // A duplicate (case-insensitive).
        state.prefix = TextEdit::new("SEL*".to_owned());
        assert_eq!(
            state.save(None, || "fresh".to_owned(), &["sel*".to_owned()]),
            Err(SnippetSaveError::PrefixDuplicate)
        );
        // An empty template.
        state.prefix = TextEdit::new("nuevo*".to_owned());
        state.template = TextEdit::new("   ".to_owned());
        assert_eq!(
            state.save(None, || "fresh".to_owned(), &[]),
            Err(SnippetSaveError::TemplateRequired)
        );
    }

    #[test]
    fn the_save_builds_the_item() {
        let mut state = SnippetEditDialogState::new();
        state.seed(true, Some(&snippet()), false);
        state.prefix = TextEdit::new("  nuevo*  ".to_owned());
        state.description = TextEdit::new("  ".to_owned());
        state.template = TextEdit::new("  SELECT 1;  ".to_owned());
        // The description falls back to the trimmed prefix.
        let item = state
            .save(Some("snip-1"), || "fresh".to_owned(), &[])
            .unwrap();
        assert_eq!(item.id, "snip-1", "the edited id is kept");
        assert_eq!(item.prefix, "nuevo*");
        assert_eq!(item.description_key, "nuevo*");
        assert_eq!(item.template, "SELECT 1;");
        // An add takes the fresh id.
        let item = state.save(None, || "fresh-2".to_owned(), &[]).unwrap();
        assert_eq!(item.id, "fresh-2");
        // A kept description.
        state.description = TextEdit::new(" my desc ".to_owned());
        let item = state.save(None, || "fresh-3".to_owned(), &[]).unwrap();
        assert_eq!(item.description_key, "my desc");
    }
}
