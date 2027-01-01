//! Port of `packages/frontend/src/windows/connection/StructureView.tsx`.
//!
//! React is a read-only table-structure panel: a table-name header with an
//! optional Edit Structure button, a six-column column table (name / type /
//! nullable / default / key badges / comment) and a summary bar. It loads a
//! cached schema and highlights a `targetColumn` case-insensitively (with a
//! timed scroll+fade). The Rune port keeps every test id, i18n key, row and
//! state: the schema snapshot and highlight are host-fed VM fields, and the
//! edit intent is a [`StructureViewAction`] on an injected host port — no fake
//! IPC, timeout or promise lives here.
//!
//! ## Keys
//!
//! `struct-edit-structure` is React's `data-testid`, kept verbatim. Each row
//! carries the `struct-col-{name}` key (React's `data-struct-col="{name}"`); the
//! `struct-view-*` keys name the other Rune-side handles for tests.
//!
//! ## Documented deviations
//!
//! * `dataTypeTextClass` (per-SQL-type text colour) is reduced to the kit's
//!   mono text tokens; the type text is still shown verbatim.
//! * `lucide Pencil` is not in the registry; `ICON_LAYOUT` stands in for it.
//! * React's 150ms scroll / 1400ms fade are host-owned timers; the port renders
//!   the `highlighted_col` the host supplies.
//!
//! Bound views and connected column lists consume the exact same delivered
//! TableStructure. Only the transient layout options belong to this view.

use crate::ui::prelude::*;
use datazen_ui_api::{IndexSpec, StructureColumnDetail, TableStructure};
use std::rc::Rc;

use crate::icons::{ICON_LAYOUT, ICON_LOADER2};
use crate::ui::copyable::CopyableError;

const ROOT: &str = "structure-view";
pub const EDIT_KEY: &str = "struct-edit-structure";
pub const TABLE_KEY: &str = "structure-view-table";
pub const SUMMARY_KEY: &str = "structure-view-summary";
pub const LOADING_KEY: &str = "structure-view-loading";
pub const ERROR_KEY: &str = "structure-view-error";

/// The driver's explicit primary marker or its primary-index name list wins.
fn unique_secondary_indexes(schema: &TableStructure) -> impl Iterator<Item = &IndexSpec> {
    schema.indexes.iter().filter(move |index| {
        index.unique
            && index.primary != Some(true)
            && !schema.primary_index_names.contains(&index.name)
    })
}

pub fn unique_columns(schema: &TableStructure) -> impl Iterator<Item = &str> {
    unique_secondary_indexes(schema).flat_map(|index| index.columns.iter().map(String::as_str))
}

pub fn unique_index_count(schema: &TableStructure) -> usize {
    unique_secondary_indexes(schema).count()
}

/// First exact-name detail, matching the prior projection even for incomplete
/// or repeated metadata. No column or detail strings are cloned.
pub(super) fn column_detail<'a>(
    schema: &'a TableStructure,
    name: &str,
) -> Option<&'a StructureColumnDetail> {
    schema
        .column_details
        .iter()
        .find(|detail| detail.name == name)
}

/// Borrowed layout options. The delivered TableStructure remains the sole
/// data authority; selection and the optional edit intent are view concerns.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StructureViewVm<'a> {
    pub table_name: &'a str,
    pub target_column: Option<&'a str>,
    pub can_edit: bool,
    pub loading: bool,
    pub error: &'a str,
    pub schema: Option<&'a TableStructure>,
    /// The host clears the highlight after its fade; never infer it from
    /// target_column once cleared.
    pub highlighted_col: Option<&'a str>,
}

impl StructureViewVm<'_> {
    /// React's target-column match: first column whose lowercased name equals
    /// the lowercased `targetColumn`.
    pub fn matched_column(&self) -> Option<&str> {
        let target = self.target_column?.to_lowercase();
        let schema = self.schema?;
        schema
            .columns
            .iter()
            .find(|col| col.name.to_lowercase() == target)
            .map(|col| col.name.as_str())
    }

    /// The effective highlight: the host-owned `highlighted_col` is the sole
    /// source. React clears it after the fade and never re-derives it from
    /// `targetColumn` (which only seeds it on initial load).
    pub fn effective_highlight(&self) -> Option<&str> {
        self.highlighted_col
    }

    /// React `t('structView.fields', { count })`.
    pub fn fields_text(&self) -> String {
        let count = self.schema.map_or(0, |schema| schema.columns.len());
        t("structView.fields").replace("{count}", &count.to_string())
    }

    /// React `t('structView.primaryKeys', { count })`.
    pub fn primary_keys_text(&self) -> String {
        let count = self.schema.map_or(0, |schema| schema.primary_keys.len());
        t("structView.primaryKeys").replace("{count}", &count.to_string())
    }

    /// React `t('structView.uniqueIndexes', { count })`.
    pub fn unique_indexes_text(&self) -> String {
        let count = self.schema.map_or(0, unique_index_count);
        t("structView.uniqueIndexes").replace("{count}", &count.to_string())
    }

    /// React `t('common.indexCount', { count })`.
    pub fn index_count_text(&self) -> String {
        let count = self.schema.map_or(0, |schema| schema.indexes.len());
        t("common.indexCount").replace("{count}", &count.to_string())
    }

    /// React `t('common.foreignKeyCount', { count })`.
    pub fn foreign_key_count_text(&self) -> String {
        let count = self.schema.map_or(0, |schema| schema.foreign_keys.len());
        t("common.foreignKeyCount").replace("{count}", &count.to_string())
    }
}

/// The single host intent the view emits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StructureViewAction {
    EditStructure { table_name: String },
}

type ActionFn<S> = Rc<dyn Fn(&mut S, StructureViewAction) + 'static>;

pub(super) fn bound_view(state: &crate::AppState, title: &str, dark: bool) -> El {
    let mut vm = StructureViewVm {
        table_name: title,
        ..Default::default()
    };
    match super::structure::bound_structure_result(state) {
        Some(Ok(structure)) => {
            if let Some(error) = structure.column_error.as_deref() {
                return error_body::<crate::AppState>(error, dark);
            }
            vm.schema = Some(structure);
        }
        Some(Err(error)) => vm.error = error,
        None => vm.loading = true,
    }
    build::<crate::AppState>(&vm, None, dark)
}

// Matches the fixed colgroup in React StructureView.
const COLUMN_SHARES: [f32; 6] = [0.24, 0.17, 0.16, 0.15, 0.12, 0.16];
const COLUMN_TABLE_MIN_WIDTH: f32 = 600.0;

fn column_cell(cell: El, width: f32) -> El {
    cell.truncate().w(width).min_w(width).px(16.0).py(10.0)
}

/// Build the view.
pub fn build<S: 'static>(
    vm: &StructureViewVm<'_>,
    on_action: Option<ActionFn<S>>,
    dark: bool,
) -> El {
    // React's guard order: loading → error → !schema (renders null).
    if vm.loading {
        return loading_body(dark);
    }
    if !vm.error.is_empty() {
        return error_body::<S>(vm.error, dark);
    }
    let schema = match vm.schema {
        Some(schema) => schema,
        None => {
            return layout::full_column("structure-view-none")
                .h_full()
                .a11y_hidden()
        }
    };

    let k = kit(dark);
    let highlight = vm.effective_highlight();
    let pk = &schema.primary_keys;
    let unique = unique_columns(schema).collect::<Vec<_>>();

    let mut root = layout::pane(ROOT);

    // ── Header ──────────────────────────────────────────────────────────────
    let mut header = table_header(vm.table_name, dark);
    if vm.can_edit {
        let mut edit =
            button::small(t("common.editStructure"), ButtonVariant::Outline).icon(&ICON_LAYOUT);
        if let Some(on_action) = on_action.clone() {
            let table = vm.table_name.to_owned();
            edit = edit.on_press(move |s: &mut S| {
                on_action(
                    s,
                    StructureViewAction::EditStructure {
                        table_name: table.clone(),
                    },
                )
            });
        }
        header = header.child(edit.build_keyed(k, EDIT_KEY));
    }
    root = root.child(header);

    // ── Column table ────────────────────────────────────────────────────────
    let width = rune::memo::layout_size("structure-view-table-scroll")
        .map_or(COLUMN_TABLE_MIN_WIDTH, |[width, _]| {
            width.max(COLUMN_TABLE_MIN_WIDTH)
        });
    let widths = COLUMN_SHARES.map(|share| share * width);
    let header_row = layout::aligned_row("structure-view-col-header", 0.0)
        .fill(k.c.layer_02)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base);
    let header_row = [
        t("structView.fieldName"),
        t("structView.type"),
        t("structView.nullable"),
        t("structView.defaultValue"),
        t("structView.primaryKey"),
        t("structView.comment"),
    ]
    .into_iter()
    .enumerate()
    .fold(header_row, |acc, (index, label)| {
        acc.child(column_cell(
            typography::secondary(k, label).key(format!("structure-view-head-{index}")),
            widths[index],
        ))
    });
    let mut table = col().key(TABLE_KEY).w(width).child(header_row);
    for column in &schema.columns {
        let detail = column_detail(schema, &column.name);
        let is_target = highlight == Some(column.name.as_str());
        let mut tr = layout::flexible_aligned_row(format!("struct-col-{}", column.name), 0.0)
            .fill(if is_target {
                k.c.surface_raised
            } else {
                k.c.layer_01
            })
            .border_sides(
                [0.0, 0.0, 1.0, 0.0],
                if is_target {
                    k.c.border_focus
                } else {
                    k.c.border_base
                },
            );
        tr = tr.child(column_cell(
            typography::code(k, column.name.clone())
                .key(format!("struct-col-name-{}", column.name)),
            widths[0],
        ));
        tr = tr.child(column_cell(
            text(column.sql_type.clone())
                .key(format!("struct-col-type-{}", column.name))
                .font(k.ty.mono)
                .color(crate::support::data_type_colors::data_type_color(
                    Some(&column.sql_type),
                    None,
                    dark,
                )),
            widths[1],
        ));
        let nullable = if column.nullable { "YES" } else { "NO" };
        tr = tr.child(column_cell(
            text(nullable.to_owned())
                .key(format!("struct-col-nullable-{}", column.name))
                .font(k.ty.text_small)
                .color(if column.nullable {
                    k.c.success.fg
                } else {
                    k.c.text_muted
                }),
            widths[2],
        ));
        let default = match detail.and_then(|detail| detail.default_value.as_deref()) {
            Some(value) if !value.is_empty() => value.to_owned(),
            _ => "—".to_owned(),
        };
        tr = tr.child(column_cell(
            typography::muted_code(k, default).key(format!("struct-col-default-{}", column.name)),
            widths[3],
        ));
        let mut badges = column_cell(
            row()
                .key(format!("struct-col-badges-{}", column.name))
                .gap(4.0)
                .flex_wrap(),
            widths[4],
        );
        if pk.iter().any(|name| name == &column.name) {
            badges = badges.child(badge("PK", "struct-col-pk", k));
        }
        if unique.contains(&column.name.as_str()) {
            badges = badges.child(badge("UQ", "struct-col-uq", k));
        }
        badges.push_if(detail.is_some_and(|detail| detail.auto_increment), || {
            badge("AI", "struct-col-ai", k)
        });
        tr = tr.child(badges);
        tr = tr.child(column_cell(
            typography::secondary(
                k,
                detail
                    .and_then(|detail| detail.comment.as_deref())
                    .unwrap_or_default(),
            )
            .key(format!("struct-col-comment-{}", column.name)),
            widths[5],
        ));
        table = table.child(tr);
    }
    root = root.child(
        layout::full_row("structure-view-table-scroll")
            .flex_height()
            .scroll_xy()
            .child(table),
    );

    root.child(summary_body(vm, dark))
}

pub(super) fn table_header(table_name: &str, dark: bool) -> El {
    let k = kit(dark);
    layout::full_row("structure-view-header")
        .px(16.0)
        .py(12.0)
        .gap(8.0)
        .center_y()
        .child(
            k.base_text(table_name.to_owned(), rune::TextStyle::new(16.0, 600.0))
                .key("structure-view-table-name")
                .truncate(),
        )
        .child(row().grow(1.0))
}

pub(super) fn summary_body(vm: &StructureViewVm<'_>, dark: bool) -> El {
    let k = kit(dark);
    layout::full_row(SUMMARY_KEY)
        .gap(12.0)
        .px(14.0)
        .py(10.0)
        .center_y()
        .fill(k.c.layer_02)
        .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_base)
        .flex_wrap()
        .child(typography::caption(k, vm.fields_text()).key("structure-view-fields"))
        .child(typography::caption(k, vm.primary_keys_text()).key("structure-view-pks"))
        .child(typography::caption(k, vm.unique_indexes_text()).key("structure-view-uniques"))
        .child(typography::caption(k, vm.index_count_text()).key("structure-view-indexes"))
        .child(typography::caption(k, vm.foreign_key_count_text()).key("structure-view-fks"))
}

pub(super) fn badge(label: &str, key: &str, k: &rune_kit::Kit) -> El {
    row()
        .key(key)
        .px(5.0)
        .py(2.0)
        .radius(4.0)
        .fill(k.c.layer_02)
        .child(typography::accent_caption(k, label.to_owned()))
}

fn loading_body(dark: bool) -> El {
    let k = kit(dark);
    layout::pane(LOADING_KEY)
        .center()
        .gap(8.0)
        .child(icon(&ICON_LOADER2, 18.0).color(k.c.text_muted))
        .child(typography::secondary(k, t("common.loadingTableStructure")))
}

fn error_body<S: 'static>(error: &str, dark: bool) -> El {
    let k = kit(dark);
    layout::pane(ERROR_KEY)
        .center()
        .child(CopyableError::new("structure-view-error-copy", error.to_owned()).build::<S>(k))
}
