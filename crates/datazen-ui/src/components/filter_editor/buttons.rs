use super::*;
use crate::ui::typography;

/// Shared action for the structured editor and the grid.
pub(crate) fn preview_sql_button<S: 'static>(
    dark: bool,
    disabled: bool,
    on_press: Rc<dyn Fn(&mut S)>,
) -> El {
    let k = kit(dark);
    let button = row()
        .key("filter-preview-sql")
        .role("button")
        .label("SQL")
        .help(t("filter.previewSqlHint"))
        .h(24.0)
        .px(8.0)
        .gap(4.0)
        .items_center()
        .radius(crate::ui::BUTTON_RADIUS)
        .focusable(!disabled)
        .focus_highlight(k.c.hover)
        .child(
            icon(&ICON_TERMINAL, 12.0)
                .color(k.c.text_muted)
                .a11y_hidden(),
        )
        .child(typography::compact(k, "SQL"));
    if disabled {
        return button.disabled(true).layer_opacity(0.5);
    }
    let pointer = on_press.clone();
    let button = button
        .hover(k.c.surface_hover)
        .on_press(move |s: &mut S, tx: &mut rune::Tx| {
            tx.focus("filter-preview-sql", tx.by_keys() || tx.focus_visible());
            pointer(s);
        });
    crate::ui::dialog::focused_enter(button, "filter-preview-sql".into(), move |s, _| on_press(s))
}

/// A small ghost button (React's `h-6 ... text-xs` ghost rows).
pub(super) fn small_ghost_button<S: 'static>(
    k: &rune_kit::Kit,
    key: &'static str,
    glyph: Option<&'static rune::Icon>,
    label: &'static str,
    disabled: bool,
    on_press: Option<Rc<dyn Fn(&mut S)>>,
) -> El {
    let mut button = row()
        .key(key)
        .role("button")
        .label(label)
        .h(24.0)
        .items_center()
        .gap(4.0)
        .px(if glyph.is_some() { 6.0 } else { 10.0 })
        .radius(crate::ui::BUTTON_RADIUS)
        .child(typography::compact(k, label).key("label"));
    if let Some(glyph) = glyph {
        button = button.child(
            icon(glyph, 12.0)
                .key("icon")
                .color(k.c.text_muted)
                .a11y_hidden(),
        );
    }
    if disabled {
        return button.disabled(true).layer_opacity(0.5);
    }
    if let Some(on_press) = on_press {
        button = button
            .hover(k.c.surface_hover)
            .on_press(move |s: &mut S| on_press(s));
    }
    button
}

/// A small text-only button (React's bare `text-xs` links).
pub(super) fn small_text_button<S: 'static>(
    k: &rune_kit::Kit,
    key: &'static str,
    label: &str,
    disabled: bool,
    on_press: Option<Rc<dyn Fn(&mut S)>>,
) -> El {
    let mut button = row()
        .key(key)
        .role("button")
        .radius(crate::ui::BUTTON_RADIUS)
        .label(label)
        .h(24.0)
        .items_center()
        .px(6.0)
        .child(
            typography::faint_caption(k, label.to_string())
                .key("label")
                .group_color(k.c.text_base),
        );
    if disabled {
        return button.disabled(true).layer_opacity(0.5);
    }
    if let Some(on_press) = on_press {
        button = button
            .hover_group_pointer()
            .on_press(move |s: &mut S| on_press(s));
    }
    button
}

/// The error banner (`filter-error` shape): the `Banner` base in its
/// plain inline variant.
pub(super) fn error_banner(
    key: &'static str,
    message: Option<&str>,
    k: &rune_kit::Kit,
) -> Option<El> {
    let message = message?;
    Banner::new(key, message)
        .variant(BannerVariant::Plain)
        .build(k)
}
