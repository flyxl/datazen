//! Filter panel, summary and mode selection. The grid supplies its own
//! structured rows. Both renderers share the header and text inputs.

mod buttons;
mod structured;
mod text_pane;
use crate::ui::layout;
use crate::ui::typography::KitText;
pub(crate) use buttons::preview_sql_button;
use buttons::{error_banner, small_ghost_button, small_text_button};
use std::rc::Rc;

use rune::{col, icon, row, text, El};

use crate::components::filter::{
    condition_summary, FilterCondition, FilterConditionChip, FilterConnector, FilterConnectorLabel,
    FilterConnectorToggle, FilterValue,
};
use crate::i18n::t;
use crate::icons::{
    ICON_CHEVRON_DOWN, ICON_CHEVRON_RIGHT, ICON_DOWNLOAD, ICON_PLUS, ICON_TERMINAL,
};
use crate::support::cell_types::CellTypeHints;
use crate::table_data_filter_utils::{filter_draft_equals_applied, is_complete_filter};
use crate::ui::banner::{Banner, BannerVariant};
use crate::ui::kit::{kit, KitBorder};

pub use super::filter::FilterColumn;

/// The pane the panel shows (`FilterPanelMode`): the structured editor,
/// Any Column, or Raw SQL.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterPanelMode {
    Structured,
    AnyColumn,
    RawSql,
}

impl FilterPanelMode {
    /// The tab's key id (`filter-mode-{value}`).
    pub fn id(self) -> &'static str {
        match self {
            FilterPanelMode::Structured => "structured",
            FilterPanelMode::AnyColumn => "anyColumn",
            FilterPanelMode::RawSql => "rawSql",
        }
    }
}

/// The API owns the stable order and spelling of the shared operators.
pub const SHARED_FILTER_OPERATORS: &[&str] = datazen_ui_api::FilterOperator::SHARED_IDS;

/// A new row uses the same operator order and fallback as a column change.
pub fn default_operator_for_column(
    data_type: Option<&str>,
    hints: Option<&CellTypeHints>,
) -> &'static str {
    super::filter::normalize_operator_for_column("eq", data_type, SHARED_FILTER_OPERATORS, hints)
}

/// The component-local state React keeps in `useState`/controlled
/// inputs: the row shown expanded and the two DBR-04 draft fields.
#[derive(Debug, Default)]
pub struct FilterEditorState {
    /// React's `editingIndex`: the condition shown as full inputs (the
    /// chip's edit action sets it; Apply clears it).
    pub editing_index: Option<usize>,
    /// The Any Column draft (React's controlled `anyColumnValue`).
    pub any_column_edit: rune::TextEdit,
    /// The Raw SQL draft (React's controlled `rawWhereValue`).
    pub raw_where_edit: rune::TextEdit,
}

/// The filter editor. Build it with the props, the host state (for the
/// editing row), and the callbacks; `build` returns `None` for React's
/// null return.
pub struct FilterEditor<'a, S: 'static> {
    columns: &'a [FilterColumn],
    supported_operators: Option<&'a [&'static str]>,
    cell_type_hints: Option<&'a CellTypeHints>,
    applied_filters: &'a [FilterCondition],
    applied_logic: FilterConnector,
    draft_filters: &'a [FilterCondition],
    draft_logic: FilterConnector,
    open: bool,
    loading: bool,
    apply_error: Option<&'a str>,
    mode: FilterPanelMode,
    raw_where_supported: bool,
    raw_preview_only: bool,
    on_submit_raw_preview: Option<Rc<dyn Fn(&mut S, String)>>,
    any_column_skipped_count: usize,
    any_column_searchable_count: usize,
    applied_raw_where: Option<&'a str>,
    raw_where_context: Option<&'a str>,
    state: Option<&'a FilterEditorState>,
    host: Option<Rc<dyn Fn(&mut S) -> &mut FilterEditorState>>,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for FilterEditor<'_, S> {
        on_open_change(&mut S, bool);
        on_logic_change(&mut S, FilterConnector);
        /// React's `onChange(index, next)`.
        on_change(&mut S, usize, FilterCondition);
        on_add(&mut S, FilterCondition);
        on_remove(&mut S, usize);
        on_apply(&mut S);
        on_clear(&mut S);
        on_mode_change(&mut S, FilterPanelMode);
        on_any_column_value_change(&mut S, String);
        on_apply_any_column(&mut S, String);
        on_raw_where_value_change(&mut S, String);
        on_apply_raw_where(&mut S, String);
        on_preview_sql(&mut S);
        on_export_filtered(&mut S);
    }
}

impl<'a, S: 'static> FilterEditor<'a, S> {
    /// The editor over the caller's props: the columns, the applied and
    /// draft lists, the open flag, and the DBR-04 inputs.
    pub fn new(
        columns: &'a [FilterColumn],
        applied_filters: &'a [FilterCondition],
        applied_logic: FilterConnector,
        draft_filters: &'a [FilterCondition],
        draft_logic: FilterConnector,
        open: bool,
    ) -> Self {
        Self {
            columns,
            supported_operators: None,
            cell_type_hints: None,
            applied_filters,
            applied_logic,
            draft_filters,
            draft_logic,
            open,
            loading: false,
            apply_error: None,
            mode: FilterPanelMode::Structured,
            raw_where_supported: false,
            raw_preview_only: false,
            on_submit_raw_preview: None,
            any_column_skipped_count: 0,
            any_column_searchable_count: 0,
            applied_raw_where: None,
            raw_where_context: None,
            state: None,
            host: None,
            callbacks: Default::default(),
        }
    }

    fn state_or_default(&self) -> &FilterEditorState {
        static EMPTY: std::sync::OnceLock<FilterEditorState> = std::sync::OnceLock::new();
        self.state
            .unwrap_or_else(|| EMPTY.get_or_init(FilterEditorState::default))
    }

    /// The host state carrying the expanded row and the draft fields.
    pub fn host_state(mut self, state: &'a FilterEditorState) -> Self {
        self.state = Some(state);
        self
    }

    /// The state accessor, so the chip's edit action records the row.
    pub fn host_mut(mut self, f: impl Fn(&mut S) -> &mut FilterEditorState + 'static) -> Self {
        self.host = Some(Rc::new(f));
        self
    }

    crate::ui::setters! {
        pub loading: bool;
        pub apply_error: Option<&'a str>;
        pub mode: FilterPanelMode;
        pub raw_where_supported: bool;
        pub cell_type_hints: Option<&'a CellTypeHints>;
        /// The operators this database serves (React's `supportedOperators`):
        /// `None` keeps the shared set. The grid shell (T163) threads the
        /// driver's declaration through, exactly as React's `filterOperators`
        /// prop does.
        pub supported_operators: &'a [&'static str] => Some;
    }

    pub(crate) fn raw_preview_only(mut self) -> Self {
        self.raw_where_supported = true;
        self.raw_preview_only = true;
        self
    }

    pub(crate) fn on_submit_raw_preview(mut self, f: impl Fn(&mut S, String) + 'static) -> Self {
        self.on_submit_raw_preview = Some(Rc::new(f));
        self
    }

    /// The Any Column scope counts (the draft itself lives in
    /// [`FilterEditorState::any_column_edit`]).
    pub fn any_column(mut self, searchable: usize, skipped: usize) -> Self {
        self.any_column_searchable_count = searchable;
        self.any_column_skipped_count = skipped;
        self
    }

    pub fn raw_where(mut self, applied: Option<&'a str>, context: Option<&'a str>) -> Self {
        self.applied_raw_where = applied;
        self.raw_where_context = context;
        self
    }

    // ---- the model computations (React's useMemo/derived values) ------

    /// The applied raw predicate, when the Raw SQL channel is the applied
    /// one (`appliedRawWhere != null && !== ''`).
    fn raw_applied(&self) -> bool {
        self.applied_raw_where.is_some_and(|raw| !raw.is_empty())
    }

    /// One applied channel at a time (DBR-04): the badge counts either,
    /// never both.
    fn badge_count(&self) -> usize {
        if self.raw_applied() {
            1
        } else {
            self.applied_filters.len()
        }
    }

    /// React's `dirty`: the draft differs from the applied list.
    fn dirty(&self) -> bool {
        !filter_draft_equals_applied(
            self.draft_filters,
            self.draft_logic,
            self.applied_filters,
            self.applied_logic,
        )
    }

    /// The first condition that cannot be sent to the database — it is
    /// marked in the list and it blocks Apply.
    pub fn incomplete(&self) -> Option<&FilterCondition> {
        self.draft_filters.iter().find(|f| !is_complete_filter(f))
    }

    /// Whether any condition after the first carries a connector of its
    /// own (the request-wide logic row is then disabled).
    fn per_condition_logic(&self) -> bool {
        self.draft_filters
            .iter()
            .skip(1)
            .any(|f| f.connector.is_some())
    }

    /// The collapsed summary: the raw predicate summary, the no-active
    /// placeholder, or the conditions joined with the connector actually
    /// in effect for each.
    pub fn summary_text(&self) -> String {
        let applied_count = self.applied_filters.len();
        if self.raw_applied() && applied_count == 0 {
            return t("filter.rawAppliedSummary").replacen(
                "{predicate}",
                self.applied_raw_where.unwrap_or(""),
                1,
            );
        }
        if applied_count == 0 {
            return t("filter.noActive").to_string();
        }
        self.applied_filters
            .iter()
            .enumerate()
            .map(|(index, filter)| {
                let condition = condition_summary(filter);
                if index == 0 {
                    condition
                } else {
                    let connector = filter.connector.unwrap_or(self.applied_logic);
                    let word = connector.label().to_uppercase();
                    format!("{word} {condition}")
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Whether the mode row is rendered at all: only with someone to
    /// switch to.
    fn mode_row_visible(&self) -> bool {
        self.callbacks.on_mode_change.is_some()
            && (self.callbacks.on_apply_any_column.is_some() || self.raw_where_supported)
    }

    /// React's `addEmpty`: a new condition on the first column with the
    /// column's default operator.
    fn add_empty_condition(&self) -> FilterCondition {
        let column = self.columns.first();
        FilterCondition::new(
            column.map(|c| c.name.clone()).unwrap_or_default(),
            default_operator_for_column(
                column.and_then(|c| c.data_type.as_deref()),
                self.cell_type_hints,
            ),
            FilterValue::Single(String::new()),
        )
    }

    // ---- the render -----------------------------------------------------

    /// The editor, or `None` when closed with nothing applied, drafted,
    /// or raw-applied (React's null return).
    pub fn build(self, dark: bool) -> Option<El> {
        self.build_with_body(dark, None)
    }

    /// Hosts with only one executable predicate can supply its real controls
    /// without presenting SQL operators or add-row actions they cannot run.
    pub(crate) fn build_with_body(self, dark: bool, body: Option<El>) -> Option<El> {
        if !self.open
            && self.applied_filters.is_empty()
            && self.draft_filters.is_empty()
            && !self.raw_applied()
        {
            return None;
        }
        let k = kit(dark);
        let mut root = layout::full_column("filter-editor")
            .shrink()
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
            .fill(k.c.surface_base)
            .items_stretch();
        if self.loading {
            root = root.disabled(true);
        }
        root = root.child(self.header_row(dark));
        if self.open {
            root = root.child(match body {
                Some(body) if self.mode_row_visible() => {
                    col().w_full().child(self.mode_row(dark)).child(body)
                }
                Some(body) => body,
                None => self.open_body(dark),
            });
        }
        Some(root)
    }

    fn add_button(&self, k: &rune_kit::Kit, key: &'static str) -> El {
        let press = self.callbacks.on_add.clone().map(|add| {
            let open = self.callbacks.on_open_change.clone().filter(|_| !self.open);
            let condition = self.add_empty_condition();
            Rc::new(move |s: &mut S| {
                if let Some(open) = &open {
                    open(s, true);
                }
                add(s, condition.clone());
            }) as Rc<dyn Fn(&mut S)>
        });
        small_ghost_button(
            k,
            key,
            Some(&ICON_PLUS),
            t("filter.add"),
            self.columns.is_empty() || self.loading,
            press,
        )
    }

    /// The collapsed summary row: `flex h-8 items-center gap-1.5 px-2`.
    fn header_row(&self, dark: bool) -> El {
        let k = kit(dark);
        let badge_count = self.badge_count();
        let mut header = layout::full_row("filter-header")
            .h(32.0)
            .items_center()
            .gap(6.0)
            .px(8.0);

        // The summary toggle: chevron + FILTER + badge + dirty + summary.
        let chevron = if self.open {
            &ICON_CHEVRON_DOWN
        } else {
            &ICON_CHEVRON_RIGHT
        };
        let summary = self.summary_text();
        let mut toggle = row()
            .key("filter-summary-toggle")
            .role("button")
            .label(t("filter.filter"))
            .expanded(self.open)
            .grow(1.0)
            .min_w(0.0)
            .items_center()
            .gap(6.0)
            .px(4.0)
            .py(2.0)
            .radius(crate::ui::BUTTON_RADIUS)
            .child(
                icon(chevron, 14.0)
                    .key("chevron")
                    .color(k.c.text_muted)
                    .a11y_hidden(),
            )
            .child(
                k.muted_text(t("filter.filter"), k.ty.text_xsmall_medium)
                    .key("label")
                    .shrink(),
            );
        if badge_count > 0 {
            let badge_text = if self.raw_applied() {
                t("filter.rawBadge").to_string()
            } else {
                t("filter.activeCount").replacen(
                    "{count}",
                    &self.applied_filters.len().to_string(),
                    1,
                )
            };
            toggle = toggle.child(
                text(badge_text)
                    .key("badge")
                    .px(6.0)
                    .radius(k.radius.xs)
                    .font(k.ty.small)
                    .color(k.c.text_accent)
                    .fill(k.alpha(k.c.bg_accent, 0.15))
                    .shrink(),
            );
        }
        if self.dirty() {
            toggle = toggle.child(
                text(t("filter.unapplied"))
                    .key("unapplied")
                    .font(k.ty.small)
                    .color(crate::ui::palette::ai_amber_text(dark))
                    .shrink(),
            );
        }
        toggle = toggle.child(
            text(summary)
                .key("summary")
                .min_w(0.0)
                .grow(1.0)
                .truncate()
                .font(k.ty.text_xsmall)
                .color(k.c.text_faint),
        );
        if let Some(on_open_change) = &self.callbacks.on_open_change {
            if !self.loading {
                let open = self.open;
                let on_open_change = Rc::clone(on_open_change);
                toggle = toggle.on_press(move |s: &mut S| on_open_change(s, !open));
            }
        } else {
            toggle = toggle.disabled(true);
        }
        header = header.child(toggle);

        // The closed add button: open + add-empty in one press (React
        // calls `onOpenChange(true)` then `addEmpty()`).
        if !self.open {
            header = header.child(self.add_button(k, "filter-add-closed"));
        }
        // The clear button, with a badge to clear.
        if badge_count > 0 {
            header = header.child(small_text_button(
                k,
                "filter-clear",
                t("filter.clear"),
                self.loading,
                self.callbacks.on_clear.clone(),
            ));
        }
        header
    }
}

impl<'a, S: 'static> FilterEditor<'a, S> {
    /// The open body: `border-t px-2 pb-2 pt-1.5` with the mode row and
    /// the active pane.
    fn open_body(&self, dark: bool) -> El {
        let k = kit(dark);
        let mut body = layout::full_column("filter-body")
            .px(8.0)
            .pb(8.0)
            .pt(6.0)
            .gap(6.0)
            .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_base)
            .items_stretch();
        if self.mode_row_visible() {
            body = body.child(self.mode_row(dark));
        }
        if self.mode == FilterPanelMode::AnyColumn && self.callbacks.on_apply_any_column.is_some() {
            body = body.child(self.any_column_pane(dark));
        } else if self.mode == FilterPanelMode::RawSql
            && self.raw_where_supported
            && self.callbacks.on_apply_raw_where.is_some()
        {
            body = body.child(self.raw_sql_pane(dark));
        } else {
            body = body.child(self.structured_pane(dark));
        }
        body
    }

    /// The mode row (`role="tablist"`): the structured tab plus Any
    /// Column when offered and Raw SQL when supported.
    fn mode_row(&self, dark: bool) -> El {
        let k = kit(dark);
        let mut modes = vec![FilterPanelMode::Structured];
        if self.callbacks.on_apply_any_column.is_some() {
            modes.push(FilterPanelMode::AnyColumn);
        }
        if self.raw_where_supported {
            modes.push(FilterPanelMode::RawSql);
        }
        let mut row_el = row()
            .key("filter-mode-row")
            .role("tablist")
            .label(t("filter.modeRowLabel"))
            .outlined(k, k.radius.sm)
            .shrink();
        for mode in modes {
            let selected = self.mode == mode;
            let mut tab = row()
                .key(format!("filter-mode-{}", mode.id()))
                .role("tab")
                .focus_selected(selected)
                .px(6.0)
                .py(2.0)
                .child(
                    text(self.mode_label(mode))
                        .key("label")
                        .font(k.ty.small)
                        .color(if selected {
                            k.c.text_accent
                        } else {
                            k.c.text_faint
                        }),
                );
            if selected {
                tab = tab.fill(k.alpha(k.c.bg_accent, 0.15));
            }
            if !self.loading {
                if let Some(on_mode_change) = &self.callbacks.on_mode_change {
                    let on_mode_change = Rc::clone(on_mode_change);
                    tab = tab.on_press(move |s: &mut S| on_mode_change(s, mode));
                }
            } else {
                tab = tab.disabled(true);
            }
            row_el = row_el.child(tab);
        }
        row_el
    }

    fn mode_label(&self, mode: FilterPanelMode) -> &'static str {
        match mode {
            FilterPanelMode::Structured => t("filter.modeStructured"),
            FilterPanelMode::AnyColumn => t("filter.modeAnyColumn"),
            FilterPanelMode::RawSql => t("filter.modeRawSql"),
        }
    }
}
