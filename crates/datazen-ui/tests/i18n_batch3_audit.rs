//! Independent audit for the T0-03 batch 3 translation sweep (`62c4e00ae`).
//!
//! The batch's own guard (`crates/datazen-ui/src/tests/i18n_sweep.rs`) skips every
//! line whose text contains a translation-call opener. That substring is also a
//! tail of `text(`, so display copy drawn through `text(...)` bypasses its
//! reverse index entirely. This audit parses the literals itself and skips only
//! the literal that really is an argument of a translation call, so `text(…)`
//! stays under the guard.
//!
//! The regression pins below are active: they assert the batch-3 gaps stay fixed
//! (explain.title, the home counts/empty states, the status bar, Columns, and the
//! generic Save/Select all/New query takeovers).

include!(concat!(env!("OUT_DIR"), "/i18n_builtin.rs"));

/// The migrated files, addressed by the same relative path the sweep uses.
const VIEWS: &[(&str, &str)] = &[
    (
        "../views/connections.rs",
        include_str!("../src/views/connections.rs"),
    ),
    ("../views/modals.rs", include_str!("../src/views/modals.rs")),
    (
        "../views/workspace.rs",
        include_str!("../src/views/workspace.rs"),
    ),
    (
        "../views/home/mcp_promo_bar.rs",
        include_str!("../src/views/home/mcp_promo_bar.rs"),
    ),
    (
        "../views/home/shortcut_footer.rs",
        include_str!("../src/views/home/shortcut_footer.rs"),
    ),
    (
        "../views/connections_home.rs",
        include_str!("../src/views/connections_home.rs"),
    ),
    (
        "../views/navigation.rs",
        include_str!("../src/views/navigation.rs"),
    ),
    ("../views/chrome.rs", include_str!("../src/views/chrome.rs")),
    (
        "../views/structure.rs",
        include_str!("../src/views/structure.rs"),
    ),
    (
        "../views/er/diagram.rs",
        include_str!("../src/views/er/diagram.rs"),
    ),
    (
        "../views/er/view.rs",
        include_str!("../src/views/er/view.rs"),
    ),
    (
        "../views/settings.rs",
        include_str!("../src/views/settings.rs"),
    ),
    (
        "../views/query_favorites.rs",
        include_str!("../src/views/query_favorites.rs"),
    ),
    (
        "../views/transfer_forms.rs",
        include_str!("../src/views/transfer_forms.rs"),
    ),
    (
        "../views/tools_ops.rs",
        include_str!("../src/views/tools_ops.rs"),
    ),
    (
        "../views/tools_sync.rs",
        include_str!("../src/views/tools_sync.rs"),
    ),
    (
        "../data_grid/view.rs",
        concat!(
            include_str!("../src/data_grid/view.rs"),
            include_str!("../src/data_grid/view/sheet.rs"),
            include_str!("../src/data_grid/view/feedback.rs"),
            include_str!("../src/data_grid/view/filters.rs"),
            include_str!("../src/data_grid/view/paging.rs"),
            include_str!("../src/data_grid/view/cells.rs"),
        ),
    ),
    (
        "../sql_editor/view.rs",
        include_str!("../src/sql_editor/view.rs"),
    ),
    ("../ui/nav.rs", include_str!("../src/ui/nav.rs")),
];

fn source(file: &str) -> &'static str {
    VIEWS
        .iter()
        .find(|(name, _)| *name == file)
        .map(|(_, source)| *source)
        .unwrap_or_else(|| panic!("{file} is not one of the swept files"))
}

/// The `//`-stripped string literals on one line, with the quote offset.
fn literals(line: &str) -> Vec<(usize, String)> {
    let bytes = line.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            break;
        }
        if bytes[i] == b'"' {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j] != b'"' {
                if bytes[j] == b'\\' {
                    j += 2;
                } else {
                    j += 1;
                }
            }
            if j < bytes.len() {
                out.push((i, line[i + 1..j].to_owned()));
                i = j + 1;
                continue;
            }
            break;
        }
        if bytes[i] == b'r' && i + 1 < bytes.len() && bytes[i + 1] == b'"' {
            let mut j = i + 2;
            while j < bytes.len() && bytes[j] != b'"' {
                j += 1;
            }
            if j < bytes.len() {
                out.push((i, line[i + 2..j].to_owned()));
                i = j + 1;
                continue;
            }
            break;
        }
        i += 1;
    }
    out
}

/// The identifier of the call whose first argument starts at `quote`.
fn call_name(line: &str, quote: usize) -> Option<&str> {
    let before = line[..quote].trim_end();
    let head = before.strip_suffix('(')?.trim_end();
    let start = head
        .rfind(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.'))
        .map_or(0, |index| index + 1);
    head[start..].rsplit('.').next()
}

/// `views/connections.rs:201` matches the runtime notice text, not a label.
fn allowed(file: &str, literal: &str) -> bool {
    file.contains("views/connections.rs") && literal == "失败"
}

#[test]
fn no_display_literal_bypasses_the_translation_table() {
    assert!(ZH_CN.len() > 3_000, "the table is missing: {}", ZH_CN.len());
    let mut failures = Vec::new();
    for (file, body) in VIEWS {
        for (index, line) in body.lines().enumerate() {
            for (quote, literal) in literals(line) {
                if literal.is_empty() {
                    continue;
                }
                let call = call_name(line, quote);
                if matches!(
                    call,
                    Some("t" | "key" | "role" | "path" | "scroll" | "icon")
                ) {
                    continue;
                }
                if allowed(file, &literal) {
                    continue;
                }
                if let Some((key, _)) = ZH_CN.iter().find(|(_, value)| *value == literal.as_str()) {
                    failures.push(format!(
                        "{file}:{}: \"{literal}\" 可用 key \"{key}\"",
                        index + 1
                    ));
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} display literal(s) bypass the translation table:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// `(file, key, how many times the batch-3 commit asks for it at that site)`.
///
/// The batch's own pin list asserts `source.contains("t(\"key\")")` once per
/// key, so a partial revert of a key that is used at several places survives.
/// Counting the sites closes that hole; `objectSearch.ddl` was missing from the
/// batch's list altogether.
#[path = "common/translation_sites.rs"]
mod translation_sites;

const PINNED: &[(&str, &str, usize)] = &[
    ("../data_grid/view.rs", "common.loading", 1),
    ("../data_grid/view.rs", "query.gridReadOnly.tooltip", 1),
    ("../data_grid/view.rs", "tableData.commit", 1),
    ("../data_grid/view.rs", "tableData.rollback", 1),
    ("../views/chrome.rs", "conn.connected", 1),
    (
        "../views/home/mcp_promo_bar.rs",
        "connWin.home.aiIntegration.copy",
        1,
    ),
    (
        "../views/home/shortcut_footer.rs",
        "keymap.action.formatSql",
        1,
    ),
    ("../views/transfer_forms.rs", "common.back", 1),
    ("../views/transfer_forms.rs", "common.stop", 1),
    ("../views/transfer_forms.rs", "export.export", 2),
    ("../views/query_favorites.rs", "filter.view.rename", 1),
    ("../views/transfer_forms.rs", "import.import", 1),
    ("../views/transfer_forms.rs", "onboarding.common.finish", 1),
    ("../views/transfer_forms.rs", "sync.next", 1),
    ("../views/er/view.rs", "common.close", 1),
    ("../views/structure.rs", "indexes.colName", 1),
    ("../views/structure.rs", "indexes.colUnique", 1),
    ("../views/structure.rs", "indexes.columns", 2),
    ("../views/structure.rs", "structView.fieldName", 1),
    ("../views/structure.rs", "structView.nullable", 1),
    ("../views/structure.rs", "structView.type", 1),
    ("../views/tools_ops.rs", "common.cancel", 2),
    ("../views/tools_ops.rs", "common.confirm", 1),
    ("../views/tools_ops.rs", "valueSearch.status.running", 1),
    ("../views/tools_sync.rs", "common.preview", 1),
    ("../views/tools_sync.rs", "filter.clear", 1),
    ("../views/tools_sync.rs", "sync.compare", 1),
    ("../views/tools_sync.rs", "sync.next", 2),
    ("../views/workspace.rs", "connWin.data", 1),
    ("../views/workspace.rs", "connWin.indexes", 1),
    ("../views/workspace.rs", "objectSearch.ddl", 1),
    ("../views/workspace.rs", "query.noFavorites", 1),
];

#[test]
fn every_batch_three_call_site_keeps_its_translation() {
    let mut failures = Vec::new();
    translation_sites::check();
    for (file, key, count) in PINNED {
        // Count only real calls: skip `//` comment lines, otherwise a comment that
        // happens to spell a translation call for the same key can mask a revert.
        let asked = source(file)
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .map(|line| line.matches(&format!("t(\"{key}\")")).count())
            .sum::<usize>();
        if asked < *count {
            failures.push(format!(
                "{file}: expected {count} t(\"{key}\") site(s), found {asked}"
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "batch-3 call sites lost their translation:\n{}",
        failures.join("\n")
    );
}

#[test]
fn the_explain_button_uses_the_query_toolbar_key() {
    assert!(
        include_str!("../src/views/workspace/query_toolbar.rs").contains("t(\"explain.title\")"),
        "views/workspace.rs still asks for the error-panel key"
    );
}

#[test]
fn the_home_counts_and_empty_states_use_the_home_keys() {
    let home = concat!(
        include_str!("../src/views/home/connection_card_list.rs"),
        include_str!("../src/views/home/home_hero.rs")
    );
    for key in [
        "connWin.home.connections.showing",
        "connWin.home.connections.noMatch",
        "connWin.home.hero.subtitleGroups",
    ] {
        assert!(
            home.contains(&format!("t(\"{key}\")")),
            "views/connections_home.rs does not ask for {key}"
        );
    }
}

#[test]
fn the_status_bar_speaks_one_language() {
    assert!(
        !source("../views/chrome.rs").contains("\"Disconnected\""),
        "views/chrome.rs still hard-codes Disconnected next to the translated Connected"
    );
}

#[test]
fn the_columns_tab_uses_the_connection_key() {
    assert!(
        include_str!("../src/views/content_status_bar.rs").contains("t(\"connWin.fields\")"),
        "status column count is not translated"
    );
}

#[test]
fn existing_generic_keys_are_taken_over() {
    assert!(
        !source("../views/settings.rs").contains("\"Update\""),
        "views/settings.rs still renders the literal Update"
    );
    assert!(
        !source("../views/tools_sync.rs").contains("\"Select all\""),
        "views/tools_sync.rs still renders the literal Select all"
    );
    assert!(
        source("../views/chrome.rs").contains("t(\"common.newQuery\")"),
        "views/chrome.rs New query button is not wired"
    );
}
