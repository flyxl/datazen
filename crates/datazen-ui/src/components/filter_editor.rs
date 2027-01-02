
mod buttons;
mod structured;
mod text_pane;
use crate::ui::prelude::*;
pub(crate) use buttons::preview_sql_button;
use buttons::{error_banner, small_ghost_button, small_text_button};
use std::rc::Rc;

use crate::components::filter::{
    condition_summary, FilterCondition, FilterConditionChip, FilterConnector, FilterConnectorLabel,
    FilterConnectorToggle, FilterValue,
};
use crate::icons::{
    ICON_CHEVRON_DOWN, ICON_CHEVRON_RIGHT, ICON_DOWNLOAD, ICON_PLUS, ICON_TERMINAL,
};
use crate::support::cell_types::CellTypeHints;
use crate::table_data_filter_utils::{filter_draft_equals_applied, is_complete_filter};
use crate::ui::banner::{Banner, BannerVariant};

pub use super::filter::FilterColumn;

crate::state_macros::named_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum FilterPanelMode {
        Structured => "structured",
        AnyColumn => "anyColumn",
        RawSql => "rawSql",
    }
    pub fn id;
}

pub const SHARED_FILTER_OPERATORS: &[&str] = datazen_ui_api::FilterOperator::SHARED_IDS;

pub fn default_operator_for_column(
    data_type: Option<&str>,
    hints: Option<&CellTypeHints>,
) -> &'static str {
    super::filter::normalize_operator_for_column("eq", data_type, SHARED_FILTER_OPERATORS, hints)
}

#[derive(Debug, Default)]
pub struct FilterEditorState {
    pub editing_index: Option<usize>,
    pub any_column_edit: rune::TextEdit,
    pub raw_where_edit: rune::TextEdit,
}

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

    pub fn host_state(mut self, state: &'a FilterEditorState) -> Self {
        self.state = Some(state);
        self
    }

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


    fn raw_applied(&self) -> bool {
        self.applied_raw_where.is_some_and(|raw| !raw.is_empty())
    }

    fn badge_count(&self) -> usize {
        if self.raw_applied() {
            1
        } else {
            self.applied_filters.len()
        }
    }

    fn dirty(&self) -> bool {
        !filter_draft_equals_applied(
            self.draft_filters,
            self.draft_logic,
            self.applied_filters,
            self.applied_logic,
        )
    }

    pub fn incomplete(&self) -> Option<&FilterCondition> {
        self.draft_filters.iter().find(|f| !is_complete_filter(f))
    }

    fn per_condition_logic(&self) -> bool {
        self.draft_filters
            .iter()
            .skip(1)
            .any(|f| f.connector.is_some())
    }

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

    fn mode_row_visible(&self) -> bool {
        self.callbacks.on_mode_change.is_some()
            && (self.callbacks.on_apply_any_column.is_some() || self.raw_where_supported)
    }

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


    pub fn build(self, dark: bool) -> Option<El> {
        self.build_with_body(dark, None)
    }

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
        root.push_if(self.open, || match body {
            Some(body) if self.mode_row_visible() => {
                col().w_full().child(self.mode_row(dark)).child(body)
            }
            Some(body) => body,
            None => self.open_body(dark),
        });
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

    fn header_row(&self, dark: bool) -> El {
        let k = kit(dark);
        let badge_count = self.badge_count();
        let mut header = layout::full_row("filter-header")
            .h(32.0)
            .items_center()
            .gap(6.0)
            .px(8.0);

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
            .flex_width()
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
        toggle.push_if(self.dirty(), || {
            text(t("filter.unapplied"))
                .key("unapplied")
                .font(k.ty.small)
                .color(crate::ui::palette::ai_amber_text(dark))
                .shrink()
        });
        toggle = toggle.child(
            text(summary)
                .key("summary")
                .flex_width()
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

        header.push_if(!self.open, || self.add_button(k, "filter-add-closed"));
        header.push_if(badge_count > 0, || {
            small_text_button(
                k,
                "filter-clear",
                t("filter.clear"),
                self.loading,
                self.callbacks.on_clear.clone(),
            )
        });
        header
    }
}

impl<'a, S: 'static> FilterEditor<'a, S> {
    fn open_body(&self, dark: bool) -> El {
        let k = kit(dark);
        let mut body = layout::full_column("filter-body")
            .px(8.0)
            .pb(8.0)
            .pt(6.0)
            .gap(6.0)
            .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_base)
            .items_stretch();
        body.push_if(self.mode_row_visible(), || self.mode_row(dark));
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
                tab = tab.on_optional_press_with(&self.callbacks.on_mode_change, &mode);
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
