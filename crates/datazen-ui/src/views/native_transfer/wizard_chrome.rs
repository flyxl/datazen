use crate::ui::prelude::*;
use rune::ChromeInsets;

use crate::{
    i18n::t,
    icons::{ICON_BOOK_OPEN, ICON_CHEVRON_LEFT, ICON_CHEVRON_RIGHT},
    native_transfer_state::{MigrationStep, NativeTool},
    state_def::AppState,
    ui::{kit::kit, theme::colors},
};

pub(super) fn card(dark: bool) -> El {
    let c = colors(dark);
    rune::col()
        .fit_width()
        .gap(12.0)
        .padding(16.0)
        .radius(12.0)
        .fill(c.surface_alt)
        .border(1.0, c.edge)
        .border_layout()
}

/// Common object-list chrome for both transfer destinations. Each mode owns
/// its selection policy, labels and callbacks; the rows retain stable keys.
pub(super) fn transfer_object_list(
    dark: bool,
    tables: &[String],
    mut cells: impl FnMut(usize, &String) -> [El; 4],
) -> El {
    let c = colors(dark);
    layout::full_column("data-transfer-table-list")
        .radius(12.0)
        .fill(c.surface_alt)
        .border(1.0, c.edge)
        .border_layout()
        .children(tables.iter().enumerate().map(|(index, name)| {
            let mut row = layout::full_row(format!("data-transfer-table-row-{index}"))
                .min_h(36.0)
                .px(12.0)
                .py(7.0)
                .gap(8.0)
                .center_y()
                .children(cells(index, name));
            if index + 1 < tables.len() {
                row = row.border_sides([0.0, 0.0, 1.0, 0.0], c.edge);
            }
            row
        }))
}

/// Shared mapping-sidebar frame. The destination mode chooses its width
/// and title style; row activation and accessibility remain with the caller.
pub(super) fn mapping_rail(dark: bool, width: f32, title: El) -> El {
    let c = colors(dark);
    col()
        .key("data-transfer-mapping-sidebar")
        .w(width)
        .radius(12.0)
        .border(1.0, c.edge)
        .border_layout()
        .child(
            row()
                .h(30.0)
                .w_full()
                .px(12.0)
                .center_y()
                .border_sides([0.0, 0.0, 1.0, 0.0], c.edge)
                .child(title),
        )
}

pub(super) fn mapping_entry(key: &str, active: bool, source: El, target: El, dark: bool) -> El {
    let c = colors(dark);
    layout::full_column(key)
        .px(12.0)
        .py(9.0)
        .fill(if active { c.surface_alt } else { c.surface })
        .child(
            source
                .color(if active { c.accent } else { c.fg })
                .truncate(),
        )
        .child(target.truncate())
}

fn step_name(step: MigrationStep) -> &'static str {
    use MigrationStep::*;
    match step {
        Endpoints => "endpoints",
        Setup => "setup",
        Objects => "objects",
        Mapping => "mapping",
        Compare => "compare",
        Plan => "plan",
        Deploy => "deploy",
        Preview => "preview",
        Result => "result",
    }
}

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
            button::regular(caption, ButtonVariant::Outline)
                .label_with(|_, ink| icon(&ICON_BOOK_OPEN, 12.0).color(ink))
                .help(caption)
                .on_press(|state: &mut AppState, tx: &mut rune::Tx| {
                    let url = datazen_ui_api::build_docs_url(
                        state.builtin_language().code(),
                        Some("schemaDiff"),
                    );
                    let _ = tx.open_url(&url);
                })
                .build_keyed(kit(dark), "schema-diff-help")
                .size(24.0, 24.0)
                .px(0.0),
        );
    }
    let actions_key = format!("{}-window-actions", tool.wizard().prefix);
    let actions_width = rune::memo::layout_with(&actions_key, |rect| rect[2]).unwrap_or(0.0);
    let leading = insets.leading + 12.0;
    let trailing = insets.trailing + 14.0;
    // Reserve equal space around the title while leaving the actions at the
    // trailing edge. Native traffic lights and history controls differ in width.
    let title_inset = leading.max(trailing + actions_width);
    crate::ui::layout::full_row(format!("{}-window-chrome", tool.wizard().prefix))
        .h(TITLEBAR_HEIGHT)
        .min_h(TITLEBAR_HEIGHT)
        .pl(title_inset)
        .pr(trailing)
        .center_y()
        .fill(c.titlebar)
        .window_drag()
        .child(
            row().w(0.0).flex_width().justify_center().child(
                text(t(tool.wizard().title))
                    .key(format!("{}-window-title", tool.wizard().prefix))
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
    let names = tool.wizard().steps;
    let current_index = names.iter().position(|step| *step == current).unwrap_or(0);
    let domain = tool.wizard().domain;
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
        group.push_if(index > 0, || {
            icon(&ICON_CHEVRON_RIGHT, 12.0).color(c.fg_muted)
        });
        group.child(
            crate::ui::layout::control_group(format!("{}-step-{name}", tool.wizard().prefix), 6.0)
                .px(8.0)
                .py(2.0)
                .child(
                    row()
                        .size(20.0, 20.0)
                        .center()
                        .radius(10.0)
                        .fill(fill)
                        .child(styled_text(
                            (index + 1).to_string(),
                            TextStyle::new(10.0, 600.0).lh(14.0),
                            number,
                        )),
                )
                .child(
                    text(t(&format!("{domain}.step.{name}")))
                        .font(TextStyle::new(12.0, if active { 600.0 } else { 400.0 }).lh(16.0))
                        .color(caption),
                ),
        )
    });
    crate::ui::layout::full_column(format!("{}-progress-band", tool.wizard().prefix))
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

/// A missing action must disable pointer and keyboard activation together.
pub(super) fn action_button(
    button: Button,
    k: &Kit,
    key: impl Into<String>,
    action: Option<impl Fn(&mut AppState, &mut Tx) + Clone + 'static>,
) -> El {
    match action {
        Some(press) => button::activated(button, k, key, press),
        None => button.disabled(true).build_keyed(k, key),
    }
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
    let button = button::extra_large(caption, ButtonVariant::Outline);
    action_button(button, kit(dark), key, action)
        .h(36.0)
        .px(18.0)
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
    let mut button = button::extra_large(
        caption,
        if primary.is_some() {
            ButtonVariant::Neutral
        } else {
            ButtonVariant::GhostMuted
        },
    );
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
            let caption = styled_text(caption, font.lh(20.0), ink).key(format!("{key}-caption"));
            let label = row().h(20.0).center_y().gap(8.0);
            if forward {
                label.child(caption).child(arrow)
            } else {
                label.child(arrow).child(caption)
            }
        });
    }
    let button_kit = primary.unwrap_or_else(|| kit(dark));
    action_button(button, button_kit, key, action)
        .h(36.0)
        .px(16.0)
}
