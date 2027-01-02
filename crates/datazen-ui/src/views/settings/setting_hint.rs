
use crate::ui::kit::KitBorder;
use crate::ui::typography::KitText;
use rune::{row, tok, El};
use rune_kit::{Kit, Placement};

use crate::ui::tooltip::Tooltip;

pub const SETTING_HINT_CLOSE_DELAY_MS: u32 = 120;

pub const SETTING_HINT_MARGIN: f32 = 8.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SettingHintState {
    open: bool,
    pending_close: bool,
    trigger_focused: bool,
}

impl SettingHintState {
    pub fn show(&mut self) {
        self.pending_close = false;
        self.open = true;
    }

    pub fn cancel_close(&mut self) {
        self.pending_close = false;
    }

    pub fn schedule_close(&mut self) {
        self.pending_close = false;
        self.pending_close = true;
    }

    pub fn focus(&mut self) {
        self.trigger_focused = true;
        self.show();
    }

    pub fn blur(&mut self) {
        self.trigger_focused = false;
        self.schedule_close();
    }

    pub fn on_close_timeout(&mut self) {
        if !self.pending_close {
            return;
        }
        self.pending_close = false;
        if !self.trigger_focused {
            self.open = false;
        }
    }

    pub fn escape(&mut self) {
        self.open = false;
        self.pending_close = false;
    }

    pub fn is_open(&self) -> bool {
        self.open
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HintRect {
    pub left: f32,
    pub top: f32,
    pub bottom: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HintSize {
    pub width: f32,
    pub height: f32,
}

pub fn place_hint(trigger: HintRect, tooltip: HintSize, viewport: HintSize) -> (f32, f32) {
    let m = SETTING_HINT_MARGIN;
    let above_top = trigger.top - tooltip.height - m;
    let left = trigger
        .left
        .max(m)
        .min((viewport.width - tooltip.width - m).max(m));
    let top_candidate = if above_top >= m {
        above_top
    } else {
        trigger.bottom + m
    };
    let top = top_candidate
        .max(m)
        .min((viewport.height - tooltip.height - m).max(m));
    (left, top)
}

pub struct SettingHint {
    key: String,
    label: String,
    text: String,
    open: bool,
}

impl SettingHint {
    pub fn new(key: impl Into<String>, label: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            text: text.into(),
            open: false,
        }
    }

    crate::ui::setters! {
        pub open: bool;
    }

    pub fn build(self, k: &Kit, layer: &mut Vec<El>) -> El {
        self.build_with_trigger(k, layer, |mark| mark)
    }

    pub(super) fn build_with_trigger(
        self,
        k: &Kit,
        layer: &mut Vec<El>,
        configure: impl FnOnce(El) -> El,
    ) -> El {
        let mark = row()
            .key(format!("{}-mark", self.key))
            .size(16.0, 16.0)
            .center()
            .outlined(k, 8.0)
            .child(k.muted_text("?", tok::type_::LABEL));
        let mark = if self.open {
            mark
        } else {
            mark.help(self.text.clone()).help_above()
        };
        Tooltip::new(format!("{}-tooltip", self.key))
            .trigger(configure(mark))
            .label(self.label)
            .text(self.text)
            .placement(Placement::TopStart)
            .open(self.open)
            .build(k, layer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_close_grace_is_120ms() {
        assert_eq!(SETTING_HINT_CLOSE_DELAY_MS, 120);
    }

    #[test]
    fn show_opens_and_a_move_onto_the_tooltip_cancels_the_close() {
        let mut state = SettingHintState::default();
        assert!(!state.is_open());
        state.show();
        assert!(state.is_open());
        state.schedule_close();
        state.cancel_close();
        state.on_close_timeout();
        assert!(state.is_open(), "the cancelled grace must not close");
    }

    #[test]
    fn the_grace_closes_after_the_timeout_when_focus_left() {
        let mut state = SettingHintState::default();
        state.show();
        state.schedule_close();
        state.on_close_timeout();
        assert!(!state.is_open());
    }

    #[test]
    fn a_retained_focus_keeps_the_tooltip_open_through_the_grace() {
        let mut state = SettingHintState::default();
        state.focus();
        assert!(state.is_open());
        state.schedule_close();
        state.on_close_timeout();
        assert!(state.is_open());
        state.blur();
        state.on_close_timeout();
        assert!(!state.is_open());
    }

    #[test]
    fn focus_opens_and_a_late_show_reopens_after_a_close() {
        let mut state = SettingHintState::default();
        state.focus();
        assert!(state.is_open());
        state.blur();
        state.on_close_timeout();
        assert!(!state.is_open());
        state.show();
        assert!(state.is_open());
    }

    #[test]
    fn escape_dismisses_immediately() {
        let mut state = SettingHintState::default();
        state.show();
        state.escape();
        assert!(!state.is_open());
        state.on_close_timeout();
        assert!(!state.is_open());
    }

    #[test]
    fn a_timeout_without_a_scheduled_close_is_inert() {
        let mut state = SettingHintState::default();
        state.show();
        state.on_close_timeout();
        assert!(state.is_open(), "only a scheduled grace may close");
    }

    #[test]
    fn place_prefers_above_and_flips_below_only_when_above_would_clip() {
        let trigger = HintRect {
            left: 100.0,
            top: 60.0,
            bottom: 76.0,
        };
        let tooltip = HintSize {
            width: 320.0,
            height: 40.0,
        };
        let viewport = HintSize {
            width: 1440.0,
            height: 816.0,
        };
        assert_eq!(place_hint(trigger, tooltip, viewport), (100.0, 12.0));

        let trigger = HintRect {
            left: 100.0,
            top: 40.0,
            bottom: 56.0,
        };
        assert_eq!(place_hint(trigger, tooltip, viewport), (100.0, 64.0));
    }

    #[test]
    fn place_clamps_to_the_eight_point_margins() {
        let tooltip = HintSize {
            width: 320.0,
            height: 40.0,
        };
        let trigger = HintRect {
            left: 0.0,
            top: 100.0,
            bottom: 116.0,
        };
        let viewport = HintSize {
            width: 1440.0,
            height: 816.0,
        };
        let (left, _) = place_hint(trigger, tooltip, viewport);
        assert_eq!(left, 8.0);
        let viewport = HintSize {
            width: 200.0,
            height: 816.0,
        };
        let (left, _) = place_hint(trigger, tooltip, viewport);
        assert_eq!(left, 8.0);
        let tooltip = HintSize {
            width: 320.0,
            height: 900.0,
        };
        let viewport = HintSize {
            width: 1440.0,
            height: 816.0,
        };
        let (_, top) = place_hint(trigger, tooltip, viewport);
        assert_eq!(top, 8.0);
        let trigger = HintRect {
            left: 100.0,
            top: 40.0,
            bottom: 56.0,
        };
        let tooltip = HintSize {
            width: 320.0,
            height: 780.0,
        };
        let viewport = HintSize {
            width: 1440.0,
            height: 816.0,
        };
        let (_, top) = place_hint(trigger, tooltip, viewport);
        assert_eq!(top, 816.0 - 780.0 - 8.0);
        let trigger = HintRect {
            left: 100.0,
            top: 800.0,
            bottom: 816.0,
        };
        let tooltip = HintSize {
            width: 320.0,
            height: 40.0,
        };
        let (_, top) = place_hint(trigger, tooltip, viewport);
        assert_eq!(top, 800.0 - 40.0 - 8.0);
    }
}
