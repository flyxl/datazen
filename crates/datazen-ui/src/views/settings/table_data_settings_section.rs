//! Port of
//! `packages/frontend/src/windows/settings/TableDataSettingsSection.tsx`
//! (T434) — the settings a table read consults and the settings a
//! grid looks like, in the "Data Browsing" section.
//!
//! They live there because that is where the user already expects
//! the page size — the row count, the order of a table and the look
//! of its grid are the same kind of decision.
//!
//! ## What maps where
//!
//! - The three `Select`s (row count mode / default sort / grid
//!   density) are the kit selects over their typed unions, keyed by
//!   the React `data-testid`s; the `is*` guards are the unions'
//!   `from_wire` (an out-of-vocabulary answer never fires
//!   `updateSettings` — the `if (is…)` shape).
//! - The `auto`-only threshold input is the conditional row: the
//!   draft `TextEdit` + the per-edit commit (`Number(v)`, the
//!   finite and `>= 0` guards, `Math.round`) — the same per-edit
//!   clamp pattern the pool-size input carries; a refused edit
//!   never fires.
//! - The three `ToggleRow`s are `settings_ui`'s toggle rows, keyed
//!   by the React `testId`s.
//! - `updateSettings` is the `on_update_field` slot (the
//!   `TableDataField` payloads — the T390 `SettingsField` shape);
//!   the store's answer flows back through
//!   [`TableDataSettingsState::resync`].
//! - `<ValuePresentationSettingsSection />` (T474) is the delegated
//!   `value_presentation_section` slot — the fragment tail mounted by
//!   `native_data_browsing_settings` with the live host persistence port.
//! - The select-open machine (`one open at a time`) is the state's
//!   `open_select` (the T390 `SettingsSelect` shape).
//!
//! ## Keys
//!
//! The selects and toggles keep the React `data-testid`s verbatim
//! (`settings-row-count-mode`, `settings-row-count-threshold`,
//! `settings-default-table-sort`, `settings-grid-density`,
//! `settings-grid-alternating-rows`, `settings-grid-row-numbers`,
//! `settings-grid-auto-hide-scrollbar`).
//!
//! Known deltas: the threshold input's `type="number"` spinners and
//! `step=1000` arrows are browser chrome the kit field does not
//! carry (the commit rule is the port's whole contract); the
//! `tabular-nums` face renders as the plain field face (the digits
//! are the layout's).

use crate::views::settings::settings_ui::{input, plain_row};
use std::rc::Rc;

use rune::{El, TextEdit};
use rune_kit::Kit;

use crate::i18n::t;

use crate::ui::select::Select;
use crate::views::settings::settings_ui::{setting_row, toggle_row, ToggleRow as ToggleRowSpec};
pub use datazen_ui_api::types::{DefaultTableSort, GridDensity};
use datazen_ui_api::types::{
    RowCountMode, DEFAULT_GRID_ALTERNATING_ROWS, DEFAULT_GRID_AUTO_HIDE_SCROLLBAR,
    DEFAULT_GRID_DENSITY, DEFAULT_GRID_ROW_NUMBERS, DEFAULT_ROW_COUNT_ESTIMATE_THRESHOLD,
    DEFAULT_ROW_COUNT_MODE, DEFAULT_TABLE_SORT,
};

/// `isRowCountMode` (the count-strategy enum's own vocabulary).
pub fn is_row_count_mode(value: &str) -> bool {
    RowCountMode::from_wire(value).is_some()
}

/// The threshold input's commit rule: `Number(v)`, the finite and
/// `>= 0` guards, `Math.round` — `None` refuses the edit (nothing
/// fires).
pub fn parse_threshold(text: &str) -> Option<u64> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let next: f64 = trimmed.parse().ok()?;
    if !next.is_finite() || next < 0.0 {
        return None;
    }
    Some(next.round() as u64)
}

/// Which of the section's selects is open (one at a time).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableDataSelect {
    RowCountMode,
    DefaultTableSort,
    GridDensity,
}

crate::defaults::state_with_defaults! {
    /// The section's settings mirror (the store fields it renders).
    #[derive(Clone, Debug, PartialEq)]
    pub struct TableDataSettings {
        pub row_count_mode: RowCountMode = DEFAULT_ROW_COUNT_MODE,
        pub row_count_estimate_threshold: u64 = DEFAULT_ROW_COUNT_ESTIMATE_THRESHOLD,
        pub default_table_sort: DefaultTableSort = DEFAULT_TABLE_SORT,
        pub grid_density: GridDensity = DEFAULT_GRID_DENSITY,
        pub grid_alternating_rows: bool = DEFAULT_GRID_ALTERNATING_ROWS,
        pub grid_row_numbers: bool = DEFAULT_GRID_ROW_NUMBERS,
        pub grid_auto_hide_scrollbar: bool = DEFAULT_GRID_AUTO_HIDE_SCROLLBAR,
    }
}

/// The `updateSettings` payloads (the T390 `SettingsField` shape).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableDataField {
    RowCountMode(RowCountMode),
    RowCountEstimateThreshold(u64),
    DefaultTableSort(DefaultTableSort),
    GridDensity(GridDensity),
    GridAlternatingRows(bool),
    GridRowNumbers(bool),
    GridAutoHideScrollbar(bool),
}

impl TableDataSelect {
    fn parse(self, value: &str) -> Option<TableDataField> {
        match self {
            Self::RowCountMode => RowCountMode::from_wire(value).map(TableDataField::RowCountMode),
            Self::DefaultTableSort => {
                DefaultTableSort::from_wire(value).map(TableDataField::DefaultTableSort)
            }
            Self::GridDensity => GridDensity::from_wire(value).map(TableDataField::GridDensity),
        }
    }
}

/// The section's state.
#[derive(Clone, PartialEq)]
pub struct TableDataSettingsState {
    /// The settings mirror (the store's slice).
    pub settings: TableDataSettings,
    /// The threshold input's draft (the controlled `<input type=
    /// "number">`'s text).
    pub threshold_edit: TextEdit,
    /// The open select (one at a time).
    pub open_select: Option<TableDataSelect>,
}

impl std::fmt::Debug for TableDataSettingsState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TableDataSettingsState")
            .field("settings", &self.settings)
            .field("threshold_edit", &self.threshold_edit.text)
            .field("open_select", &self.open_select)
            .finish()
    }
}

impl TableDataSettingsState {
    pub fn new(settings: &TableDataSettings) -> Self {
        Self {
            settings: settings.clone(),
            threshold_edit: TextEdit::new(settings.row_count_estimate_threshold.to_string()),
            open_select: None,
        }
    }

    /// The store's next read (the settings prop's flow-back).
    pub fn resync(&mut self, settings: &TableDataSettings) {
        self.settings = settings.clone();
        self.threshold_edit = TextEdit::new(settings.row_count_estimate_threshold.to_string());
    }

    /// Flow back persisted values while the user is still typing the
    /// auto-threshold. The field commits valid numeric drafts on change; a
    /// full resync after each digit would replace `"26"` with the persisted
    /// `"2"` before the next digit lands.
    pub fn resync_settings_preserving_threshold_draft(&mut self, settings: &TableDataSettings) {
        self.settings = settings.clone();
    }

    /// Whether the threshold row renders (the `auto`-only rule: the
    /// other modes do not read it, and a field that does nothing is
    /// worse than no field).
    pub fn threshold_visible(&self) -> bool {
        self.settings.row_count_mode == RowCountMode::Auto
    }

    /// The trigger's press: open, or close when already open.
    pub fn toggle_select(&mut self, which: TableDataSelect) {
        self.open_select = crate::ui::select::toggled_menu(self.open_select, which);
    }

    /// The listbox's dismissal.
    pub fn close_select(&mut self) {
        self.open_select = None;
    }
}

/// `TableDataSettingsSection()`: the section over the state, the
/// threshold draft's lens and the host's update slot.
pub struct TableDataSettingsSection<'a, S: 'static> {
    state: &'a TableDataSettingsState,
    dark: bool,
    section_edit: Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TableDataSettingsState>,
    threshold_edit: Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit>,
    /// `updateSettings` — the field writes.
    on_update_field: Option<Rc<dyn Fn(&mut S, TableDataField)>>,
    /// `<ValuePresentationSettingsSection />` (T474) — the delegated
    /// tail.
    value_presentation_section: Option<El>,
}

impl<'a, S: 'static> TableDataSettingsSection<'a, S> {
    pub fn new(
        state: &'a TableDataSettingsState,
        dark: bool,
        section_edit: impl for<'b> Fn(&'b mut S) -> &'b mut TableDataSettingsState + 'static,
        threshold_edit: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
    ) -> Self {
        Self {
            state,
            dark,
            section_edit: Rc::new(section_edit),
            threshold_edit: Rc::new(threshold_edit),
            on_update_field: None,
            value_presentation_section: None,
        }
    }

    crate::ui::callbacks! {
        /// The `updateSettings` slot.
        on_update_field(&mut S, TableDataField);
    }

    crate::ui::setters! {
        /// The delegated `<ValuePresentationSettingsSection />` (T474).
        pub value_presentation_section: Option<El>;
    }

    fn select_row(&self, k: &Kit, layer: &mut Vec<El>, which: TableDataSelect) -> El {
        let settings = &self.state.settings;
        use RowCountMode::{Auto, Estimated, Exact};
        let (key, label, hint, menu) = match which {
            TableDataSelect::RowCountMode => {
                let key = "settings-row-count-mode";
                let choices = [
                    (Auto, "settings.rowCountMode.auto"),
                    (Exact, "settings.rowCountMode.exact"),
                    (Estimated, "settings.rowCountMode.estimated"),
                    (RowCountMode::None, "settings.rowCountMode.none"),
                ];
                let menu =
                    Select::from_pairs(key, choices.map(|(v, label)| (v.as_str(), t(label))))
                        .selected(settings.row_count_mode.as_str());
                (key, "settings.rowCountMode", None, menu)
            }
            TableDataSelect::DefaultTableSort => {
                let key = "settings-default-table-sort";
                let menu = Select::from_pairs(
                    key,
                    DefaultTableSort::ALL.map(|v| (v.as_str(), t(v.label_key()))),
                )
                .selected(settings.default_table_sort.as_str());
                (
                    key,
                    "settings.defaultTableSort",
                    Some("settings.defaultTableSort.hint"),
                    menu,
                )
            }
            TableDataSelect::GridDensity => {
                let key = "settings-grid-density";
                let menu = Select::from_pairs(
                    key,
                    GridDensity::ALL.map(|v| (v.as_str(), t(v.label_key()))),
                )
                .selected(settings.grid_density.as_str());
                (
                    key,
                    "settings.gridDensity",
                    Some("settings.gridDensity.hint"),
                    menu,
                )
            }
        };
        let toggle = self.section_edit.clone();
        let close = self.section_edit.clone();
        let mut menu = menu
            .label(t(label))
            .height(36.0)
            .open(self.state.open_select == Some(which))
            .on_toggle(move |s: &mut S| toggle(s).toggle_select(which))
            .on_close(move |s: &mut S| close(s).close_select());
        if let Some(update) = self.on_update_field.clone() {
            let edit = self.section_edit.clone();
            menu = menu.on_choose(move |s: &mut S, value, _| {
                if let Some(field) = which.parse(value) {
                    update(s, field);
                }
                edit(s).close_select();
            });
        }
        let field = menu.build(k, layer);
        setting_row(k, layer, format!("{key}-row"), t(label), hint.map(t), field)
    }

    /// The section (the React fragment of rows).
    pub fn build(self, k: &Kit, layer: &mut Vec<El>) -> El {
        let state = self.state;
        let mut body = crate::ui::layout::stack("table-data-settings-section", 20.0);

        body = body.child(self.select_row(k, layer, TableDataSelect::RowCountMode));

        // The threshold input (the `auto` mode only).
        if state.threshold_visible() {
            let label = "settings.rowCountEstimateThreshold";
            let lens = self.threshold_edit.clone();
            let mut field = input(
                k,
                "settings-row-count-threshold",
                label,
                &state.threshold_edit,
            )
            .width(128.0)
            .on_edit::<S>(move |s| lens(s));
            if let Some(update) = self.on_update_field.clone() {
                let read = self.threshold_edit.clone();
                field = field.on_change(move |s: &mut S, _| {
                    if let Some(rows) = parse_threshold(&read(s).text) {
                        update(s, TableDataField::RowCountEstimateThreshold(rows));
                    }
                });
            }
            body = body.child(plain_row(
                k,
                "settings-row-count-threshold-row",
                t(label),
                field.build(self.dark),
            ));
        }

        body = body
            .child(self.select_row(k, layer, TableDataSelect::DefaultTableSort))
            .child(self.select_row(k, layer, TableDataSelect::GridDensity));

        let mut grid_toggle =
            |key: &str, label: &str, hint: &str, checked, field: fn(bool) -> TableDataField| {
                let update = self.on_update_field.clone();
                toggle_row(
                    k,
                    layer,
                    ToggleRowSpec {
                        key: key.to_owned(),
                        label: t(label),
                        hint: Some(t(hint)),
                        checked,
                        disabled: false,
                    },
                    Rc::new(move |s: &mut S, value| {
                        if let Some(update) = &update {
                            update(s, field(value));
                        }
                    }),
                )
            };
        let grid = &state.settings;
        body = body
            .child(grid_toggle(
                "settings-grid-alternating-rows",
                "settings.gridAlternatingRows",
                "settings.gridAlternatingRows.hint",
                grid.grid_alternating_rows,
                TableDataField::GridAlternatingRows,
            ))
            .child(grid_toggle(
                "settings-grid-row-numbers",
                "settings.gridRowNumbers",
                "settings.gridRowNumbers.hint",
                grid.grid_row_numbers,
                TableDataField::GridRowNumbers,
            ))
            .child(grid_toggle(
                "settings-grid-auto-hide-scrollbar",
                "settings.gridAutoHideScrollbar",
                "settings.gridAutoHideScrollbar.hint",
                grid.grid_auto_hide_scrollbar,
                TableDataField::GridAutoHideScrollbar,
            ));

        // `<ValuePresentationSettingsSection />` (T474's slot).
        if let Some(section) = &self.value_presentation_section {
            body = body.child(section.clone());
        }

        body
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_browsing_menu_accepts_only_its_own_values() {
        use TableDataField as Field;
        use TableDataSelect as Menu;

        let allowed = [
            (
                Menu::RowCountMode,
                "auto",
                Field::RowCountMode(RowCountMode::Auto),
            ),
            (
                Menu::RowCountMode,
                "exact",
                Field::RowCountMode(RowCountMode::Exact),
            ),
            (
                Menu::RowCountMode,
                "estimated",
                Field::RowCountMode(RowCountMode::Estimated),
            ),
            (
                Menu::RowCountMode,
                "none",
                Field::RowCountMode(RowCountMode::None),
            ),
            (
                Menu::DefaultTableSort,
                "primaryKeyAsc",
                Field::DefaultTableSort(DefaultTableSort::PrimaryKeyAsc),
            ),
            (
                Menu::DefaultTableSort,
                "primaryKeyDesc",
                Field::DefaultTableSort(DefaultTableSort::PrimaryKeyDesc),
            ),
            (
                Menu::DefaultTableSort,
                "none",
                Field::DefaultTableSort(DefaultTableSort::None),
            ),
            (
                Menu::GridDensity,
                "compact",
                Field::GridDensity(GridDensity::Compact),
            ),
            (
                Menu::GridDensity,
                "standard",
                Field::GridDensity(GridDensity::Standard),
            ),
            (
                Menu::GridDensity,
                "relaxed",
                Field::GridDensity(GridDensity::Relaxed),
            ),
        ];
        for menu in [
            Menu::RowCountMode,
            Menu::DefaultTableSort,
            Menu::GridDensity,
        ] {
            for value in allowed
                .iter()
                .map(|entry| entry.1)
                .chain(["inherit", "", "AUTO", "unknown"])
            {
                let expected = allowed
                    .iter()
                    .find(|&&(m, wire, _)| (m, wire) == (menu, value));
                assert_eq!(menu.parse(value), expected.map(|v| v.2), "{menu:?} {value}");
            }
        }
    }

    #[test]
    fn the_guards_recognize_only_their_vocabularies() {
        for value in ["auto", "exact", "estimated", "none"] {
            assert!(is_row_count_mode(value), "{value} is a row count mode");
        }
        assert!(!is_row_count_mode("yolo"));
        assert_eq!(
            DefaultTableSort::from_wire("primaryKeyAsc"),
            Some(DefaultTableSort::PrimaryKeyAsc)
        );
        assert_eq!(
            DefaultTableSort::from_wire("primaryKeyDesc"),
            Some(DefaultTableSort::PrimaryKeyDesc)
        );
        assert_eq!(
            DefaultTableSort::from_wire("none"),
            Some(DefaultTableSort::None)
        );
        assert_eq!(
            DefaultTableSort::from_wire("inherit"),
            None,
            "the toolbar-only value is not a default"
        );
        assert_eq!(
            GridDensity::from_wire("compact"),
            Some(GridDensity::Compact)
        );
        assert_eq!(
            GridDensity::from_wire("relaxed"),
            Some(GridDensity::Relaxed)
        );
        assert_eq!(GridDensity::from_wire("cozy"), None);
    }

    #[test]
    fn the_threshold_commit_rounds_and_refuses() {
        assert_eq!(parse_threshold("1500"), Some(1500));
        assert_eq!(parse_threshold("1500.6"), Some(1501), "Math.round");
        assert_eq!(parse_threshold(" 42 "), Some(42), "trimmed");
        assert_eq!(parse_threshold("0"), Some(0));
        assert_eq!(parse_threshold("-5"), None, "negative refused");
        assert_eq!(parse_threshold("abc"), None, "NaN refused");
        assert_eq!(parse_threshold(""), None, "empty refused");
    }

    #[test]
    fn the_defaults_are_the_pre_settings_grid() {
        let settings = TableDataSettings::default();
        assert_eq!(settings.row_count_mode, RowCountMode::Auto);
        assert_eq!(settings.row_count_estimate_threshold, 200_000);
        assert_eq!(settings.default_table_sort, DefaultTableSort::PrimaryKeyAsc);
        assert_eq!(settings.grid_density, GridDensity::Standard);
        assert!(settings.grid_alternating_rows, "striped rows");
        assert!(settings.grid_row_numbers, "the # gutter");
        assert!(!settings.grid_auto_hide_scrollbar, "visible scrollbars");
    }

    #[test]
    fn the_threshold_row_is_the_auto_mode_only() {
        let mut state = TableDataSettingsState::new(&TableDataSettings::default());
        assert!(state.threshold_visible());
        state.resync(&TableDataSettings {
            row_count_mode: RowCountMode::Exact,
            ..TableDataSettings::default()
        });
        assert!(!state.threshold_visible(), "exact does not read it");
        state.resync(&TableDataSettings {
            row_count_mode: RowCountMode::None,
            ..TableDataSettings::default()
        });
        assert!(!state.threshold_visible());
        state.resync(&TableDataSettings::default());
        assert!(state.threshold_visible(), "auto reads it");
        // The draft re-seeds on resync (the controlled input): a
        // stale draft never survives the store's flow-back.
        state.threshold_edit = TextEdit::new("999".to_owned());
        state.resync(&TableDataSettings {
            row_count_estimate_threshold: 300_000,
            ..TableDataSettings::default()
        });
        assert_eq!(
            state.threshold_edit.text, "300000",
            "the draft mirrors the store"
        );

        state.threshold_edit = TextEdit::new("262000".to_owned());
        state.resync_settings_preserving_threshold_draft(&TableDataSettings {
            row_count_estimate_threshold: 262_000,
            ..TableDataSettings::default()
        });
        assert_eq!(state.settings.row_count_estimate_threshold, 262_000);
        assert_eq!(state.threshold_edit.text, "262000");
    }

    #[test]
    fn the_selects_open_one_at_a_time() {
        let mut state = TableDataSettingsState::new(&TableDataSettings::default());
        state.toggle_select(TableDataSelect::RowCountMode);
        assert_eq!(state.open_select, Some(TableDataSelect::RowCountMode));
        // A second press closes.
        state.toggle_select(TableDataSelect::RowCountMode);
        assert_eq!(state.open_select, None);
        // Another select's press switches.
        state.toggle_select(TableDataSelect::GridDensity);
        state.toggle_select(TableDataSelect::DefaultTableSort);
        assert_eq!(state.open_select, Some(TableDataSelect::DefaultTableSort));
        // The dismissal closes.
        state.close_select();
        assert_eq!(state.open_select, None);
    }
}
