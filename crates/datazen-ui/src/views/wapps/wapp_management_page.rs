
use crate::icons::{ICON_DOWNLOAD, ICON_PACKAGE_OPEN};
use crate::state_def::AppState;
use crate::ui::dialog::Dialog;
use crate::ui::palette;
use crate::ui::prelude::*;
use crate::views::wapps::wapp_card::wapp_card;
use crate::views::wapps::wapp_summary::{all_wapp_groups, filtered_wapps, wapp_counts, WappFilter};
use datazen_ui_api::types::wapp::WappSummary;
use datazen_ui_api::WappListError;
use rune::tok;
use rune::{Color, ScrollSpec, TextCase};

const CONTENT_MAX_WIDTH: f32 = 1024.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WappRemoveRequest {
    pub wapp_id: String,
    pub message: String,
}

pub fn wapp_management_page(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    let _ = theme;
    let k = kit(dark);
    let filtered = filtered_wapps(state);
    let read_only =
        state.desktop.wapp_listing_is_read_only() || !state.desktop.supports_wapp_management();
    let busy = state.wapp.wapp_action_pending.is_some();
    let can_open_pages = state.can_open_wapp_pages();
    let show_counts = state.wapp.wapps_snapshot_known;
    let counts = show_counts.then(|| wapp_counts(&state.wapp.wapps));

    let page = col()
        .key("extension-management-page")
        .fill(k.c.page)
        .flex_height()
        .w_full()
        .scroll(ScrollSpec::default());

    let mut content = layout::full_column("extension-page-content")
        .max_w(CONTENT_MAX_WIDTH)
        .self_center()
        .px(24.0)
        .py(24.0)
        .child(page_header(state, k, dark, show_counts));

    let search = search_row(state, k, dark, counts);
    content = content.child(if read_only {
        let refreshing = state.wapp.wapps_pending.is_some();
        col().gap(8.0).mt(16.0).child(search).child(
            button::regular(
                t(if refreshing {
                    "extensions.page.nativeRefreshing"
                } else {
                    "extensions.page.nativeRefresh"
                }),
                ButtonVariant::Outline,
            )
            .disabled(refreshing)
            .on_press(|state: &mut AppState| state.fetch_wapps())
            .build_keyed(k, "extension-refresh-installed"),
        )
    } else {
        search.mt(16.0)
    });

    if let Some(error) = state
        .wapp.wapp_action_error
        .clone()
        .or_else(|| state.wapp.wapps_error.clone())
        .or_else(|| {
            state.wapp.wapps_list_problem.map(|problem| {
                t(match problem {
                    WappListError::Unavailable => "extensions.page.nativeListUnavailable",
                    WappListError::Unreadable => "extensions.page.nativeListUnreadable",
                })
                .to_owned()
            })
        })
    {
        content = content.child(
            text(error)
                .key("extension-page-error")
                .font(k.ty.body)
                .color(palette::danger_text(dark))
                .selectable(true)
                .w_full()
                .wrap()
                .mt(12.0),
        );
    }

    content.push_if(state.wapp.wapps_pending.is_some(), || {
        text(t("common.loading"))
            .key("extension-page-loading")
            .color(k.c.text_muted)
            .mt(12.0)
    });

    if filtered.is_empty() {
        if state.wapp.wapps_snapshot_known && state.wapp.wapps_list_problem.is_none() {
            content = content.child(empty_state(k).mt(40.0));
        }
    } else if let Some(groups) = all_wapp_groups(&filtered, state.wapp.wapp_filter) {
        let mut group_stack = layout::full_column("extension-groups").mt(16.0).gap(24.0);
        for (group_key, items) in groups {
            if items.is_empty() {
                continue;
            }
            let label_key = match group_key {
                "workspace" => "extensions.page.groupWorkspace",
                _ => "extensions.page.groupTheme",
            };
            group_stack = group_stack.child(
                layout::full_column(format!("extension-group-{group_key}"))
                    .child(
                        text(t(label_key))
                            .key(format!("extension-group-{group_key}-header"))
                            .font(TextStyle::new(11.0, 600.0).lh(16.5).tracking(0.3))
                            .color(k.c.text_faint)
                            .text_case(TextCase::Uppercase)
                            .w_full()
                            .mb(8.0),
                    )
                    .child(wapp_grid(
                        &format!("extension-grid-{group_key}"),
                        &items,
                        dark,
                        read_only,
                        busy,
                        can_open_pages,
                    )),
            );
        }
        content = content.child(group_stack);
    } else {
        content = content.child(
            wapp_grid(
                "extension-grid",
                &filtered,
                dark,
                read_only,
                busy,
                can_open_pages,
            )
            .mt(16.0),
        );
    }

    content.push_if(read_only && !state.wapp.wapps.is_empty(), || {
        k.muted_text(t("extensions.page.nativeReadOnly"), k.ty.body)
            .key("extension-page-read-only")
            .w_full()
            .wrap()
            .mt(12.0)
    });

    page.child(content)
}

fn page_header(state: &AppState, k: &'static Kit, dark: bool, show_counts: bool) -> El {
    let _ = dark;
    let mut header = layout::full_row("extension-page-header")
        .items_start()
        .gap(16.0);
    let mut title = layout::aligned_row("extension-page-title-row", 8.0).child(
        k.base_text(
            t("extensions.page.title"),
            TextStyle::new(16.0, 600.0).lh(24.0),
        )
        .key("extension-page-title"),
    );
    title.push_if(show_counts, || {
        crate::ui::typography::faint_caption(
            k,
            t("extensions.page.count").replace("{count}", &state.wapp.wapps.len().to_string()),
        )
        .key("extension-page-count")
    });
    header = header.child(
        layout::split_column("extension-page-heading")
            .child(title)
            .child(
                text(t("extensions.page.subtitle"))
                    .key("extension-page-subtitle")
                    .font(k.ty.text_xsmall.lh(16.0))
                    .color(k.c.text_faint)
                    .w_full()
                    .wrap()
                    .mt(4.0),
            ),
    );
    let shadow = Color::BLACK.alpha(26.0 / 255.0);
    if state.desktop.wapp_listing_is_read_only() && !state.desktop.supports_wapp_zip_review() {
        return header;
    }
    let action_label = t(if state.desktop.wapp_listing_is_read_only() {
        "extensions.native.review"
    } else {
        "extensions.page.install"
    });
    header = header.child(
        crate::ui::button::action("extension-install-button", action_label)
            .h(36.0)
            .px(18.0)
            .gap(8.0)
            .center()
            .radius(crate::ui::BUTTON_RADIUS)
            .fill(k.c.bg_accent)
            .hover(k.c.submit_hover)
            .focus_ring(2.0, 0.0, k.c.bg_accent.alpha(0.60))
            .shadow(1.0, 3.0, shadow)
            .box_shadow(rune::Shadow {
                y: 1.0,
                blur: 2.0,
                spread: -1.0,
                color: shadow,
                ..rune::Shadow::default()
            })
            .child(
                icon(&ICON_DOWNLOAD, 16.0)
                    .key("extension-install-button-icon")
                    .color(k.c.submit_icon)
                    .a11y_hidden(),
            )
            .child(
                text(action_label)
                    .key("extension-install-button-label")
                    .font(TextStyle::new(13.0, 600.0).lh(19.5))
                    .color(k.c.submit_fg)
                    .a11y_hidden(),
            )
            .on_press(|state: &mut AppState| state.open_install_wapp_dialog()),
    );
    header
}

fn search_row(
    state: &AppState,
    k: &'static Kit,
    dark: bool,
    counts: Option<(usize, usize, usize)>,
) -> El {
    let _ = dark;
    let mut search = layout::aligned_row("extension-page-search", 8.0).flex_wrap();
    search = search.child(
        TextField::standard("extension-search-input", &state.wapp.wapp_search)
            .height(32.0)
            .width(320.0)
            .shrink()
            .pad_x(12.0)
            .text_style(k.ty.text_xsmall)
            .placeholder(t("extensions.page.searchPlaceholder"))
            .on_edit(|state: &mut AppState| &mut state.wapp.wapp_search)
            .build(dark),
    );
    let count_for = |filter: WappFilter| {
        counts.map(|counts| match filter {
            WappFilter::All => counts.0,
            WappFilter::Workspace => counts.1,
            WappFilter::Theme => counts.2,
        })
    };
    for filter in WappFilter::ALL {
        let selected = state.wapp.wapp_filter == filter;
        let (fill, border, ink) = if selected {
            (
                k.alpha(k.c.bg_accent, 0.15),
                k.alpha(k.c.bg_accent, 0.6),
                k.c.bg_accent,
            )
        } else {
            (Color::TRANSPARENT, k.c.border_base, k.c.text_muted)
        };
        let count = count_for(filter)
            .map(|count| count.to_string())
            .unwrap_or_else(|| "—".into());
        let label = t(filter.label_key()).replace("{count}", &count);
        search = search.child(
            crate::ui::button::action(filter.key(), label.clone())
                .h(26.0)
                .px(12.0)
                .center_y()
                .radius(13.0)
                .fill(fill)
                .border(1.0, border)
                .on_press(move |state: &mut AppState| state.wapp.wapp_filter = filter)
                .child(text(label).font(k.ty.text_xsmall).color(ink)),
        );
    }
    search
}

fn empty_state(k: &'static Kit) -> El {
    layout::full_column("extension-page-empty")
        .items_center()
        .gap(8.0)
        .px(16.0)
        .py(48.0)
        .outlined(k, k.radius.lg)
        .border_dash(4.0, 4.0)
        .child(
            icon(&ICON_PACKAGE_OPEN, 24.0)
                .key("extension-page-empty-icon")
                .color(k.c.text_faint),
        )
        .child(
            text(t("extensions.page.emptyTitle"))
                .key("extension-page-empty-title")
                .font(k.ty.body)
                .color(k.c.text_muted),
        )
        .child(
            text(t("extensions.page.emptyHint"))
                .key("extension-page-empty-hint")
                .font(k.ty.text_xsmall)
                .color(k.c.text_faint)
                .max_w(384.0)
                .wrap()
                .align(rune::Align::Center),
        )
}

fn wapp_grid(
    key: &str,
    items: &[&WappSummary],
    dark: bool,
    read_only: bool,
    busy: bool,
    can_open_pages: bool,
) -> El {
    use super::grid_tracks::{tracks, GAP};
    let measured = rune::memo::layout_with(key, |rect| rect[2]);
    let (columns, width) = tracks(measured);
    let mut grid = layout::full_column(key.to_owned()).gap(GAP);
    for (index, chunk) in items.chunks(columns).enumerate() {
        let mut line = layout::full_row(format!("{key}-row-{index}"))
            .items_stretch()
            .gap(GAP);
        for wapp in chunk {
            line = line.child(wapp_card(
                wapp,
                dark,
                read_only,
                busy,
                can_open_pages,
                width,
            ));
        }
        grid = grid.child(line);
    }
    grid
}

pub fn wapp_remove_confirm_dialog(state: &AppState, dark: bool) -> Dialog {
    let message = state
        .wapp.wapp_remove_request
        .as_ref()
        .map(|request| request.message.clone())
        .unwrap_or_default();
    let k = kit(dark);
    Dialog::new("wapp-remove-dialog", t("extensions.page.uninstallTitle"))
        .open_at(state.wapp.wapp_remove_epoch)
        .width(512.0)
        .fit()
        .body_max_height(448.0)
        .child(
            layout::full_row("wapp-remove-dialog-message-row")
                .items_start()
                .gap(12.0)
                .child(
                    icon(&crate::icons::ICON_ALERT_TRIANGLE, 20.0)
                        .key("wapp-remove-dialog-warning")
                        .mt(2.0)
                        .color(k.c.warning.fg),
                )
                .child(
                    text(message)
                        .key("wapp-remove-dialog-message")
                        .font(k.ty.body)
                        .color(k.c.text_muted)
                        .wrap()
                        .flex_width()
                        .selectable(true),
                ),
        )
        .footer(
            button::large(t("common.cancel"), ButtonVariant::Ghost)
                .on_press(|state: &mut AppState| state.answer_remove_wapp(false))
                .build_keyed(k, "extension-remove-cancel"),
        )
        .footer(
            button::large(t("common.confirm"), ButtonVariant::Danger)
                .on_press(|state: &mut AppState| state.answer_remove_wapp(true))
                .build_keyed(k, "extension-remove-confirm"),
        )
        .on_close(|state: &mut AppState| state.answer_remove_wapp(false))
}
