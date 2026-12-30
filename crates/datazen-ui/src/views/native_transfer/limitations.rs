use crate::ui::button::{self, KeyedButton};
use crate::ui::typography::styled_text;
use crate::ui::typography::KitText;
use rune::{col, row, El, Key, Mods, TextStyle, Tx};
use rune_kit::ButtonVariant;

use crate::{
    i18n::t,
    native_transfer_state::NativeTool,
    state_def::AppState,
    ui::{
        dialog::{on_activate, Dialog},
        toggle::Checkbox,
    },
    views::{
        data_transfer::transfer_limitation_keys::TRANSFER_LIMITATION_KEYS,
        schema_diff::schema_diff_limitation_keys::SCHEMA_DIFF_LIMITATION_KEYS,
    },
};

fn items(tool: NativeTool) -> Option<&'static [&'static str]> {
    match tool {
        NativeTool::Transfer => Some(&TRANSFER_LIMITATION_KEYS),
        NativeTool::SchemaDiff => Some(&SCHEMA_DIFF_LIMITATION_KEYS),
        NativeTool::SyncPreview => None,
    }
}

pub(crate) fn open(state: &mut AppState) {
    let tool = state.native_transfer.tool;
    state.native_transfer.limitations = items(tool)
        .map(|_| tool.wizard().operation)
        .filter(|&tool| !state.desktop.migration_limitations_dismissed(tool))
        .map(|_| false);
}

pub(super) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some(remember) = state.native_transfer.limitations else {
        return;
    };
    let tool = state.native_transfer.tool;
    let Some(items) = items(tool) else {
        return;
    };
    let spec = tool.wizard();
    let prefix = spec.prefix;
    let operation = spec.operation;
    let title = format!("{}.limitations.title", spec.domain);
    let dismiss = format!("{}.limitations.dontShowAgain", spec.domain);
    let panel = format!("{prefix}-limitations-dialog");
    let close_key = format!("{prefix}-limitations-close");
    let dismiss_key = format!("{prefix}-limitations-dismiss");
    let appearance = crate::ui::kit::dialog_kit(dark);
    let k = &appearance;
    let style = crate::ui::typography::BODY;
    let toggle = move |state: &mut AppState| {
        if state.native_transfer.tool == tool {
            if let Some(remember) = state.native_transfer.limitations.as_mut() {
                *remember = !*remember;
            }
        }
    };
    let close = move |state: &mut AppState, tx: &mut Tx| {
        if state.native_transfer.tool != tool {
            return;
        }
        let Some(remember) = state.native_transfer.limitations.take() else {
            return;
        };
        if remember {
            state.desktop.dismiss_migration_limitations(operation);
        }
        let focus = if state.in_migration_child_window() {
            format!("{prefix}-source-connection-field-trigger")
        } else {
            spec.launcher.to_owned()
        };
        tx.return_focus(focus, tx.by_keys() || tx.focus_visible());
    };

    let bullets = col().w_full().gap(4.0).children(items.iter().map(|&key| {
        row()
            .w_full()
            .gap(8.0)
            .child(k.muted_text("•", style).w(8.0))
            .child(k.muted_text(t(key), style).min_w(0.0).grow(1.0).wrap())
    }));
    let mut checkbox_kit = k.clone();
    checkbox_kit.ty.text_xsmall = style;
    checkbox_kit.c.text_muted = k.c.text_base;
    let checkbox = Checkbox::new(dismiss_key, remember)
        .label(t(&dismiss))
        .on_toggle(toggle)
        .build(&checkbox_kit)
        // On macOS, Rune includes controls with their own keyboard action
        // in Tab order even when system keyboard navigation is off.
        .on_key(move |state: &mut AppState, event, tx| {
            if event.mods != Mods::default() || !matches!(&event.key, Key::Text(key) if key == " ")
            {
                return false;
            }
            if !tx.key_repeat() {
                toggle(state);
            }
            true
        });
    let button_label = t("common.close");
    let button = button::large(button_label, ButtonVariant::Submit)
        .label_with(move |_, ink| {
            styled_text(button_label, TextStyle::new(13.0, 600.0).lh(20.0), ink)
        })
        .build_keyed(k, close_key.clone())
        .h(36.0)
        .px(18.0);
    Dialog::new(panel, t(&title))
        .open(true)
        .fit()
        .body_max_height(420.0)
        .header_pad((21.0, 17.0))
        .body_pad((21.0, 17.0))
        .footer_pad((21.0, 12.0))
        .footer_height(61.0)
        .child(
            crate::ui::layout::stack(format!("{prefix}-limitations"), 12.0)
                .child(bullets)
                .child(checkbox),
        )
        .footer(on_activate(button, close_key, close))
        .on_close_tx_with_focused_enter(close)
        .build(k, layer);
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Cx, Env, KeyEvent, Runtime};

    #[test]
    fn press_space_on_remember_even_when_macos_keyboard_navigation_is_off() {
        fn view(state: &AppState, _: &mut Cx<AppState>) -> El {
            let mut layer = Vec::new();
            mount(state, false, &mut layer);
            let opener = row()
                .key("native-tool-transfer")
                .size(120.0, 24.0)
                .focusable(true);
            rune_kit::root(opener, layer)
        }

        let mut state = AppState::default();
        state.native_transfer.tool = NativeTool::Transfer;
        open(&mut state);
        let mut rt = Runtime::new(state, view, (960.0, 640.0), Env::new(false, 1.0));
        rt.set_full_keyboard_access(false);
        rt.frame(0.0);
        let focused = |rt: &Runtime<AppState>, key| {
            rt.elements()
                .iter()
                .any(|e| e.focused && e.key.as_deref() == Some(key))
        };
        let press = |rt: &mut Runtime<AppState>, key| {
            rt.key(KeyEvent {
                key,
                mods: Mods::default(),
            });
            rt.frame(0.0);
        };
        assert!(focused(&rt, "data-transfer-limitations-dialog-close"));
        press(&mut rt, Key::Tab);
        assert!(focused(&rt, "data-transfer-limitations-dismiss"));
        press(&mut rt, Key::Text(" ".into()));
        assert_eq!(rt.state.native_transfer.limitations, Some(true));
        press(&mut rt, Key::Tab);
        assert!(focused(&rt, "data-transfer-limitations-close"));
        press(&mut rt, Key::Enter);
        assert_eq!(rt.state.native_transfer.limitations, None);
        assert!(focused(&rt, "native-tool-transfer"));
    }
}
