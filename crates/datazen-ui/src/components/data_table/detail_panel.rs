//! T236: the row-detail drawer, ported from
//! `packages/frontend/src/components/DataTable/DetailPanel.tsx`.
//!
//! The aside that shows one row's fields beside the grid: a column search,
//! one field row per column, and the same value presentation the grid reads.
//! The drawer shows the **same columns** as the grid next to it (the driver's
//! `cellTypeHints` answer the same type question, and the presentation plans
//! are built from the same (columns, source, snapshot) triple), so grid and
//! aside agree cell for cell.
//!
//! | React piece | here |
//! |---|---|
//! | `DetailPanelProps` | [`DetailPanel`] builder + [`DetailPanelState`] |
//! | `filteredColumns` (`useMemo`) | [`filtered_columns`] |
//! | `multiRow` | [`multi_row`] |
//! | `FieldRow`'s type/value classification | [`FieldFacts`] / [`field_facts`] |
//! | the display `<pre>`'s content chain | [`displayed_text`] |
//! | the blob line's byte count | [`blob_byte_count`] |
//! | `InlineFieldEditor.commit` | [`commit_field_edit`] |
//! | `InlineFieldEditor.handleKeyDown` (the model) | [`editor_key_decision`] / [`EditorKeyDecision`] (Enter commits a short field; a long-text field's Return inserts the newline via `on_submit`, the `ai_context_settings` shape) |
//! | the search box's `TextEdit` | [`DetailPanelState::query`] |
//! | BUG-005's display/edit modes | [`DetailPanelState::enter_edit`] / [`exit_edit`] |
//! | `quickLookOpen` per field | [`DetailPanelState::quick_look`] |
//! | `presentationColumn` | [`DetailPanelState::presentation_column`] |
//! | `isBlobType` / `isJsonValue` / `prettyJson` imports | [`super::quick_look_dialog`] (T378's file, started early) |
//! | `ColumnPresentationDialog` | actual host-owned dialog mounted independently of the drawer |
//!
//! ## Deliberate boundaries
//!
//! * **QuickLookDialog awaits T378** (same segment): the drawer owns the
//!   state and the gate (`can_quick_look` + [`DetailPanelState::quick_look`])
//!   and renders the per-field button, but the dialog element itself is not
//!   mounted yet; T378 grows `quick_look_dialog.rs` into the viewer and adds
//!   the mount.
//! * The session-merged snapshot (`useSessionValuePresentationSnapshot`) is a
//!   host-side merge through the ported
//!   `hooks::use_column_presentation_session` hook, exactly as DataTable
//!   consumes it; the drawer receives the already-merged snapshot.
//! * The type label's Tailwind class (`dataTypeTextClass`) is the kit's
//!   semantic colour token here: [`crate::support::data_type_colors::data_type_color`].
//!
//! ## Deviations from the React source (deliberate)
//!
//! - `value.length` is UTF-16 code units in React; the byte-count line and
//!   the quick-look gate count Unicode code points
//!   ([`crate::support::to_edit_string::count_code_points`]), the same
//!   documented convention the rest of the crate pins.
//! - The hover-only reveal of the quick-look / presentation buttons
//!   (`opacity-0 group-hover:opacity-100`) stays visible: Rune rows have no
//!   group-hover cascade, and an always-visible affordance beats an
//!   invisible one (the buttons remain `title`-labelled).
//! - `Number(trimmed)` in the commit path accepts only the plain
//!   decimal/exponent forms `f64` parses; JS-only spellings (`0x10`,
//!   whitespace padding) degrade to the null commit instead of their JS
//!   values, and the wire's `NaN → null` equivalence is kept verbatim.
//! - `toLocaleString` is not involved here; the badge's `{count}` placeholder
//!   is formatted by the caller (`t("detail.editingRows")` keeps `{count}`).
//! - **Commits land on Return, not on blur** (the T023-S3 /
//!   `column_mapping_editor` shape): Rune exposes no field-level Escape or
//!   blur hook, so the short field's `on_submit` is the commit and the
//!   long-text field's `on_submit` inserts the newline React's textarea
//!   inserts. The runtime's field Escape blurs the caret and nothing else:
//!   the editing entry stays until a submit, and the next activation re-seeds
//!   the local from the value — which is React's Escape restore; React's
//!   blur-commit is the same deviation class. React's `autoFocus` on the
//!   editor is the field's own click (Rune has no programmatic focus).
//!
//! The element keys: the root is `detail-panel`; the field rows are
//! `detail-field-<index>` (Rune keys derive from position, React's list key
//! `col.id` is parity-only), and the presentation button keeps React's
//! `data-testid` shape `detail-field-presentation-<column name>` as its key.

// The drawer's host (the grid shell that mounts the aside beside it) lands
// with a later task; until then nothing in the crate constructs the view.

mod field_values;
mod legacy_fields;
mod owned_column_presentation;
mod owned_fields;

pub use field_values::{
    blob_byte_count, blob_line, commit_field_edit, displayed_text, editing_rows_text,
    editor_key_decision, field_facts, filtered_columns, multi_row, EditorKeyDecision, FieldCommit,
    FieldFacts,
};
pub(crate) use owned_fields::{
    owned_inline_text_input, owned_quick_look_key, OwnedField, OwnedValue,
};
#[cfg(test)]
mod owned_renderer_tests;
#[cfg(test)]
mod presentation_tests;

use crate::ui::field::FieldFrame;
use crate::ui::prelude::*;
use std::collections::BTreeMap;
use std::rc::Rc;

use rune::{text_input, TextEdit};
use serde_json::Value;

use super::column_presentation_dialog::ValuePresentationSnapshot;
use super::column_presentation_plan::{ColumnSource, TimestampPresenter};
use super::table_header::Column;
use crate::icons::{ICON_SEARCH, ICON_X};
use crate::support::cell_types::CellTypeHints;
use crate::support::to_edit_string::to_edit_string;
use crate::support::value_presentation::registry::ValuePresentationRegistry;

// Tailwind → pt constants (the codebase's px-to-pt convention).
const ASIDE_W: f32 = 288.0; // w-72
const HEADER_H: f32 = 40.0; // h-10
const HEADER_PAD_X: f32 = 12.0; // px-3
const HEADER_GAP: f32 = 8.0; // gap-2
const SEARCH_PAD_X: f32 = 12.0; // px-3
const SEARCH_PAD_Y: f32 = 8.0; // py-2
const SEARCH_ICON: f32 = 14.0; // h-3.5 w-3.5
const CLEAR_ICON: f32 = 12.0; // h-3 w-3
const FIELD_ICON: f32 = 12.0; // h-3 w-3 (Maximize2)
const INPUT_H: f32 = 28.0; // h-7
const INPUT_PAD_X: f32 = 8.0; // px-2 (the editor)
const INPUT_PAD_Y: f32 = 4.0; // py-1 (the editor)
const FIELD_PAD_X: f32 = 12.0; // px-3
const FIELD_PAD_Y: f32 = 10.0; // py-2.5
const FIELD_GAP: f32 = 6.0; // gap-1.5
const FIELD_LABEL_GAP: f32 = 4.0; // mb-1
const PRE_MAX_H: f32 = 128.0; // max-h-32
const BADGE_PAD_X: f32 = 8.0; // px-2
const BADGE_PAD_Y: f32 = 2.0; // py-0.5
const BADGE_RADIUS: f32 = 8.0; // rounded-full → the crate's pill radius
const BUTTON_PAD: f32 = 2.0; // p-0.5
const EDITOR_MIN_H: f32 = 28.0; // min-h-[28px] (the textarea form)
/// The byte budget a string must exceed before the quick-look gate opens
/// (React's `value.length > 120`).
const QUICK_LOOK_MIN_LENGTH: usize = 120;

// ---------------------------------------------------------------------------
// The drawer's state (the host owns one; React's hooks land here)
// ---------------------------------------------------------------------------

/// The drawer's own UI state — everything React kept in `useState` inside
/// `DetailPanel` and its two children. The row, the columns and the props
/// are per-frame inputs ([`DetailPanel`]); only the editable state lives
/// here.
#[derive(Clone, Debug, Default)]
pub struct DetailPanelState {
    /// The search box's text (`query`).
    pub query: TextEdit,
    /// BUG-005's per-field edit state: a column name → its editor text. A
    /// field with no entry is in the display state (the default); entering
    /// the editor seeds it with `toEditString(value)` and leaving drops it,
    /// which is React's `useEffect` reset in the ownership world.
    pub editing: BTreeMap<String, TextEdit>,
    /// Which column's Quick Look is open (`quickLookOpen`, per field);
    /// the dialog element itself awaits T378.
    pub quick_look: Option<String>,
    /// Which column's presentation dialog is open (`presentationColumn`).
    pub presentation_column: Option<String>,
}

impl DetailPanelState {
    /// The empty drawer: no query, every field displaying, nothing open.
    pub fn new() -> Self {
        Self::default()
    }

    /// BUG-005's "enter the editor": seed the field's local text with the
    /// value's edit form (React's `useState(display)` on mount — the local
    /// starts from the raw value, never the presented one).
    pub fn enter_edit(&mut self, column: &str, value: &Value) {
        self.editing
            .insert(column.to_owned(), TextEdit::new(to_edit_string(value)));
    }

    /// BUG-005's "return to display": drop the field's local text. The next
    /// entry re-seeds it, which is the reset half of React's `useEffect`.
    pub fn exit_edit(&mut self, column: &str) {
        self.editing.remove(column);
    }

    /// The field's editor text, if the field is editing.
    pub fn field_editor(&self, column: &str) -> Option<&TextEdit> {
        self.editing.get(column)
    }

    /// The search text as the filter reads it (the raw `TextEdit` string).
    pub fn query_text(&self) -> &str {
        &self.query.text
    }
}

// ---------------------------------------------------------------------------
// The view
// ---------------------------------------------------------------------------

/// The drawer, one per grid. Callers wire the per-frame data (row, columns,
/// selection) plus the host callbacks; [`build`](DetailPanel::build) paints
/// the aside and, when the presentation dialog is open, its layer element.
pub struct DetailPanel<'a, S> {
    state: &'a DetailPanelState,
    open: bool,
    columns: &'a [Column],
    row: Option<&'a Value>,
    header_action: Option<El>,
    above_header: Option<El>,
    owned_fields: Option<Option<&'a [OwnedField<'a>]>>,
    owned_label: Option<&'a dyn Fn(u32, &str) -> Option<String>>,
    search_epoch: Option<u64>,
    query_search_scope: Option<String>,
    owned_row: Option<(u32, u64, u64)>,
    search_changed: Option<Rc<dyn Fn(&mut S, &mut Tx)>>,
    search_clear: Option<Rc<dyn Fn(&mut S, &mut Tx)>>,
    owned_quick_look: Option<Rc<dyn Fn(&mut S, u32, &mut Tx)>>,
    owned_edit: Option<Rc<dyn Fn(&mut S, u32, &mut Tx)>>,
    owned_inline: Option<(u32, El)>,
    row_index: Option<usize>,
    editable: bool,
    selected_rows: usize,
    cell_type_hints: Option<&'a CellTypeHints>,
    presentation_snapshot: Option<&'a ValuePresentationSnapshot>,
    presentation_source: Option<&'a ColumnSource>,
    presentation_registry: Option<&'a ValuePresentationRegistry>,
    presentation_presenter: Option<&'a TimestampPresenter>,
    on_field_edit: Option<Rc<dyn Fn(&mut S, usize, &str, Value)>>,
    host: Option<Rc<dyn Fn(&mut S) -> &mut DetailPanelState>>,
    on_open_column_presentation: Option<Rc<dyn Fn(&mut S, &str)>>,
}

impl<'a, S: 'static> DetailPanel<'a, S> {
    /// The drawer for `state`, closed until [`open`](DetailPanel::open).
    pub fn new(state: &'a DetailPanelState) -> Self {
        Self {
            state,
            open: false,
            columns: &[],
            row: None,
            header_action: None,
            above_header: None,
            owned_fields: None,
            owned_label: None,
            search_epoch: None,
            query_search_scope: None,
            owned_row: None,
            search_changed: None,
            search_clear: None,
            owned_quick_look: None,
            owned_edit: None,
            owned_inline: None,
            row_index: None,
            editable: false,
            selected_rows: 0,
            cell_type_hints: None,
            presentation_snapshot: None,
            presentation_source: None,
            presentation_registry: None,
            presentation_presenter: None,
            on_field_edit: None,
            host: None,
            on_open_column_presentation: None,
        }
    }

    crate::ui::setters! {
        /// React `open`: `false` mounts nothing.
        pub open: bool;
        /// The grid's columns — the drawer shows the same columns, so the type
        /// labels answer the same question the grid's do.
        pub columns: &'a [Column];
        /// The selected row (`row[col.name]` reads each field; `None` paints the
        /// no-selection line).
        pub row: Option<&'a Value>;
        /// Dedicated read-only Table input. None means no selected row and
        /// never falls through to the legacy missing-field-as-NULL path.
        pub(crate) header_action: Option<El>;
        /// An actual owner's notice above the header, within the same aside.
        pub(crate) above_header: Option<El>;
    }

    pub(crate) fn owned_read_only(
        mut self,
        row: Option<&'a [OwnedField<'a>]>,
        search_epoch: u64,
    ) -> Self {
        self.owned_fields = Some(row);
        self.search_epoch = Some(search_epoch);
        self
    }

    /// Borrow the live owner's display-only label projection. The renderer
    /// invokes it only for visible fields, and never for editing or NULL.
    pub(crate) fn owned_display_label(
        mut self,
        label: &'a dyn Fn(u32, &str) -> Option<String>,
    ) -> Self {
        self.owned_label = Some(label);
        self
    }

    /// Query results own a distinct input scope (editor, result, and epoch).
    /// Keep the Table search keys and their lease checks unchanged.
    pub(crate) fn query_search_scope(mut self, scope: String) -> Self {
        self.query_search_scope = Some(scope);
        self
    }

    pub(crate) fn on_owned_inline(
        mut self,
        editor: Option<(u32, El)>,
        open: impl Fn(&mut S, u32, &mut Tx) + 'static,
    ) -> Self {
        self.owned_inline = editor;
        self.owned_edit = Some(Rc::new(open));
        self
    }

    pub(crate) fn on_owned_quick_look(
        mut self,
        row: u32,
        row_revision: u64,
        visibility: u64,
        f: impl Fn(&mut S, u32, &mut Tx) + 'static,
    ) -> Self {
        self.owned_row = Some((row, row_revision, visibility));
        self.owned_quick_look = Some(Rc::new(f));
        self
    }

    pub(crate) fn on_owned_search(
        mut self,
        change: impl Fn(&mut S, &mut Tx) + 'static,
        clear: impl Fn(&mut S, &mut Tx) + 'static,
    ) -> Self {
        self.search_changed = Some(Rc::new(change));
        self.search_clear = Some(Rc::new(clear));
        self
    }

    crate::ui::setters! {
        /// React `rowIndex` — the row the edits commit to.
        pub row_index: Option<usize>;
        /// React `editable`: whether the fields offer the editor at all.
        pub editable: bool;
        /// The size of React's `selectedRows` set (the badge only needs the
        /// count).
        pub selected_rows: usize;
        /// React `cellTypeHints`.
        pub cell_type_hints: &'a CellTypeHints => Some;
        /// The session-merged presentation snapshot (the host merges through the
        /// ported session hook, the same merge DataTable consumes).
        pub presentation_snapshot: &'a ValuePresentationSnapshot => Some;
        /// React `presentationSource` (the table identity; `None` for
        /// query-result columns, where overrides are unavailable).
        pub presentation_source: &'a ColumnSource => Some;
        /// React `presentationRegistry` (the default is the global one when the
        /// caller wires none).
        pub presentation_registry: &'a ValuePresentationRegistry => Some;
        /// The timestamp engine's presenter, the same one the dialog previews
        /// with; `None` leaves `ready` plans on the `plan-error` fallback.
        pub presentation_presenter: &'a TimestampPresenter => Some;
    }

    crate::ui::callbacks! {
        /// React `onFieldEdit(row, col, value)` — the drawer's edit commits.
        /// Without it the fields never offer the editor (`editable &&
        /// onCommit` in React).
        on_field_edit(&mut S, usize, &str, Value);
        /// The drawer's own state accessor — the search box, the per-field edit
        /// state and the quick-look / presentation records live behind it.
        host(&mut S) -> &mut DetailPanelState;
        /// React `onOpenColumnPresentation` (T09): the aside field-menu entry.
        /// The button mounts only when the callback exists, exactly as React's
        /// `{onOpenColumnPresentation && (<button …>)}`; the host bridges the
        /// drawer's `presentationColumn` and the dialog state's config/open.
        on_open_column_presentation(&mut S, &str);
    }

    /// Build the aside. The real host mounts the shared presentation dialog
    /// separately. Keep the existing layer argument for the legacy builder's
    /// callers; a closed drawer mounts nothing.
    pub fn build(mut self, dark: bool, _layer: &mut Vec<El>) -> Option<El> {
        if !self.open {
            return None;
        }
        let k = kit(dark);
        let multi = multi_row(self.row_index, self.selected_rows);

        let header_action = self.header_action.take();
        let above_header = self.above_header.take();
        let mut aside = col()
            .key("detail-panel")
            .w(ASIDE_W)
            .h_full()
            .fill(k.c.layer_01)
            .border_sides([0.0, 0.0, 0.0, 1.0], k.c.border_base)
            .children(above_header)
            .child(self.header(&k, multi, header_action));

        // The mounted Table Detail is a fixed-width peer of the grid.
        // Preserve the old sizing for the generic renderer.
        aside = if self.owned_fields.is_some() {
            aside.min_w(ASIDE_W).max_w(ASIDE_W)
        } else {
            aside.shrink()
        };

        let inline = self.owned_inline.take();
        let body = if let Some(fields) = self.owned_fields {
            if let Some(fields) = fields {
                crate::ui::layout::vertical_pane("detail-panel-body")
                    .child(self.search_row(&k))
                    .child(self.owned_field_list(&k, fields, dark, inline))
            } else {
                col()
                    .key("detail-panel-empty-row")
                    .grow(1.0)
                    .items_center()
                    .child(
                        typography::caption(k, t("detail.noSelection"))
                            .key("detail-panel-no-selection"),
                    )
            }
        } else {
            match self.row {
                // React's null row: the centered no-selection line, and nothing
                // else (no search box either — it lives inside the non-null arm).
                None => col()
                    .key("detail-panel-empty-row")
                    .grow(1.0)
                    .items_center()
                    .child(
                        typography::caption(k, t("detail.noSelection").to_owned())
                            .key("detail-panel-no-selection"),
                    ),
                Some(row) => {
                    let mut body = col().key("detail-panel-body").grow(1.0);
                    body = body.child(self.search_row(&k));
                    body = body.child(self.field_list(&k, row, dark));
                    body
                }
            }
        };
        aside = aside.child(body);

        Some(aside)
    }

    /// The title row: `DETAIL` on the left, the bulk-edit badge when
    /// `multiRow`.
    fn header(&self, k: &Kit, multi: bool, action: Option<El>) -> El {
        let mut header = row()
            .key("detail-panel-header")
            .h(HEADER_H)
            .shrink()
            .items_center()
            .justify_between()
            .gap(HEADER_GAP)
            .px(HEADER_PAD_X)
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base);
        header = header.child(
            k.muted_text(t("detail.title").to_owned(), k.ty.text_xsmall_medium)
                .key("detail-panel-title")
                .text_case(rune::TextCase::Uppercase),
        );
        if multi {
            header = header.child(
                typography::accent_caption(k, editing_rows_text(self.selected_rows))
                    .key("detail-panel-editing-rows")
                    .px(BADGE_PAD_X)
                    .py(BADGE_PAD_Y)
                    .radius(BADGE_RADIUS)
                    .fill(k.alpha(k.c.text_accent, 0.15)),
            );
        }
        header.children(action)
    }

    fn search_key(&self, control: &str) -> String {
        if let Some(scope) = &self.query_search_scope {
            return format!("query-detail-search-{control}-{scope}");
        }
        let mut key = format!("detail-panel-search-{control}");
        if let Some(epoch) = self.search_epoch {
            key.push_str(&format!("-{epoch}"));
        }
        key
    }

    /// The search row: the leading search glyph, the mono query input and,
    /// while a query is typed, the trailing clear button.
    fn search_row(&self, k: &Kit) -> El {
        let state = self.state;
        let mut search = row()
            .key("detail-panel-search")
            .shrink()
            .items_center()
            .border_sides([0.0, 0.0, 1.0, 0.0], k.alpha(k.c.border_base, 0.5))
            .px(SEARCH_PAD_X)
            .py(SEARCH_PAD_Y)
            .child(
                icon(&ICON_SEARCH, SEARCH_ICON)
                    .key("detail-panel-search-icon")
                    .color(k.c.text_muted),
            );

        // React's input: `h-7 w-full rounded-sm border border-edge/50
        // bg-surface-raised/30 pl-8 pr-7 font-mono text-xs`. The leading
        // glyph and trailing clear button are siblings in the row here (React
        // absolutely positions them inside the input's own padding), so the
        // field grows instead of taking the full width — the clear button
        // keeps its space at the row's end instead of being squeezed out.
        let mut input = text_input(&state.query, k.ty.mono)
            .key(self.search_key("input"))
            .flex_width()
            .min_h(INPUT_H)
            .px(INPUT_PAD_X)
            .field_frame(k, state.query.focused)
            .label(t("detail.searchColumns"))
            .placeholder(t("detail.searchColumns"), k.alpha(k.c.text_faint, 0.7));
        if let Some(host) = &self.host {
            let host = Rc::clone(host);
            input = input.on_edit(rune::edit_access(move |s: &mut S| &mut host(s).query));
        }
        if let Some(change) = self.search_changed.as_ref() {
            let change = Rc::clone(change);
            input = input.on_input_change(move |s: &mut S, tx| change(s, tx));
        }
        search = search.child(input);

        // The clear button mounts only while a query is typed
        // (`{query && (<button …>)}`).
        if !state.query.text.is_empty() {
            let mut clear = row()
                .key(self.search_key("clear"))
                .shrink()
                .items_center()
                .radius(crate::ui::BUTTON_RADIUS)
                .py(BUTTON_PAD)
                .focusable(true)
                .focus_ring(2.0, 2.0, k.c.border_focus)
                .hover(k.c.surface_raised)
                .help(t("detail.clearSearch").to_owned())
                .child(
                    icon(&ICON_X, CLEAR_ICON)
                        .key("detail-panel-search-clear-icon")
                        .color(k.c.text_muted),
                );
            if let Some(clear_owned) = self.search_clear.as_ref() {
                let clear_owned = Rc::clone(clear_owned);
                clear = clear.on_press(move |s: &mut S, tx: &mut rune::Tx| clear_owned(s, tx));
            } else if let Some(host) = &self.host {
                let host = Rc::clone(host);
                clear = clear.on_press(move |s: &mut S| {
                    // React's `setQuery('')`: the whole text, not just the
                    // selection, clears.
                    host(s).query = TextEdit::new(String::new());
                });
            }
            search = search.child(clear);
        }
        search
    }
}
