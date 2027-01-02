
use crate::icons::ICON_TRASH;
use crate::state_def::AppState;
use crate::ui::badge::{Badge, BadgeTone};
use crate::ui::prelude::*;
use crate::ui::toggle::Switch;
use crate::views::wapps::permission_labels::wapp_permission_label;
use crate::views::wapps::wapp_summary::{has_pages, has_themes, WAPP_API_VERSION};
use datazen_ui_api::types::wapp::WappSummary;
use rune_kit::{IconButton, IconButtonVariant};

pub fn wapp_card(
    wapp: &WappSummary,
    dark: bool,
    read_only: bool,
    busy: bool,
    can_open_pages: bool,
    width: f32,
) -> El {
    let k = kit(dark);
    let card_key = format!("extension-card-{}", wapp.id);
    let api_mismatch = wapp.api_version != WAPP_API_VERSION;
    let dimmed = api_mismatch || !wapp.enabled;

    let mut card = col()
        .key(card_key.clone())
        .w(width)
        .min_w(width)
        .px(16.0)
        .py(16.0)
        .gap(10.0)
        .framed(k, k.radius.lg, k.c.layer_01)
        .hover(k.c.hover);

    card = card.child(
        layout::aligned_row(format!("{card_key}-identity"), 10.0)
            .child(card_icon_slot(wapp, &k, &card_key))
            .child(
                layout::split_column(format!("{card_key}-head"))
                    .gap(2.0)
                    .child(
                        layout::aligned_row(format!("{card_key}-name-row"), 6.0)
                            .child(
                                text(wapp.name.clone())
                                    .key(format!("{card_key}-name"))
                                    .font(k.ty.body_medium)
                                    .color(k.c.text_base)
                                    .flex_width()
                                    .truncate(),
                            )
                            .child(version_chip(wapp, &k, &card_key)),
                    )
                    .child(card_byline(wapp, &k, &card_key)),
            ),
    );

    if let Some(description) = wapp
        .description
        .clone()
        .filter(|description| !description.is_empty())
    {
        card = card.child(
            text(description)
                .key(format!("{card_key}-description"))
                .font(k.ty.text_xsmall.lh(19.5))
                .color(k.c.text_muted)
                .w_full()
                .wrap()
                .max_lines(2),
        );
    }

    let mut badges = layout::full_row(format!("{card_key}-badges"))
        .gap(4.0)
        .flex_wrap();
    if api_mismatch {
        let hint = t("extensions.page.apiMismatchHint")
            .replace("{wapp}", &wapp.api_version.to_string())
            .replace("{host}", &WAPP_API_VERSION.to_string());
        badges = badges.child(
            Badge::new(
                format!("{card_key}-badge-api-mismatch"),
                t("extensions.page.apiMismatch"),
            )
            .tone(BadgeTone::Warning)
            .build(dark)
            .help(hint),
        );
    }
    badges.push_if(!has_pages(wapp) && has_themes(wapp), || {
        Badge::new(
            format!("{card_key}-badge-theme"),
            t("extensions.page.themeBadge"),
        )
        .tone(BadgeTone::Accent)
        .build(dark)
    });
    for perm in &wapp.permissions {
        let perm = perm.as_str();
        badges = badges.child(
            Badge::new(format!("{card_key}-badge-permission-{perm}"), perm)
                .build(dark)
                .help(wapp_permission_label(perm).unwrap_or(perm)),
        );
    }
    card = card.child(badges);

    if !read_only && !has_pages(wapp) && has_themes(wapp) {
        card = card.child(
            text(t("extensions.page.themeHint"))
                .key(format!("{card_key}-theme-hint"))
                .font(k.ty.small)
                .color(k.c.text_faint)
                .w_full()
                .wrap(),
        );
    }

    card = card.child(col().key(format!("{card_key}-spacer")).flex_height());

    card = card.child(card_footer(
        wapp,
        &k,
        &card_key,
        api_mismatch,
        read_only,
        busy,
        can_open_pages,
    ));

    if dimmed {
        card = card.opacity(0.6);
    }
    card
}

fn card_icon_slot(wapp: &WappSummary, k: &Kit, card_key: &str) -> El {
    let initial = wapp
        .name
        .chars()
        .next()
        .map(|c| c.to_uppercase().collect::<String>())
        .unwrap_or_default();
    row()
        .key(format!("{card_key}-icon"))
        .size(36.0, 36.0)
        .shrink()
        .center()
        .radius(k.radius.md)
        .fill(k.c.layer_02)
        .child(
            styled_text(initial, TextStyle::new(16.0, 600.0), k.c.bg_accent)
                .key(format!("{card_key}-icon-initial")),
        )
}

fn version_chip(wapp: &WappSummary, k: &Kit, card_key: &str) -> El {
    row()
        .key(format!("{card_key}-version"))
        .shrink()
        .center_y()
        .px(4.0)
        .py(1.0)
        .radius(4.0)
        .fill(k.c.layer_02)
        .child(
            k.faint_text(format!("v{}", wapp.version), TextStyle::new(10.0, 400.0))
                .key(format!("{card_key}-version-text")),
        )
}

fn card_byline(wapp: &WappSummary, k: &Kit, card_key: &str) -> El {
    let byline = match wapp.author.as_deref() {
        Some(author) if !author.is_empty() => format!("by {author}"),
        _ => wapp.id.clone(),
    };
    text(byline)
        .key(format!("{card_key}-byline"))
        .font(k.ty.small)
        .color(k.c.text_faint)
        .fit_width()
        .truncate()
}

fn card_footer(
    wapp: &WappSummary,
    k: &Kit,
    card_key: &str,
    api_mismatch: bool,
    read_only: bool,
    busy: bool,
    can_open_pages: bool,
) -> El {
    let mut footer = layout::aligned_row(format!("{card_key}-footer"), 8.0)
        .pt(10.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base);

    let disabled_help = t("extensions.page.nativeReadOnly");
    let mut toggle = Switch::new(format!("{card_key}-toggle"), wapp.enabled)
        .web()
        .label(t("extensions.page.toggle"))
        .disabled(api_mismatch || read_only || busy);
    if !read_only && !busy {
        let wapp_id = wapp.id.clone();
        toggle = toggle.on_toggle(move |state: &mut AppState| state.toggle_wapp(&wapp_id));
    }
    footer = footer.child(toggle.build(k).help(if read_only {
        disabled_help
    } else if api_mismatch {
        t("extensions.page.apiMismatch")
    } else {
        t("extensions.page.toggle")
    }));

    if has_pages(wapp) && !api_mismatch {
        let mut open = button::large(t("extensions.page.open"), ButtonVariant::Outline)
            .disabled(!wapp.enabled || read_only || !can_open_pages);
        if !read_only && can_open_pages {
            let wapp_id = wapp.id.clone();
            open = open.on_press(move |state: &mut AppState| {
                state.open_wapp_page(&wapp_id);
            });
        }
        let mut button = open.build_keyed(k, format!("{card_key}-open"));
        if read_only {
            button = button.help(disabled_help);
        }
        footer = footer.child(button);
    }

    footer = footer.child(col().key(format!("{card_key}-footer-spacer")).grow(1.0));

    let mut uninstall = IconButton::new(&ICON_TRASH)
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::Large)
        .label(t("extensions.page.uninstall"))
        .help(if read_only {
            disabled_help
        } else {
            t("extensions.page.uninstall")
        })
        .disabled(read_only || busy);
    if !read_only && !busy {
        let wapp_id = wapp.id.clone();
        uninstall = uninstall.on_press(move |state: &mut AppState| state.ask_remove_wapp(&wapp_id));
    }
    footer = footer.child(uninstall.build_keyed(k, format!("{card_key}-uninstall")));
    footer
}
