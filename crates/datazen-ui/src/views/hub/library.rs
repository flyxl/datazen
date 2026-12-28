use super::*;
use crate::views::workspace::query_favorite_ui::{self, FavoriteRow, Rows};
use datazen_ui_api::FavoriteSpec;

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
    pub(crate) fn leave_hub(&mut self, next: Section) {
        if self.active == Section::SqlLibrary && next != self.active {
            self.retire_native_snippet_add();
            self.retire_snippet_delete_confirmation();
            self.hub.reading = None;
            self.hub.picker = None;
            self.hub.error = None;
        }
    }

    pub(crate) fn enter_sql_library(&mut self) {
        query_favorite_ui::refresh(self);
    }

    pub(crate) fn library_snippets(&self) -> bool {
        self.active == Section::SqlLibrary && self.hub.source == Source::Snippets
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
            && self.native_kv.is_none()
            && self.connect_loading.is_none()
            && self.home_slot.is_none()
            && self.sql_close_request.is_none()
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
                && self.query_editor_current_connection().as_deref()
                    != Some(saved.connection.as_str()))
        {
            self.hub.error = Some("hub.wrongConnection");
            return;
        }
        if self.start_sql() {
            self.sql = crate::sql_editor::SqlEditor::from_doc(&saved.sql);
            self.remember_saved_query(&saved.sql);
            if let Some(tab) = self.tabs.selected() {
                self.hub.names.insert(tab.id, saved.title);
            }
        }
    }
}

fn favorites(state: &AppState, dark: bool) -> Option<El> {
    let entries: Vec<(FavoriteSpec, FavoriteRow)> = match query_favorite_ui::rows(state) {
        Rows::Legacy(rows) => rows
            .into_iter()
            .map(|row| (row.clone(), FavoriteRow::Legacy(row)))
            .collect(),
        Rows::Scoped {
            generation,
            root,
            rows,
        } => rows
            .into_iter()
            .map(|(row, artifact, version)| {
                (
                    row,
                    FavoriteRow::Scoped {
                        generation,
                        root,
                        artifact,
                        version,
                    },
                )
            })
            .collect(),
        Rows::Pending => return Some(hint(t("common.loading"), dark)),
        Rows::Unavailable => {
            return (state.hub.source == Source::Favorites)
                .then(|| hint(t("hub.unavailable"), dark))
        }
    };
    let mut result = list(dark);
    let mut count = 0;
    let connections = state.visible_connections();
    for (row, handle) in entries {
        let owner = connections
            .iter()
            .find(|p| p.id == row.connection)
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
            row.title,
            owner,
            false,
            dark,
            move |s, _| {
                if s.active == Section::SqlLibrary {
                    s.show_favorite(&handle);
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

pub(crate) fn library(state: &AppState, _theme: Theme, dark: bool) -> El {
    let mut heading_row = row()
        .w_full()
        .center_y()
        .gap(8.)
        .child(heading(t("hub.library"), dark).grow(1.));
    if state.can_start_sql() {
        heading_row = heading_row
            .child(button(
                "hub-open-file",
                t("hub.openFile"),
                false,
                dark,
                files::choose,
            ))
            .child(button(
                "hub-new-query",
                t("common.newQuery"),
                true,
                dark,
                |s, _| {
                    s.start_sql();
                },
            ));
    } else {
        heading_row = heading_row.child(button(
            "hub-choose-db",
            t("hub.choose"),
            true,
            dark,
            |s, _| s.select_databases(),
        ));
    }
    let mut body = col().w_full().min_w(0.).gap(16.).child(heading_row);
    if !state.can_start_sql() {
        body = body.child(hint(t("hub.noSession"), dark));
    } else if let Some(owner) = state.query_editor_current_connection() {
        if let Some(profile) = state
            .visible_connections()
            .into_iter()
            .find(|p| p.id == owner)
        {
            let target = match state.new_query_target() {
                Ok(Some(db)) => t("hub.target")
                    .replace("{name}", &format!("{} · {}", profile.name, db.database)),
                Ok(None) => t("hub.target").replace("{name}", &profile.name),
                Err(()) => t("hub.noSession").to_owned(),
            };
            body = body.child(
                row()
                    .key("hub-current-target")
                    .gap(8.)
                    .center_y()
                    .child(
                        col()
                            .size(8., 8.)
                            .radius(4.)
                            .fill(connection_ink(&owner, dark)),
                    )
                    .child(hint(&target, dark)),
            );
        }
    }
    if let Some(error) = state.hub.error {
        body = body.child(text(t(error)).color(colors(dark).danger).wrap());
    }
    let field = TextField::new("hub-search", &state.hub.search)
        .height(34.)
        .grow()
        .radius(crate::ui::BUTTON_RADIUS)
        .border(1., colors(dark).edge)
        .fill(colors(dark).surface_alt)
        .label(t("hub.search"))
        .placeholder(t("hub.search"))
        .on_edit(|s: &mut AppState| &mut s.hub.search)
        .on_submit(|s: &mut AppState, _| s.hub.source = Source::Recent)
        .build(dark);
    let mut search = row().w_full().center_y().gap(10.).child(field);
    if state.desktop.supports_global_query_history() {
        search = search.child(button(
            "hub-history",
            t("query.historyTitle"),
            false,
            dark,
            |s, _| s.open_global_query_history(),
        ));
    }
    let mut filters = row().center_y().gap(6.);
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
    } else if all {
        let mut result = list(dark);
        let mut hits = 0;
        for entry in state
            .native_editor_snippets()
            .into_iter()
            .filter(|v| state.library_matches(&v.name, &v.sql))
        {
            result = result.child(item(
                format!("hub-snippet-{hits}"),
                &ICON_CODE,
                entry.name,
                t("query.snippets"),
                false,
                dark,
                |s, _| s.hub.source = Source::Snippets,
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
    shell("hub-sql-library", body)
}
