
use crate::ui::prelude::*;
use std::collections::HashSet;
use std::rc::Rc;

use rune::{col, icon, row, text, tok::Family, El, ScrollSpec, Tx};

use crate::icons::ICON_EXTERNAL_LINK;
use crate::ui::toggle::Checkbox;
use crate::views::data_sync::data_sync_compare_step::DataSyncMappingStatus;
use crate::views::data_sync::mapping_view::{
    display_table_name, mapping_label_key, mapping_status, summarize_mappings,
};
use datazen_ui_api::native_data_sync::MappingInspection;

const ACTIONS_WIDTH: f32 = 96.0;
const SOURCE_FILTER_WIDTH: f32 = 42.0;
const RECORDSET_WIDTH: f32 = 50.0;
const SCHEMA_DIFF_WIDTH: f32 = 56.0;
const DATA_TRANSFER_WIDTH: f32 = 58.0;

pub(crate) struct ScopeBinding<S: 'static> {
    render: Rc<dyn Fn(&str) -> Option<El>>,
    toggle: Rc<dyn Fn(&mut S, String)>,
}

impl<S: 'static> ScopeBinding<S> {
    pub(crate) fn new(
        render: impl Fn(&str) -> Option<El> + 'static,
        toggle: impl Fn(&mut S, String) + 'static,
    ) -> Self {
        Self {
            render: Rc::new(render),
            toggle: Rc::new(toggle),
        }
    }
}

pub struct MappingPanel<'a, S: 'static> {
    rows: Vec<&'a MappingInspection>,
    disabled_tables: &'a HashSet<String>,
    pub(crate) scope_editor: Option<ScopeBinding<S>>,
    on_open_schema_diff: Rc<dyn Fn(&mut S, &mut Tx)>,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for MappingPanel<'_, S> {
        on_toggle_disabled(&mut S, String);
        on_open_data_transfer_tx(&mut S, &mut Tx);
    }
}

impl<'a, S: 'static> MappingPanel<'a, S> {
    pub fn new(
        rows: Vec<&'a MappingInspection>,
        disabled_tables: &'a HashSet<String>,
        on_open_schema_diff: impl Fn(&mut S, &mut Tx) + 'static,
    ) -> Self {
        Self {
            rows,
            disabled_tables,
            on_open_schema_diff: Rc::new(on_open_schema_diff),
            callbacks: Default::default(),
            scope_editor: None,
        }
    }

    pub fn scope_editor(
        mut self,
        render: impl Fn(&str) -> Option<El> + 'static,
        toggle: impl Fn(&mut S, String) + 'static,
    ) -> Self {
        self.scope_editor = Some(ScopeBinding::new(render, toggle));
        self
    }

    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        let mut root = layout::full_column("data-sync-mapping-panel")
            .px(16.0)
            .py(8.0)
            .pb(9.0)
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base);
        if self.rows.is_empty() {
            return root;
        }
        let summary = summarize_mappings(
            self.rows
                .iter()
                .map(|row| mapping_status(row, self.disabled_tables)),
        );
        root = root.child(self.title_row(&k, &summary));
        root = root.child(self.table_list(&k));
        root.push_if(summary.incompatible > 0, || self.incompatible_hint(&k));
        root
    }

    fn title_row(
        &self,
        k: &Kit,
        summary: &crate::views::data_sync::mapping_view::MappingSummary,
    ) -> El {
        layout::aligned_row("data-sync-mapping-panel-title-row", 8.0)
            .pb(8.0)
            .child(
                text(t("sync.mappingTitle").to_uppercase())
                    .key("data-sync-mapping-panel-title")
                    .font(rune::tok::TextStyle {
                        size: 12.0,
                        weight: 600.0,
                        line_height: 16.0,
                        tracking: 0.6,
                        ..k.ty.text_xsmall
                    })
                    .color(k.c.text_muted),
            )
            .child(col().key("data-sync-mapping-panel-spacer").grow(1.0))
            .child(
                k.muted_text(
                    t("sync.mappingSummary")
                        .replace("{matched}", &summary.matched.to_string())
                        .replace("{incompatible}", &summary.incompatible.to_string())
                        .replace("{unmapped}", &summary.unmapped.to_string()),
                    k.ty.text_xsmall.lh(16.0),
                )
                .key("data-sync-mapping-summary"),
            )
    }

    fn table_list(&self, k: &Kit) -> El {
        const VIEWPORT: &str = "data-sync-mapping-panel-list";
        const CONTENT: &str = "data-sync-mapping-panel-list-content";
        let actions_width = ACTIONS_WIDTH;
        let content = layout::full_column(CONTENT)
            .child(self.header_row(k, actions_width))
            .children(
                self.rows
                    .iter()
                    .map(|table| self.table_row(k, table, actions_width)),
            );
        let list = layout::full_column(VIEWPORT)
            .max_h(144.0)
            .scroll(ScrollSpec::default())
            .outlined(k, 8.0)
            .border_layout()
            .child(content);
        crate::ui::scrollbars::vertical_panel::<S>(list, VIEWPORT, CONTENT, k)
    }

    fn header_row(&self, k: &Kit, actions_width: f32) -> El {
        layout::aligned_row("data-sync-mapping-panel-header", 12.0)
            .fill(k.c.surface_weak)
            .px(12.0)
            .py(6.0)
            .child(col().key("data-sync-mapping-panel-header-check").w(24.0))
            .child(
                text(t("sync.tableName").to_uppercase())
                    .key("data-sync-mapping-panel-header-name")
                    .font(rune::tok::TextStyle {
                        size: 11.0,
                        weight: 600.0,
                        line_height: 16.0,
                        tracking: 0.55,
                        ..k.ty.text_xsmall
                    })
                    .color(k.c.text_muted)
                    .flex_width(),
            )
            .child(
                col().w(160.0).items_end().child(
                    text(t("sync.status").to_uppercase())
                        .key("data-sync-mapping-panel-header-status")
                        .font(rune::tok::TextStyle {
                            size: 11.0,
                            weight: 600.0,
                            line_height: 16.0,
                            tracking: 0.55,
                            ..k.ty.text_xsmall
                        })
                        .color(k.c.text_muted),
                ),
            )
            .child(
                col()
                    .key("data-sync-mapping-panel-header-actions")
                    .w(actions_width),
            )
    }

    fn row_key(table_row: &MappingInspection) -> String {
        format!(
            "data-sync-mapping-row-{}->{}",
            table_row.table.source_table, table_row.table.target_table
        )
    }

    fn table_row(&self, k: &Kit, table_row: &MappingInspection, actions_width: f32) -> El {
        let base = Self::row_key(table_row);
        let status = mapping_status(table_row, self.disabled_tables);
        let is_disabled = status == DataSyncMappingStatus::Disabled
            || self.disabled_tables.contains(&table_row.table.source_table);
        let reason = table_row
            .incompatible_reason
            .as_deref()
            .filter(|reason| !reason.is_empty());
        let can_toggle = matches!(
            status,
            DataSyncMappingStatus::Matched | DataSyncMappingStatus::Disabled
        );

        let mut line = layout::aligned_row(format!("{base}-cells"), 12.0).px(12.0);
        line = if reason.is_some() {
            line.pt(6.0)
        } else {
            line.py(6.0)
        };
        line = line.child(self.include_checkbox(k, &base, table_row, is_disabled, can_toggle));
        line = line.child(
            k.base_text(
                display_table_name(&table_row.table.source_table, &table_row.table.target_table)
                    .into_owned(),
                k.ty.text_xsmall.family(Family::Mono).lh(16.0),
            )
            .key(format!("{base}-name"))
            .flex_width()
            .truncate(),
        );
        line = line.child(Self::status_cell(k, &base, status));
        line = line.child(self.actions_cell(k, &base, table_row, status, actions_width));

        let mut cell = layout::full_column(base.clone())
            .min_h(41.0)
            .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_base)
            .pt(1.0)
            .child(line);
        if reason.is_some() {
            cell = cell.pb(6.0);
        }
        if status == DataSyncMappingStatus::Incompatible {
            cell = cell.fill(k.alpha(k.c.warning.fg, 0.05));
        }
        if is_disabled {
            cell = cell.opacity(0.6);
        }
        if let Some(reason) = reason {
            cell = cell.child(
                col().w_full().pl(48.0).pr(12.0).child(
                    text(reason.to_owned())
                        .key(format!("{base}-reason"))
                        .font(rune::tok::TextStyle {
                            size: 11.0,
                            line_height: 16.0,
                            ..k.ty.text_xsmall
                        })
                        .color(k.c.warning.fg),
                ),
            );
        }
        if let Some(editor) = self
            .scope_editor
            .as_ref()
            .filter(|_| {
                status == DataSyncMappingStatus::Matched && !table_row.table.source_table.is_empty()
            })
            .and_then(|scope| (scope.render)(&table_row.table.source_table))
        {
            cell = cell.child(col().w_full().pl(36.0).pt(8.0).child(editor));
        }
        cell
    }

    fn include_checkbox(
        &self,
        k: &Kit,
        base: &str,
        table_row: &MappingInspection,
        is_disabled: bool,
        can_toggle: bool,
    ) -> El {
        let mut checkbox = Checkbox::new(format!("{base}-include"), !is_disabled)
            .box_size(14.0)
            .disabled(!can_toggle);
        if can_toggle {
            let source = table_row.table.source_table.clone();
            let on_toggle = self.callbacks.on_toggle_disabled.clone();
            checkbox = checkbox.on_toggle(move |s: &mut S| {
                if let Some(callback) = &on_toggle {
                    if !source.is_empty() {
                        callback(s, source.clone());
                    }
                }
            });
        }
        checkbox.build(k).label(t("sync.includeTable"))
    }

    fn status_cell(k: &Kit, base: &str, status: DataSyncMappingStatus) -> El {
        col().w(160.0).items_end().child(
            k.muted_text(t(mapping_label_key(status)), k.ty.text_xsmall.lh(16.0))
                .key(format!("{base}-status")),
        )
    }

    fn actions_cell(
        &self,
        k: &Kit,
        base: &str,
        table_row: &MappingInspection,
        status: DataSyncMappingStatus,
        width: f32,
    ) -> El {
        let mut actions = row().key(format!("{base}-actions-content")).gap(4.0);
        if let Some(scope) = self
            .scope_editor
            .as_ref()
            .filter(|_| status == DataSyncMappingStatus::Matched)
        {
            for (suffix, caption) in [
                ("data-sync-source-filter", "sync.sourceFilter"),
                ("data-sync-recordset", "sync.recordset"),
            ] {
                let key = format!("{base}-{suffix}");
                let source = table_row.table.source_table.clone();
                let on_toggle = scope.toggle.clone();
                let toggle = move |s: &mut S, _: &mut rune::Tx| on_toggle(s, source.clone());
                let width = if suffix == "data-sync-source-filter" {
                    SOURCE_FILTER_WIDTH
                } else {
                    RECORDSET_WIDTH
                };
                let button = Self::action_button(t(caption), width, k, toggle.clone()).key(&key);
                actions = actions.child(crate::ui::dialog::focused_enter(button, key, toggle));
            }
        }
        if status == DataSyncMappingStatus::Incompatible {
            let callback = self.on_open_schema_diff.clone();
            actions = actions.child(
                Self::action_button(
                    t("common.schemaDiff"),
                    SCHEMA_DIFF_WIDTH,
                    k,
                    move |s, tx| {
                        callback(s, tx);
                    },
                )
                .key(format!("{base}-schema-diff")),
            );
            if let Some(callback) = self.callbacks.on_open_data_transfer_tx.clone() {
                actions = actions.child(
                    Self::action_button(
                        t("common.dataTransfer"),
                        DATA_TRANSFER_WIDTH,
                        k,
                        move |s, tx| {
                            callback(s, tx);
                        },
                    )
                    .key(format!("{base}-data-sync-open-transfer")),
                );
            }
        }
        row()
            .key(format!("{base}-actions"))
            .w(width)
            .justify_end()
            .child(actions)
    }

    fn action_button(
        label: impl Into<String>,
        width: f32,
        k: &Kit,
        on_press: impl Fn(&mut S, &mut Tx) + 'static,
    ) -> El {
        let label = label.into();
        let visible_label = label.clone();
        button::small(label, ButtonVariant::Ghost)
            .on_press(on_press)
            .label_with(move |font, ink| {
                text(visible_label)
                    .font(rune::tok::TextStyle {
                        size: 10.0,
                        weight: 600.0,
                        line_height: 12.0,
                        ..font
                    })
                    .color(ink)
                    .align(rune::Align::Center)
                    .wrap()
                    .w_full()
            })
            .build(k)
            .w(width)
            .h(28.0)
            .px(8.0)
    }

    fn incompatible_hint(&self, k: &Kit) -> El {
        layout::aligned_row("data-sync-incompatible-hint", 4.0)
            .pt(8.0)
            .child(
                icon(&ICON_EXTERNAL_LINK, 12.0)
                    .key("data-sync-incompatible-hint-icon")
                    .color(k.c.text_muted),
            )
            .child(
                k.base_text(t("sync.incompatibleHint"), k.ty.text_xsmall.lh(16.0))
                    .key("data-sync-incompatible-hint-text"),
            )
    }
}
