use rune::{col, icon, row, text, ChromeInsets, El, TextStyle, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

use crate::{
    i18n::t,
    icons::{ICON_BOOK_OPEN, ICON_CHEVRON_LEFT, ICON_CHEVRON_RIGHT},
    native_transfer_state::{MigrationStep, NativeTool},
    state_def::AppState,
    ui::{dialog::focused_enter, kit::kit, theme::colors},
};

use super::wizard::{prefix, step_name, steps, title};

pub(crate) const TITLEBAR_HEIGHT: f32 = 40.0;

pub(super) use crate::ui::kit::primary_kit;

pub(super) fn title_bar(
    tool: NativeTool,
    history: Option<El>,
    insets: ChromeInsets,
    dark: bool,
) -> El {
    let c = colors(dark);
    let mut actions = row().center_y().gap(4.0).children(history);
    if tool == NativeTool::SchemaDiff {
        let caption = t("docs.openSchemaDiffHelp");
        actions = actions.child(
            Button::new(caption)
                .variant(ButtonVariant::Outline)
                .control_size(ControlSize::Regular)
                .label_with(|_, ink| icon(&ICON_BOOK_OPEN, 12.0).color(ink))
                .help(caption)
                .on_press_tx(|state: &mut AppState, tx| {
                    let url = datazen_ui_api::build_docs_url(
                        state.builtin_language().code(),
                        Some("schemaDiff"),
                    );
                    let _ = tx.open_url(&url);
                })
                .build(kit(dark))
                .key("schema-diff-help")
                .size(24.0, 24.0)
                .px(0.0),
        );
    }
    let actions_key = format!("{}-window-actions", prefix(tool));
    let actions_width = rune::memo::layout_with(&actions_key, |rect| rect[2]).unwrap_or(0.0);
    let leading = insets.leading + 12.0;
    let trailing = insets.trailing + 14.0;
    // Reserve equal space around the title while leaving the actions at the
    // trailing edge. Native traffic lights and history controls differ in width.
    let title_inset = leading.max(trailing + actions_width);
    row()
        .key(format!("{}-window-chrome", prefix(tool)))
        .w_full()
        .h(TITLEBAR_HEIGHT)
        .min_h(TITLEBAR_HEIGHT)
        .pl(title_inset)
        .pr(trailing)
        .center_y()
        .fill(c.titlebar)
        .window_drag()
        .child(
            row().w(0.0).grow(1.0).min_w(0.0).justify_center().child(
                text(title(tool))
                    .key(format!("{}-window-title", prefix(tool)))
                    .font(TextStyle::new(12.0, 500.0).lh(18.0))
                    .color(c.titlebar_fg)
                    .truncate(),
            ),
        )
        .child(row().w(title_inset - trailing - actions_width))
        .child(actions.key(actions_key))
}

pub(super) fn stepper(tool: NativeTool, current: MigrationStep, dark: bool) -> El {
    let c = colors(dark);
    let names = steps(tool);
    let current_index = names.iter().position(|step| *step == current).unwrap_or(0);
    let domain = match tool {
        NativeTool::Transfer => "transfer",
        NativeTool::SchemaDiff => "schemaDiff",
        NativeTool::SyncPreview => "sync",
    };
    let chips = names.iter().enumerate().map(|(index, step)| {
        let name = step_name(*step);
        let active = index == current_index;
        let (fill, number, caption) = if active {
            (c.accent, c.on_accent, c.accent)
        } else if index < current_index {
            (c.accent.alpha(0.2), c.accent, c.accent.alpha(0.8))
        } else {
            (c.surface_raised, c.fg_muted, c.fg_muted)
        };
        let mut group = row().items_center().gap(4.0);
        if index > 0 {
            group = group.child(icon(&ICON_CHEVRON_RIGHT, 12.0).color(c.fg_muted));
        }
        group.child(
            row()
                .key(format!("{}-step-{name}", prefix(tool)))
                .center_y()
                .gap(6.0)
                .px(8.0)
                .py(2.0)
                .child(
                    row()
                        .size(20.0, 20.0)
                        .center()
                        .radius(10.0)
                        .fill(fill)
                        .child(
                            text((index + 1).to_string())
                                .font(TextStyle::new(10.0, 600.0).lh(14.0))
                                .color(number),
                        ),
                )
                .child(
                    text(t(&format!("{domain}.step.{name}")))
                        .font(TextStyle::new(12.0, if active { 600.0 } else { 400.0 }).lh(16.0))
                        .color(caption),
                ),
        )
    });
    col()
        .key(format!("{}-progress-band", prefix(tool)))
        .w_full()
        .items_center()
        .px(24.0)
        .py(12.0)
        .min_h(49.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], c.edge)
        .border_layout()
        .child(
            row()
                .w_full()
                .max_w(896.0)
                .min_w(0.0)
                .items_center()
                .justify_center()
                .gap(4.0)
                .flex_wrap()
                .children(chips),
        )
}

pub(super) fn nav_button(
    key: &'static str,
    caption: &str,
    direction: Option<bool>,
    primary: bool,
    dark: bool,
    action: Option<fn(&mut AppState, &mut Tx)>,
) -> El {
    let primary = primary.then(|| primary_kit(dark));
    wizard_button(
        key,
        caption,
        direction,
        None,
        primary.as_ref(),
        dark,
        action,
    )
}

pub(super) fn outline_button(
    key: &'static str,
    caption: &str,
    dark: bool,
    action: Option<fn(&mut AppState, &mut Tx)>,
) -> El {
    let button = Button::new(caption)
        .variant(ButtonVariant::Outline)
        .control_size(ControlSize::ExtraLarge)
        .disabled(action.is_none());
    let element = match action {
        Some(action) => button.on_press_tx(action),
        None => button,
    }
    .build(kit(dark))
    .key(key)
    .h(36.0)
    .px(18.0)
    .radius(9.0);
    if let Some(action) = action {
        focused_enter(element, key.into(), action)
    } else {
        element
    }
}

pub(super) fn execute_button(
    key: &'static str,
    caption: &str,
    glyph: Option<&'static rune::Icon>,
    dark: bool,
    action: Option<fn(&mut AppState, &mut Tx)>,
) -> El {
    let c = colors(dark);
    let mut success = primary_kit(dark);
    success.c.bg_button_neutral = c.success;
    success.c.hover = c.success.alpha(0.85);
    wizard_button(key, caption, None, glyph, Some(&success), dark, action)
}

fn wizard_button(
    key: &'static str,
    caption: &str,
    direction: Option<bool>,
    glyph: Option<&'static rune::Icon>,
    primary: Option<&Kit>,
    dark: bool,
    action: Option<fn(&mut AppState, &mut Tx)>,
) -> El {
    let mut button = Button::new(caption)
        .variant(if primary.is_some() {
            ButtonVariant::Neutral
        } else {
            ButtonVariant::GhostMuted
        })
        .control_size(ControlSize::ExtraLarge)
        .disabled(action.is_none());
    if let Some(glyph) = glyph {
        button = button.icon(glyph);
    }
    if let Some(forward) = direction {
        let caption = caption.to_owned();
        button = button.label_with(move |font, ink| {
            let arrow = icon(
                if forward {
                    &ICON_CHEVRON_RIGHT
                } else {
                    &ICON_CHEVRON_LEFT
                },
                16.0,
            )
            .color(ink)
            .key(format!("{key}-icon"));
            let arrow = row().size(16.0, 20.0).center().child(arrow);
            let caption = text(caption)
                .font(font.lh(20.0))
                .color(ink)
                .key(format!("{key}-caption"));
            let label = row().h(20.0).center_y().gap(8.0);
            if forward {
                label.child(caption).child(arrow)
            } else {
                label.child(arrow).child(caption)
            }
        });
    }
    let button_kit = primary.unwrap_or_else(|| kit(dark));
    let element = match action {
        Some(action) => button.on_press_tx(action),
        None => button,
    }
    .build(button_kit)
    .key(key)
    .h(36.0)
    .px(16.0)
    .radius(9.0);
    if let Some(action) = action {
        focused_enter(element, key.into(), action)
    } else {
        element
    }
}
