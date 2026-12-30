//! Filter row for the global query-history dialog.
//!
//! Ported from `packages/frontend/src/components/history/HistoryFilterBar.tsx`.
//! Purely presentational: owns no state, emits changes via callbacks.
//!
//! This component currently has no production consumer; it will be wired by the
//! query-history dialog/view migration track. Reusable API items are kept with
//! per-item `#[allow(dead_code)]` (not file-level) until wired.
//!
//! Search icon placement: React absolutely positions the icon inside the input.
//! Rune `TextField` base is reused for the editable input; the search icon is
//! positioned absolutely inside the search input container with left inset so its
//! rect falls inside the input rect (icon.x >= input.x, icon.x + icon.w <= input.x + 40),
//! with `TextField` `pad_x` reserving text space (Rune layout equivalent).
//!
//! ## Keys
//!
//! - `history-filter-bar`: root column (bottom border + pb-3)
//! - `history-filter-bar-row`: wrapping row holding search + selects + reset
//! - `history-filter-bar-search`: search input container (focusable text field inside)
//! - `history-filter-bar-search-icon`: search icon (inside input bounds)
//! - `history-filter-bar-search-field`: underlying text field element
//! - `history-filter-bar-connection-trigger`: connection scope select trigger
//! - `history-filter-bar-database-trigger`: database select trigger (conditional)
//! - `history-filter-bar-schema-trigger`: schema select trigger (conditional)
//! - `history-filter-bar-status-trigger`: status select trigger
//! - `history-filter-bar-range-trigger`: time range select trigger
//! - `history-filter-bar-sort-trigger`: sort select trigger
//! - `history-filter-bar-reset-filters`: reset button (conditional)

use crate::ui::button::{self, KeyedButton};
use std::rc::Rc;

use rune::{icon, row, El, TextEdit};
use rune_kit::ButtonVariant;

use crate::i18n::t;
use crate::icons::ICON_SEARCH;
use crate::ui::field::TextField;
use crate::ui::kit::kit;
use crate::ui::select::Select;

/// An option's stored value, display label and menu position belong together.
/// Unknown saved values fall back to the first entry, as in the React bar.
macro_rules! history_choices {
    ($name:ident, $key:literal, $first:ident => $initial:literal, $label:literal;
        $($variant:ident => $wire:literal, $key_label:literal;)+) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub enum $name {
            #[default]
            $first,
            $($variant,)+
        }

        impl $name {
            pub fn as_value(self) -> &'static str {
                match self {
                    Self::$first => $initial,
                    $(Self::$variant => $wire,)+
                }
            }

            pub fn from_value(value: &str) -> Self {
                match value {
                    $($wire => Self::$variant,)+
                    _ => Self::$first,
                }
            }

            pub fn label(self) -> &'static str {
                match self {
                    Self::$first => t($label),
                    $(Self::$variant => t($key_label),)+
                }
            }

            fn picker<S: 'static>(self, set: Handler<S, Self>) -> Select {
                let options = [Self::$first, $(Self::$variant,)+];
                picker($key, options.map(|v| (v.as_value(), v.label())), self.label(), set, Self::from_value)
            }
        }
    };
}

history_choices! {
    HistoryRange, "history-filter-bar-range",
    All => "all", "query.historyRangeAll";
    Today => "today", "query.historyRangeToday";
    D7 => "7d", "query.historyRange7d";
    D30 => "30d", "query.historyRange30d";
    D90 => "90d", "query.historyRange90d";
}

history_choices! {
    HistorySort, "history-filter-bar-sort",
    Recent => "recent", "query.historySortRecent";
    Oldest => "oldest", "query.historySortOldest";
    Slowest => "slowest", "query.historySortSlowest";
}

history_choices! {
    HistoryStatus, "history-filter-bar-status",
    All => "all", "query.historyStatusAll";
    Success => "success", "query.historyStatusSuccess";
    Failed => "failed", "query.historyStatusFailed";
}

crate::defaults::state_with_defaults! {
    /// Filter/query state. Mirrors frontend `HistoryQueryState`.
    #[derive(Clone, Debug, PartialEq, Eq)]
        pub struct HistoryQueryState {
        pub search: String,
        pub connection_id: String = "all".to_string(),
        pub database: String,
        pub schema: String,
        pub status: HistoryStatus = HistoryStatus::All,
        pub range: HistoryRange = HistoryRange::All,
        pub sort: HistorySort = HistorySort::Recent,
    }
}

/// Connection option for scope select.
#[derive(Clone, Debug)]
pub struct HistoryConnectionOption {
    pub id: String,
    pub name: String,
}

/// Which select dropdown is currently open (owned by caller state).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HistoryFilterOpen {
    #[default]
    None,
    Connection,
    Database,
    Schema,
    Status,
    Range,
    Sort,
}

/// Pure-presentational filter bar builder.
///
/// Select dropdowns render into `layer` (caller provides overlay layer vector).
/// `open` indicates which dropdown is open; callers toggle/close via callbacks.
pub struct HistoryFilterBar<'a, S: 'static> {
    value: HistoryQueryState,
    search_edit: &'a TextEdit,
    connections: Vec<HistoryConnectionOption>,
    databases: Vec<String>,
    schemas: Vec<String>,
    open: HistoryFilterOpen,
    callbacks: Filters<S>,
}

crate::ui::callback_group! {
    Filters<S> for HistoryFilterBar<'_, S> {
        on_search_edit<'b>(&'b mut S) -> &'b mut TextEdit;
        on_set_connection(&mut S, String);
        on_set_database(&mut S, String);
        on_set_schema(&mut S, String);
        on_set_status(&mut S, HistoryStatus);
        on_set_range(&mut S, HistoryRange);
        on_set_sort(&mut S, HistorySort);
        on_reset(&mut S);
        on_toggle_open(&mut S, HistoryFilterOpen);
        on_close(&mut S);
    }
}

type Handler<S, T> = Option<Rc<dyn Fn(&mut S, T)>>;

fn picker<'a, S: 'static, T: 'static>(
    key: &'static str,
    options: impl IntoIterator<Item = (&'a str, &'a str)>,
    current: &str,
    set: Handler<S, T>,
    parse: fn(&str) -> T,
) -> Select {
    let mut select = Select::from_pairs(key, options).current(Some(current));
    if let Some(set) = set {
        select = select.on_choose(move |s: &mut S, v, _| set(s, parse(v)));
    }
    select
}

// The connection stores "all" directly. Database and schema use an empty name.
fn scope_picker<S: 'static>(
    key: &'static str,
    all: &str,
    items: &[String],
    current: &str,
    set: Handler<S, String>,
) -> Select {
    let options =
        std::iter::once(("all", all)).chain(items.iter().map(|s| (s.as_str(), s.as_str())));
    picker(
        key,
        options,
        if current.is_empty() { all } else { current },
        set,
        |v| {
            if v == "all" {
                String::new()
            } else {
                v.to_owned()
            }
        },
    )
}

impl<'a, S: 'static> HistoryFilterBar<'a, S> {
    pub fn new(value: HistoryQueryState, search_edit: &'a TextEdit) -> Self {
        Self {
            value,
            search_edit,
            connections: Vec::new(),
            databases: Vec::new(),
            schemas: Vec::new(),
            open: HistoryFilterOpen::None,
            callbacks: Filters::default(),
        }
    }

    crate::ui::setters! {
        pub connections: Vec<HistoryConnectionOption>;
        pub databases: Vec<String>;
        pub schemas: Vec<String>;
        pub open: HistoryFilterOpen;
    }

    pub fn build(self, dark: bool, layer: &mut Vec<El>) -> El {
        let k = kit(dark);
        let value = self.value;

        // search: TextField base reused as the editable input. React places icon with
        // absolute positioning inside the input; Rune here uses an absolutely positioned
        // icon inside the search container so icon.x >= input.x and icon.x + icon.w <= input.x + 40,
        // with TextField pad_x leaving visual space (equivalent placement).
        let search_input = if let Some(edit) = self.callbacks.on_search_edit.clone() {
            TextField::new("history-filter-bar-search-field", self.search_edit)
                .height(32.0)
                .pad_x(32.0)
                .placeholder(t("query.searchHistory"))
                .on_edit(move |s: &mut S| edit(s))
                .build(dark)
        } else {
            row()
                .key("history-filter-bar-search-field")
                .h(32.0)
                .w_full()
                .px(32.0)
                .center_y()
                .child(crate::ui::typography::faint_caption(
                    k,
                    t("query.searchHistory"),
                ))
        };

        let search = row()
            .key("history-filter-bar-search")
            .grow(1.0)
            .min_w(180.0)
            .h(32.0)
            .items_center()
            .child(search_input.grow(1.0).min_w(0.0))
            .child(
                icon(&ICON_SEARCH, 16.0)
                    .key("history-filter-bar-search-icon")
                    .color(k.c.text_faint)
                    .a11y_hidden()
                    .absolute(10.0, 8.0),
            );

        // React: `flex flex-wrap items-center gap-2`. Wrapping is what keeps the row
        // inside a 960pt window once the controls use the React widths.
        let mut bar = crate::ui::layout::full_row("history-filter-bar-row")
            .flex_wrap()
            .items_center()
            .gap(8.0)
            .px(0.0)
            .py(0.0)
            .child(search);

        let handlers = self.callbacks;
        let mut dropdown = |kind: HistoryFilterOpen, width: f32, select: Select| {
            let mut select = select.width(width).open(self.open == kind);
            if let Some(toggle) = handlers.on_toggle_open.clone() {
                select = select.on_toggle(move |s: &mut S| toggle(s, kind));
            }
            if let Some(close) = handlers.on_close.clone() {
                select = select.on_close(move |s: &mut S| close(s));
            }
            select.build(&k, layer)
        };
        let all = t("query.historyScopeAll");
        let connections = std::iter::once(("all", all)).chain(
            self.connections
                .iter()
                .map(|c| (c.id.as_str(), c.name.as_str())),
        );
        let current = connections
            .clone()
            .find(|(id, _)| *id == value.connection_id)
            .map_or(all, |(_, name)| name);
        let connection = picker(
            "history-filter-bar-connection",
            connections,
            current,
            handlers.on_set_connection,
            str::to_owned,
        );
        bar = bar.child(dropdown(HistoryFilterOpen::Connection, 128.0, connection));

        if value.connection_id != "all" && !self.databases.is_empty() {
            let database = scope_picker(
                "history-filter-bar-database",
                t("query.historyAllDatabases"),
                &self.databases,
                &value.database,
                handlers.on_set_database,
            );
            bar = bar.child(dropdown(HistoryFilterOpen::Database, 112.0, database));
        }
        if value.connection_id != "all" && !self.schemas.is_empty() {
            let schema = scope_picker(
                "history-filter-bar-schema",
                t("query.historyAllSchemas"),
                &self.schemas,
                &value.schema,
                handlers.on_set_schema,
            );
            bar = bar.child(dropdown(HistoryFilterOpen::Schema, 112.0, schema));
        }
        bar = bar
            .child(dropdown(
                HistoryFilterOpen::Status,
                112.0,
                value.status.picker(handlers.on_set_status),
            ))
            .child(dropdown(
                HistoryFilterOpen::Range,
                128.0,
                value.range.picker(handlers.on_set_range),
            ))
            .child(dropdown(
                HistoryFilterOpen::Sort,
                128.0,
                value.sort.picker(handlers.on_set_sort),
            ));

        // reset button (conditional) - kit Button base; key kept for compatibility/tests.
        let def = HistoryQueryState::default();
        let changed = value.search != def.search
            || value.connection_id != def.connection_id
            || value.database != def.database
            || value.schema != def.schema
            || value.status != def.status
            || value.range != def.range;
        if changed {
            let mut reset = button::small(t("common.reset"), ButtonVariant::Ghost);
            if let Some(on_reset) = handlers.on_reset {
                reset = reset.on_press(move |s: &mut S| on_reset(s));
            }
            bar = bar.child(reset.build_keyed(&k, "history-filter-bar-reset-filters"));
        }

        // outer container with bottom border like React (border-b border-edge pb-3)
        crate::ui::layout::full_column("history-filter-bar")
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
            .border_layout()
            .pb(12.0)
            .child(bar.wrap())
    }
}
