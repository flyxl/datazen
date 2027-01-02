
use crate::ui::prelude::*;
use std::rc::Rc;

use crate::icons::ICON_SQUARE;
use crate::ui::spinner::{Spinner, SpinnerSize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum QueryPhase {
    #[default]
    Idle,
    Running,
    CancelRequested,
    Succeeded,
    Failed,
    Cancelled,
    OutcomeUnknown,
}

impl QueryPhase {
    fn is_active(self) -> bool {
        matches!(self, Self::Running | Self::CancelRequested)
    }

    fn label_key(self) -> &'static str {
        match self {
            Self::CancelRequested => "query.cancelling",
            Self::Running => "query.running",
            Self::Cancelled => "query.cancelled",
            Self::Failed | Self::OutcomeUnknown => "common.failed",
            Self::Succeeded | Self::Idle => "common.success",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CancelCapability {
    Supported,
    Unsupported,
    #[default]
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CancelActionState {
    Available,
    Requested,
    #[default]
    Unavailable,
    Failed,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QueryExecutionStatusVm {
    pub phase: QueryPhase,
    pub cancel_capability: CancelCapability,
    pub cancel_state: CancelActionState,
    pub elapsed_ms: Option<u64>,
    pub row_count: Option<u64>,
    pub affected_rows: Option<u64>,
}

pub struct QueryExecutionStatus<S: 'static> {
    vm: QueryExecutionStatusVm,
    show_cancel: bool,
    stop_key: &'static str,
    on_cancel: Option<Rc<dyn Fn(&mut S) + 'static>>,
}

impl<S: 'static> Default for QueryExecutionStatus<S> {
    fn default() -> Self {
        Self::new()
    }
}

impl<S: 'static> QueryExecutionStatus<S> {
    pub fn new() -> Self {
        Self {
            vm: QueryExecutionStatusVm::default(),
            show_cancel: true,
            stop_key: "editor-stop-button",
            on_cancel: None,
        }
    }

    crate::ui::setters! {
        pub vm: QueryExecutionStatusVm;
        pub show_cancel: bool;
        pub stop_key: &'static str;
    }

    crate::ui::callbacks! {
        on_cancel(&mut S);
    }

    pub fn build(self, dark: bool) -> Option<El> {
        if self.vm.phase == QueryPhase::Idle {
            return None;
        }
        let k = kit(dark);
        let c = k.c;
        let vm = &self.vm;
        let active = vm.phase.is_active();
        let can_cancel = active && vm.cancel_state == CancelActionState::Available;

        let mut strip = row()
            .key("query-execution-status")
            .role("status")
            .gap(8.0)
            .items_center()
            .shrink();

        strip.push_if(active, || {
            Spinner::new("query-execution-status-spinner")
                .size(SpinnerSize::Sm)
                .build(dark)
        });

        strip = strip.child(
            text(t(vm.phase.label_key()))
                .key("query-execution-status-phase")
                .font(k.ty.small)
                .color(c.text_muted),
        );

        strip.push_some(vm.elapsed_ms, |elapsed| {
            styled_text(format!("{elapsed} ms"), k.ty.small, c.text_muted)
                .key("query-execution-status-elapsed")
        });

        strip.push_some(vm.row_count, |rows| {
            styled_text(
                format!("{rows} {}", t("common.rows")),
                k.ty.small,
                c.text_muted,
            )
            .key("query-execution-status-rows")
        });

        strip.push_some(vm.affected_rows, |affected| {
            styled_text(
                format!("{affected} {}", t("query.affectedRows")),
                k.ty.small,
                c.text_muted,
            )
            .key("query-execution-status-affected")
        });

        strip.push_if(active && self.show_cancel, || {
            self.stop_button(&k, can_cancel)
        });

        if active && vm.cancel_capability != CancelCapability::Supported {
            let note = match vm.cancel_capability {
                CancelCapability::Unknown => t("query.cancelUnknown"),
                _ => t("query.cancelUnavailable"),
            };
            strip = strip.child(
                styled_text(note, k.ty.small, c.text_muted)
                    .key("query-execution-status-cancel-note")
                    .shrink(),
            );
        }

        Some(strip)
    }

    fn stop_button(&self, k: &rune_kit::Kit, can_cancel: bool) -> El {
        let c = k.c;
        let vm = &self.vm;
        let tooltip: Option<&'static str> = match vm.cancel_capability {
            CancelCapability::Unsupported => Some(t("query.cancelUnavailable")),
            CancelCapability::Unknown => Some(t("query.cancelUnknown")),
            CancelCapability::Supported => None,
        };
        let label = if vm.phase == QueryPhase::CancelRequested {
            t("query.cancelling")
        } else {
            t("query.stop")
        };

        let mut button = row()
            .key(self.stop_key)
            .role("button")
            .gap(4.0)
            .px(6.0)
            .py(4.0)
            .radius(crate::ui::BUTTON_RADIUS)
            .items_center()
            .opacity(if can_cancel { 1.0 } else { 0.5 })
            .hover(k.alpha(c.danger.bg, 0.1));
        if let Some(tooltip) = tooltip {
            button = button.label(tooltip).help(tooltip);
        }
        if can_cancel {
            button = button.focusable(true).focus_ring(2.0, 2.0, c.border_focus);
            button = button.on_optional_press(&self.on_cancel);
        }

        button
            .child(
                icon(&ICON_SQUARE, 12.0)
                    .key("editor-stop-button-icon")
                    .color(c.danger.fg),
            )
            .child(styled_text(label, k.ty.small, c.danger.fg).key("label"))
    }
}
