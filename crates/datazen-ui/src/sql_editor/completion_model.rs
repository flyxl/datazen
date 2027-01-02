use crate::components::sql_editor::completion::SqlCompletionDialect;
use datazen_ui_api::NativeEditorCompletionQuotePolicy;

use super::function_completion::{self, FunctionApplications};
use super::model::{starts_with_ignore_ascii_case, word_start, SqlEditor, COMPLETION_LIMIT, KEYWORDS};

/// Catalog candidates are tied to one query tab, accepted live session,
/// and exact target database (including an explicit database override).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CompletionScope {
    pub tab_id: u32,
    pub session_generation: u32,
    pub target: datazen_ui_api::NativeQueryDatabase,
}

/// The in-canvas completion: the exact original range and its candidates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Completion {
    start: usize,
    prefix: String,
    items: Vec<String>,
    function_applications: FunctionApplications,
    selected: usize,
    scope: Option<CompletionScope>,
    alias_serial: Option<u64>,
}

impl SqlEditor {
    /// The completion candidates, newest refresh; empty when closed.
    pub fn completion_items(&self) -> &[String] {
        self.completion
            .as_ref()
            .map(|c| c.items.as_slice())
            .unwrap_or(&[])
    }

    /// Which completion item is highlighted.
    pub fn completion_selected(&self) -> usize {
        self.completion.as_ref().map(|c| c.selected).unwrap_or(0)
    }

    pub(super) fn completion_detail(&self, index: usize) -> Option<&str> {
        let completion = self.completion.as_ref()?;
        let label = completion.items.get(index)?;
        let entry = completion.function_applications.get(label)?;
        (!entry.detail.is_empty()).then_some(entry.detail.as_str())
    }

    pub(crate) fn alias_completion_serial(&self) -> Option<u64> {
        self.completion
            .as_ref()
            .and_then(|popup| popup.alias_serial)
    }

    pub(crate) fn show_alias_columns(
        &mut self,
        serial: u64,
        scope: CompletionScope,
        start: usize,
        prefix: &str,
        columns: Vec<String>,
        policy: NativeEditorCompletionQuotePolicy,
        table_prefix: Option<&str>,
    ) {
        let matching = columns
            .into_iter()
            .filter(|name| !name.is_empty() && starts_with_ignore_ascii_case(name, prefix));
        let items = super::from_completion::catalog_items(
            matching,
            Some((policy, &SqlCompletionDialect::catalog())),
            |name, quote| match table_prefix {
                Some(prefix) => format!("{prefix}.{}", quote(name)),
                None => quote(name),
            },
        );
        self.completion = (!items.is_empty()).then(|| Completion {
            start,
            prefix: prefix.to_owned(),
            items,
            selected: 0,
            scope: Some(scope),
            function_applications: FunctionApplications::new(),
            alias_serial: Some(serial),
        });
    }

    pub(crate) fn completion_scope(&self) -> Option<&CompletionScope> {
        self.completion.as_ref()?.scope.as_ref()
    }

    pub(crate) fn clear_catalog_completion(&mut self) {
        if self.completion_scope().is_some() {
            self.completion_close();
        }
    }

    pub fn has_completion(&self) -> bool {
        self.completion.is_some()
    }
    pub fn completion_down(&mut self) {
        if let Some(completion) = &mut self.completion {
            completion.selected = (completion.selected + 1) % completion.items.len();
        }
    }

    pub fn completion_up(&mut self) {
        if let Some(completion) = &mut self.completion {
            completion.selected =
                (completion.selected + completion.items.len() - 1) % completion.items.len();
        }
    }

    pub fn completion_close(&mut self) {
        self.completion = None;
    }

    /// Insert the highlighted completion over its prefix.
    pub fn completion_accept(&mut self) {
        self.try_accept_completion();
    }

    /// Whether a still-applicable completion handled the key.
    pub(super) fn try_accept_completion(&mut self) -> bool {
        self.try_accept_completion_index(self.completion_selected())
    }

    /// Insert completion item `index` over the prefix (the canvas list's click).
    pub fn completion_accept_index(&mut self, index: usize) {
        self.try_accept_completion_index(index);
    }

    fn try_accept_completion_index(&mut self, index: usize) -> bool {
        let Some(completion) = self.completion.take() else {
            return false;
        };
        let Some(word) = completion.items.get(index) else {
            return false;
        };
        let function = completion.function_applications.get(word);
        let caret = self.selection.main();
        if caret.anchor != caret.head
            || ((completion.scope.is_some() || function.is_some()) && self.selection.len() != 1)
            || self.composition().is_some()
            || self.document.text.get(completion.start..caret.head)
                != Some(completion.prefix.as_str())
            || (function.is_some()
                && !function_completion::plain_select_expression(
                    &self.document.text,
                    completion.start,
                    &completion.prefix,
                ))
        {
            return false;
        }
        let insert = function.map_or(word.as_str(), |entry| entry.apply.as_str());
        self.push_history();
        self.apply_change(completion.start, caret.head, insert);
        true
    }

    /// Rebuild the completion from the word at the caret; close it when nothing matches.
    pub fn refresh_completion(&mut self) {
        self.refresh_completion_sources(false);
    }

    pub(super) fn refresh_completion_sources(&mut self, query: bool) {
        self.refresh_completion_for_trigger(query, false);
    }

    fn refresh_completion_for_trigger(&mut self, query: bool, explicit: bool) {
        let caret = self.selection.main();
        let head = caret.head;
        let start = word_start(&self.document.text, head);
        let prefix = &self.document.text[start..head];
        if (prefix.is_empty() && !(explicit && self.document.text.trim().is_empty()))
            || !prefix.bytes().all(|byte| byte.is_ascii_alphabetic())
        {
            self.completion = None;
            return;
        }
        let mut items: Vec<String> = KEYWORDS
            .iter()
            .filter(|keyword| starts_with_ignore_ascii_case(keyword, prefix))
            .take(COMPLETION_LIMIT)
            .map(|keyword| (*keyword).to_owned())
            .collect();
        let function_applications = if query
            && self.selection.len() == 1
            && caret.anchor == head
            && self.composition().is_none()
        {
            function_completion::applications(&self.document.text, start, prefix)
        } else {
            FunctionApplications::new()
        };
        for label in function_applications.keys() {
            if items.len() < COMPLETION_LIMIT && !items.contains(label) {
                items.push(label.clone());
            }
        }
        self.completion = if items.is_empty() {
            None
        } else {
            Some(Completion {
                start,
                prefix: prefix.to_owned(),
                items,
                function_applications,
                selected: 0,
                scope: None,
                alias_serial: None,
            })
        };
    }

    /// Replace the ordinary keyword popup only if this exact native catalog can
    /// actually offer a relation in a supported FROM or JOIN position.
    #[cfg(test)]
    pub(crate) fn refresh_from_catalog(
        &mut self,
        scope: CompletionScope,
        catalog: &datazen_ui_api::Catalog,
    ) {
        self.refresh_from_catalog_with_policy(scope, catalog, None);
    }

    #[cfg(test)]
    pub(crate) fn request_completion(
        &mut self,
        from: Option<(CompletionScope, &datazen_ui_api::Catalog)>,
    ) {
        self.request_completion_with_policy(from, None);
    }

    pub(crate) fn refresh_from_catalog_with_policy(
        &mut self,
        scope: CompletionScope,
        catalog: &datazen_ui_api::Catalog,
        policy: Option<NativeEditorCompletionQuotePolicy>,
    ) {
        let caret = self.selection.main();
        if self.selection.len() != 1 || caret.anchor != caret.head || self.composition().is_some() {
            return;
        }
        let Some((start, prefix)) =
            super::from_completion::from_prefix(&self.document.text, caret.head, false)
        else {
            return;
        };
        if let Some(completion) = catalog_completion(scope, catalog, start, prefix, policy) {
            self.completion = Some(completion);
        }
    }

    /// Start (not accept) a manual completion. A known relation position
    /// never falls back to guessed tables or to a different database.
    pub(crate) fn request_completion_with_policy(
        &mut self,
        from: Option<(CompletionScope, &datazen_ui_api::Catalog)>,
        policy: Option<NativeEditorCompletionQuotePolicy>,
    ) {
        let caret = self.selection.main();
        if self.selection.len() != 1 || caret.anchor != caret.head || self.composition().is_some() {
            return;
        }
        if let Some((start, prefix)) =
            super::from_completion::from_prefix(&self.document.text, caret.head, true)
        {
            self.completion = from.and_then(|(scope, catalog)| {
                catalog_completion(scope, catalog, start, prefix, policy)
            });
            return;
        }
        let Some(before) = self.document.text.get(..caret.head) else {
            return;
        };
        let Some(after) = self.document.text.get(caret.head..) else {
            return;
        };
        // Keep the independent keyword source conservative: no explicit
        // guesses inside quoted/comment/qualified input or mid-identifier.
        if before.contains(['\'', '"', '`', '#', '$', '[', ']', '\\', '.'])
            || before.contains("--")
            || before.contains("/*")
            || after
                .chars()
                .next()
                .is_some_and(super::from_completion::identifier_continuation)
        {
            self.completion_close();
            return;
        }
        self.refresh_completion_for_trigger(true, true);
    }
}

fn catalog_completion(
    scope: CompletionScope,
    catalog: &datazen_ui_api::Catalog,
    start: usize,
    prefix: &str,
    policy: Option<NativeEditorCompletionQuotePolicy>,
) -> Option<Completion> {
    let dialect = SqlCompletionDialect::catalog();
    let items = super::from_completion::relations_with_policy(
        catalog,
        &scope.target.database,
        prefix,
        policy.map(|value| (value, &dialect)),
    );
    (!items.is_empty()).then(|| Completion {
        start,
        prefix: prefix.to_owned(),
        items,
        function_applications: FunctionApplications::new(),
        selected: 0,
        scope: Some(scope),
        alias_serial: None,
    })
}
