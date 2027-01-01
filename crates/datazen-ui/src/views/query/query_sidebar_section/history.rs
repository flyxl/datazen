//! Typed history grouping and painted controls of the mounted query library.

use super::{HistoryScope, HISTORY_SEARCH_KEY, SCOPE_ALL_KEY, SCOPE_CURRENT_KEY};
use crate::ui::prelude::*;
use datazen_ui_api::{
    ToolbarQueryHistoryEffectiveScope, ToolbarQueryHistoryEntry, ToolbarQueryHistorySearchPage,
};

const UNKNOWN_DB_KEY: &str = "__unknown_db__";

/// References to the actual delivered rows and their original page indices.
/// No SQL, database, timestamp or ID is copied into a second view model.
pub(crate) struct HistorySection<'a> {
    key: &'a str,
    pub label: Option<&'a str>,
    pub items: Vec<(usize, &'a ToolbarQueryHistoryEntry)>,
}

fn group_history<'a>(
    entries: &'a [ToolbarQueryHistoryEntry],
    unknown_label: &'a str,
) -> Vec<HistorySection<'a>> {
    let mut groups: Vec<HistorySection<'a>> = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let key = entry
            .record
            .database
            .as_deref()
            .map(str::trim)
            .filter(|db| !db.is_empty())
            .unwrap_or(UNKNOWN_DB_KEY);
        match groups.iter_mut().find(|group| group.key == key) {
            Some(group) => group.items.push((index, entry)),
            None => groups.push(HistorySection {
                key,
                label: Some(if key == UNKNOWN_DB_KEY {
                    unknown_label
                } else {
                    key
                }),
                items: vec![(index, entry)],
            }),
        }
    }
    // Preserve the first entry's timestamp and stable group order on ties.
    let newest = |group: &HistorySection<'_>| {
        group.items.first().and_then(|(_, entry)| {
            crate::support::formatters::parse_zoned_instant(&entry.record.executed_at)
        })
    };
    groups.sort_by(|a, b| newest(b).cmp(&newest(a)));
    groups
}

fn find_group(groups: &[HistorySection<'_>], database: Option<&str>) -> Option<usize> {
    let key = database?.trim();
    if key.is_empty() {
        return None;
    }
    groups.iter().position(|group| group.key == key)
}

/// The legacy adapter returns a bounded, unfiltered snapshot; scope/search
/// remain the same local rules as before, but consume one borrowed grouping.
pub(crate) fn legacy_sections<'a>(
    entries: &'a [ToolbarQueryHistoryEntry],
    database: Option<&str>,
    scope: HistoryScope,
    search: &str,
    unknown_label: &'a str,
) -> (Vec<HistorySection<'a>>, bool) {
    let mut groups = group_history(entries, unknown_label);
    let fallback = if scope == HistoryScope::Current {
        if let Some(index) = find_group(&groups, database) {
            groups.swap(0, index);
            groups.truncate(1);
            groups[0].label = None;
            false
        } else {
            true
        }
    } else {
        false
    };
    let needle = search.trim().to_lowercase();
    if !needle.is_empty() {
        for group in &mut groups {
            group
                .items
                .retain(|(_, entry)| entry.record.sql.to_lowercase().contains(&needle));
        }
    }
    (groups, fallback)
}

/// The typed worker already applied the full-range scope/search. Preserve
/// its exact group ordering and database membership; do not locally refilter.
pub(crate) fn searched_sections<'a>(
    page: &'a ToolbarQueryHistorySearchPage,
    unknown_label: &'a str,
) -> Vec<HistorySection<'a>> {
    match &page.effective_scope {
        ToolbarQueryHistoryEffectiveScope::Current(database) => vec![HistorySection {
            key: database,
            label: None,
            items: page.entries.iter().enumerate().collect(),
        }],
        ToolbarQueryHistoryEffectiveScope::All
        | ToolbarQueryHistoryEffectiveScope::AllBecauseCurrentAbsent => page
            .groups
            .iter()
            .map(|group| {
                let label = group.database.as_deref().unwrap_or(unknown_label);
                HistorySection {
                    key: group.database.as_deref().unwrap_or(UNKNOWN_DB_KEY),
                    label: Some(label),
                    items: page
                        .entries
                        .iter()
                        .enumerate()
                        .filter(|(_, entry)| entry.record.database == group.database)
                        .collect(),
                }
            })
            .collect(),
    }
}

pub(crate) fn search_row<S: 'static>(
    search: &rune::TextEdit,
    search_edit: impl for<'b> Fn(&'b mut S) -> &'b mut rune::TextEdit + 'static,
    dark: bool,
) -> El {
    let k = kit(dark);
    let field = TextField::standard(HISTORY_SEARCH_KEY, search)
        .height(30.0)
        .grow()
        .pad_x(8.0)
        .text_style(k.ty.text_small)
        .placeholder(t("query.searchHistory"))
        .on_edit(move |s: &mut S| search_edit(s));
    layout::flexible_row("query-history-search-row")
        .gap(8.0)
        .px(8.0)
        .py(6.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .child(field.build(dark))
}

pub(crate) fn scope_row<S: 'static>(
    scope: HistoryScope,
    on_scope: impl Fn(&mut S, HistoryScope) + Clone + 'static,
    dark: bool,
) -> El {
    let k = kit(dark);
    let current = scope == HistoryScope::Current;
    let make = |key: &str, label: &str, active: bool, scope: HistoryScope| {
        let mut button = crate::ui::button::action(key.to_owned(), label.to_owned())
            .h(20.0)
            .shrink()
            .center_y()
            .px(8.0)
            .radius(crate::ui::BUTTON_RADIUS)
            .checked(active)
            .child(
                text(label.to_owned())
                    .font(k.ty.text_xsmall)
                    .color(if active {
                        k.c.submit_fg
                    } else {
                        k.c.text_muted
                    }),
            );
        button = if active {
            button.fill(k.c.bg_accent)
        } else {
            button.border(1.0, k.c.border_base).hover(k.c.hover)
        };
        let callback = on_scope.clone();
        button.on_press(move |s: &mut S| callback(s, scope))
    };
    layout::flexible_row("query-history-scope-row")
        .flex_wrap()
        .gap(4.0)
        .px(8.0)
        .py(7.5)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .child(make(
            SCOPE_CURRENT_KEY,
            t("query.historyScopeCurrent"),
            current,
            HistoryScope::Current,
        ))
        .child(make(
            SCOPE_ALL_KEY,
            t("query.historyScopeAll"),
            !current,
            HistoryScope::All,
        ))
}

/// Actual mounted History row body; the caller owns row identity and actions.
pub(crate) fn history_entry_content(
    sql: &str,
    success: bool,
    metadata: &[String],
    section_at: usize,
    item_at: usize,
    dark: bool,
) -> El {
    let k = kit(dark);
    col()
        .fit_width()
        .gap(4.0)
        .px(12.0)
        .py(8.0)
        .pb(9.0)
        .child(
            text(sql.to_owned())
                .key(format!("history-sql-{section_at}-{item_at}"))
                .font(rune::TextStyle::new(12.0, 400.0).mono().lh(16.0))
                .color(k.c.text_weak)
                .truncate()
                .fit_width(),
        )
        .child(
            layout::flexible_row(format!("history-meta-{section_at}-{item_at}"))
                .flex_wrap()
                .gap(8.0)
                .center_y()
                .child(
                    text(if success {
                        t("common.success")
                    } else {
                        t("common.failed")
                    })
                    .key(format!("history-status-{section_at}-{item_at}"))
                    .font(rune::TextStyle::new(11.0, 400.0).lh(16.0))
                    .color(if success {
                        k.c.success.fg
                    } else {
                        k.c.danger.fg
                    }),
                )
                .children(metadata.iter().enumerate().map(|(part, value)| {
                    k.muted_text(value.clone(), rune::TextStyle::new(11.0, 400.0).lh(16.0))
                        .key(format!("history-time-{section_at}-{item_at}-{part}"))
                        .min_w(0.0)
                        .wrap()
                })),
        )
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
}

#[cfg(test)]
mod tests;
