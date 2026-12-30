//! T177: `windows/data-sync/DataSyncObjectsStep.tsx` ported to Rune.
//!
//! Third step of the Data Sync wizard: the inspected table mapping the user
//! reviews before the comparison starts. Three branches, exactly React's
//! conditional: the inspecting spinner (`syncState === 'inspecting'`), the
//! mapping table (`rows.length > 0`, compared=false — this step always
//! shows the pre-comparison face), and the empty state. The panel's own
//! optional callbacks are required here (`onOpenDataTransfer` is not
//! optional in this step's props).
//!
//! ## Keys
//!
//! | part | key |
//! |---|---|
//! | root (React test id) | `data-sync-objects-step` |
//! | inspecting branch | `…-inspecting` (+ `-spinner`, `-text`) |
//! | empty branch | `…-empty` |
//!
//! ## Documented deviations from React
//!
//! * **`space-y-3`** becomes the root column's `gap(12.0)` (one branch
//!   child at a time, so the spacing is latent in both).
//! * The spinner's `size="xl"`/`tone="accent"` is the crate's
//!   `SpinnerSize::Xxl` / `SpinnerTone::Accent` (`ui/spinner.rs`' registry
//!   mapping).
//! * **`text-center`** on the empty state: the branch is a full-width
//!   column with centered children.

// The production consumer is the Data Sync window track (T268); until it
// wires the step in, the component tests are the only callers.
#![allow(dead_code)] // reusable component; wired by the Data Sync wizard (T268)

use crate::ui::layout;
use crate::ui::typography;
use std::collections::HashSet;
use std::rc::Rc;

use rune::{El, Tx};
use rune_kit::Kit;

use crate::i18n::t;
use crate::ui::kit::{kit, KitBorder};
use crate::ui::spinner::{Spinner, SpinnerSize, SpinnerTone};
use crate::views::data_sync::data_sync_compare_step::{DataSyncTableResult, SyncState};
use crate::views::data_sync::mapping_panel::{MappingPanel, MappingPanelVm};
use crate::views::data_transfer::source_filter_editor::StructuredSourceFilter;

/// The step builder. `S` is the host state that owns the disabled set, the
/// filters and the navigation actions (the panel's callbacks pass through).
pub struct DataSyncObjectsStep<S: 'static> {
    sync_state: SyncState,
    rows: Vec<DataSyncTableResult>,
    disabled_tables: HashSet<String>,
    dark: bool,
    scope_editor: Option<Rc<dyn Fn(&str) -> Option<El>>>,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for DataSyncObjectsStep<S> {
        /// `onToggleDisabled` — passed through to the mapping panel.
        on_toggle_disabled(&mut S, String);
        /// `onOpenSchemaDiff` — passed through.
        on_open_schema_diff(&mut S);
        /// Tx-aware navigation used by Native hosts that open a sibling window.
        on_open_schema_diff_tx(&mut S, &mut Tx);
        /// `onOpenDataTransfer` — passed through (required in this step).
        on_open_data_transfer(&mut S);
        /// Tx-aware navigation used by Native hosts that open a sibling window.
        on_open_data_transfer_tx(&mut S, &mut Tx);
        /// `onUpdateSourceFilter` — passed through.
        on_update_source_filter(&mut S, String, Option<StructuredSourceFilter>);
        /// The mapping panel's expand toggle — passed through.
        on_toggle_filter_editor(&mut S, String);
    }
}

impl<S: 'static> DataSyncObjectsStep<S> {
    pub fn new(
        sync_state: SyncState,
        rows: Vec<DataSyncTableResult>,
        disabled_tables: HashSet<String>,
    ) -> Self {
        Self {
            sync_state,
            rows,
            disabled_tables,
            dark: true,
            callbacks: Default::default(),
            scope_editor: None,
        }
    }

    crate::ui::setters! {
        /// The step renders through the kit the window's theme picked.
        pub dark: bool;
    }

    pub(crate) fn scope_editor(mut self, render: impl Fn(&str) -> Option<El> + 'static) -> Self {
        self.scope_editor = Some(Rc::new(render));
        self
    }

    pub fn build(self, _dark: bool) -> El {
        let k = kit(self.dark);
        let root = layout::stack("data-sync-objects-step", 12.0);
        if self.sync_state == SyncState::Inspecting {
            return root.child(self.inspecting_branch(&k));
        }
        if !self.rows.is_empty() {
            return root.child(self.mapping_branch());
        }
        root.child(self.empty_branch(&k))
    }

    /// `flex justify-center py-12 text-sm text-fg-muted`: the Xxl accent
    /// spinner beside the inspecting label.
    fn inspecting_branch(&self, k: &Kit) -> El {
        layout::full_row("data-sync-objects-step-inspecting")
            .justify_center()
            .py(48.0)
            .gap(8.0)
            .child(
                Spinner::new("data-sync-objects-step-spinner")
                    .size(SpinnerSize::Xxl)
                    .tone(SpinnerTone::Accent)
                    .build(self.dark),
            )
            .child(
                typography::secondary(k, t("sync.inspecting")).key("data-sync-objects-step-text"),
            )
    }

    /// The mapping panel, `compared=false` (the pre-comparison face), with
    /// every callback wired through.
    fn mapping_branch(&self) -> El {
        let mut panel = MappingPanel::<S>::new(MappingPanelVm {
            rows: self.rows.clone(),
            disabled_tables: self.disabled_tables.clone(),
            compared: false,
            filter_table: None,
        });
        if let Some(callback) = self.callbacks.on_toggle_disabled.clone() {
            panel = panel.on_toggle_disabled(move |s, table| callback(s, table));
        }
        if let Some(callback) = self.callbacks.on_open_schema_diff.clone() {
            panel = panel.on_open_schema_diff(move |s| callback(s));
        }
        if let Some(callback) = self.callbacks.on_open_schema_diff_tx.clone() {
            panel = panel.on_open_schema_diff_tx(move |s, tx| callback(s, tx));
        }
        if let Some(callback) = self.callbacks.on_open_data_transfer.clone() {
            panel = panel.on_open_data_transfer(move |s| callback(s));
        }
        if let Some(callback) = self.callbacks.on_open_data_transfer_tx.clone() {
            panel = panel.on_open_data_transfer_tx(move |s, tx| callback(s, tx));
        }
        if let Some(callback) = self.callbacks.on_update_source_filter.clone() {
            panel =
                panel.on_update_source_filter(move |s, table, filter| callback(s, table, filter));
        }
        if let Some(callback) = self.callbacks.on_toggle_filter_editor.clone() {
            panel = panel.on_toggle_filter_editor(move |s, table| callback(s, table));
        }
        if let Some(editor) = self.scope_editor.clone() {
            panel = panel.scope_editor(editor);
        }
        panel.build(self.dark)
    }

    /// `rounded-lg border border-edge bg-surface-alt px-4 py-8
    /// text-center text-sm text-fg-muted`.
    fn empty_branch(&self, k: &Kit) -> El {
        layout::full_column("data-sync-objects-step-empty")
            .framed(k, 4.0, k.c.surface_weak)
            .px(16.0)
            .py(32.0)
            .child(
                typography::secondary(k, t("sync.noTablesFound"))
                    .key("data-sync-objects-step-empty-text"),
            )
    }
}
