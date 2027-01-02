use super::*;
use crate::views::workspace::query_favorite_ui::{self, FavoriteRow, Rows};
use std::{borrow::Cow, sync::Arc};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Source {
    #[default]
    Recent,
    Drafts,
    Favorites,
    Snippets,
    Files,
}

impl AppState {
    pub(crate) fn sql_search_open(&self) -> bool {
        self.hub.searching && matches!(self.active, Section::Connections | Section::Workspace)
    }

    pub(crate) fn close_sql_search(&mut self) {
        if !self.hub.searching {
            return;
        }
        self.retire_native_snippet_add();
        self.retire_snippet_delete_confirmation();
        self.hub.searching = false;
        self.hub.reading = None;
        self.hub.picker = None;
        self.hub.error = None;
        query_favorite_ui::retire_dock(self);
        query_favorite_ui::refresh(self);
    }

    pub(crate) fn open_sql_search(&mut self) {
        self.hub.searching = true;
        self.hub.search = TextEdit::default();
        self.hub.source = Source::Recent;
        query_favorite_ui::refresh(self);
        self.refresh_remote_snippets();
    }

    pub(in crate::views) fn insert_in_query(&mut self, sql: &str) -> bool {
        if self.can_start_sql()
            && query_favorite_ui::can_apply(self)
            && self
                .query_editor_viewport()
                .is_some_and(|v| v.owns_current_query(self))
        {
            self.insert_snippet_sql(sql);
            self.query.active_editor.sql.focus();
            self.close_sql_search();
            return true;
        }
        false
    }

    pub(crate) fn library_snippets(&self) -> bool {
        self.sql_search_open() && self.hub.source == Source::Snippets
    }

    pub(crate) fn library_matches(&self, name: &str, sql: &str) -> bool {
        let needle = self.hub.search.text.trim().to_lowercase();
        needle.is_empty()
            || name.to_lowercase().contains(&needle)
            || sql.to_lowercase().contains(&needle)
    }

    pub(crate) fn library_search(&self) -> &str {
        &self.hub.search.text
    }

    pub(super) fn can_start_sql(&self) -> bool {
        self.session_open()
            && self.connection.native_kv.is_none()
            && self.connection.connect_loading.is_none()
            && self.query.sql_close_request.is_none()
    }

    pub(super) fn start_sql(&mut self) -> bool {
        if !self.can_start_sql() {
            return false;
        }
        let previous = self.active;
        self.select(Section::Workspace);
        if self.active != Section::Workspace {
            return false;
        }
        if self.new_query_in_current_database() {
            true
        } else {
            self.select(previous);
            self.hub.error = Some("hub.noSession");
            false
        }
    }

    fn show_favorite(&mut self, handle: &FavoriteRow) {
        let Some(saved) = handle.saved(self) else {
            self.hub.error = Some("hub.stale");
            return;
        };
        if !self.can_start_sql()
            || (!saved.connection.is_empty()
                && self.query_editor_current_connection() != Some(saved.connection.as_str()))
        {
            self.hub.error = Some("hub.wrongConnection");
            return;
        }
        if !self.insert_in_query(&saved.sql) && self.start_sql() {
            self.query.active_editor.sql = crate::sql_editor::SqlEditor::from_doc(&saved.sql);
            self.remember_saved_query(&saved.sql);
            if let Some(tab) = self.tabs.selected() {
                self.hub.names.insert(tab.id, saved.title);
            }
        }
    }
}

fn favorites(state: &AppState, dark: bool) -> Option<El> {
    let entries = match query_favorite_ui::rows(state) {
        Rows::Pending => return Some(hint(t("common.loading"), dark)),
        Rows::Unavailable => {
            return (state.hub.source == Source::Favorites)
                .then(|| hint(t("hub.unavailable"), dark))
        }
        rows => rows.entries(),
    };
    let mut result = list(dark);
    let mut count = 0;
    for (row, handle) in entries {
        let owner = state
            .visible_profile(&row.connection)
            .map(|p| p.name.as_str())
            .unwrap_or_default();
        if !state.library_matches(&format!("{} {owner}", row.title), &row.sql) {
            continue;
        }
        let index = count;
        count += 1;
        result = result.child(item(
            format!("hub-favorite-{index}"),
            &ICON_BOOKMARK,
            match row {
                Cow::Owned(row) => row.title,
                Cow::Borrowed(row) => row.title.clone(),
            },
            owner,
            false,
            dark,
            move |s, tx| {
                if s.sql_search_open() {
                    s.show_favorite(&handle);
                    if !s.sql_search_open() {
                        tx.focus(crate::sql_editor::QUERY_EDITOR, false);
                    }
                }
            },
        ));
    }
    (count > 0).then_some(result)
}

fn query_rows(state: &AppState, dark: bool) -> Option<El> {
    let mut rows = list(dark);
    let mut count = 0;
    for tab in state.visited_tabs() {
        if tab.kind != TabKind::Query {
            continue;
        }
        let matches = match state.hub.source {
            Source::Drafts => state.unsaved_query(tab.id),
            Source::Files => state.hub.files.contains_key(&tab.id),
            _ => true,
        };
        if matches
            && state.library_matches(
                &state.resource_title(tab),
                state.query_text(tab.id).unwrap_or_default(),
            )
        {
            rows = rows.child(tab_item(state, tab, dark));
            count += 1;
        }
    }
    (count > 0).then_some(rows)
}

pub(in crate::views) fn navigator_actions(dark: bool) -> El {
    let mut actions = row().w_full().flex_wrap().center_y().gap(2.).padding(4.);
    for (key, label, source) in [
        ("sql-search", "hub.sqlSearch", Source::Recent),
        ("sql-favorites", "hub.saved", Source::Favorites),
        ("sql-files", "hub.fileTab", Source::Files),
    ] {
        actions = actions.child(button(key, t(label), false, dark, move |s, tx| {
            s.open_sql_search();
            s.hub.source = source;
            if source == Source::Recent {
                tx.focus("hub-search", true);
            }
        }));
    }
    actions
}

fn action_icon(
    key: &'static str,
    label: &'static str,
    glyph: &'static rune::Icon,
    dark: bool,
    action: impl Fn(&mut AppState, &mut Tx) + Clone + 'static,
) -> El {
    let c = colors(dark);
    let control = crate::ui::button::hinted_action(key, t(label))
        .size(28., 28.)
        .center()
        .focus_ring(2., -2., c.accent)
        .radius(crate::ui::BUTTON_RADIUS)
        .hover(c.surface_raised)
        .child(icon(glyph, 16.).color(c.fg_secondary));
    on_activate(control, key.to_owned(), action)
}

pub(in crate::views) fn search_panel(state: &AppState, dark: bool) -> El {
    let mut heading_row = row()
        .w_full()
        .center_y()
        .gap(4.)
        .child(action_icon(
            "sql-back",
            "hub.backTree",
            &ICON_ARROW_LEFT,
            dark,
            |s, _| s.close_sql_search(),
        ))
        .child(
            text(t("hub.sqlSearch"))
                .grow(1.)
                .min_w(0.)
                .truncate()
                .font(TextStyle::new(13., 600.))
                .color(colors(dark).fg),
        );
    if state.can_start_sql() {
        heading_row = heading_row
            .child(action_icon(
                "hub-open-file",
                "hub.openFile",
                &ICON_FOLDER_OPEN,
                dark,
                files::choose,
            ))
            .child(action_icon(
                "hub-new-query",
                "common.newQuery",
                &ICON_PLUS,
                dark,
                |s, _| {
                    s.start_sql();
                },
            ));
    }
    let mut body = col().w_full().min_w(0.).gap(8.).child(heading_row);
    if !state.can_start_sql() {
        body = body.child(hint(t("hub.noSession"), dark)).child(button(
            "hub-choose-db",
            t("hub.choose"),
            false,
            dark,
            |s, _| {
                s.close_sql_search();
                s.select_databases();
            },
        ));
    } else if let Some(owner) = state.query_editor_current_connection() {
        if let Some(profile) = state.visible_profile(owner) {
            let target = match state.new_query_target() {
                Ok(Some(db)) => t("hub.target")
                    .replace("{name}", &format!("{} · {}", profile.name, db.database)),
                Ok(None) => t("hub.target").replace("{name}", &profile.name),
                Err(()) => t("hub.noSession").to_owned(),
            };
            body = body.child(hint(&target, dark).key("hub-current-target").min_w(0.));
        }
    }
    if let Some(error) = state.hub.error {
        body = body.child(text(t(error)).color(colors(dark).danger).wrap());
    }
    let field = TextField::standard("hub-search", &state.hub.search)
        .height(34.)
        .grow()
        .label(t("hub.search"))
        .placeholder(t("hub.search"))
        .on_edit(|s: &mut AppState| &mut s.hub.search)
        .on_key(|s: &mut AppState, ev, tx| {
            if ev.key != rune::Key::Escape || !s.sql_search_open() {
                return false;
            }
            s.close_sql_search();
            tx.focus("sql-search", true);
            true
        })
        .build(dark);
    let mut search = col().w_full().gap(6.).child(row().w_full().child(field));
    if state.desktop.supports_global_query_history() {
        search = search.child(button(
            "hub-history",
            t("query.historyTitle"),
            false,
            dark,
            |s, _| s.open_global_query_history(),
        ));
    }
    let mut filters = row().w_full().flex_wrap().center_y().gap(4.);
    for (key, label, kind) in [
        (
            "recent",
            if state.hub.search.text.trim().is_empty() {
                "hub.recent"
            } else {
                "hub.all"
            },
            Source::Recent,
        ),
        ("drafts", "hub.drafts", Source::Drafts),
        ("favorites", "query.favoritesTitle", Source::Favorites),
        ("snippets", "query.snippets", Source::Snippets),
        ("files", "hub.files", Source::Files),
    ] {
        filters = filters.child(chip(
            &format!("library-{key}"),
            t(label),
            state.hub.source == kind,
            dark,
            move |s, _| {
                s.hub.source = kind;
                if kind == Source::Snippets
                    || (kind == Source::Recent && !s.hub.search.text.trim().is_empty())
                {
                    s.refresh_remote_snippets();
                }
                s.hub.error = None;
            },
        ));
    }
    body = body.child(search).child(filters);
    let source = state.hub.source;
    let all = source == Source::Recent && !state.hub.search.text.trim().is_empty();
    let mut found = false;
    if matches!(source, Source::Recent | Source::Drafts | Source::Files) {
        if let Some(rows) = query_rows(state, dark) {
            if all {
                body = body.child(hint(t("hub.open"), dark));
            }
            body = body.child(rows);
            found = true;
        }
    }
    if source == Source::Files || all {
        if let Some(rows) = files::recent(state, dark) {
            body = body.child(rows);
            found = true;
        }
    }
    if source == Source::Favorites || all {
        if let Some(rows) = favorites(state, dark) {
            if all {
                body = body.child(hint(t("query.favoritesTitle"), dark));
            }
            body = body.child(rows);
            found = true;
        }
    }
    if source == Source::Snippets {
        body = body.child(crate::views::settings::snippet_add_live::section(
            state,
            kit(dark),
        ));
        found = true;
    } else if all && !state.native_snippet_inventory_ready() {
        let loading = state.native_snippets_busy()
            && state.desktop.remote_snippets_login_current() == Some(true);
        body = body
            .child(hint(t("query.snippets"), dark))
            .child(
                hint(
                    t(if loading {
                        "common.loading"
                    } else {
                        "settings.nativeSnippet.remoteUnavailable"
                    }),
                    dark,
                )
                .key("hub-snippets-unconfirmed"),
            );
        if !state.native_snippets_busy() && state.native_snippet_list_recovery() {
            body = body.child(button(
                "hub-snippets-refresh",
                t("settings.nativeSnippet.refresh"),
                false,
                dark,
                |s, _| {
                    if s.sql_search_open()
                        && s.hub.source == Source::Recent
                        && !s.hub.search.text.trim().is_empty()
                    {
                        s.refresh_remote_snippets();
                    }
                },
            ));
        }
        found = true;
    } else if all {
        let mut result = list(dark);
        let mut hits = 0;
        let inventory = state.native_editor_snippets();
        for (index, entry) in inventory
            .iter()
            .enumerate()
            .filter(|(_, v)| state.library_matches(&v.name, &v.sql))
        {
            let selected = Arc::clone(&inventory);
            result = result.child(item(
                format!("hub-snippet-{hits}"),
                &ICON_CODE,
                entry.name.clone(),
                t("query.snippets"),
                false,
                dark,
                move |s, tx| {
                    if !s.sql_search_open() || !s.remote_snippet_row_current(&selected[index]) {
                        return;
                    }
                    if s.insert_in_query(&selected[index].sql) {
                        tx.focus(crate::sql_editor::QUERY_EDITOR, false);
                    } else {
                        s.hub.source = Source::Snippets;
                    }
                },
            ));
            hits += 1;
        }
        if hits > 0 {
            body = body.child(result);
            found = true;
        }
    }
    if !found {
        let label = if !state.hub.search.text.trim().is_empty() {
            "hub.noMatches"
        } else {
            match source {
                Source::Files => "hub.noFiles",
                Source::Favorites => "query.noFavorites",
                Source::Drafts => "hub.noDrafts",
                _ => "hub.noQueries",
            }
        };
        body = body.child(list(dark).padding(20.).child(hint(t(label), dark)));
    }
    if state.hub.reading.is_some() {
        body = body.child(hint(t("common.loading"), dark));
    }
    shell("navigator-sql-search", body)
}
