
use crate::ui::prelude::*;
use std::collections::HashSet;
use std::rc::Rc;

use crate::ui::spinner::{Spinner, SpinnerSize, SpinnerTone};
use crate::views::data_sync::mapping_panel::{MappingPanel, ScopeBinding};
use datazen_ui_api::native_data_sync::MappingInspection;

pub struct DataSyncObjectsStep<'a, S: 'static> {
    inspecting: bool,
    rows: Vec<&'a MappingInspection>,
    disabled_tables: &'a HashSet<String>,
    dark: bool,
    scope_editor: Option<ScopeBinding<S>>,
    on_open_schema_diff: Rc<dyn Fn(&mut S, &mut Tx)>,
    on_open_data_transfer: Rc<dyn Fn(&mut S, &mut Tx)>,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for DataSyncObjectsStep<'_, S> {
        on_toggle_disabled(&mut S, String);
    }
}

impl<'a, S: 'static> DataSyncObjectsStep<'a, S> {
    pub fn new(
        inspecting: bool,
        rows: Vec<&'a MappingInspection>,
        disabled_tables: &'a HashSet<String>,
        on_open_schema_diff: impl Fn(&mut S, &mut Tx) + 'static,
        on_open_data_transfer: impl Fn(&mut S, &mut Tx) + 'static,
    ) -> Self {
        Self {
            inspecting,
            rows,
            disabled_tables,
            dark: true,
            on_open_schema_diff: Rc::new(on_open_schema_diff),
            on_open_data_transfer: Rc::new(on_open_data_transfer),
            callbacks: Default::default(),
            scope_editor: None,
        }
    }

    crate::ui::setters! {
        pub dark: bool;
    }

    pub fn scope_editor(
        mut self,
        render: impl Fn(&str) -> Option<El> + 'static,
        toggle: impl Fn(&mut S, String) + 'static,
    ) -> Self {
        self.scope_editor = Some(ScopeBinding::new(render, toggle));
        self
    }

    pub fn build(self, _dark: bool) -> El {
        let k = kit(self.dark);
        let root = layout::stack("data-sync-objects-step", 12.0);
        if self.inspecting {
            return root.child(self.inspecting_branch(&k));
        }
        if !self.rows.is_empty() {
            return root.child(self.mapping_branch());
        }
        root.child(self.empty_branch(&k))
    }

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

    fn mapping_branch(self) -> El {
        let schema_diff = self.on_open_schema_diff;
        let transfer = self.on_open_data_transfer;
        let mut panel = MappingPanel::<S>::new(self.rows, self.disabled_tables, move |s, tx| {
            schema_diff(s, tx)
        })
        .on_open_data_transfer_tx(move |s, tx| transfer(s, tx));
        if let Some(callback) = self.callbacks.on_toggle_disabled {
            panel = panel.on_toggle_disabled(move |s, table| callback(s, table));
        }
        panel.scope_editor = self.scope_editor;
        panel.build(self.dark)
    }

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
