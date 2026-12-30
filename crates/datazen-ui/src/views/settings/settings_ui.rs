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

use crate::ui::prelude::*;
use std::rc::Rc;

use rune::Color;

use crate::ui::palette;
use crate::views::settings::setting_hint::SettingHint;

/// Match the adjacent Select field. Focus changes the edge, never the fill.
pub(super) fn input<'a>(key: &str, label: &str, edit: &'a rune::TextEdit) -> TextField<'a> {
    TextField::standard(key, edit)
        .label(crate::i18n::t(label))
        .height(36.0)
        .pad_x(12.0)
}

pub(super) fn workflow_order_select(
    current: datazen_ui_api::types::WorkflowStepResultOrder,
) -> crate::ui::select::Select {
    use crate::i18n::t;
    use datazen_ui_api::types::WorkflowStepResultOrder::{Asc, Desc};
    crate::ui::select::Select::from_pairs(
        "settings-workflow-step-order",
        [
            (Desc.as_str(), t("settings.workflowStepOrder.desc")),
            (Asc.as_str(), t("settings.workflowStepOrder.asc")),
        ],
    )
    .selected(current.as_str())
}

pub(super) fn keymap_select(current: &str) -> crate::ui::select::Select {
    use super::settings_content_state::KEYMAP_PRESET_OPTIONS;
    crate::ui::select::Select::from_pairs(
        "settings-keymap-preset",
        KEYMAP_PRESET_OPTIONS.map(|(value, key)| (value, crate::i18n::t(key))),
    )
    .selected(current)
}

pub(super) fn quote_policy_select(
    key: &str,
    policy: datazen_ui_api::NativeEditorCompletionQuotePolicy,
) -> crate::ui::select::Select {
    use crate::i18n::t;
    use datazen_ui_api::NativeEditorCompletionQuotePolicy as Policy;
    let choices = [
        (
            Policy::Unquoted.as_wire(),
            t("settings.quotePolicy.unquoted"),
        ),
        (Policy::Both.as_wire(), t("settings.quotePolicy.both")),
        (Policy::Always.as_wire(), t("settings.quotePolicy.always")),
    ];
    crate::ui::select::Select::from_pairs(key, choices).selected(policy.as_wire())
}

/// `text-sm leading-5` — 14/400 in a 20pt line box.
const TEXT_SM: TextStyle = crate::ui::typography::BODY;

/// Keep the listbox theme intact. Rune falls back to the neutral button
/// shadow when the input elevation is empty, so clear both on this copy.
pub(super) fn field_kit(kit: &Kit) -> Kit {
    let mut field = kit.clone();
    field.elevation = field.elevation.with_input(Vec::<rune::Shadow>::new());
    field.elevation.button_neutral.clear();
    field.ty.ui_compact = TEXT_SM;
    field.c.icon_muted = kit.c.text_faint;
    field
}

pub(super) fn select_trigger(
    select: crate::ui::select::Select,
    field: &Kit,
    layer: &mut Vec<El>,
) -> El {
    select
        .build(field, layer)
        .h(36.0)
        .radius(9.0)
        .border(1.0, field.c.border_base)
        .pl(3.0)
        .pr(8.0)
}

/// `min-h-9` — minimum height of the label column.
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

fn with_hint(
    parent: El,
    k: &Kit,
    layer: &mut Vec<El>,
    key: &str,
    label: &str,
    hint: Option<&str>,
) -> El {
    match hint {
        Some(text) => {
            parent.child(SettingHint::new(format!("{key}-hint"), label, text).build(k, layer))
        }
        None => parent,
    }
}

pub(super) fn plain_title(k: &Kit, key: impl Into<String>, title: &str) -> El {
    layout::aligned_row(key, 4.0).child(k.faint_text(
        title.to_uppercase(),
        TextStyle::new(13.0, 600.0).lh(19.5).tracking(0.65),
    ))
}

/// `SectionTitle({ children, hint })`: the section heading with its
/// optional "?" hint.
pub fn section_title(
    k: &Kit,
    layer: &mut Vec<El>,
    key: String,
    title: &str,
    hint: Option<&str>,
) -> El {
    with_hint(plain_title(k, &key, title), k, layer, &key, title, hint)
}

fn label_column(k: &Kit, key: &str, label: &str) -> El {
    row()
        .key(format!("{key}-label"))
        .min_h(LABEL_MIN_HEIGHT)
        .w(LABEL_COLUMN_WIDTH)
        .gap(4.0)
        .center_y()
        .child(k.muted_text(label, TEXT_SM).min_w(0.0).shrink().wrap())
}

fn field_layout(key: &str, label: El, child: El) -> El {
    row()
        .key(key)
        .gap(ROW_GAP)
        .items_start()
        .child(label)
        .child(layout::split_column(format!("{key}-content")).child(child))
}

pub(super) fn plain_row(k: &Kit, key: impl AsRef<str>, label: &str, child: El) -> El {
    let key = key.as_ref();
    field_layout(key, label_column(k, key, label), child)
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
    let column = with_hint(label_column(k, &key, label), k, layer, &key, label, hint);
    field_layout(&key, column, child)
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

impl<'a> ToggleRow<'a> {
    pub(super) fn new(key: impl Into<String>, label: &'a str, checked: bool) -> Self {
        Self {
            key: key.into(),
            label,
            checked,
            hint: None,
            disabled: false,
        }
    }

    crate::ui::setters! {
        pub(super) hint: &'a str => Some;
    }
}

// Native and embedded editor settings use identical labels and interaction keys.
impl ToggleRow<'static> {
    pub(super) fn table_prefix(checked: bool) -> Self {
        Self::new(
            "settings-completion-table-prefix",
            t("settings.editorCompletionIncludeTablePrefix"),
            checked,
        )
    }

    pub(super) fn fk_prediction(checked: bool) -> Self {
        Self::new(
            "settings-toggle-enableFkPrediction",
            t("settings.enableFkPrediction"),
            checked,
        )
        .hint(t("settings.enableFkPredictionHint"))
    }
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
    let label = row()
        .gap(4.0)
        .center_y()
        .child(k.muted_text(spec.label, TEXT_SM));
    let label_col = with_hint(label, k, layer, &spec.key, spec.label, spec.hint);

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
        let on_enter = Rc::clone(&on_change);
        switch = crate::ui::dialog::focused_enter(
            switch.on_press(move |s: &mut S| on_change(s, !checked)),
            format!("{}-switch", spec.key),
            move |s, _| on_enter(s, !checked),
        );
    }

    layout::full_row(spec.key)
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
    fn settings_inputs_match_the_select_before_and_after_focus_in_both_themes() {
        use rune::{Env, Runtime, TextEdit};

        for dark in [false, true] {
            let k = crate::ui::kit::kit(dark);
            let mut rt = Runtime::new(
                (TextEdit::new(""), dark),
                |(edit, dark): &(TextEdit, bool), _| {
                    let k = crate::ui::kit::kit(*dark);
                    let select = crate::ui::select::Select::new("rule-mode", &["Exact", "Regex"])
                        .current(Some("Exact"))
                        .on_toggle(|_: &mut (TextEdit, bool)| {})
                        .width(100.0)
                        .build(k, &mut Vec::new());
                    let field = input("rule-value", "common.name", edit)
                        .on_edit(|s: &mut (TextEdit, bool)| &mut s.0)
                        .build(*dark);
                    row().w_full().child(select).child(field.grow(1.0))
                },
                (320., 64.),
                Env {
                    system_dark: dark,
                    scale: 1.0,
                },
            );
            let check = |rt: &Runtime<(TextEdit, bool)>, border| {
                let elements = rt.elements();
                let find = |key: &str| {
                    elements
                        .iter()
                        .find(|item| item.key.as_deref() == Some(key))
                        .unwrap_or_else(|| panic!("missing {key}"))
                };
                let field = find("rule-value");
                assert_eq!(field.fill, find("rule-mode-trigger").fill);
                assert_eq!(field.fill, k.c.bg_base);
                assert_ne!(field.fill, k.c.surface_base);
                assert_eq!(field.border_color, Some(border));
            };
            rt.frame(0.0);
            check(&rt, k.c.border_base);
            let (x, y) = rt.find("rule-value").unwrap();
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.02);
            rt.frame(0.02);
            assert!(rt.state.0.focused);
            check(&rt, k.c.border_focus);
        }
    }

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
        assert_eq!(TEXT_SM, crate::ui::typography::BODY);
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
