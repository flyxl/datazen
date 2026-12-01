//! Port of `packages/frontend/src/windows/connection/navigator/DatabaseValueSearchDialog.tsx`.
//!
//! The scan itself is host-owned (`ValueSearchDriver` + IPC); this view owns the
//! cockpit: value/mode, scope and type selectors, the schema-qualified picker,
//! cost/progress/answer surfaces and the locate intent. Everything observable
//! is a [`ValueSearchVm`] value plus [`ValueSearchHostPort`] callbacks — no fake
//! IPC, promise, timer or thread.
//!
//! ## Keys
//!
//! React `data-testid`s are preserved on the dialog and every control/row
//! (`value-search-input`, `-mode`, `-start`, `-scope`, `-types`, `-results`,
//! `value-search-result-{key}`, `value-search-locate-{key}`, …).
//!
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use rune::{col, icon, row, text, El, Key, TextEdit, TextStyle, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

use crate::i18n::t;
use crate::icons::{ICON_CHEVRON_DOWN, ICON_CHEVRON_RIGHT, ICON_LOCATE, ICON_SEARCH, ICON_SQUARE};
use crate::ui::dialog::{focused_enter, Dialog};
use crate::ui::field::TextField;
use crate::ui::kit::kit;
use crate::ui::select::Select;
use crate::ui::toggle::Checkbox;

pub const DIALOG_KEY: &str = "database-value-search-dialog";

mod value_search_model;
pub use value_search_model::*;
type PickFn<S> = Rc<dyn Fn(&mut S, &str) + 'static>;

/// Kit select wrapper with per-key open state; the built trigger is renamed to
/// the React `data-testid` so callers see the exact key.
fn select_el<S: 'static>(
    key: &str,
    labels: &[String],
    values: &[&str],
    current: &str,
    accessible_name: &str,
    width: Option<f32>,
    disabled: bool,
    vm: &ValueSearchVm,
    dark: bool,
    layer: &mut Vec<El>,
    host: &ValueSearchHostPort<S>,
    pick: PickFn<S>,
) -> El {
    let k = kit(dark);
    let mut select = Select::new(format!("{key}-picker"), labels)
        .values(values)
        .current(Some(current))
        .label(accessible_name)
        .disabled(disabled);
    let wrapper = if let Some(width) = width {
        select = select.width(width);
        row().key(key).w(width)
    } else {
        row().key(key).grow(1.0).min_w(0.0)
    };
    if !disabled {
        let opened = vm.select_open_values.get(key).copied().unwrap_or(false);
        if let Some(accessor) = host.select_open.clone() {
            let owned = key.to_owned();
            let a = accessor.clone();
            select = select.open(opened).on_toggle(move |s: &mut S| {
                let open = a(s, &owned);
                *open = !*open;
            });
            let a = accessor.clone();
            let owned = key.to_owned();
            select = select.on_close(move |s: &mut S| *a(s, &owned) = false);
            let a = accessor;
            let owned = key.to_owned();
            select = select.on_choose(move |s: &mut S, chosen: &str, _tx: &mut Tx| {
                pick(s, chosen);
                *a(s, &owned) = false;
            });
        } else {
            select = select.on_toggle(|_s: &mut S| {});
            select = select.on_choose(move |s: &mut S, chosen: &str, _tx: &mut Tx| pick(s, chosen));
        }
    }
    wrapper.child(select.build(k, layer))
}

fn button<S: 'static>(
    key: &str,
    label: String,
    dark: bool,
    disabled: bool,
    handler: Option<Rc<dyn Fn(&mut S) + 'static>>,
) -> El {
    let mut palette = kit(dark).clone();
    palette.c.bg_contrast = palette.c.bg_accent;
    let el = Button::new(label)
        .variant(ButtonVariant::Contrast)
        .control_size(ControlSize::ExtraLarge)
        .disabled(disabled);
    if let Some(handler) = handler {
        let click = handler.clone();
        return focused_enter(
            el.on_press(move |s: &mut S| click(s))
                .build(&palette)
                .key(key),
            key.to_owned(),
            move |s: &mut S, _| handler(s),
        );
    }
    el.build(&palette).key(key)
}

/// Build the dialog into `layer`. A closed dialog mounts nothing.
pub fn database_value_search_dialog<S: 'static>(
    vm: &ValueSearchVm,
    dark: bool,
    layer: &mut Vec<El>,
    host: ValueSearchHostPort<S>,
) {
    let k = kit(dark);
    let mut popovers = Vec::new();
    let busy = is_busy(vm.progress.as_ref());
    let all_targets = value_search_targets(&vm.tables);
    let targets: Vec<SearchTarget> = match vm.scope {
        SearchScope::All => all_targets.clone(),
        SearchScope::Selected => all_targets
            .iter()
            .filter(|target| vm.selected_keys.contains(&target_key(target)))
            .cloned()
            .collect(),
    };

    let body_limit = rune::memo::window_layout(&format!("{DIALOG_KEY}-layer"))
        .map_or(448.0, |[_, _, _, h]| h * 0.7);
    let dialog = Dialog::new(DIALOG_KEY, t("valueSearch.title"))
        .open(vm.open)
        .description(t("valueSearch.description"))
        .width(576.0)
        .fit()
        .body_max_height(body_limit)
        .click_outside(true)
        .on_close_tx_with_focused_enter({
            let on_close = host.on_close.clone();
            move |s: &mut S, tx: &mut Tx| {
                if let Some(on_close) = &on_close {
                    on_close(s, tx);
                }
            }
        });
    let mut body = col().w_full().min_w(0.0).gap(12.0);

    // One start action shared by the button and the value field's Enter key,
    // mirroring React's `start()` (guarded by value, targets and busy state).
    let start_action: Option<Rc<dyn Fn(&mut S) + 'static>> = host.on_start.clone().map(|cb| {
        let request = StartRequest {
            db_session_id: vm.db_session_id.clone(),
            database: vm.database.clone(),
            targets: targets.clone(),
            value: vm.value.text.trim().to_owned(),
            mode: vm.mode,
            cell_types: cell_types_for_scope(vm.type_scope),
        };
        Rc::new(move |s: &mut S| cb(s, request.clone())) as Rc<dyn Fn(&mut S)>
    });

    // Search line: value + match mode + start/pause/resume/cancel.
    let mut value_field = TextField::new("value-search-input", &vm.value)
        .height(28.0)
        .pad_x(8.0)
        .grow()
        .placeholder(t("valueSearch.placeholder"))
        .disabled(busy);
    if let Some(accessor) = host.value_edit.clone() {
        value_field = value_field.on_edit(rune::edit_access(move |s: &mut S| accessor(s)));
    }
    if let Some(action) = start_action.clone() {
        let can_start = !busy && !vm.value.text.trim().is_empty() && !targets.is_empty();
        value_field = value_field.on_key(move |s: &mut S, ev: &rune::KeyEvent, _tx: &mut Tx| {
            if ev.key == Key::Enter && can_start {
                action(s);
                return true;
            }
            false
        });
    }
    let search_line = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(icon(&ICON_SEARCH, 14.0).color(k.c.text_muted))
        .child(value_field.build(dark));

    let mut mode_labels = Vec::new();
    let mut mode_values = Vec::new();
    for mode in MODES {
        mode_labels.push(t(mode.label_key()).to_owned());
        mode_values.push(mode.as_str());
    }
    let on_mode = host.on_mode.clone();
    let mode_pick: PickFn<S> = Rc::new(move |s: &mut S, chosen: &str| {
        if let Some(cb) = &on_mode {
            cb(s, mode_from_str(chosen));
        }
    });
    let mode_select = select_el(
        "value-search-mode",
        &mode_labels,
        &mode_values,
        t(vm.mode.label_key()),
        t("valueSearch.modeLabel"),
        Some(114.0),
        busy,
        vm,
        dark,
        &mut popovers,
        &host,
        mode_pick,
    );
    let mut search_line = search_line.child(mode_select);
    let status = vm.progress.as_ref().map(|p| p.status);
    if !busy {
        search_line = search_line.child(button(
            "value-search-start",
            t("valueSearch.start").to_owned(),
            dark,
            vm.value.text.trim().is_empty() || targets.is_empty(),
            start_action.clone(),
        ));
    }
    match status {
        Some(SearchStatus::Running) => {
            search_line = search_line.child(button(
                "value-search-pause",
                t("valueSearch.pause").to_owned(),
                dark,
                false,
                host.on_pause.clone(),
            ));
        }
        Some(SearchStatus::Paused) => {
            search_line = search_line.child(button(
                "value-search-resume",
                t("valueSearch.resume").to_owned(),
                dark,
                false,
                host.on_resume.clone(),
            ));
        }
        _ => {}
    }
    if busy {
        search_line = search_line.child(
            Button::new("")
                .icon(&ICON_SQUARE)
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .build(k)
                .key("value-search-cancel")
                .on_press({
                    let on_cancel = host.on_cancel.clone();
                    move |s: &mut S| {
                        if let Some(cb) = &on_cancel {
                            cb(s);
                        }
                    }
                }),
        );
    }
    body = body.child(search_line);

    // Scope line: all/selected + searchable type scope.
    let scope_labels = [
        t("valueSearch.scope.all").replace("{count}", &all_targets.len().to_string()),
        t("valueSearch.scope.selected").replace("{count}", &vm.selected_keys.len().to_string()),
    ];
    let on_scope = host.on_scope.clone();
    let scope_pick: PickFn<S> = Rc::new(move |s: &mut S, chosen: &str| {
        if let Some(cb) = &on_scope {
            cb(
                s,
                if chosen == "selected" {
                    SearchScope::Selected
                } else {
                    SearchScope::All
                },
            );
        }
    });
    let scope_select = select_el(
        "value-search-scope",
        &scope_labels,
        &["all", "selected"],
        if vm.scope == SearchScope::All {
            &scope_labels[0]
        } else {
            &scope_labels[1]
        },
        t("valueSearch.scopeLabel"),
        None,
        busy,
        vm,
        dark,
        &mut popovers,
        &host,
        scope_pick,
    );
    let type_scopes = type_scopes_for_driver(vm.driver_type.as_deref());
    let type_labels: Vec<String> = type_scopes
        .iter()
        .map(|scope| t(scope.label_key()).to_owned())
        .collect();
    let type_values: Vec<&str> = type_scopes.iter().map(|scope| scope.as_str()).collect();
    let on_type_scope = host.on_type_scope.clone();
    let type_pick: PickFn<S> = Rc::new(move |s: &mut S, chosen: &str| {
        if let Some(cb) = &on_type_scope {
            cb(s, type_scope_from_str(chosen));
        }
    });
    let type_select = select_el(
        "value-search-types",
        &type_labels,
        &type_values,
        t(vm.type_scope.label_key()),
        t("valueSearch.typesLabel"),
        None,
        busy,
        vm,
        dark,
        &mut popovers,
        &host,
        type_pick,
    );
    body = body.child(
        row()
            .w_full()
            .gap(8.0)
            .child(scope_select)
            .child(type_select),
    );

    // Selected-scope table picker: schema-qualified, filterable.
    if vm.scope == SearchScope::Selected {
        let mut picker = col()
            .key("value-search-table-picker")
            .w_full()
            .gap(6.0)
            .border(1.0, k.c.border_base);
        let mut filter_field = TextField::new("value-search-table-filter", &vm.picker_filter)
            .height(24.0)
            .pad_x(8.0)
            .placeholder(t("valueSearch.pickerPlaceholder"))
            .disabled(busy);
        if let Some(accessor) = host.picker_filter_edit.clone() {
            filter_field = filter_field.on_edit(rune::edit_access(move |s: &mut S| accessor(s)));
        }
        picker = picker.child(filter_field.build(dark));
        let needle = vm.picker_filter.text.trim().to_lowercase();
        let rows: Vec<&SearchTarget> = all_targets
            .iter()
            .filter(|target| target_key(target).to_lowercase().contains(&needle))
            .collect();
        let mut options = col().w_full().max_h(160.0).scroll(rune::ScrollSpec {
            stick_bottom: false,
        });
        if rows.is_empty() {
            options = options.child(
                text(t("valueSearch.pickerEmpty"))
                    .key("value-search-picker-empty")
                    .font(k.ty.text_xsmall)
                    .color(k.c.text_muted),
            );
        }
        for target in rows {
            let key = target_key(target);
            let mut option = Checkbox::new(
                format!("value-search-table-option-{key}"),
                vm.selected_keys.contains(&key),
            )
            .label(key.clone())
            .disabled(busy);
            if let Some(on_toggle_target) = host.on_toggle_target.clone() {
                let toggle_key = key.clone();
                option = option.on_toggle(move |s: &mut S| on_toggle_target(s, toggle_key.clone()));
            }
            options = options.child(option.build(k));
        }
        picker = picker.child(options);
        picker = picker.child(
            text(
                t("valueSearch.pickerCount")
                    .replace("{selected}", &vm.selected_keys.len().to_string())
                    .replace("{total}", &all_targets.len().to_string()),
            )
            .key("value-search-picker-count")
            .font(k.ty.text_xsmall)
            .color(k.c.text_muted),
        );
        body = body.child(picker);
    }

    if vm.type_scope != TypeScope::Text {
        body = body.child(
            text(t("valueSearch.types.note"))
                .key("value-search-types-note")
                .font(k.ty.text_xsmall)
                .color(k.c.text_muted),
        );
    }
    body = body.child(
        text(t("valueSearch.costNote").replace("{count}", &targets.len().to_string()))
            .key("value-search-cost-note")
            .w_full()
            .min_w(0.0)
            .wrap()
            .font(TextStyle::new(10.0, 400.0).lh(15.0))
            .color(k.c.text_muted),
    );

    if let Some(progress) = vm.progress.as_ref() {
        if progress.status != SearchStatus::Idle {
            let line = match progress.status {
                SearchStatus::Running => progress.current.as_deref().map_or_else(
                    || t("valueSearch.status.running").to_owned(),
                    |table| t("valueSearch.scanning").replace("{table}", table),
                ),
                status => t(status.status_key()).to_owned(),
            };
            body = body.child(
                row()
                    .key("value-search-progress")
                    .w_full()
                    .gap(8.0)
                    .h(26.0)
                    .px(8.0)
                    .center_y()
                    .radius(6.0)
                    .border(1.0, k.c.border_base)
                    .fill(k.c.layer_01)
                    .child(
                        text(line)
                            .min_w(0.0)
                            .grow(1.0)
                            .truncate()
                            .font(TextStyle::new(10.0, 400.0))
                            .color(k.c.text_base),
                    )
                    .child(
                        text(format!("{} / {}", progress.completed, progress.total))
                            .key("value-search-progress-count")
                            .font(k.ty.text_xsmall)
                            .color(k.c.text_muted),
                    ),
            );
        }
        if progress.status == SearchStatus::Done {
            if let Some(ms) = progress.elapsed_ms {
                // React uses Math.round(ms / 1000); add half a second before the
                // integer division so 1500ms reports 2s, then keep the 1s floor.
                let seconds = ((ms + 500) / 1000).max(1);
                body = body.child(
                    text(
                        t("valueSearch.doneNote")
                            .replace("{count}", &progress.total.to_string())
                            .replace("{seconds}", &seconds.to_string()),
                    )
                    .key("value-search-done-note")
                    .font(TextStyle::new(10.0, 400.0).lh(15.0))
                    .color(k.c.text_muted),
                );
            }
        }
    }

    let results = vm
        .progress
        .as_ref()
        .map(|p| p.results.as_slice())
        .unwrap_or(&[]);
    let ranked = rank_tables(results, 3);
    if !ranked.is_empty() {
        let mut box_el = col()
            .key("value-search-most-likely")
            .w_full()
            .gap(4.0)
            .padding(6.0)
            .radius(6.0)
            .border(1.0, k.c.text_accent.alpha(0.4))
            .fill(k.c.text_accent.alpha(0.05))
            .child(
                text(t("valueSearch.mostLikely"))
                    .font(k.ty.text_xsmall)
                    .color(k.c.text_accent),
            );
        for result in &ranked {
            box_el = box_el.child(result_row(result, true, vm, dark, &host));
        }
        body = body.child(box_el);
    }
    let hits = with_hits(results);
    if !hits.is_empty() {
        let mut box_el = col()
            .key("value-search-results")
            .w_full()
            .gap(2.0)
            .min_h(96.0)
            .max_h(256.0)
            .padding(4.0)
            .radius(6.0)
            .border(1.0, k.c.border_base)
            .scroll(rune::ScrollSpec {
                stick_bottom: false,
            });
        for result in &hits {
            box_el = box_el.child(result_row(result, false, vm, dark, &host));
        }
        body = body.child(box_el);
    }
    if vm
        .progress
        .as_ref()
        .is_some_and(|p| p.status == SearchStatus::Done)
        && hits.is_empty()
    {
        body = body.child(
            text(t("valueSearch.noHits"))
                .key("value-search-empty")
                .font(k.ty.text_xsmall)
                .color(k.c.text_muted),
        );
    }
    let zero: Vec<&SearchResult> = results
        .iter()
        .filter(|result| result.matches == Some(0))
        .collect();
    if !zero.is_empty() {
        body = body.child(summary(zero, false, vm.zero_expanded, &host, k));
    }
    let errors: Vec<&SearchResult> = results
        .iter()
        .filter(|result| result.matches.is_none())
        .collect();
    if !errors.is_empty() {
        body = body.child(summary(errors, true, vm.errors_expanded, &host, k));
    }
    if all_targets.is_empty() {
        body = body.child(
            row()
                .gap(6.0)
                .child(icon(&ICON_SEARCH, 14.0).color(k.c.text_muted))
                .child(
                    text(t("valueSearch.noTables"))
                        .key("value-search-no-tables")
                        .font(k.ty.text_xsmall)
                        .color(k.c.text_muted),
                ),
        );
    }
    dialog.child(body).build(k, layer);
    layer.extend(popovers);
}

fn summary<S: 'static>(
    results: Vec<&SearchResult>,
    errors: bool,
    expanded: bool,
    host: &ValueSearchHostPort<S>,
    k: &Kit,
) -> El {
    let (key, label) = if errors {
        ("value-search-errors-summary", t("valueSearch.errors"))
    } else {
        ("value-search-zero-hits-summary", t("valueSearch.zeroHits"))
    };
    let label = label.replace("{count}", &results.len().to_string());
    let glyph = if expanded {
        &ICON_CHEVRON_DOWN
    } else {
        &ICON_CHEVRON_RIGHT
    };
    let mut button = row()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .center_y()
        .gap(4.0)
        .child(icon(glyph, 10.0).color(k.c.text_muted))
        .child(text(label).font(k.ty.text_xsmall).color(k.c.text_muted));
    if let Some(change) = host.on_toggle_summary.clone() {
        let click = change.clone();
        button = focused_enter(
            button.on_press(move |s| click(s, errors)),
            key.to_owned(),
            move |s, _| change(s, errors),
        );
    }
    let mut section = col().w_full().child(button);
    if expanded {
        for result in results {
            let mut label = result.schema.as_ref().map_or_else(
                || result.table.clone(),
                |schema| format!("{schema}.{}", result.table),
            );
            if errors {
                label.push_str(": ");
                label.push_str(&result.reason);
            }
            section = section.child(
                text(label)
                    .font(k.ty.text_xsmall)
                    .color(k.c.text_muted)
                    .truncate(),
            );
        }
    }
    section
}

fn result_row<S: 'static>(
    result: &SearchResult,
    likely: bool,
    vm: &ValueSearchVm,
    dark: bool,
    host: &ValueSearchHostPort<S>,
) -> El {
    let k = kit(dark);
    let key = target_key(&SearchTarget {
        table: result.table.clone(),
        schema: result.schema.clone(),
    });
    let variant = if likely { "top-" } else { "" };
    let row_el = row()
        .key(format!("value-search-{variant}result-{key}"))
        .w_full()
        .min_w(0.0)
        .h(36.0)
        .px(8.0)
        .gap(8.0)
        .center_y();
    let name_key = format!("value-search-{variant}name-{key}");
    let locate_key = format!("value-search-{variant}locate-{key}");
    let mut name = row()
        .key(name_key.clone())
        .min_w(0.0)
        .grow(1.0)
        .gap(4.0)
        .center_y();
    if let Some(schema) = result.schema.as_deref().filter(|name| !name.is_empty()) {
        name = name.child(
            text(format!("{schema}."))
                .font(TextStyle::new(10.0, 400.0))
                .color(k.c.text_muted),
        );
    }
    name = name.child(
        text(result.table.clone())
            .min_w(0.0)
            .truncate()
            .font(TextStyle::new(12.0, 400.0))
            .color(k.c.text_base),
    );
    let badge = row().px(6.0).radius(3.0).fill(k.c.layer_01).child(
        text(
            result
                .matches
                .map_or_else(|| "-".to_owned(), |m| m.to_string()),
        )
        .font(TextStyle::new(10.0, 400.0))
        .color(k.c.text_muted),
    );
    let locate = Button::new(t("valueSearch.locate"))
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Regular)
        .icon(&ICON_LOCATE)
        .disabled(result.columns.is_empty())
        .build(k)
        .key(locate_key.clone());
    if let (Some(on_locate), Some(run), false) = (
        host.on_locate.clone(),
        vm.last_run.clone(),
        result.columns.is_empty(),
    ) {
        let intent = LocateIntent {
            table: result.table.clone(),
            schema: result.schema.clone(),
            database: vm.database.clone(),
            value: run.0,
            mode: run.1,
            columns: result.columns.clone(),
        };
        let action = move |s: &mut S, _: &mut Tx| on_locate(s, intent.clone());
        let name = focused_enter(
            name.role("button")
                .label(result.table.clone())
                .focusable(true)
                .on_press_tx(action.clone()),
            name_key,
            action.clone(),
        );
        let locate = focused_enter(locate.on_press_tx(action.clone()), locate_key, action);
        return row_el.child(name).child(badge).child(locate);
    }
    row_el.child(name).child(badge).child(locate)
}
