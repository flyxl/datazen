use super::*;
use crate::components::data_table::table_filter_toolbar;
use crate::{
    components::filter::{FilterCondition, FilterConditionChip, FilterValue},
    data_grid::filter_sql::{self, condition_key, editable, picker, Draft, Picker},
    AppState,
};
use datazen_ui_api::FilterConnector as Logic;

fn condition_chip(f: &datazen_ui_api::FilterCondition) -> FilterCondition {
    let value = f
        .value
        .as_ref()
        .map(|v| {
            FilterValue::Single(
                v.as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| v.to_string()),
            )
        })
        .unwrap_or(FilterValue::None);
    FilterCondition::new(f.column.as_str(), f.operator.as_str(), value).connector(f.connector)
}

struct Conditions<'a> {
    state: &'a AppState,
    owner: (u32, u32),
    dark: bool,
}

impl Conditions<'_> {
    fn logic(&self, extra: Option<usize>, inherited: Option<Logic>) -> El {
        let k = crate::ui::kit::kit(self.dark);
        let owner = self.owner;
        let disabled = self.state.table.table_loading.is_some();
        let explicit = extra.is_none() && filter_sql::has_explicit_logic(self.state);
        let current = inherited.unwrap_or(self.state.table.active.grid.filter_draft_logic);
        let mut buttons = if let Some(i) = extra {
            let row = row()
                .key(format!("filter-condition-connector-{i}"))
                .gap(2.0);
            if inherited.is_none() {
                row.layer_opacity(0.7)
                    .description(t("filter.connectorInherited"))
            } else {
                row
            }
        } else {
            row().gap(6.0).items_center().flex_wrap()
        };
        for option in [Logic::And, Logic::Or] {
            let update = move |s: &mut AppState| {
                if !editable(s, owner) {
                    return;
                }
                if let Some(i) = extra {
                    if let Some(row) = s.table.active.grid.filter_extra.get_mut(i) {
                        row.connector = Some(option);
                    }
                } else if !filter_sql::has_explicit_logic(s) {
                    s.table.active.grid.filter_draft_logic = option;
                }
            };
            let (key, label) = match extra {
                Some(i) => (
                    format!("filter-condition-{}-{i}", option.as_str()),
                    option.as_str().to_ascii_uppercase(),
                ),
                None => (
                    format!("filter-logic-{}", option.as_str()),
                    t(if option == Logic::And {
                        "filter.and"
                    } else {
                        "filter.or"
                    })
                    .to_owned(),
                ),
            };
            let active = current == option;
            let mut control = button::small(
                label,
                if active {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::Ghost
                },
            )
            .disabled(disabled || explicit)
            .on_press(update)
            .build_keyed(k, key.as_str())
            .checked(active);
            if explicit {
                control = control.description(t("filter.globalLogicDisabledHint"));
            }
            if extra.is_some() || (!explicit && !disabled) {
                control = crate::ui::dialog::focused_enter(control, key, move |s, _| update(s));
            }
            buttons = buttons.child(control);
        }
        buttons
    }

    fn row(&self, index: usize, draft: &Draft, layer: &mut Vec<El>) -> El {
        let state = self.state;
        let owner = self.owner;
        let loading = state.table.table_loading.is_some();
        let k = crate::ui::kit::kit(self.dark);
        let mut line = row().gap(6.0).items_center().min_w(0.0);
        if let Some(i) = index.checked_sub(1) {
            line = line.child(self.logic(Some(i), draft.connector));
        }
        let value_key = condition_key(index, "value");
        if let Some(rule) = filter_sql::draft_row(state, index)
            .ok()
            .flatten()
            .filter(|_| state.table.active.grid.filter_editing != Some(index))
        {
            let target = if rule.value.is_some() {
                value_key
            } else {
                format!("{}-trigger", condition_key(index, "operator"))
            };
            let chip =
                FilterConditionChip::new(format!("filter-chip-{index}"), condition_chip(&rule))
                    .disabled(loading)
                    .on_edit_tx(move |s: &mut AppState, tx| {
                        if editable(s, owner) {
                            s.table.active.grid.filter_editing = Some(index);
                            tx.focus(target.clone(), tx.by_keys());
                        }
                    })
                    .on_remove(move |s: &mut AppState| filter_sql::remove_row(s, owner, index))
                    .build(self.dark);
            return if index == 0 { chip } else { line.child(chip) };
        }
        line = line
            .child(picker(state, owner, Picker::Column(index), layer, k))
            .child(picker(state, owner, Picker::Operator(index), layer, k));
        if filter_sql::needs_value(draft.operator) {
            let column = state.table.active.grid.column_name(draft.column).unwrap_or("-");
            let input = TextField::standard(&value_key, &draft.value)
                .on_edit(move |s: &mut AppState| {
                    let grid = &mut s.table.active.grid;
                    index
                        .checked_sub(1)
                        .and_then(|i| grid.filter_extra.get_mut(i))
                        .map(|r| &mut r.value)
                        .unwrap_or(&mut grid.filter_first.value)
                })
                .on_submit(move |s: &mut AppState, tx| {
                    filter_sql::finish_row_edit(s, owner, index, tx)
                })
                .height(28.0)
                .grow();
            let input = if index == 0 {
                input.pad_x(8.0).radius(4.0).label(format!(
                    "{column}: {}",
                    filter_sql::operator_label(draft.operator)
                ))
            } else {
                input.label(column)
            };
            line = line.child(input.build(self.dark));
        }
        line.child(
            button::small(t("common.remove"), ButtonVariant::Ghost)
                .disabled(loading)
                .on_press(move |s: &mut AppState| filter_sql::remove_row(s, owner, index))
                .build_keyed(k, condition_key(index, "remove")),
        )
    }
}
fn can_refresh_table_data(state: &crate::AppState, owner: (u32, u32)) -> bool {
    filter_sql::panel_owner(state) == Some(owner)
        && state.table.table_loading.is_none()
        && state.connection.connect_loading.is_none()
        && state.table.commit_loading.is_none()
        && !state.table.active.grid.is_editing()
        && state.table.active.grid.dirty_cells() == 0
}

fn table_data_refresh(state: &crate::AppState, owner: (u32, u32), dark: bool) -> El {
    let k = crate::ui::kit::kit(dark);
    let enabled = can_refresh_table_data(state, owner);
    let button = row()
        .key("table-data-refresh")
        .w(28.0)
        .min_w(28.0)
        .h(28.0)
        .center()
        .radius(crate::ui::BUTTON_RADIUS)
        .role("button")
        .label(t("connWin.refresh"))
        .disabled(!enabled)
        .hover(k.c.surface_raised)
        .child(
            rune::icon(&crate::icons::ICON_REFRESH, 14.0).color(if enabled {
                k.c.text_muted
            } else {
                k.c.border_base
            }),
        );
    if !enabled {
        return button;
    }
    let refresh = move |state: &mut crate::AppState, _: &mut rune::Tx| {
        if can_refresh_table_data(state, owner) {
            state.reload_table_page();
        }
    };
    crate::ui::dialog::on_activate(
        button.focusable(true),
        "table-data-refresh".to_owned(),
        refresh,
    )
}

pub(super) fn filter_bar(
    state: &crate::AppState,
    ink: rune::Color,
    muted: rune::Color,
    well: rune::Color,
    dark: bool,
    live_file: bool,
    toolbar_controls: Option<El>,
    layer: &mut Vec<El>,
) -> El {
    let column = state.table.active.grid.column_name(state.table.active.filter_column).unwrap_or("-");
    let label = text(format!("in: {column}")).font(label_style()).color(ink);
    let chip = compact_button("filter-column")
        .fill(well)
        .on_press(|state: &mut crate::AppState| state.cycle_filter_column());
    let field = TextField::standard("filter-input", &state.table.active.filter_editor)
        .text_style(label_style())
        .on_edit(|state: &mut crate::AppState| &mut state.table.active.filter_editor)
        .on_submit(|state: &mut crate::AppState, tx| {
            state.apply_filter();
            tx.blur();
        });
    let count =
        styled_text(table_count_text(&state.table.active.grid), label_style(), muted).key("grid-filter-count");
    let mut bar = crate::ui::layout::full_row("grid-filter")
        .gap(if state.selected_bound_view() {
            2.0
        } else {
            8.0
        })
        .center_y();
    if let Some(filter) = state.selected_bound_value_filter() {
        let label = format!("{} · {}", t("valueSearch.title"), filter.value);
        bar = bar.child(
            compact_button("value-search-clear-locate")
                .role("button")
                .label(t("common.clear"))
                .focusable(true)
                .help(label.clone())
                .max_w(220.0)
                .fill(well)
                .child(text(label).font(label_style()).truncate())
                .on_press(|state: &mut crate::AppState| state.clear_bound_value_filter()),
        );
    }
    if live_file {
        let k = crate::ui::kit::kit(dark);
        let contains = t("filter.contains");
        let owner = filter_sql::panel_owner(state);
        let open = filter_sql::panel_open(state);
        let vm = table_filter_toolbar::TableFilterToolbarVm {
            loading: state.table.table_loading.is_some(),
            filter_panel_open: open,
            applied_filter_count: filter_sql::applied(state).len(),
            draft_filter_count: usize::from(!state.table.active.filter_editor.text.trim().is_empty()),
        };
        if let Some(owner) = owner {
            bar = bar.child(table_data_refresh(state, owner, dark)).child(
                table_filter_toolbar::manual_toggle(&vm, dark, move |s: &mut crate::AppState| {
                    filter_sql::set_panel(s, owner, !open)
                }),
            );
        }
        if let Some((epoch, candidate)) = state.table_time_display_control() {
            let label = match state.builtin_language() {
                datazen_ui_api::BuiltinLanguage::English => "Refresh for Time Display",
                datazen_ui_api::BuiltinLanguage::SimplifiedChinese => "刷新时间显示",
            };
            let request = move |s: &mut crate::AppState, _: &mut rune::Tx| {
                s.request_table_time_display(epoch, &candidate);
            };
            let button = crate::ui::dialog::on_activate(
                crate::ui::button::action("table-time-display-refresh", label)
                    .h(28.0)
                    .px(8.0)
                    .center_y()
                    .radius(crate::ui::BUTTON_RADIUS)
                    .focus_ring(2.0, 1.0, k.c.border_focus)
                    .hover(k.c.surface_raised)
                    .child(text(label).font(label_style()).color(ink)),
                "table-time-display-refresh".to_owned(),
                request,
            );
            bar = bar.child(button);
        }
        if state.table_time_display_failed() {
            let label = match state.builtin_language() {
                datazen_ui_api::BuiltinLanguage::English => {
                    "Time Display could not refresh. Previous rows were kept."
                }
                datazen_ui_api::BuiltinLanguage::SimplifiedChinese => {
                    "无法刷新时间显示。已保留原有数据行。"
                }
            };
            bar = bar.child(
                styled_text(label, label_style(), muted)
                    .key("table-time-display-failed")
                    .role("status")
                    .wrap(),
            );
        }
        let view_owner = owner.filter(|_| state.selected_bound_view());
        let (controls, composer) = crate::data_grid::table_toolbar::controls(state, dark, layer);
        bar = bar.children(controls);
        let bar = if view_owner.is_some() && state.selected_bound_value_filter().is_none() {
            bar.items_start()
        } else {
            bar.flex_wrap()
        };
        let bar = bar
            .min_h(33.0)
            .px(8.0)
            .py(2.0)
            .fill(k.c.layer_01)
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
            .border_layout();
        let quick = if let Some(owner) = owner {
            row()
                .min_w(84.0)
                .grow(1.0)
                .pl(4.0)
                .child(crate::data_grid::quick_filter::field(state, owner, dark))
        } else {
            row()
                .min_w(212.0)
                .grow(1.0)
                .gap(6.0)
                .center_y()
                .child(
                    chip.max_w(86.0)
                        .label(format!("in: {column}"))
                        .child(label.truncate()),
                )
                .child(count.max_w(44.0).truncate())
                .child(
                    field
                        .height(28.0)
                        .grow()
                        .pad_x(8.0)
                        .placeholder(contains)
                        .label(format!("{column}: {contains}"))
                        .build(dark),
                )
        };
        let bar = bar.child(quick);
        let bar = crate::data_grid::filter_layout::append_secondary_controls(
            bar,
            toolbar_controls,
            k.c.layer_01,
            k.c.border_base,
        );
        let Some(owner) = owner else {
            return bar.children(filter_sql::trigger(state, dark).filter(|_| {
                state.selected_bound_table().is_some() && !state.selected_bound_view()
            }));
        };

        use crate::components::filter_editor::{FilterColumn, FilterEditor, FilterPanelMode};
        let columns: Vec<_> = (0..state.table.active.grid.cols)
            .filter_map(|index| {
                let name = state.table.active.grid.column_name(index)?;
                Some(FilterColumn::new(name, state.table.active.grid.column_type(index)))
            })
            .collect();
        let applied_plan = filter_sql::applied(state);
        let draft_plan = filter_sql::draft(state);
        let applied = applied_plan.iter().map(condition_chip).collect::<Vec<_>>();
        let draft = draft_plan
            .as_ref()
            .map(|f| f.iter().map(condition_chip).collect::<Vec<_>>())
            .unwrap_or_default();
        let any_scope = filter_sql::any_column_expansion(state, "");
        let mode = filter_sql::effective_mode(state);
        let editor = FilterEditor::<crate::AppState>::new(
            &columns,
            &applied,
            state.table.active.structured_logic,
            &draft,
            state.table.active.grid.filter_draft_logic,
            open,
        )
        .loading(vm.loading)
        .mode(mode)
        .any_column(
            any_scope.searchable_columns.len(),
            any_scope.skipped_columns.len(),
        )
        .host_state(&state.table.active.grid.filter_editor_host)
        .host_mut(|s| &mut s.table.active.grid.filter_editor_host)
        .raw_preview_only()
        .raw_where_supported(filter_sql::raw_mode_supported(state))
        .on_apply_raw_where(move |s, value| {
            filter_sql::preview_raw(s, owner, value, filter_sql::PreviewOpener::RawButton)
        })
        .on_submit_raw_preview(move |s, value| {
            filter_sql::preview_raw(s, owner, value, filter_sql::PreviewOpener::RawInput)
        })
        .on_mode_change(move |s, mode| filter_sql::set_mode(s, owner, mode))
        .on_apply_any_column(move |s, value| filter_sql::apply_any_column(s, owner, &value))
        .on_open_change(move |s, open| filter_sql::set_panel(s, owner, open))
        .on_add(move |s, _| filter_sql::set_panel(s, owner, true))
        .on_clear(move |s| {
            if filter_sql::panel_owner(s) == Some(owner) {
                s.table.active.grid.filter_first.value = rune::TextEdit::new(String::new());
                s.table.active.grid.filter_extra.clear();
                s.table.active.grid.filter_first_present = false;
                s.table.active.grid.filter_editing = None;
                s.table.active.grid.filter_first.operator = 0;
                s.table.active.grid.filter_picker = None;
                s.table.active.filter_editor = rune::TextEdit::new(String::new());
                s.apply_filter();
            }
        });

        let body = if open && mode == FilterPanelMode::Structured {
            let rows = Conditions { state, owner, dark };
            let hide = button::small(t("filter.collapse"), ButtonVariant::Ghost)
                .on_press(move |s: &mut crate::AppState| filter_sql::set_panel(s, owner, false))
                .build_keyed(k, "filter-collapse");
            let apply = button::small(t("filter.apply"), ButtonVariant::Neutral)
                .disabled(
                    vm.loading
                        || draft_plan.as_ref().is_err()
                        || (draft_plan.as_ref().ok() == Some(&applied_plan)
                            && state.table.active.grid.filter_draft_logic == state.table.active.structured_logic),
                )
                .on_press(move |s: &mut crate::AppState| {
                    filter_sql::apply_panel(s, owner);
                })
                .build_keyed(k, "filter-apply");
            let add = button::small(t("filter.add"), ButtonVariant::Neutral)
                .disabled(vm.loading)
                .on_press(move |s: &mut crate::AppState| filter_sql::add_row(s, owner))
                .build_keyed(k, "filter-add");

            let mut body = col().gap(6.0);
            if state.table.active.grid.filter_first_present {
                body = body.child(rows.row(0, &state.table.active.grid.filter_first, layer));
            } else {
                body = body.child(
                    styled_text(t("filter.noActive"), label_style(), muted).key("filter-no-active"),
                );
            }
            if draft_plan.is_err() {
                body = body.child(
                    styled_text(t("filter.incomplete"), label_style(), muted)
                        .key("filter-structured-error"),
                );
            }

            for (i, extra) in state.table.active.grid.filter_extra.iter().enumerate() {
                body = body.child(rows.row(i + 1, extra, layer));
            }
            let mut actions = rows.logic(None, None);
            if filter_sql::has_explicit_logic(state) {
                let reset = move |s: &mut crate::AppState| {
                    if editable(s, owner) {
                        for row in &mut s.table.active.grid.filter_extra {
                            row.connector = None;
                        }
                    }
                };
                let label = t("filter.connectorReset").replace(
                    "{logic}",
                    &state.table.active.grid.filter_draft_logic.as_str().to_ascii_uppercase(),
                );
                let key = "filter-connector-reset";
                let button = button::small(label, ButtonVariant::Ghost)
                    .disabled(vm.loading)
                    .on_press(reset)
                    .build_keyed(k, key);
                actions = actions.child(crate::ui::dialog::focused_enter(
                    button,
                    key.into(),
                    move |s, tx| {
                        reset(s);
                        tx.focus(
                            format!("filter-logic-{}", s.table.active.grid.filter_draft_logic.as_str()),
                            tx.by_keys(),
                        );
                    },
                ));
            }
            body = body.child(actions.child(add).child(col().grow(1.0))
                .children(filter_sql::trigger(state, dark))
                .children(crate::data_grid::native_export::trigger(state, dark, "table-filter-export",
                    crate::components::data_table::data_export_dialog_options::ExportScope::FilteredTable, None))
                .child(hide).child(apply));

            Some(body.key("filter-body").w_full().px(8.0).py(6.0))
        } else {
            None
        };
        crate::ui::layout::flexible_column("native-table-filter")
            .child(bar)
            .children(composer)
            .children(crate::data_grid::quick_filter::error(state, dark))
            .children(editor.build_with_body(dark, body))
    } else {
        bar.h(28.0)
            .child(chip.child(label))
            .child(field.height(24.0).width(220.0).build(dark))
            .child(count)
            .children(
                filter_sql::trigger(state, dark).filter(|_| {
                    state.selected_bound_table().is_some() && !state.selected_bound_view()
                }),
            )
    }
}
