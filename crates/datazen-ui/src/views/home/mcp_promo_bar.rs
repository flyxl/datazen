//! The connection landing page's compact MCP command and clipboard action.

use rune::{col, icon, row, text, tok, El, TextStyle, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize};

use crate::i18n::t;
use crate::icons::{ICON_CHECK, ICON_COPY, ICON_SPARKLES, ICON_TERMINAL};
use crate::state_def::AppState;
use crate::ui::{kit::kit, palette};
use crate::views::connection_workspace_home::{copy_home_row, home_row_copied};

pub use crate::views::connection_workspace_home::HOME_COPY_FEEDBACK_MS as MCP_COPIED_FEEDBACK_MS;

pub const MCP_COPY_ROW_ID: &str = "__mcp__";
pub const MCP_DEFAULT_COMMAND: &str = "datazen --mcp";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct McpPromoVm {
    pub cli_command: String,
}

impl McpPromoVm {
    pub fn with_default_command() -> Self {
        Self {
            cli_command: MCP_DEFAULT_COMMAND.to_owned(),
        }
    }
}

pub fn mcp_copied(state: &AppState) -> bool {
    home_row_copied(state, MCP_COPY_ROW_ID)
}

pub fn build_mcp_promo_bar(vm: &McpPromoVm, state: &AppState, theme: tok::Theme, dark: bool) -> El {
    let accent = crate::ui::theme::accent(dark);
    let command = &vm.cli_command;
    row()
        .key("home-mcp-promo-bar")
        .w_full()
        .gap(12.0)
        .center_y()
        .radius(12.0)
        .fill(theme.card)
        .border(1.0, theme.card_border)
        .px(16.0)
        .py(12.0)
        .child(
            row()
                .size(32.0, 32.0)
                .radius(8.0)
                .center()
                .fill(palette::accent_tint_fill(dark))
                .child(icon(&ICON_SPARKLES, 16.0).color(accent))
                .a11y_hidden(),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text("DataZen MCP Server")
                        .font(TextStyle::new(14.0, 600.0).lh(20.0))
                        .color(theme.text)
                        .truncate(),
                )
                .child(
                    text(t("connWin.home.mcp.shortDesc"))
                        .key("home-mcp-desc-i18n")
                        .font(TextStyle::new(12.0, 400.0).lh(16.0))
                        .color(theme.text_secondary)
                        .truncate(),
                ),
        )
        .child(
            row()
                .key("home-mcp-command")
                .label(command.clone())
                .help(command.clone())
                .shrink()
                .min_w(76.0)
                .h(30.0)
                .max_w(360.0)
                .px(12.0)
                .gap(8.0)
                .center_y()
                .radius(8.0)
                .fill(theme.bg)
                .border(1.0, theme.card_border)
                .child(icon(&ICON_TERMINAL, 14.0).color(theme.text_secondary))
                .child(
                    text(command.clone())
                        .key("home-mcp-command-text")
                        .font(TextStyle::new(12.0, 400.0).lh(16.0).mono())
                        .color(theme.text)
                        .shrink()
                        .truncate(),
                ),
        )
        .child(copy_button(command.clone(), state, dark))
}

fn copy_button(command: String, state: &AppState, dark: bool) -> El {
    let k = kit(dark);
    let copied = mcp_copied(state);
    let (label, glyph) = if copied {
        (t("connWin.home.aiIntegration.copied"), &ICON_CHECK)
    } else {
        (t("connWin.home.aiIntegration.copy"), &ICON_COPY)
    };
    let success = k.c.success.fg;
    Button::new(label)
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .label_with(move |_, ink| {
            let color = if copied { success } else { ink };
            row()
                .gap(4.0)
                .center_y()
                .child(icon(glyph, 14.0).color(color))
                .child(
                    text(label.to_owned())
                        .font(TextStyle::new(12.0, 400.0).lh(16.0))
                        .color(color),
                )
        })
        .on_press_tx(move |state: &mut AppState, tx: &mut Tx| {
            copy_home_row(state, tx, MCP_COPY_ROW_ID, &command);
        })
        .build(k)
        .key("home-mcp-copy-button")
        .h(28.0)
        .px(8.0)
}
