
use crate::constants::*;
use crate::state_def::AppState;
use crate::types::Section;
use crate::ui::palette;
use crate::ui::prelude::*;
use crate::views::{connection_page, modal_layer, query_selected, running_execution_close_host};
use rune::tok::type_;
use rune::{Align, Cx};

pub fn main_page(state: &AppState, cx: &mut Cx<AppState>) -> El {
    state.shell.system_dark.set(cx.system_dark());
    let dark = state.dark_theme();
    let theme = crate::ui::theme::app_theme(dark);
    cx.caption_color(crate::ui::theme::colors(dark).titlebar_fg_muted);

    if main_load_failed(state) {
        let mut layer = modal_layer(state, theme, dark);
        crate::native_result_message::mount(state, dark, &mut layer);
        crate::native_app_archive::mount(state, dark, &mut layer);
        crate::query_editor_tabs::unsaved::mount(state, dark, &mut layer);
        return layout::full_column("datazen-root")
            .h_full()
            .fill(theme.bg)
            .on_paste(|state: &mut AppState, text, _| {
                if state.active == Section::Workspace
                    && !query_selected(state)
                    && state.table.active.grid.has_page()
                    && state.table.active.grid.is_editable()
                {
                    state.table.active.grid.paste_tsv(text);
                } else if query_selected(state)
                    && !state.query_tool_mounted()
                    && state.query.active_editor.sql.focused()
                {
                    state.query.active_editor.sql.insert(text);
                }
            })
            .child(main_titlebar(
                state,
                dark,
                cx,
                t("menu.appName").to_owned(),
                &mut layer,
            ))
            .child(layout::pane("menu-dismiss-scope").child(main_load_error_body(state, dark)))
            .children(layer);
    }

    let page = connection_page(state, cx);
    let mut notices = Vec::new();
    crate::native_result_message::mount(state, dark, &mut notices);
    crate::native_app_archive::mount(state, dark, &mut notices);
    crate::views::hub::rename_dialog(state, dark, &mut notices);
    crate::query_editor_tabs::unsaved::mount(state, dark, &mut notices);
    page.children(notices)
        .children(running_execution_close_host(state, dark))
}

fn main_load_failed(state: &AppState) -> bool {
    state.connection.connections_load_error.is_some()
        && state
            .connection.desktop_connections
            .as_ref()
            .map_or(true, |list| list.is_empty())
}

fn main_titlebar(
    state: &AppState,
    dark: bool,
    cx: &mut Cx<AppState>,
    label: String,
    layer: &mut Vec<El>,
) -> El {
    let c = crate::ui::theme::colors(dark);
    let controls = crate::views::shell_menu::titlebar_menu(state, dark, layer);
    crate::views::shell_menu::titlebar_frame(
        cx.chrome_insets(),
        TITLEBAR_HEIGHT,
        c.titlebar,
        controls,
        crate::views::shell_menu::titlebar_label(label, c.titlebar_fg),
        crate::views::theme_toggle_slot(state, dark, layer),
        false,
    )
}

fn main_load_error_body(state: &AppState, dark: bool) -> El {
    let sentence = state.connection.connections_load_error.clone().unwrap_or_default();
    let retry = |state: &mut AppState, _: &mut rune::Tx| state.sync_desktop_connections();
    col()
        .key("main-load-error")
        .w_full()
        .flex_height()
        .center()
        .gap(16.0)
        .px(24.0)
        .child(
            text(sentence)
                .key("main-load-error-message")
                .role("alert")
                .selectable(true)
                .w_full()
                .wrap()
                .align(Align::Center)
                .font(type_::BODY)
                .color(palette::danger_text(dark)),
        )
        .child(
            crate::ui::dialog::on_activate(
                button::extra_large(t("common.retry"), ButtonVariant::Contrast)
                    .build_keyed(kit(dark), "main-load-retry"),
                "main-load-retry".to_owned(),
                retry,
            ),
        )
}
