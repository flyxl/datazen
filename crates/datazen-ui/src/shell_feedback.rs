//! Transient shell feedback stays attached to the active main window.

use rune::{col, El, Tx};
use rune_kit::{ToastEffect, ToastEvent, ToastPage};

use crate::i18n::t;
use crate::state_def::AppState;
use crate::ui::kit::kit;
use crate::ui::toast::{Toast, ToastHost};

pub(crate) struct ShellFeedback {
    window_focused: bool,
    hovered: Option<String>,
    hint: Option<String>,
    pending_stop_error: bool,
    notices: ToastHost<Notice>,
    pending_monitor: Vec<(String, String)>,
    pending_failure: Vec<(String, String)>,
    now: f64,
}

enum Notice {
    WindowQueryStop,
    Dashboard { title: String, body: String },
    OperationFailure { title: String, body: String },
}

impl Default for ShellFeedback {
    fn default() -> Self {
        Self {
            window_focused: true,
            hovered: None,
            hint: None,
            pending_stop_error: false,
            notices: ToastHost::new(),
            pending_monitor: Vec::new(),
            pending_failure: Vec::new(),
            now: 0.0,
        }
    }
}

impl ShellFeedback {
    pub(crate) fn rail_hover(&mut self, key: &str, inside: bool) {
        if inside && self.window_focused {
            self.hovered = Some(key.to_owned());
        } else if self.hovered.as_deref() == Some(key) {
            self.hovered = None;
        }
    }

    pub(crate) fn show_hint(&self, key: &str) -> bool {
        self.hint.as_deref() == Some(key)
    }

    pub(crate) fn dashboard_notification(&mut self, title: String, body: String) {
        self.pending_monitor.push((title, body));
    }

    pub(crate) fn operation_failed(&mut self, title: String, body: String) {
        self.pending_failure.push((title, body));
    }

    pub(crate) fn stop_failed(&mut self) {
        self.pending_stop_error = true;
    }
}

pub(crate) fn rail_hint(
    state: &AppState,
    key: &str,
    label: &str,
    trigger: El,
    dark: bool,
    layer: &mut Vec<El>,
) -> El {
    crate::ui::tooltip::Tooltip::new(format!("{key}-hint"))
        .trigger(trigger)
        .label(label)
        .placement(rune_kit::Placement::Right)
        .open(state.shell_feedback.show_hint(key))
        .build(kit(dark), layer)
        .w_full()
}

pub(crate) fn window_focus(state: &mut AppState, focused: bool, _: &mut Tx) {
    let feedback = &mut state.shell_feedback;
    feedback.window_focused = focused;
    if !focused {
        feedback.hovered = None;
        feedback.hint = None;
    }
}

pub(crate) fn window_visibility(state: &mut AppState, visible: bool, tx: &mut Tx) {
    if !visible {
        window_focus(state, false, tx);
    }
    let page = if visible {
        ToastPage::Shown
    } else {
        ToastPage::Hidden
    };
    let effects = state.shell_feedback.notices.step(ToastEvent::Page {
        page,
        now: tx.clock(),
    });
    apply_effects(effects, tx);
}

pub(crate) fn poll(state: &mut AppState, now: f64, tx: &mut Tx, covered: bool) -> bool {
    let show = !state.sidebar_expanded() && !covered;
    let feedback = &mut state.shell_feedback;
    feedback.now = now;
    let focused = tx
        .focused()
        .filter(|key| tx.focus_visible() && key.starts_with("rail-"));
    let hint = if show && feedback.window_focused {
        feedback.hovered.as_deref().or(focused)
    } else {
        None
    };
    let mut dirty = hint != feedback.hint.as_deref();
    if dirty {
        feedback.hint = hint.map(str::to_owned);
    }
    if std::mem::take(&mut feedback.pending_stop_error) {
        apply_effects(
            feedback
                .notices
                .show("window-query-stop", Notice::WindowQueryStop, Some(7.0), now),
            tx,
        );
        dirty = true;
    }
    for (title, body) in std::mem::take(&mut feedback.pending_monitor) {
        let key = format!("dashboard-monitor-{title}-{body}");
        apply_effects(
            feedback
                .notices
                .show(key, Notice::Dashboard { title, body }, Some(12.0), now),
            tx,
        );
        dirty = true;
    }
    for (title, body) in std::mem::take(&mut feedback.pending_failure) {
        let key = format!("operation-failed-{title}-{body}");
        apply_effects(
            feedback.notices.show(
                key,
                Notice::OperationFailure { title, body },
                Some(8.0),
                now,
            ),
            tx,
        );
        dirty = true;
    }
    dirty | apply_effects(feedback.notices.tick(now), tx)
}

fn apply_effects(effects: rune::machine::Effects<ToastEffect>, tx: &mut Tx) -> bool {
    let mut dirty = false;
    for effect in effects {
        match effect {
            ToastEffect::WakeAt(due) => tx.wake_at(due),
            ToastEffect::Closed(_) => dirty = true,
            ToastEffect::Pulse(_) => {}
        }
    }
    dirty
}

pub(crate) fn overlay(base: El, state: &AppState) -> El {
    let feedback = &state.shell_feedback;
    if feedback.notices.is_empty() {
        return base;
    }
    let k = kit(state.dark_theme());
    let region = feedback.notices.render(k, |entry| {
        let id = entry.id;
        match &entry.options {
            Notice::WindowQueryStop => Toast::new(
                format!("shell-stop-error-{id}"),
                t("query.session.closeWindowStopFailed"),
            ),
            Notice::Dashboard { title, body } => {
                Toast::new(format!("dashboard-monitor-notice-{id}"), title.clone())
                    .description(body.clone())
            }
            Notice::OperationFailure { title, body } => {
                Toast::new(format!("operation-failed-notice-{id}"), title.clone())
                    .description(body.clone())
            }
        }
        .on_close(move |state: &mut AppState| {
            let feedback = &mut state.shell_feedback;
            feedback.notices.dismiss(id, feedback.now);
        })
        .build(k)
    });
    base.child(
        col()
            .key("shell-feedback")
            .pin(None, None, Some(16.0), Some(16.0))
            .child(region),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{app_key, app_poll, view};
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    fn key(rt: &mut Runtime<AppState>, key: Key) {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.frame(0.0);
        rt.frame(0.0);
    }

    #[test]
    fn rail_hint_tracks_keyboard_focus_and_leaves_on_window_blur() {
        let mut rt = Runtime::new(
            AppState::default(),
            view,
            (960.0, 640.0),
            Env::new(false, 1.0),
        );
        rt.on_key = Some(app_key);
        rt.poll = Some(app_poll);
        rt.frame(0.0);
        rt.update(|state, tx| {
            if state.sidebar_expanded() {
                state.toggle_sidebar_expanded();
            }
            tx.focus("rail-workflows", true);
        });
        rt.frame(0.0);
        rt.frame(0.0);
        assert!(rt.find("rail-workflows-hint-tooltip").is_some());
        rt.update(|state, tx| window_focus(state, false, tx));
        rt.frame(0.0);
        assert!(rt.find("rail-workflows-hint-tooltip").is_none());
        rt.update(|state, tx| window_focus(state, true, tx));
        rt.frame(0.0);
        key(&mut rt, Key::Enter);
        assert_eq!(rt.state.active, crate::types::Section::Workflows);
    }

    #[test]
    fn refused_stop_uses_the_root_toast_and_times_out_when_visible() {
        let mut rt = Runtime::new(
            AppState::default(),
            view,
            (960.0, 640.0),
            Env::new(false, 1.0),
        );
        rt.poll = Some(app_poll);
        rt.frame(0.0);
        rt.update(|state, _| state.shell_feedback.stop_failed());
        rt.frame(0.0);
        rt.frame(0.0);
        assert!(rt.find("shell-feedback").is_some());
        rt.frame(7.1);
        assert!(rt.find("shell-feedback").is_none());
    }
}
