use crate::ui::layout;
use crate::ui::typography::KitText;
use std::collections::BTreeMap;

use datazen_ui_api::{
    get_param_label, is_sensitive_param_name, parse_sql_param_occurrences, parse_sql_params,
    substitute_sql_params, ParamValue, SqlParamDialectPolicy,
};
use rune::{text, El, Key, Mods, TextEdit, TextStyle};

use crate::{state_def::AppState, support::sql_dialects::dialect_profile::builtin_dialect_profile};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PreparedQuerySql {
    pub(crate) sql: String,
    pub(crate) history_sql: Option<String>,
    pub(crate) history_values: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MissingParameter {
    pub(crate) label: String,
}

pub(crate) fn panel(state: &AppState, dark: bool) -> Option<El> {
    let policy = parameter_policy(state);
    let params = parse_sql_params(state.query.active_editor.sql.doc(), Some(&policy));
    if params.is_empty() {
        return None;
    }

    let kit = crate::ui::kit::kit(dark);
    let mut controls = layout::full_row("sql-bind-param-controls")
        .flex_wrap()
        .center_y()
        .gap(4.0)
        .px(9.0)
        .py(4.0)
        .child(
            kit.muted_text(
                format!("{}:", crate::i18n::t("query.params").to_uppercase()),
                TextStyle::new(12.0, 600.0).tracking(0.68),
            )
            .mr(4.0),
        );

    for param in params {
        let stable_id = param.stable_id.clone();
        let label = get_param_label(&param);
        let sensitive = is_sensitive_param_name(&param.name.to_ascii_lowercase());
        let mut preview = state
            .query
            .active_editor
            .bind_param_edits
            .get(&stable_id)
            .cloned()
            .unwrap_or_else(|| TextEdit::new(String::new()));
        if sensitive {
            preview.set_secure(true);
        }
        let edit_for_state = preview.clone();
        let edit_id = stable_id.clone();
        let key_id = stable_id.clone();
        let mut field =
            crate::ui::field::TextField::standard(format!("sql-bind-param-{stable_id}"), &preview)
                .width(112.0)
                .height(24.0)
                .text_style(TextStyle::new(12.0, 400.0))
                .placeholder(crate::i18n::t("query.paramValue"))
                .label(label.clone());
        if sensitive {
            field = field.secure();
        }
        let input = field
            .on_edit(move |state: &mut AppState| {
                let edit = state
                    .query
                    .active_editor
                    .bind_param_edits
                    .entry(edit_id.clone())
                    .or_insert_with(|| edit_for_state.clone());
                if sensitive {
                    edit.set_secure(true);
                }
                edit
            })
            .on_key(move |state: &mut AppState, event, _tx| {
                if event.mods != Mods::default() {
                    return false;
                }
                let history_len = state
                    .query
                    .query_editor_tabs
                    .bind_param_history
                    .get(&key_id)
                    .map_or(0, Vec::len);
                if history_len == 0 {
                    return false;
                }
                match &event.key {
                    Key::Down => {
                        if state
                            .query
                            .query_editor_tabs
                            .bind_param_history_open
                            .as_deref()
                            == Some(key_id.as_str())
                        {
                            state.query.query_editor_tabs.bind_param_history_index =
                                (state.query.query_editor_tabs.bind_param_history_index + 1)
                                    % history_len;
                        } else {
                            state.query.query_editor_tabs.bind_param_history_open =
                                Some(key_id.clone());
                            state.query.query_editor_tabs.bind_param_history_index = 0;
                        }
                        true
                    }
                    Key::Up => {
                        if state
                            .query
                            .query_editor_tabs
                            .bind_param_history_open
                            .as_deref()
                            == Some(key_id.as_str())
                        {
                            state.query.query_editor_tabs.bind_param_history_index = state
                                .query
                                .query_editor_tabs
                                .bind_param_history_index
                                .checked_sub(1)
                                .unwrap_or(history_len - 1);
                        } else {
                            state.query.query_editor_tabs.bind_param_history_open =
                                Some(key_id.clone());
                            state.query.query_editor_tabs.bind_param_history_index =
                                history_len - 1;
                        }
                        true
                    }
                    Key::Enter
                        if state
                            .query
                            .query_editor_tabs
                            .bind_param_history_open
                            .as_deref()
                            == Some(key_id.as_str()) =>
                    {
                        let value = state
                            .query
                            .query_editor_tabs
                            .bind_param_history
                            .get(&key_id)
                            .and_then(|entries| {
                                entries.get(state.query.query_editor_tabs.bind_param_history_index)
                            })
                            .cloned();
                        if let Some(value) = value {
                            if let Some(edit) =
                                state.query.active_editor.bind_param_edits.get_mut(&key_id)
                            {
                                edit.replace_text(value);
                            }
                        }
                        state.query.query_editor_tabs.bind_param_history_open = None;
                        true
                    }
                    Key::Escape
                        if state
                            .query
                            .query_editor_tabs
                            .bind_param_history_open
                            .as_deref()
                            == Some(key_id.as_str()) =>
                    {
                        state.query.query_editor_tabs.bind_param_history_open = None;
                        true
                    }
                    _ => false,
                }
            })
            .build(dark);
        controls = controls.child(
            layout::control_group(format!("sql-bind-param-row-{stable_id}"), 4.0)
                .child(text(label).font(TextStyle::new(12.375, 400.0).mono()))
                .child(input),
        );
    }

    let mut panel = layout::full_column("sql-bind-params")
        .fill(kit.c.page)
        .border(1.0, kit.c.border_base)
        .child(controls);
    if let Some(history) = history_panel(state, dark) {
        panel = panel.child(history);
    }
    Some(panel)
}

fn history_panel(state: &AppState, dark: bool) -> Option<El> {
    let stable_id = state
        .query
        .query_editor_tabs
        .bind_param_history_open
        .as_ref()?;
    let entries = state
        .query
        .query_editor_tabs
        .bind_param_history
        .get(stable_id)?;
    if entries.is_empty() {
        return None;
    }

    let kit = crate::ui::kit::kit(dark);
    let mut menu = layout::stack(format!("sql-bind-param-history-{stable_id}"), 2.0)
        .px(4.0)
        .py(4.0)
        .fill(kit.c.layer_01)
        .border(1.0, kit.c.border_base)
        .role("listbox")
        .child(text(crate::i18n::t("query.editor.param.historyLabel")));
    for (index, value) in entries.iter().enumerate() {
        let id = stable_id.clone();
        let selected_value = value.clone();
        let mut item = layout::full_row(format!("sql-bind-param-history-item-{stable_id}-{index}"))
            .px(8.0)
            .py(4.0)
            .role("option")
            .focusable(true)
            .on_press(move |state: &mut AppState| {
                if let Some(edit) = state.query.active_editor.bind_param_edits.get_mut(&id) {
                    edit.replace_text(selected_value.clone());
                }
                state.query.query_editor_tabs.bind_param_history_open = None;
            })
            .child(text(value.clone()));
        if index == state.query.query_editor_tabs.bind_param_history_index {
            item = item.fill(kit.c.surface_raised);
        }
        menu = menu.child(item);
    }
    let clear_id = stable_id.clone();
    let clear = crate::ui::toolbar::ToolbarButton::<AppState>::new(
        format!("sql-bind-param-history-clear-{stable_id}"),
        crate::i18n::t("query.editor.param.clearHistory"),
    )
    .compact(true)
    .on_press(move |state| {
        state
            .query
            .query_editor_tabs
            .bind_param_history
            .remove(&clear_id);
        state.query.query_editor_tabs.bind_param_history_open = None;
        state.query.query_editor_tabs.bind_param_history_index = 0;
    })
    .build(dark);
    Some(menu.child(clear))
}

pub(crate) fn record_history(state: &mut AppState, values: &[(String, String)]) {
    for (stable_id, value) in values.iter().filter(|(_, value)| !value.is_empty()) {
        let entries = state
            .query
            .query_editor_tabs
            .bind_param_history
            .entry(stable_id.clone())
            .or_default();
        entries.retain(|existing| existing != value);
        entries.insert(0, value.clone());
        entries.truncate(5);
    }
}

fn parameter_policy(state: &AppState) -> SqlParamDialectPolicy {
    let database_type = state
        .current_desktop_profile()
        .map(|profile| profile.engine.as_str());
    parameter_policy_for_type(database_type)
}

fn parameter_policy_for_type(database_type: Option<&str>) -> SqlParamDialectPolicy {
    let resolved = database_type
        .and_then(builtin_dialect_profile)
        .map(|profile| profile.parameter_policy)
        .unwrap_or(
            crate::support::sql_dialects::dialect_profile::ParameterPolicy {
                at_named: false,
                question: false,
                dollar_positional: false,
                dollar_named: false,
                template: true,
            },
        );
    SqlParamDialectPolicy {
        enable_at: Some(resolved.at_named),
        enable_question: Some(resolved.question),
        enable_dollar_positional: Some(resolved.dollar_positional),
        enable_dollar_named: Some(resolved.dollar_named),
        enable_template: Some(resolved.template),
        filter_occurrences: None,
    }
}

pub(crate) fn prepare_for_execution(
    state: &AppState,
    target_sql: &str,
) -> Result<PreparedQuerySql, MissingParameter> {
    let policy = parameter_policy(state);
    let source = state.query.active_editor.sql.doc();
    let start = target_source_start(state, target_sql);
    prepare_sql(
        source,
        target_sql,
        start,
        &state.query.active_editor.bind_param_edits,
        &policy,
    )
}

fn target_source_start(state: &AppState, target_sql: &str) -> Option<usize> {
    if target_sql.is_empty() {
        return None;
    }
    let source = state.query.active_editor.sql.doc();
    let mut selected = state
        .query
        .active_editor
        .sql
        .selection
        .ranges()
        .iter()
        .filter(|range| range.from() < range.to());
    if let Some(range) = selected.next() {
        if selected.next().is_none() {
            if let Some(segment) = source.get(range.from()..range.to()) {
                if segment.trim() == target_sql {
                    return Some(range.from() + segment.len() - segment.trim_start().len());
                }
            }
        }
    }
    let caret = state.query.active_editor.sql.selection.main().head;
    source
        .match_indices(target_sql)
        .min_by_key(|(start, _)| start.abs_diff(caret))
        .map(|(start, _)| start)
}

fn prepare_sql(
    source_sql: &str,
    target_sql: &str,
    source_start: Option<usize>,
    edits: &BTreeMap<String, TextEdit>,
    policy: &SqlParamDialectPolicy,
) -> Result<PreparedQuerySql, MissingParameter> {
    let occurrences = parse_sql_param_occurrences(target_sql, Some(policy));
    if occurrences.is_empty() {
        return Ok(PreparedQuerySql {
            sql: target_sql.to_owned(),
            history_sql: None,
            history_values: Vec::new(),
        });
    }

    let source_occurrences = parse_sql_param_occurrences(source_sql, Some(policy));
    let source_start = source_start.or_else(|| {
        source_sql
            .match_indices(target_sql)
            .next()
            .map(|(start, _)| start)
    });
    let mut values = BTreeMap::new();
    for occurrence in &occurrences {
        let source_id = source_start
            .and_then(|start| {
                let absolute = start.checked_add(occurrence.from)?;
                source_occurrences
                    .iter()
                    .find(|source_occurrence| source_occurrence.from == absolute)
                    .map(|source_occurrence| source_occurrence.id.as_str())
            })
            .unwrap_or(occurrence.id.as_str());
        let raw = edits
            .get(source_id)
            .or_else(|| edits.get(&occurrence.id))
            .map(|edit| edit.text.clone())
            .unwrap_or_default();
        values.insert(occurrence.id.clone(), ParamValue::Str(raw));
    }

    let params = parse_sql_params(target_sql, Some(policy));
    for param in &params {
        let value = values.get(&param.stable_id);
        let is_missing = match value {
            None | Some(ParamValue::Null) => true,
            Some(ParamValue::Str(value)) => value.trim().is_empty(),
            Some(ParamValue::Bool(_) | ParamValue::Number(_)) => false,
        };
        if is_missing {
            return Err(MissingParameter {
                label: get_param_label(param),
            });
        }
    }

    let history_values = params
        .iter()
        .filter(|param| !is_sensitive_param_name(&param.name.to_ascii_lowercase()))
        .filter_map(|param| match values.get(&param.stable_id) {
            Some(ParamValue::Str(value)) if !value.is_empty() => {
                Some((param.stable_id.clone(), value.clone()))
            }
            _ => None,
        })
        .collect();
    Ok(PreparedQuerySql {
        sql: substitute_sql_params(target_sql, &values, Some(policy)),
        history_sql: Some(target_sql.to_owned()),
        history_values,
    })
}

#[cfg(test)]
mod tests {
    use super::{parameter_policy_for_type, prepare_sql};
    use datazen_ui_api::{parse_sql_param_occurrences, SqlParamDialectPolicy};
    use rune::TextEdit;
    use std::collections::BTreeMap;

    fn edit(value: &str) -> TextEdit {
        TextEdit::new(value.to_owned())
    }

    #[test]
    fn parameter_policy_matches_builtin_driver_declarations() {
        let postgres = parameter_policy_for_type(Some("postgresql"));
        assert_eq!(postgres.enable_dollar_positional, Some(true));
        assert_eq!(postgres.enable_question, Some(false));

        let sqlite = parameter_policy_for_type(Some("sqlite"));
        assert_eq!(sqlite.enable_question, Some(true));
        assert_eq!(sqlite.enable_dollar_positional, Some(false));

        let unknown = parameter_policy_for_type(Some("custom-driver"));
        assert_eq!(unknown.enable_template, Some(true));
        assert_eq!(unknown.enable_at, Some(false));
    }

    #[test]
    fn named_values_are_required_and_quoted_by_the_shared_substituter() {
        let policy = parameter_policy_for_type(Some("postgresql"));
        let source = "SELECT :name, :active";
        let occurrences = parse_sql_param_occurrences(source, Some(&policy));
        let edits = BTreeMap::from([
            (occurrences[0].id.clone(), edit("O'Reilly")),
            (occurrences[1].id.clone(), edit("true")),
        ]);
        let prepared = prepare_sql(source, source, Some(0), &edits, &policy)
            .expect("provided parameter values should be prepared");
        assert_eq!(prepared.sql, "SELECT 'O''Reilly', TRUE");
        assert_eq!(prepared.history_sql.as_deref(), Some(source));

        let missing = prepare_sql(
            "SELECT :name",
            "SELECT :name",
            Some(0),
            &BTreeMap::new(),
            &policy,
        )
        .expect_err("missing values must be blocked before execution");
        assert_eq!(missing.label, ":name");
    }

    #[test]
    fn selected_positional_statement_uses_its_document_value() {
        let policy = parameter_policy_for_type(Some("sqlite"));
        let source = "SELECT ?; SELECT ?";
        let target = "SELECT ?";
        let second_start = source.rfind(target).expect("second statement");
        let source_occurrences = parse_sql_param_occurrences(source, Some(&policy));
        assert_eq!(source_occurrences.len(), 2);
        let edits = BTreeMap::from([
            (source_occurrences[0].id.clone(), edit("1")),
            (source_occurrences[1].id.clone(), edit("42")),
        ]);
        let prepared = prepare_sql(source, target, Some(second_start), &edits, &policy)
            .expect("the selected positional parameter should resolve");
        assert_eq!(prepared.sql, "SELECT 42");
        assert_eq!(prepared.history_sql.as_deref(), Some(target));
    }

    #[test]
    fn sensitive_values_are_redacted_from_query_history() {
        let policy = parameter_policy_for_type(Some("postgresql"));
        let source = "SELECT :token";
        let occurrences = parse_sql_param_occurrences(source, Some(&policy));
        let edits = BTreeMap::from([(occurrences[0].id.clone(), edit("opaque-value"))]);
        let prepared = prepare_sql(source, source, Some(0), &edits, &policy)
            .expect("a supplied secret should still execute");
        assert_eq!(prepared.sql, "SELECT 'opaque-value'");
        assert_eq!(prepared.history_sql.as_deref(), Some(source));
    }

    #[test]
    fn no_parameters_leave_sql_unchanged() {
        let prepared = prepare_sql(
            "SELECT 1",
            "SELECT 1",
            Some(0),
            &BTreeMap::new(),
            &SqlParamDialectPolicy::default(),
        )
        .expect("plain SQL has no missing values");
        assert_eq!(prepared.sql, "SELECT 1");
        assert_eq!(prepared.history_sql, None);
    }
}
