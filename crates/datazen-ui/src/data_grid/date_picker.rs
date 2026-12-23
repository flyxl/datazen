//! Date selection for the precise cell that opened the table context menu.

use std::rc::Rc;

use chrono::{Datelike, Local, NaiveDate, NaiveTime, Timelike};
use rune::{El, TextEdit, Tx};
use rune_kit::{
    DatePicker, DatePickerState, DateValue, IconButton, IconButtonVariant, Placement, Popover,
    TimeField, TimeFieldState, TimeValue,
};

use super::{
    freeze::{header_lease, HeaderLease},
    temporal_edit,
};
use crate::{
    i18n::t,
    ui::{dialog::focused_enter, kit::kit, temporal_input::TemporalKind},
    views::set_value_date_dialog::{self, PickerKind, SetValueDateAction, SetValueDateDialogVm},
    AppState,
};

const GRID: &str = "data-grid-scroll";
const CALENDAR: &str = "set-value-calendar";
const CALENDAR_ANCHOR: &str = "set-value-calendar-trigger";
const CALENDAR_CONTENT: &str = "set-value-calendar-content";
const BUTTON: &str = "set-value-calendar-button";

struct Target {
    lease: HeaderLease,
    row: u32,
    column: u32,
    name: String,
    original_draft: String,
    nonce: u64,
}

#[derive(Default)]
pub(crate) struct State {
    target: Option<Target>,
    vm: SetValueDateDialogVm,
    calendar_open: bool,
    calendar: DatePickerState,
    time: TimeFieldState,
}

pub(super) fn offered(state: &AppState, row: u32, column: u32) -> Option<PickerKind> {
    header_lease(state)?;
    let grid = &state.grid;
    let name = grid.column_name(column)?;
    if !grid.is_editable()
        || grid.read_only_reason().is_some()
        || grid.primary_key_columns().is_empty()
        || grid.is_primary_key(name)
        || !grid.has_loaded_cell(row, column)
    {
        return None;
    }
    match temporal_edit::kind(grid, (row, column))? {
        TemporalKind::Date => Some(PickerKind::Date),
        TemporalKind::DateTime => Some(PickerKind::DateTime),
        TemporalKind::Time => None,
    }
}

pub(super) fn open(
    state: &mut AppState,
    lease: HeaderLease,
    row: u32,
    column: u32,
    nonce: u64,
    tx: &mut Tx,
) {
    let Some(kind) = offered(state, row, column) else {
        return;
    };
    let Some(name) = state.grid.column_name(column).map(str::to_owned) else {
        return;
    };
    let value = state.grid.cell(row, column);
    state.table_date_picker = State {
        target: Some(Target {
            lease,
            row,
            column,
            name: name.clone(),
            original_draft: value.clone(),
            nonce,
        }),
        vm: SetValueDateDialogVm {
            open: true,
            column_name: name,
            column_type: state.grid.column_type(column).map(str::to_owned),
            kind,
            draft: TextEdit::new(value),
        },
        ..Default::default()
    };
    tx.return_focus(GRID, tx.by_keys());
}

fn target(state: &AppState) -> Option<&Target> {
    let target = state.table_date_picker.target.as_ref()?;
    (header_lease(state) == Some(target.lease)
        && offered(state, target.row, target.column).is_some()
        && state.grid.column_name(target.column) == Some(target.name.as_str())
        && state.grid.cell(target.row, target.column) == target.original_draft)
        .then_some(target)
}

pub(crate) fn retire_stale(state: &mut AppState) -> bool {
    if state.table_date_picker.target.is_some() && target(state).is_none() {
        state.table_date_picker = State::default();
        return true;
    }
    false
}

fn date_value(date: NaiveDate) -> Option<DateValue> {
    DateValue::new(date.year(), date.month() as u8, date.day() as u8)
}

fn parse_date(text: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(text.get(..10)?, "%Y-%m-%d").ok()
}

fn parse_time(text: &str) -> Option<TimeValue> {
    let (_, text) = text.split_once(['T', ' '])?;
    let time = NaiveTime::parse_from_str(text, "%H:%M:%S")
        .or_else(|_| NaiveTime::parse_from_str(text, "%H:%M"))
        .ok()?;
    TimeValue::new(time.hour() as u8, time.minute() as u8, time.second() as u8)
}

fn close_calendar(state: &mut AppState, tx: &mut Tx) {
    state.table_date_picker.calendar_open = false;
    tx.return_focus(BUTTON, tx.by_keys());
}

fn toggle_calendar(state: &mut AppState, tx: &mut Tx) {
    if target(state).is_none() {
        return;
    }
    if state.table_date_picker.calendar_open {
        close_calendar(state, tx);
        return;
    }
    let picker = &mut state.table_date_picker;
    let selected = parse_date(&picker.vm.draft.text).and_then(date_value);
    let today = date_value(Local::now().date_naive());
    picker.calendar = match selected.or(today) {
        Some(day) => DatePickerState::with_focus(selected, day),
        None => DatePickerState::new(selected),
    };
    picker.time = TimeFieldState::new(Some(
        parse_time(&picker.vm.draft.text).unwrap_or(TimeValue::MIDNIGHT),
    ));
    picker.calendar_open = true;
    if tx.by_keys() {
        let day = picker.calendar.focused();
        tx.focus_when_shown(
            format!(
                "set-value-calendar-grid-day-{:04}-{:02}-{:02}",
                day.year(),
                day.month(),
                day.day()
            ),
            true,
        );
    }
}

fn pick_day(state: &mut AppState, day: DateValue, tx: &mut Tx) {
    if target(state).is_none() {
        return;
    }
    let picker = &mut state.table_date_picker;
    let date = format!("{:04}-{:02}-{:02}", day.year(), day.month(), day.day());
    let value = if picker.vm.kind == PickerKind::DateTime {
        let time = picker.time.value().unwrap_or(TimeValue::MIDNIGHT);
        format!("{date}T{time}")
    } else {
        date
    };
    picker.vm.draft.replace_text(value);
    if picker.vm.kind == PickerKind::Date {
        close_calendar(state, tx);
    }
}

fn pick_time(state: &mut AppState, time: Option<TimeValue>) {
    let Some(time) = time.filter(|_| target(state).is_some()) else {
        return;
    };
    let picker = &mut state.table_date_picker;
    let date = parse_date(&picker.vm.draft.text).unwrap_or_else(|| Local::now().date_naive());
    picker.vm.draft.replace_text(format!("{date}T{time}"));
}

fn calendar_placement(kind: PickerKind) -> (Placement, f32) {
    // Use the same vertical room as the React picker when choosing a side.
    // Its estimate includes a longer month and the optional time row.
    let estimated_height = if kind == PickerKind::DateTime {
        292.0
    } else {
        250.0
    };
    let viewport = rune::memo::window_layout_with("set-value-date-dialog-scrim", |rect| rect[3]);
    let anchor_bottom = rune::memo::window_layout_with(CALENDAR_ANCHOR, |rect| rect[1] + rect[3]);
    if viewport
        .zip(anchor_bottom)
        .is_some_and(|(height, bottom)| bottom + 4.0 + estimated_height > height - 8.0)
    {
        let content_height = rune::memo::window_layout_with(CALENDAR_CONTENT, |rect| rect[3]);
        let gap = content_height.map_or(4.0, |height| 4.0 + (estimated_height - height).max(0.0));
        (Placement::TopStart, gap)
    } else {
        (Placement::BottomStart, 4.0)
    }
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some(target) = target(state) else { return };
    let nonce = target.nonce;
    let nullable = temporal_edit::nullable(state, &state.grid, &target.name);
    let picker = &state.table_date_picker;
    let k = kit(dark);
    let trigger = focused_enter(
        IconButton::new(&rune_kit::glyphs::CALENDAR)
            .variant(IconButtonVariant::Ghost)
            .label(t("dataTable.pickDate"))
            .on_press_tx(toggle_calendar)
            .build(k)
            .key(BUTTON),
        BUTTON.into(),
        toggle_calendar,
    );
    let (placement, gutter) = calendar_placement(picker.vm.kind);
    let mut popover = Popover::new(CALENDAR)
        .label(t("dataTable.pickDate"))
        .placement(placement)
        .gutter(gutter)
        .padding(8.0)
        .open(picker.calendar_open)
        .on_close_tx(close_calendar);
    if picker.calendar_open {
        let mut calendar = DatePicker::new(&picker.calendar)
            .key("set-value-calendar-grid")
            .compact(true)
            .on_edit(|state: &mut AppState| &mut state.table_date_picker.calendar)
            .on_select_tx(pick_day)
            .on_escape(close_calendar);
        if let Some(today) = date_value(Local::now().date_naive()) {
            calendar = calendar.today(today);
        }
        popover = popover.child(calendar.build(k));
        if picker.vm.kind == PickerKind::DateTime {
            let time = TimeField::new(&picker.time)
                .key("set-value-calendar-time")
                .hour_12(false)
                .show_seconds(true)
                .leading_icon(false)
                .allow_empty(false)
                .height(24.0)
                .width(Some(112.0))
                .on_edit(|state: &mut AppState| &mut state.table_date_picker.time)
                .on_change(pick_time)
                .on_key(|state: &mut AppState, event, tx| {
                    if event.key == rune::Key::Escape {
                        close_calendar(state, tx);
                        true
                    } else {
                        false
                    }
                })
                .build(k);
            popover = popover.child(rune::row().w_full().mt(4.0).center().child(time));
        }
    }
    set_value_date_dialog::build_with_controls(
        &picker.vm,
        Some(Rc::new(|state: &mut AppState| {
            &mut state.table_date_picker.vm.draft
        })),
        Some(Rc::new(move |state: &mut AppState, action, tx| {
            if state
                .table_date_picker
                .target
                .as_ref()
                .map(|target| target.nonce)
                != Some(nonce)
            {
                return;
            }
            match action {
                SetValueDateAction::Apply(value) => {
                    if let Some(target) = self::target(state) {
                        let cell = (target.row, target.column);
                        state.grid.stage_temporal_edit(cell, &value);
                    }
                }
                SetValueDateAction::Close => {
                    state.table_date_picker = State::default();
                    tx.return_focus(GRID, tx.by_keys());
                }
            }
        })),
        set_value_date_dialog::Controls {
            nullable,
            calendar: Some((popover, trigger)),
        },
        dark,
        layer,
    );
}
