use datazen_ui_api::native_transfer::MigrationOperation;
use rune::{col, row, text, El, Key, Mods, TextStyle, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize};

use crate::{
    i18n::t,
    native_transfer_state::NativeTool,
    state_def::AppState,
    ui::{
        dialog::{focused_enter, Dialog},
        kit::kit,
        toggle::Checkbox,
    },
    views::{
        data_transfer::transfer_limitation_keys::TRANSFER_LIMITATION_KEYS,
        schema_diff::schema_diff_limitation_keys::SCHEMA_DIFF_LIMITATION_KEYS,
    },
};

fn operation(tool: NativeTool) -> Option<MigrationOperation> {
    match tool {
        NativeTool::Transfer => Some(MigrationOperation::DataTransfer),
        NativeTool::SchemaDiff => Some(MigrationOperation::SchemaDiff),
        NativeTool::SyncPreview => None,
    }
}

pub(crate) fn open(state: &mut AppState) {
    state.native_transfer.limitations = operation(state.native_transfer.tool)
        .filter(|&tool| !state.desktop.migration_limitations_dismissed(tool))
        .map(|_| false);
}

pub(super) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some(remember) = state.native_transfer.limitations else {
        return;
    };
    let tool = state.native_transfer.tool;
    let Some(operation) = operation(tool) else {
        return;
    };
    let (prefix, title, dismiss, items): (_, _, _, &[&str]) = match tool {
        NativeTool::Transfer => (
            "data-transfer",
            "transfer.limitations.title",
            "transfer.limitations.dontShowAgain",
            &TRANSFER_LIMITATION_KEYS,
        ),
        NativeTool::SchemaDiff => (
            "schema-diff",
            "schemaDiff.limitations.title",
            "schemaDiff.limitations.dontShowAgain",
            &SCHEMA_DIFF_LIMITATION_KEYS,
        ),
        NativeTool::SyncPreview => return,
    };
    let panel = format!("{prefix}-limitations-dialog");
    let close_key = format!("{prefix}-limitations-close");
    let dismiss_key = format!("{prefix}-limitations-dismiss");
    let mut appearance = kit(dark).clone();
    appearance.c.bg_base = appearance.c.surface_weak;
    appearance.c.bg_icon_button_contrast = appearance.c.bg_accent;
    appearance.c.submit_highlight = appearance.c.bg_accent.alpha(0.0);
    let k = &appearance;
    let style = TextStyle::new(14.0, 400.0).lh(20.0);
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
        let focus = if state.native_sync_child_lifetime.is_some() {
            format!("{prefix}-source-connection-field-trigger")
        } else {
            match tool {
                NativeTool::Transfer => "native-tool-transfer",
                NativeTool::SchemaDiff => "native-tool-schema-diff",
                NativeTool::SyncPreview => return,
            }
            .to_owned()
        };
        tx.return_focus(focus, tx.by_keys() || tx.focus_visible());
    };

    let bullets = col().w_full().gap(4.0).children(items.iter().map(|&key| {
        row()
            .w_full()
            .gap(8.0)
            .child(text("•").font(style).color(k.c.text_muted).w(8.0))
            .child(
                text(t(key))
                    .font(style)
                    .color(k.c.text_muted)
                    .min_w(0.0)
                    .grow(1.0)
                    .wrap(),
            )
    }));
    let mut checkbox_kit = k.clone();
    checkbox_kit.ty.text_xsmall = style;
    checkbox_kit.c.text_muted = k.c.text_base;
    let checkbox = Checkbox::new(dismiss_key, remember)
        .label(t(dismiss))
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
    let button = Button::new(button_label)
        .variant(ButtonVariant::Submit)
        .control_size(ControlSize::Large)
        .label_with(move |_, ink| {
            text(button_label)
                .font(TextStyle::new(13.0, 600.0).lh(20.0))
                .color(ink)
        })
        .build(k)
        .key(close_key.clone())
        .h(36.0)
        .px(18.0)
        .radius(9.0);
    Dialog::new(panel, t(title))
        .open(true)
        .fit()
        .body_max_height(420.0)
        .header_pad((21.0, 17.0))
        .body_pad((21.0, 17.0))
        .footer_pad((21.0, 12.0))
        .footer_height(61.0)
        .child(
            col()
                .key(format!("{prefix}-limitations"))
                .w_full()
                .gap(12.0)
                .child(bullets)
                .child(checkbox),
        )
        .footer(focused_enter(button.on_press_tx(close), close_key, close))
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
