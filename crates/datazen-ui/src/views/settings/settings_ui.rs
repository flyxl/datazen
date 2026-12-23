//! Port of `packages/frontend/src/windows/settings/settingsUi.tsx`
//! (T399).
//!
//! The settings subtree's shared primitives: [`section_title`],
//! [`setting_row`] and [`toggle_row`] — the three exports the React
//! file hands every settings section.
//!
//! ## What maps where
//!
//! - `SectionTitle` (the `text-[13px] font-semibold uppercase
//!   tracking-wider text-fg-muted` heading plus its optional
//!   [`crate::views::settings::setting_hint::SettingHint`]) is
//!   [`section_title`]; the hint's label is the title, exactly as the
//!   React call sites pass it.
//! - `SettingRow` (the 16pt gutter, the 160pt `w-40` label column with
//!   its 36pt `min-h-9`, the `flex-1` content) is [`setting_row`].
//! - `ToggleRow` (label left, the hand-rolled pill switch right) is
//!   [`toggle_row`]: a 36×20pt track, a 14pt knob at x=3/x=18, the
//!   accent track when checked and the opaque `bg-edge` track when
//!   not, half-opacity when disabled — the React literal's geometry,
//!   the [`crate::ui::palette::edge_solid`] mapping the wizard dots
//!   established for `bg-edge`.
//!
//! The landed sections' local `section_title` stand-ins (T172's
//! shell, T222's appearance, T244's cleanup, …) predate this module
//! and keep their audits; new sections build on this one, and the
//! stand-ins retire as their sections are touched.
//!
//! The switch knob's CSS shadow is not yet implemented.

use std::rc::Rc;

use rune::{col, row, text, Color, El, TextStyle};
use rune_kit::Kit;

use crate::ui::palette;
use crate::views::settings::setting_hint::SettingHint;

/// `text-sm` (14/400) — the rows' label ink size.
const TEXT_SM: TextStyle = TextStyle::new(14.0, 400.0).lh(20.0);
/// `text-sm leading-5` — the SettingRow label's 20pt line box.
const LABEL_MIN_HEIGHT: f32 = 36.0;
/// `w-40` — the label column.
const LABEL_COLUMN_WIDTH: f32 = 160.0;
/// `gap-4` — the row gutter.
const ROW_GAP: f32 = 16.0;
/// The switch track (`h-5 w-9`).
const SWITCH_TRACK: (f32, f32) = (36.0, 20.0);
/// The switch knob (`h-3.5 w-3.5`).
const SWITCH_KNOB: f32 = 14.0;
/// The knob's two x positions (`translate-x-[3px]` / `[18px]`).
const SWITCH_KNOB_X: (f32, f32) = (3.0, 18.0);

/// `SectionTitle({ children, hint })`: the section heading with its
/// optional "?" hint.
pub fn section_title(
    k: &Kit,
    layer: &mut Vec<El>,
    key: String,
    title: &str,
    hint: Option<&str>,
) -> El {
    let mut heading = row().key(key.clone()).w_full().gap(4.0).center_y().child(
        text(title.to_uppercase())
            .font(TextStyle::new(13.0, 600.0).lh(19.5).tracking(0.65))
            .color(k.c.text_faint),
    );
    if let Some(hint) = hint {
        heading = heading.child(
            SettingHint::new(format!("{key}-hint"), title.to_owned(), hint.to_owned())
                .build(k, layer),
        );
    }
    heading
}

/// `SettingRow({ label, hint, children })`: the two-column row — the
/// 160pt label column (with its optional hint) and the `flex-1`
/// content.
pub fn setting_row(
    k: &Kit,
    layer: &mut Vec<El>,
    key: String,
    label: &str,
    hint: Option<&str>,
    child: El,
) -> El {
    let mut label_col = row()
        .key(format!("{key}-label"))
        .min_h(LABEL_MIN_HEIGHT)
        .w(LABEL_COLUMN_WIDTH)
        .gap(4.0)
        .center_y()
        .child(
            text(label.to_owned())
                .font(TEXT_SM)
                .color(k.c.text_muted)
                .min_w(0.0)
                .shrink()
                .wrap(),
        );
    if let Some(hint) = hint {
        label_col = label_col.child(
            SettingHint::new(format!("{key}-hint"), label.to_owned(), hint.to_owned())
                .build(k, layer),
        );
    }
    row()
        .key(key.clone())
        .gap(ROW_GAP)
        .items_start()
        .child(label_col)
        .child(
            col()
                .key(format!("{key}-content"))
                .min_w(0.0)
                .grow(1.0)
                .child(child),
        )
}

/// `ToggleRow`'s switch payload.
pub struct ToggleRow<'a> {
    /// The row key (the React `testId`: a stable hook for tests; the
    /// accessible name is translated, so it cannot be one).
    pub key: String,
    pub label: &'a str,
    pub hint: Option<&'a str>,
    pub checked: bool,
    /// A row can be unavailable while still displaying its current
    /// value.
    pub disabled: bool,
}

/// `ToggleRow({ label, hint, checked, onChange, testId, disabled })`:
/// the label left, the pill switch right. `on_change` fires only
/// when enabled (the React click guard), with the **next** value.
pub fn toggle_row<S: 'static>(
    k: &Kit,
    layer: &mut Vec<El>,
    spec: ToggleRow<'_>,
    on_change: Rc<dyn Fn(&mut S, bool)>,
) -> El {
    let mut label_col = row().gap(4.0).center_y().child(
        text(spec.label.to_owned())
            .font(TEXT_SM)
            .color(k.c.text_muted),
    ); // text-fg-secondary
    if let Some(hint) = spec.hint {
        label_col = label_col.child(
            SettingHint::new(
                format!("{}-hint", spec.key),
                spec.label.to_owned(),
                hint.to_owned(),
            )
            .build(k, layer),
        );
    }

    // The pill: accent when checked, the opaque edge fill when not,
    // half-opacity when disabled (`cursor-not-allowed opacity-50`).
    let alpha = if spec.disabled { 0.5 } else { 1.0 };
    let track = if spec.checked {
        k.c.bg_accent
    } else {
        palette::edge_solid(k.dark)
    };
    let track = track.alpha(alpha);
    let knob_x = if spec.checked {
        SWITCH_KNOB_X.1
    } else {
        SWITCH_KNOB_X.0
    };

    let mut switch = row()
        .key(format!("{}-switch", spec.key))
        .size(SWITCH_TRACK.0, SWITCH_TRACK.1)
        // Match the React button's switch semantics, not a nameless generic
        // clickable row. Keep disabled values discoverable without a tab stop.
        .role("switch")
        .label(spec.label.to_owned())
        .checked(spec.checked)
        .focusable(!spec.disabled)
        .disabled(spec.disabled)
        .focus_ring(2.0, 1.0, k.c.border_focus)
        .radius(SWITCH_TRACK.1 / 2.0)
        .fill(track)
        .pl(knob_x)
        .center_y()
        .child(
            col()
                .key(format!("{}-knob", spec.key))
                .size(SWITCH_KNOB, SWITCH_KNOB)
                .radius(SWITCH_KNOB / 2.0)
                .fill(Color::WHITE.alpha(alpha))
                .a11y_hidden()
                .center(),
        );
    if !spec.disabled {
        let checked = spec.checked;
        switch = switch.on_press(move |s: &mut S| on_change(s, !checked));
    }

    row()
        .key(spec.key)
        .w_full()
        .gap(ROW_GAP)
        .justify_between()
        .center_y()
        .child(label_col)
        .child(switch)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_geometry_is_the_react_literal() {
        // gap-4, w-40, min-h-9, the 36×20 track, the 14pt knob, the
        // 3/18 knob travel.
        assert_eq!(ROW_GAP, 16.0);
        assert_eq!(LABEL_COLUMN_WIDTH, 160.0);
        assert_eq!(LABEL_MIN_HEIGHT, 36.0);
        assert_eq!(SWITCH_TRACK, (36.0, 20.0));
        assert_eq!(SWITCH_KNOB, 14.0);
        assert_eq!(SWITCH_KNOB_X, (3.0, 18.0));
        assert_eq!(TEXT_SM, TextStyle::new(14.0, 400.0));
    }

    #[test]
    fn light_switch_has_a_name_and_keyboard_activation_only_when_enabled() {
        use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime};

        #[derive(Default)]
        struct State {
            checked: bool,
            writes: usize,
        }
        fn view(s: &State, _: &mut Cx<State>) -> El {
            let mut layer = Vec::new();
            let k = crate::ui::kit::kit(false);
            let mut root = col();
            for (key, label, disabled) in [
                ("safe-mode", "Safe mode", false),
                ("locked-setting", "Read only", true),
            ] {
                root = root.child(toggle_row(
                    k,
                    &mut layer,
                    ToggleRow {
                        key: key.into(),
                        label,
                        hint: None,
                        checked: s.checked,
                        disabled,
                    },
                    Rc::new(|s: &mut State, value| {
                        s.checked = value;
                        s.writes += 1;
                    }),
                ));
            }
            root.children(layer)
        }
        let mut rt = Runtime::new(State::default(), view, (480.0, 240.0), Env::new(false, 1.0));
        rt.frame(0.0);
        for (key, label, enabled) in [
            ("safe-mode-switch", "Safe mode", true),
            ("locked-setting-switch", "Read only", false),
        ] {
            let el = rt
                .elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(key))
                .unwrap();
            assert_eq!(el.role, "switch");
            assert_eq!(el.label.as_deref(), Some(label));
            assert_eq!(el.focusable, enabled);
        }
        rt.update(|_, tx| tx.focus("safe-mode-switch", true));
        rt.frame(0.0);
        rt.key(KeyEvent {
            key: Key::Text(" ".into()),
            mods: Mods::default(),
        });
        rt.frame(0.0);
        assert!(rt.state.checked);
        assert_eq!(rt.state.writes, 1);

        let (x, y) = rt.find("locked-setting-switch").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        assert_eq!(
            rt.state.writes, 1,
            "disabled switch never invokes the callback"
        );
    }

    #[test]
    fn the_knob_x_follows_the_checked_state() {
        assert_eq!(SWITCH_KNOB_X.0, 3.0, "unchecked rests at 3");
        assert_eq!(SWITCH_KNOB_X.1, 18.0, "checked travels to 18");
        // 36 - 14 - 18 = 4pt of travel room on the far side: the knob
        // stays inside the track at both ends.
        assert!(SWITCH_KNOB_X.1 + SWITCH_KNOB <= SWITCH_TRACK.0);
        assert!(SWITCH_KNOB_X.0 + SWITCH_KNOB <= SWITCH_TRACK.0);
    }
}
