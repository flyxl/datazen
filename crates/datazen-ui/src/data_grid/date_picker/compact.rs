use crate::ui::typography::styled_text;
use crate::ui::typography::KitText;
use chrono::Local;
use rune::{col, el, icon, row, text, Current, Direction, El, Key, KeyEvent, LiveRegion, Tx};
use rune_kit::{
    CalendarMonth, DatePickerEffect, DatePickerEvent, DatePickerState, DateValue, MonthGrid,
    Weekday,
};

use super::{close_calendar, date_value, pick_day, State, BUTTON};
use crate::{ui::kit::kit, AppState};

const COMPACT_CELL_W: f32 = 30.0;
const COMPACT_CELL_H: f32 = 24.0;
const COMPACT_CELL_GAP: f32 = 2.0;

pub(super) fn build(picker: &State, k: &rune_kit::Kit) -> El {
    let prefix = "set-value-calendar-grid";
    let month = picker.calendar.view_month();
    let grid = MonthGrid::build(month, Weekday::Sunday);
    let focused = picker.calendar.focused();
    let roving = compact_roving_date(grid, focused);
    let weeks = compact_grid_weeks(grid);
    let row_count = weeks.len() + 1;
    let today = date_value(Local::now().date_naive());

    let header = crate::ui::layout::aligned_row(format!("{prefix}-header"), 2.0)
        .child(compact_nav_button(
            k,
            prefix,
            "prev-month",
            &rune_kit::glyphs::CHEVRON_LEFT,
            "Previous month",
            month.add_months(-1).is_some(),
            DatePickerEvent::MoveMonths {
                delta: -1,
                focus_cell: false,
            },
        ))
        .child(
            row()
                .key(format!("{prefix}-heading"))
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .center()
                .live_region(LiveRegion::Polite)
                .child(styled_text(month.title(), k.ty.ui_medium, k.c.text_strong).unselectable()),
        )
        .child(compact_nav_button(
            k,
            prefix,
            "next-month",
            &rune_kit::glyphs::CHEVRON_RIGHT,
            "Next month",
            month.add_months(1).is_some(),
            DatePickerEvent::MoveMonths {
                delta: 1,
                focus_cell: false,
            },
        ));

    let mut weekday_row = row()
        .key(format!("{prefix}-weekdays"))
        .role("row")
        .row_index(1)
        .gap(COMPACT_CELL_GAP);
    for (col_idx, weekday) in grid.weekdays.into_iter().enumerate() {
        weekday_row = weekday_row.child(
            row()
                .key(format!("{prefix}-wd-{col_idx}"))
                .role("columnheader")
                .label(weekday.full_name())
                .row_index(1)
                .column_index(col_idx + 1)
                .size(COMPACT_CELL_W, 16.0)
                .center()
                .child(
                    k.muted_text(weekday.short_name(), k.ty.small_medium)
                        .unselectable()
                        .a11y_hidden(),
                ),
        );
    }

    let mut calendar_grid = col()
        .key(format!("{prefix}-grid"))
        .role("grid")
        .label(format!("Calendar, {}", month.title()))
        .row_count(row_count)
        .column_count(7)
        .gap(COMPACT_CELL_GAP)
        .child(weekday_row);
    for (week_idx, week) in weeks.into_iter().enumerate() {
        let a11y_row = week_idx + 2;
        let mut week_row = row()
            .key(format!("{prefix}-week-{week_idx}"))
            .role("row")
            .row_index(a11y_row)
            .gap(COMPACT_CELL_GAP);
        for (col_idx, cell) in week.into_iter().enumerate() {
            let Some(day) = cell.filter(|day| day.in_month) else {
                week_row = week_row.child(el().size(COMPACT_CELL_W, COMPACT_CELL_H).a11y_hidden());
                continue;
            };
            let date = day.date;
            let cell_el = compact_day_cell(
                k,
                prefix,
                date,
                a11y_row,
                col_idx + 1,
                picker.calendar.selected() == Some(date),
                today == Some(date),
                roving == date,
            );
            week_row = week_row.child(bind_compact_day_cell(cell_el, date));
        }
        calendar_grid = calendar_grid.child(week_row);
    }

    col()
        .key(prefix)
        .w(COMPACT_CELL_W * 7.0 + COMPACT_CELL_GAP * 6.0)
        .gap(4.0)
        .child(header)
        .child(calendar_grid)
}

fn compact_nav_button(
    k: &rune_kit::Kit,
    prefix: &str,
    suffix: &str,
    glyph: &'static rune::Icon,
    label: &'static str,
    enabled: bool,
    event: DatePickerEvent,
) -> El {
    let color = if enabled {
        k.c.icon_muted
    } else {
        k.c.icon_faint
    };
    let mut button = row()
        .key(format!("{prefix}-{suffix}"))
        .role("button")
        .label(label)
        .size(24.0, 20.0)
        .center()
        .radius(crate::ui::BUTTON_RADIUS)
        .child(icon(glyph, 14.0).color(color));
    if enabled {
        button = k.interactive(button.focusable(true).hit()).on_press(
            move |state: &mut AppState, tx: &mut rune::Tx| apply_picker_event(state, tx, event),
        );
    } else {
        button = button.disabled(true).opacity(0.45);
    }
    button
}

fn compact_day_cell(
    k: &rune_kit::Kit,
    prefix: &str,
    date: DateValue,
    row_idx: usize,
    col_idx: usize,
    selected: bool,
    today: bool,
    roving: bool,
) -> El {
    let mut cell = row()
        .key(compact_day_key(prefix, date))
        .role("gridcell")
        .label(date.full_label())
        .row_index(row_idx)
        .column_index(col_idx)
        .focus_selected(selected)
        .size(COMPACT_CELL_W, COMPACT_CELL_H)
        .center()
        .radius(k.radius.sm);
    if today {
        cell = cell.current(Current::Date);
    }
    if selected {
        cell = cell
            .fill(k.c.bg_accent)
            .hover(k.on(k.c.contrast_hover, k.c.bg_accent))
            .press(k.on(k.c.contrast_pressed, k.c.bg_accent));
    } else if today {
        cell = cell
            .border(1.0, k.c.border_focus)
            .hover(k.c.hover)
            .press(k.c.pressed);
    } else {
        cell = cell.hover(k.c.hover).press(k.c.pressed);
    }
    cell.focusable(true)
        .tab_index(if roving { 0 } else { -1 })
        .focus_ring(2.0, 1.0, k.c.border_focus)
        .hit()
        .child(
            text(format!("{}", date.day()))
                .font(if selected || today {
                    k.ty.ui_medium
                } else {
                    k.ty.ui_compact
                })
                .color(if selected {
                    k.c.submit_fg
                } else if today {
                    k.c.text_strong
                } else {
                    k.c.text_base
                })
                .unselectable()
                .a11y_hidden(),
        )
}

fn bind_compact_day_cell(cell: El, date: DateValue) -> El {
    cell.on_focus_change(move |state: &mut AppState, focused, _tx| {
        let event = if focused {
            DatePickerEvent::CellFocused(date)
        } else {
            DatePickerEvent::CellBlurred(date)
        };
        let _ = state
            .table_date_picker
            .calendar
            .step(event, Weekday::Sunday, None, None);
    })
    .on_key(move |state: &mut AppState, event, tx| compact_picker_key(state, event, tx, date))
    .on_press(move |state: &mut AppState, tx: &mut rune::Tx| {
        apply_picker_event(state, tx, DatePickerEvent::Select(date));
    })
}

fn compact_day_key(prefix: &str, date: DateValue) -> String {
    format!(
        "{prefix}-day-{:04}-{:02}-{:02}",
        date.year(),
        date.month(),
        date.day()
    )
}

fn compact_grid_weeks(grid: MonthGrid) -> Vec<[Option<rune_kit::CalendarDay>; 7]> {
    grid.weeks
        .into_iter()
        .filter(|week| week.iter().flatten().any(|day| day.in_month))
        .map(|week| week.map(|cell| cell.filter(|day| day.in_month)))
        .collect()
}

fn compact_roving_date(grid: MonthGrid, focused: DateValue) -> DateValue {
    if grid.contains(focused) && CalendarMonth::from_date(focused) == grid.month {
        focused
    } else {
        grid.month.first_day()
    }
}

fn apply_picker_event(state: &mut AppState, tx: &mut Tx, event: DatePickerEvent) {
    let effects = state
        .table_date_picker
        .calendar
        .step(event, Weekday::Sunday, None, None);
    for effect in effects {
        match effect {
            DatePickerEffect::FocusDate(date) => {
                tx.focus(compact_day_key("set-value-calendar-grid", date), true)
            }
            DatePickerEffect::Selected(date) => pick_day(state, date, tx),
            DatePickerEffect::Dismiss => close_calendar(state, tx),
            // This picker edits one cell and never starts a range.
            DatePickerEffect::RangeAnchor(_)
            | DatePickerEffect::RangeSelected(_)
            | DatePickerEffect::RangeCancelled => {}
        }
    }
}

fn compact_picker_key(
    state: &mut AppState,
    event: &KeyEvent,
    tx: &mut Tx,
    date: DateValue,
) -> bool {
    let rtl = tx.key_direction() == Direction::Rtl;
    let Some(picker_event) = compact_key_event(event, date, rtl) else {
        return false;
    };
    apply_picker_event(state, tx, picker_event);
    true
}

fn compact_key_event(event: &KeyEvent, date: DateValue, rtl: bool) -> Option<DatePickerEvent> {
    if event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.logo {
        return None;
    }
    Some(match &event.key {
        Key::Left => DatePickerEvent::MoveDays(if rtl { 1 } else { -1 }),
        Key::Right => DatePickerEvent::MoveDays(if rtl { -1 } else { 1 }),
        Key::Up => DatePickerEvent::MoveDays(-7),
        Key::Down => DatePickerEvent::MoveDays(7),
        Key::PageUp if event.mods.shift => DatePickerEvent::MoveYears {
            delta: -1,
            focus_cell: true,
        },
        Key::PageUp => DatePickerEvent::MoveMonths {
            delta: -1,
            focus_cell: true,
        },
        Key::PageDown if event.mods.shift => DatePickerEvent::MoveYears {
            delta: 1,
            focus_cell: true,
        },
        Key::PageDown => DatePickerEvent::MoveMonths {
            delta: 1,
            focus_cell: true,
        },
        Key::Home => DatePickerEvent::StartOfWeek,
        Key::End => DatePickerEvent::EndOfWeek,
        Key::Enter => DatePickerEvent::Select(date),
        Key::Text(value) if value == " " => DatePickerEvent::Select(date),
        Key::Escape => DatePickerEvent::Escape,
        _ => return None,
    })
}

#[cfg(test)]
mod compact_calendar_tests {
    use super::*;
    use rune::{Cx, Env, Runtime};

    fn date(year: i32, month: u8, day: u8) -> DateValue {
        DateValue::new(year, month, day).expect("valid fixture date")
    }

    #[test]
    fn compact_grid_omits_adjacent_month_days_and_empty_weeks() {
        let month = CalendarMonth::new(2026, 12).expect("valid fixture month");
        let grid = MonthGrid::build(month, Weekday::Sunday);
        let weeks = compact_grid_weeks(grid);

        assert_eq!(weeks.len(), 5);
        assert!(weeks.iter().flatten().flatten().all(|day| day.in_month));
        assert_eq!(
            compact_roving_date(grid, date(2026, 11, 30)),
            date(2026, 12, 1)
        );
    }

    #[test]
    fn compact_grid_arrow_navigation_crosses_month_boundary() {
        let start = date(2026, 12, 31);
        let event = compact_key_event(&KeyEvent::from(Key::Right), start, false)
            .expect("right arrow should be handled");
        let mut state = DatePickerState::with_focus(Some(start), start);
        let effects = state.step(event, Weekday::Sunday, None, None);

        assert_eq!(state.focused(), date(2027, 1, 1));
        assert!(effects
            .into_iter()
            .any(|effect| effect == DatePickerEffect::FocusDate(date(2027, 1, 1))));
        assert!(
            compact_grid_weeks(MonthGrid::build(state.view_month(), Weekday::Sunday))
                .iter()
                .flatten()
                .flatten()
                .all(|day| day.in_month)
        );
    }

    #[test]
    fn compact_grid_escape_produces_dismiss_effect() {
        let current = date(2026, 4, 15);
        let event = compact_key_event(&KeyEvent::from(Key::Escape), current, false)
            .expect("escape should be handled");
        let mut state = DatePickerState::with_focus(Some(current), current);
        let effects = state.step(event, Weekday::Sunday, None, None);

        assert_eq!(
            effects.into_iter().collect::<Vec<_>>(),
            vec![DatePickerEffect::Dismiss]
        );
    }

    #[test]
    fn compact_grid_keys_cover_month_year_week_and_selection_actions() {
        let current = date(2026, 4, 15);
        let mut shifted_page = KeyEvent::from(Key::PageDown);
        shifted_page.mods.shift = true;

        assert_eq!(
            compact_key_event(&KeyEvent::from(Key::Up), current, false),
            Some(DatePickerEvent::MoveDays(-7))
        );
        assert_eq!(
            compact_key_event(&KeyEvent::from(Key::PageUp), current, false),
            Some(DatePickerEvent::MoveMonths {
                delta: -1,
                focus_cell: true,
            })
        );
        assert_eq!(
            compact_key_event(&shifted_page, current, false),
            Some(DatePickerEvent::MoveYears {
                delta: 1,
                focus_cell: true,
            })
        );
        assert_eq!(
            compact_key_event(&KeyEvent::from(Key::Home), current, false),
            Some(DatePickerEvent::StartOfWeek)
        );
        assert_eq!(
            compact_key_event(&KeyEvent::from(Key::End), current, false),
            Some(DatePickerEvent::EndOfWeek)
        );
        assert_eq!(
            compact_key_event(&KeyEvent::from(Key::Enter), current, false),
            Some(DatePickerEvent::Select(current))
        );
        assert_eq!(
            compact_key_event(&KeyEvent::from(Key::Left), current, true),
            Some(DatePickerEvent::MoveDays(1))
        );
        let mut modified = KeyEvent::from(Key::Right);
        modified.mods.ctrl = true;
        assert_eq!(compact_key_event(&modified, current, false), None);
    }

    fn calendar_view(state: &AppState, _cx: &mut Cx<AppState>) -> El {
        let trigger = crate::ui::button::action(BUTTON, "Choose date").child(text("Choose date"));
        if state.table_date_picker.calendar_open {
            col()
                .child(trigger)
                .child(build(&state.table_date_picker, kit(false)))
        } else {
            trigger
        }
    }

    fn mount_calendar(selected: DateValue) -> Runtime<AppState> {
        let mut state = AppState::default();
        state.table_date_picker.calendar_open = true;
        state.table_date_picker.calendar = DatePickerState::with_focus(Some(selected), selected);
        let mut runtime = Runtime::new(state, calendar_view, (280.0, 240.0), Env::new(false, 1.0));
        runtime.frame(0.0);
        runtime
    }

    fn click(runtime: &mut Runtime<AppState>, key: &str) {
        let (x, y) = runtime.find(key).unwrap_or_else(|| panic!("missing {key}"));
        runtime.pointer_down(x, y);
        runtime.pointer_up(x, y);
        runtime.settle_all();
        runtime.frame(0.0);
    }

    #[test]
    fn compact_calendar_renders_only_month_days_and_navigates_by_keyboard() {
        let start = date(2026, 12, 31);
        let mut runtime = mount_calendar(start);
        assert!(runtime
            .find("set-value-calendar-grid-day-2026-11-30")
            .is_none());
        assert!(runtime
            .find("set-value-calendar-grid-day-2027-01-01")
            .is_none());
        assert!(runtime.find("set-value-calendar-grid-week-5").is_none());
        assert!(runtime.find("set-value-calendar-grid-prev-year").is_none());
        assert!(runtime.find("set-value-calendar-grid-next-year").is_none());

        click(&mut runtime, "set-value-calendar-grid-day-2026-12-31");
        assert_eq!(
            runtime.state.table_date_picker.calendar.selected(),
            Some(start)
        );
        runtime.key(KeyEvent::from(Key::Right));
        runtime.settle_all();
        runtime.frame(0.0);

        assert!(runtime
            .find("set-value-calendar-grid-day-2027-01-01")
            .is_some());
        assert!(runtime
            .find("set-value-calendar-grid-day-2026-12-31")
            .is_none());
    }

    #[test]
    fn compact_calendar_escape_closes_and_returns_focus_to_trigger() {
        let mut runtime = mount_calendar(date(2026, 4, 15));
        click(&mut runtime, "set-value-calendar-grid-day-2026-04-15");
        runtime.key(KeyEvent::from(Key::Escape));
        runtime.settle_all();
        runtime.frame(0.0);

        assert!(!runtime.state.table_date_picker.calendar_open);
        assert!(runtime.find("set-value-calendar-grid").is_none());
        assert!(runtime
            .elements()
            .iter()
            .any(|element| element.key.as_deref() == Some(BUTTON) && element.focused));
    }
}
