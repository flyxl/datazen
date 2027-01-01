//! Transfer column mapping editor.
//!
//! The three actual callers own the destination table and source scope.
//! This component only maps columns: Auto Match/Clear, unmapped warning,
//! sticky header, per-row edits and select overlays. It renders no duplicate
//! target-name draft, recordset editor or placeholder source filter.
//!
//! The wizard database mapping owns the target field and the per-table
//! SourceDraft. The insert-only mapping routes own their exact catalog target.
//! Rows mount through ColumnMappingRow::build_inner, collecting all select
//! overlays into the caller's single kit root. The header stays above the
//! scrolling rows, with keys suffixed by the exact source column.

use crate::ui::prelude::*;
use std::collections::HashMap;
use std::rc::Rc;

use rune::{ScrollSpec, TextEdit};

use super::column_mapping_row::{
    target_options, ColumnMappingPatch, ColumnMappingRow, ColumnMappingRowVm, TargetOption,
    TransferColumnMapping,
};
use super::transfer_mapping_view::{
    auto_match_column_mappings, clear_unmapped_column_mappings, normalize_column_mappings,
    show_target_type, unmapped_target_columns, ColumnMappingTablePatch, TransferTableVm,
};

// ---------------------------------------------------------------------------
// Host-owned editor state
// ---------------------------------------------------------------------------

/// The per-row host state: the two `TextEdit` buffers the row edits into
/// and the target select's open flag. The shell owns one per normalized
/// mapping row, keyed by source column, and re-seeds the buffers from the
/// model whenever a patch lands (see [`ColumnMappingEditorState::resync_rows`]).
#[derive(Clone, Debug)]
pub struct ColumnMappingRowHost {
    pub source_column: String,
    pub target_column_edit: TextEdit,
    pub target_native_type_edit: TextEdit,
    pub target_select_open: bool,
}

impl ColumnMappingRowHost {
    fn new(mapping: &TransferColumnMapping) -> Self {
        Self {
            source_column: mapping.source_column.clone(),
            target_column_edit: TextEdit::new(mapping.target_column.clone()),
            target_native_type_edit: TextEdit::new(
                mapping.target_native_type.clone().unwrap_or_default(),
            ),
            target_select_open: false,
        }
    }
}

/// The host-owned editor state: the table snapshot, the two shell props,
/// and the edit buffers. The shell takes `&state` each frame and drives
/// every callback through one `editor_mut` accessor, the same shape as
/// `AiChatPanel`'s `panel_mut`.
#[derive(Clone, Debug)]
pub struct ColumnMappingEditorState {
    pub table: TransferTableVm,
    pub structure_mode: bool,
    pub disabled: bool,
    pub target_type_suggestions: HashMap<String, String>,
    pub rows: Vec<ColumnMappingRowHost>,
}

impl ColumnMappingEditorState {
    pub fn new(table: TransferTableVm, structure_mode: bool, disabled: bool) -> Self {
        let mut state = Self {
            table,
            structure_mode,
            disabled,
            target_type_suggestions: HashMap::new(),
            rows: Vec::new(),
        };
        state.resync_rows();
        state
    }

    /// The normalized mapping rows the shell renders (the same list React
    /// maps over: `normalizeColumnMappings(table)`).
    pub fn mappings(&self) -> Vec<TransferColumnMapping> {
        normalize_column_mappings(&self.table)
    }

    /// Re-seed column edits after applying a mapping patch.
    pub fn apply_table_patch(&mut self, patch: &ColumnMappingTablePatch) {
        patch.apply_to(&mut self.table);
        self.resync_rows();
    }

    /// Rebuild the per-row hosts from the current normalized mappings,
    /// reusing a host (with its select-open flag) when the same source
    /// column is still present, and re-seeding both edit buffers from the
    /// mapping — so an auto-match or clear that rewrites the model cannot
    /// leave a stale buffer behind.
    pub fn resync_rows(&mut self) {
        let mappings = normalize_column_mappings(&self.table);
        let mut old: HashMap<String, ColumnMappingRowHost> = std::mem::take(&mut self.rows)
            .into_iter()
            .map(|host| (host.source_column.clone(), host))
            .collect();
        let mut next = Vec::with_capacity(mappings.len());
        for mapping in &mappings {
            let mut host = match old.remove(&mapping.source_column) {
                Some(host) => host,
                None => ColumnMappingRowHost::new(mapping),
            };
            if host.target_column_edit.text != mapping.target_column {
                host.target_column_edit
                    .replace_text(mapping.target_column.clone());
            }
            let native = mapping.target_native_type.as_deref().unwrap_or_default();
            if host.target_native_type_edit.text != native {
                host.target_native_type_edit.replace_text(native);
            }
            next.push(host);
        }
        self.rows = next;
    }

    /// The S1 view model for row `index`, or `None` when the index is
    /// outside the normalized rows (defensive: the shell skips it).
    pub fn row_vm(&self, index: usize) -> Option<ColumnMappingRowVm> {
        let mappings = self.mappings();
        let mapping = mappings.get(index)?;
        let options = target_options(
            self.table.target_columns.as_deref().unwrap_or_default(),
            &mapping.target_column,
            t("transfer.mapping.pickTargetColumn"),
        );
        Some(self.row_vm_for(index, mapping, options))
    }

    /// The frame already owns the normalized list. Project only this row;
    /// do not normalize and clone every other column for each visible row.
    fn row_vm_for(
        &self,
        index: usize,
        mapping: &TransferColumnMapping,
        target_options: Vec<TargetOption>,
    ) -> ColumnMappingRowVm {
        let table = &self.table;
        ColumnMappingRowVm {
            row: mapping.clone(),
            create_new: table.create_new,
            show_target_type: show_target_type(self.structure_mode, table),
            source_type: table.source_type(&mapping.source_column).map(str::to_owned),
            suggested_target_type: self
                .target_type_suggestions
                .get(&mapping.source_column)
                .cloned(),
            type_text_updates_live: false,
            target_options,
            target_select_open: self
                .rows
                .get(index)
                .map(|host| host.target_select_open)
                .unwrap_or(false),
            disabled: self.disabled,
        }
    }
}

type EditorFn<S> = Rc<dyn Fn(&mut S) -> &mut ColumnMappingEditorState>;
type TableChange<S> = Rc<dyn Fn(&mut S, ColumnMappingTablePatch)>;

/// `ColumnMappingEditor` (React 35–193): the target-table input +
/// create-new toggle, the auto-match / clear-unmapped buttons, the
/// unmapped-target warning, the table header, and the row list.
///
/// `build` returns the inner editor element, **not** a kit root: the
/// caller roots the editor once (see the module docs on the mounting
/// decision). The rows' select listboxes are pushed into `layer`, which
/// the caller mounts alongside the root.
pub struct ColumnMappingEditor<'a, S: 'static> {
    state: &'a ColumnMappingEditorState,
    editor: Option<EditorFn<S>>,
    on_change: Option<TableChange<S>>,
}

impl<'a, S: 'static> ColumnMappingEditor<'a, S> {
    pub fn new(state: &'a ColumnMappingEditorState) -> Self {
        Self {
            state,
            editor: None,
            on_change: None,
        }
    }

    /// The state accessor every callback drives, e.g.
    /// `|state| &mut state.editor`. One accessor wires the whole editor;
    /// without it the shell renders read-only (see the module docs).
    pub fn editor_mut(
        mut self,
        f: impl Fn(&mut S) -> &mut ColumnMappingEditorState + 'static,
    ) -> Self {
        self.editor = Some(Rc::new(f));
        self
    }

    crate::ui::callbacks! {
        /// Every row/button commit carries the full column mapping list.
        on_change(&mut S, ColumnMappingTablePatch);
    }

    pub fn build(self, dark: bool, layer: &mut Vec<El>) -> El {
        let k = kit(dark);
        let state = self.state;
        let table = &state.table;
        // Both buttons own the same frame snapshot; the row renderer borrows it.
        let mappings = Rc::new(state.mappings());
        let unmapped_targets = unmapped_target_columns(table);
        let show_types = show_target_type(state.structure_mode, table);

        let change: TableChange<S> = self.on_change.clone().unwrap_or_else(|| Rc::new(|_, _| {}));
        let editor = self.editor.clone();

        // React root: `flex min-h-0 flex-1 flex-col gap-3`.
        let mut root = crate::ui::layout::full_column("data-transfer-column-editor")
            .h_full()
            .min_w(0.0)
            .min_h(0.0)
            .gap(12.0);

        root = root.child(self.actions_row(k, &change, Rc::clone(&mappings)));

        if !unmapped_targets.is_empty() {
            let warning = t("transfer.mapping.unmappedTargetWarning")
                .replace("{columns}", &unmapped_targets.join(", "));
            root = root.child(
                crate::ui::typography::warning_caption(k, warning)
                    .key("data-transfer-unmapped-target-warning")
                    .wrap(),
            );
        }

        // React table: `min-h-0 flex-1 overflow-auto rounded-lg border
        // border-edge bg-surface`. The header lives above the rows'
        // scroll container (sticky by construction, see the module docs).
        let mut table_el = crate::ui::layout::flexible_column("data-transfer-column-table")
            .flex_height()
            .fill(k.c.surface_base)
            .border(1.0, k.c.border_base);
        table_el = table_el.child(self.header_row(k, show_types));
        table_el = table_el.child(self.rows_list(dark, layer, &change, &editor, &mappings));
        root.child(table_el)
    }

    /// React 131–149: the auto-match / clear-unmapped ghost small buttons.
    fn actions_row(
        &self,
        k: &'static rune_kit::Kit,
        change: &TableChange<S>,
        mappings: Rc<Vec<TransferColumnMapping>>,
    ) -> El {
        let state = self.state;
        let table = &state.table;
        let disabled = state.disabled;
        let mut actions = row()
            .key("data-transfer-column-actions")
            .gap(8.0)
            .fit_width();

        // `handleAutoMatch`: the target pool is the source columns while
        // creating a new table, the target columns otherwise.
        let source_columns = table.auto_match_sources(&mappings);
        let target_columns = if table.create_new {
            source_columns.clone()
        } else {
            table.target_columns.clone().unwrap_or_default()
        };
        let existing = Rc::clone(&mappings);
        let auto_change = Rc::clone(change);
        let auto_match_label = t("transfer.mapping.autoMatch");
        let mut auto_match = Button::new(auto_match_label)
            .label_with(move |_, ink| {
                styled_text(auto_match_label, crate::ui::typography::SMALL_SEMIBOLD, ink)
            })
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .disabled(disabled);
        auto_match = auto_match.on_press(move |s: &mut S| {
            if disabled {
                return;
            }
            auto_change(
                s,
                ColumnMappingTablePatch {
                    column_mappings: Some(auto_match_column_mappings(
                        &source_columns,
                        &target_columns,
                        &existing,
                    )),
                    ..ColumnMappingTablePatch::default()
                },
            );
        });
        actions = actions.child(
            auto_match
                .build_keyed(k, "data-transfer-auto-match")
                .px(8.5),
        );

        let clear_change = Rc::clone(change);
        let clear_label = t("transfer.mapping.clearUnmapped");
        let mut clear = Button::new(clear_label)
            .label_with(move |_, ink| {
                styled_text(clear_label, crate::ui::typography::SMALL_SEMIBOLD, ink)
            })
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .disabled(disabled);
        clear = clear.on_press(move |s: &mut S| {
            if disabled {
                return;
            }
            clear_change(
                s,
                ColumnMappingTablePatch {
                    column_mappings: Some(clear_unmapped_column_mappings(&mappings)),
                    ..ColumnMappingTablePatch::default()
                },
            );
        });
        actions = actions.child(clear.build_keyed(k, "data-transfer-clear-unmapped").px(8.5));

        actions
    }

    /// React 152–166: the sticky header — source / [source type] /
    /// target / [target type] / skip, `text-[11px] font-semibold
    /// uppercase tracking-wider text-fg-muted`, `px-3 py-1.5`, on the
    /// `bg-surface-alt` strip with a bottom border.
    fn header_row(&self, k: &'static rune_kit::Kit, show_types: bool) -> El {
        let mut header = crate::ui::layout::control_group("data-transfer-column-header", 12.0)
            .px(12.0)
            .py(6.0)
            .fit_width()
            .fill(k.c.surface_weak)
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base);
        header = header.child(header_cell(
            t("transfer.mapping.sourceColumn").to_uppercase(),
            None,
            k,
        ));
        header.push_if(show_types, || {
            header_cell(
                t("transfer.mapping.sourceType").to_uppercase(),
                Some(112.0),
                k,
            )
        });
        header = header.child(header_cell(
            t("transfer.mapping.targetColumn").to_uppercase(),
            None,
            k,
        ));
        header.push_if(show_types, || {
            header_cell(
                t("transfer.mapping.targetType").to_uppercase(),
                Some(144.0),
                k,
            )
        });
        // `w-16 shrink-0 text-center`.
        header = header.child(row().w(64.0).center().child(header_cell(
            t("transfer.mapping.skip").to_uppercase(),
            None,
            k,
        )));
        header
    }

    /// React 167–181: the mapping rows, one S1 row per normalized mapping,
    /// mounted through `build_inner` (see the module docs). Rows without a
    /// host entry — impossible after `resync_rows`, guarded anyway — are
    /// skipped rather than panicking on an index.
    fn rows_list(
        &self,
        dark: bool,
        layer: &mut Vec<El>,
        change: &TableChange<S>,
        editor: &Option<EditorFn<S>>,
        mappings: &[TransferColumnMapping],
    ) -> El {
        let state = self.state;
        let columns = state.table.target_columns.as_deref().unwrap_or_default();
        let pick_label = t("transfer.mapping.pickTargetColumn");
        let has_empty = columns.iter().any(String::is_empty);
        // Preserve the Select debug uniqueness diagnostic for malformed
        // catalogs even while closed; valid rows need only their caption.
        let malformed_labels = cfg!(debug_assertions) && !state.table.create_new && {
            let labels: std::collections::BTreeSet<_> =
                columns.iter().map(String::as_str).collect();
            labels.len() != columns.len() || (!has_empty && labels.contains(pick_label))
        };
        let mut list = crate::ui::layout::flexible_column("data-transfer-column-rows")
            .flex_height()
            .scroll(ScrollSpec::default());
        for (index, mapping) in mappings.iter().enumerate() {
            let Some(host) = state.rows.get(index) else {
                continue;
            };
            // A closed target select only opens on input; it never steps
            // through its choices while closed. The opening frame restores
            // every option in the original order and with the original IDs.
            let current = mapping.target_column.as_str();
            let options = if state.table.create_new {
                Vec::new()
            } else if host.target_select_open
                || malformed_labels
                || (cfg!(debug_assertions)
                    && !has_empty
                    && !current.is_empty()
                    && current == pick_label)
            {
                target_options(columns, current, pick_label)
            } else {
                let label = if current.is_empty() && !has_empty {
                    pick_label
                } else {
                    current
                };
                vec![TargetOption::new(current, label)]
            };
            let mut vm = state.row_vm_for(index, mapping, options);
            let row_key = format!("data-transfer-column-row-{}", mapping.source_column);
            let row_source = mapping.source_column.clone();
            vm.type_text_updates_live = true;
            let mut row_builder = ColumnMappingRow::<S>::new(row_key, vm);
            if let Some(acc) = editor.clone() {
                let change = Rc::clone(change);
                let disabled = state.disabled;
                // Each closure below captures its own clone of the
                // accessor; the row builder takes them one at a time.
                let change_acc = Rc::clone(&acc);
                let close_source = row_source.clone();
                row_builder = row_builder
                    .target_column_edit(&host.target_column_edit)
                    .target_native_type_edit(&host.target_native_type_edit)
                    .on_change(move |s: &mut S, patch: ColumnMappingPatch| {
                        if disabled {
                            return;
                        }
                        let next = {
                            let ed = change_acc(s);
                            let mut current = ed.mappings();
                            if index >= current.len() {
                                return;
                            }
                            patch.apply_to(&mut current[index]);
                            current
                        };
                        // Choosing closes the listbox: the kit's
                        // `on_choose` documents that closing is the app's
                        // call, so the shell closes the row it chose from
                        // (matched by source column, not by index — the
                        // index can shift across a resync).
                        {
                            let ed = change_acc(s);
                            if let Some(host) = ed
                                .rows
                                .iter_mut()
                                .find(|host| host.source_column == close_source)
                            {
                                host.target_select_open = false;
                            }
                        }
                        change(
                            s,
                            ColumnMappingTablePatch {
                                column_mappings: Some(next),
                                ..ColumnMappingTablePatch::default()
                            },
                        );
                    });
                let edit_acc = Rc::clone(&acc);
                row_builder = row_builder.on_target_column_edit(move |s: &mut S| {
                    &mut edit_acc(s).rows[index].target_column_edit
                });
                let edit_acc = Rc::clone(&acc);
                row_builder = row_builder.on_target_native_type_edit(move |s: &mut S| {
                    &mut edit_acc(s).rows[index].target_native_type_edit
                });
                let toggle_acc = Rc::clone(&acc);
                row_builder = row_builder.on_toggle_select(move |s: &mut S| {
                    let ed = toggle_acc(s);
                    ed.rows[index].target_select_open = !ed.rows[index].target_select_open;
                });
                let close_acc = Rc::clone(&acc);
                row_builder = row_builder.on_close_select(move |s: &mut S| {
                    close_acc(s).rows[index].target_select_open = false;
                });
            }
            let (row_el, row_layer) = row_builder.build_inner(dark);
            layer.extend(row_layer);
            list = list.child(row_el);
        }
        list
    }
}

/// One header cell: 11pt semibold uppercase muted text. `width` is
/// `Some(w)` for the fixed `w-28` / `w-36` cells, `None` for the `flex-1`
/// source / target cells.
fn header_cell(label: String, width: Option<f32>, k: &rune_kit::Kit) -> El {
    let mut cell = k
        .muted_text(label, TextStyle::new(11.0, 600.0).lh(16.0).tracking(0.55))
        .truncate();
    match width {
        Some(w) => cell = cell.w(w),
        None => cell = cell.flex_width(),
    }
    cell
}
