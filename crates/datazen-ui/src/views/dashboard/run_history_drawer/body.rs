use crate::ui::prelude::*;

use rune::{Color, ScrollSpec};

use super::super::chart_widget_tile::TileViewMode;
use crate::icons::ICON_ALERT_TRIANGLE;
use crate::support::formatters::format_last_connected;
use crate::ui::palette;
use crate::ui::spinner::{Spinner, SpinnerSize};

use super::{
    status_color, status_label, type_xs, RunHistoryDrawer, RunIndexEntryVm, ALERT_ICON, ALERT_MT,
    ENTRY_GAP, ENTRY_PX, ENTRY_PY, LIST_PY, LIST_W, NOTE_PX, ROOT_KEY, SPINNER_GAP, TOGGLE_PX,
    TOGGLE_PY, VIEW_PX, VIEW_PY, VIEW_TOGGLE_KEY,
};

impl<'a, S: 'static> RunHistoryDrawer<'a, S> {

    pub(super) fn body_row(&self, k: &Kit, dark: bool) -> El {
        layout::full_row(format!("{ROOT_KEY}-body"))
            .flex_height()
            .child(self.list_column(k, dark))
            .child(self.content_column(k, dark))
    }

    fn list_column(&self, k: &Kit, dark: bool) -> El {
        let column = col()
            .key(format!("{ROOT_KEY}-list"))
            .w(LIST_W)
            .border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_base);
        if self.state.loading_index {
            return column.child(
                row()
                    .key(format!("{ROOT_KEY}-list-loading"))
                    .grow(1.0)
                    .center()
                    .gap(SPINNER_GAP)
                    .child(
                        Spinner::new(format!("{ROOT_KEY}-list-loading-spinner"))
                            .size(SpinnerSize::Lg)
                            .build(dark),
                    )
                    .child(
                        k.muted_text(t("common.loading"), type_xs())
                            .key(format!("{ROOT_KEY}-list-loading-text")),
                    ),
            );
        }
        if self.state.index_error.is_some() {
            return column;
        }
        if self.state.index.is_empty() {
            return column.child(
                col()
                    .key(format!("{ROOT_KEY}-list-empty"))
                    .grow(1.0)
                    .center()
                    .px(ENTRY_PX)
                    .child(
                        k.muted_text(t("dashboard.noHistory"), type_xs())
                            .key(format!("{ROOT_KEY}-list-empty-text"))
                            .wrap(),
                    ),
            );
        }
        let mut list = layout::vertical_pane(format!("{ROOT_KEY}-list-scroll"))
            .scroll(ScrollSpec::default())
            .py(LIST_PY);
        for entry in &self.state.index {
            list = list.child(self.entry_button(k, dark, entry));
        }
        column.child(list)
    }

    fn entry_button(&self, k: &Kit, dark: bool, entry: &RunIndexEntryVm) -> El {
        let id = entry.id.as_str();
        let selected = self.state.selected_id.as_deref() == Some(id);
        let time = format_last_connected(Some(&entry.started_at));
        let status = status_label(entry.status);
        let name = format!("{time} {status}");
        let mut button = crate::ui::button::action(format!("{ROOT_KEY}-entry-{id}"), name)
            .w_full()
            .items_start()
            .gap(ENTRY_GAP)
            .px(ENTRY_PX)
            .py(ENTRY_PY)
            .focus_ring(2.0, 2.0, k.c.border_focus);
        if selected {
            button = button.fill(k.c.surface_raised);
        } else {
            button = button.hover(k.c.surface_raised);
        }
        button = button.child(
            col()
                .key(format!("{ROOT_KEY}-entry-{id}-lines"))
                .grow(1.0)
                .min_w(0.0)
                .child(
                    k.base_text(time, type_xs())
                        .key(format!("{ROOT_KEY}-entry-{id}-time"))
                        .truncate(),
                )
                .child(
                    styled_text(status, type_xs(), status_color(entry.status, k, dark))
                        .key(format!("{ROOT_KEY}-entry-{id}-status")),
                ),
        );
        if entry.alert_fired {
            button = button.child(
                icon(&ICON_ALERT_TRIANGLE, ALERT_ICON)
                    .key(format!("{ROOT_KEY}-entry-{id}-alert"))
                    .color(palette::alert_amber(dark))
                    .mt(ALERT_MT),
            );
        }
        button = button.on_optional_press_with(&self.on_select, &entry.id);
        button
    }


    fn content_column(&self, k: &Kit, dark: bool) -> El {
        let mut column = layout::split_column(format!("{ROOT_KEY}-content")).min_h(0.0);
        if let Some((render, chart_available)) = self.result {
            column.push_if(chart_available, || self.view_toggle_row(k));
            return column.child(render(k));
        }
        column.child(self.content_body(k, dark))
    }

    fn view_toggle_row(&self, k: &Kit) -> El {
        layout::full_row(VIEW_TOGGLE_KEY)
            .justify_end()
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
            .px(TOGGLE_PX)
            .py(TOGGLE_PY)
            .child(
                row()
                    .key(format!("{VIEW_TOGGLE_KEY}-group"))
                    .items_center()
                    .radius(k.radius.sm)
                    .border(1.0, k.c.border_base)
                    .child(self.view_button(
                        k,
                        TileViewMode::Chart,
                        "run-history-view-chart",
                        t("dashboard.viewChart"),
                    ))
                    .child(self.view_button(
                        k,
                        TileViewMode::Table,
                        "run-history-view-table",
                        t("dashboard.viewTable"),
                    )),
            )
    }

    fn view_button(&self, k: &Kit, mode: TileViewMode, key: &str, label: &str) -> El {
        let selected = self.state.view_mode == mode;
        let ink = if selected {
            k.c.text_accent
        } else {
            k.c.text_muted
        };
        let mut label_el = text(label)
            .key(format!("{key}-label"))
            .font(TextStyle::new(10.0, 400.0))
            .color(ink);
        let mut button = crate::ui::button::hinted_action(key, label)
            .items_center()
            .px(VIEW_PX)
            .py(VIEW_PY)
            .focus_ring(2.0, 2.0, k.c.border_focus);
        if selected {
            button = button.fill(k.alpha(k.c.bg_accent, 0.2));
        } else {
            button = button.hover_group();
            label_el = label_el.group_color(k.c.text_weak);
        }
        button = button.on_optional_press_with(&self.on_view_mode_change, &mode);
        button.child(label_el)
    }

    fn content_body(&self, k: &Kit, dark: bool) -> El {
        let body = layout::pane(format!("{ROOT_KEY}-states"));
        if let Some(error) = self.state.run_error.clone() {
            return body.child(centered_note(
                k,
                "run-history-load-error",
                &error,
                k.c.danger.fg,
            ));
        }
        if self.state.selected_id.is_none() && !self.state.loading_index {
            return body.child(centered_note(
                k,
                "run-history-select-run",
                t("dashboard.selectRun"),
                k.c.text_muted,
            ));
        }
        if self.state.loading_run {
            return body.child(
                row()
                    .key("run-history-loading")
                    .grow(1.0)
                    .center()
                    .gap(SPINNER_GAP)
                    .child(
                        Spinner::new("run-history-loading-spinner")
                            .size(SpinnerSize::Lg)
                            .build(dark),
                    )
                    .child(
                        k.muted_text(t("common.loading"), type_xs())
                            .key("run-history-loading-text"),
                    ),
            );
        }
        body
    }
}

fn centered_note(k: &Kit, key: &str, message: &str, color: Color) -> El {
    layout::full_column(key)
        .grow(1.0)
        .center()
        .px(NOTE_PX)
        .child(
            styled_text(message, k.ty.text_xsmall, color)
                .key(format!("{key}-text"))
                .wrap(),
        )
}
