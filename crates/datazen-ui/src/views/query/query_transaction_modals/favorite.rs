//! The favorite-name dialog (React `FavoriteNameDialog`).

use crate::ui::prelude::*;

use rune::ScrollSpec;

use crate::ui::dialog::Dialog;

use super::{
    can_save_favorite, FavoriteNameEdit, LiveAction, QueryTransactionModalAction as Action,
};

pub const FAVORITE_KEY: &str = "query-favorite-dialog";
pub const TITLE_INPUT_KEY: &str = "query-favorite-title-input";
pub const SQL_KEY: &str = "query-favorite-sql";
pub const CANCEL_KEY: &str = "query-favorite-cancel";
pub const SAVE_KEY: &str = "query-favorite-save";

/// The React preview is CSS white-space: normal, not a SQL transform.
/// Only this paint value collapses ordinary whitespace. The stock owner still
/// saves the exact draft bytes and accessibility receives the original text.
fn preview_paint(sql: &str) -> String {
    let mut painted = String::with_capacity(sql.len());
    let mut pending_space = false;
    for ch in sql.chars() {
        if matches!(ch, ' ' | '\t' | '\r' | '\n' | '\x0c') {
            pending_space = !painted.is_empty();
        } else {
            if pending_space {
                painted.push(' ');
                pending_space = false;
            }
            painted.push(ch);
        }
    }
    painted
}

/// React: title input (`data-testid="query-favorite-title-input"`) with
/// Enter-to-save, a read-only SQL block, ghost cancel and a Save button that is
/// disabled while the title is blank.
pub fn build<S: 'static>(
    name: &rune::TextEdit,
    sql: &str,
    name_edit: FavoriteNameEdit<S>,
    epoch: u64,
    save_failed: bool,
    dark: bool,
    layer: &mut Vec<El>,
    live_action: LiveAction<S>,
) {
    let mut modal_kit = (*kit(dark)).clone();
    // Match the favorite dialog's React semantic surface and primary CTA
    // without changing the palette of neighboring dialogs.
    let colors = crate::ui::theme::colors(dark);
    modal_kit.c.bg_base = colors.surface_alt;
    modal_kit.c.bg_icon_button_contrast = colors.accent;
    modal_kit.c.submit_fg = colors.on_accent;
    if dark {
        modal_kit.c.submit_hover = colors.accent_hover;
        modal_kit.c.submit_highlight = colors.accent.alpha(0.0);
    }
    let k = &modal_kit;
    let edit_accessor = name_edit.clone();
    let submit_action = live_action.clone();
    let field = TextField::standard(TITLE_INPUT_KEY, name)
        .height(32.0)
        .pad_x(8.0)
        .placeholder(t("query.favoriteTitlePlaceholder"))
        .on_edit(rune::edit_access(move |s: &mut S| edit_accessor(s)))
        .on_submit(move |s: &mut S, tx: &mut Tx| {
            if !tx.key_repeat() && can_save_favorite(name_edit(s).text.as_str()) {
                submit_action(s, Action::FavoriteSave, tx);
            }
        });
    let disabled = !can_save_favorite(name.text.as_str());
    // The bound input owns focus inside this row.
    let field = field
        .build(dark)
        .focus_within_ring(1.0, -1.0, k.c.border_focus);

    let body = layout::flexible_stack("query-favorite-dialog-body", 8.0)
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(
                    k.muted_text(t("query.favoriteTitle"), k.ty.text_small.lh(16.0))
                        .key("query-favorite-title-label")
                        .h(16.0),
                )
                .child(field)
                .children(save_failed.then(|| {
                    text(t("common.operationFailed"))
                        .key("query-favorite-save-error")
                        .color(k.c.danger.fg)
                        .wrap()
                })),
        )
        .child(
            col()
                .fit_width()
                .gap(4.0)
                .child(
                    k.muted_text("SQL", k.ty.text_small.lh(16.0))
                        .key("query-favorite-sql-label")
                        .h(16.0),
                )
                // Cap only the scrolling SQL region. The full content is still
                // readable; a long preview must not move the input or footer.
                .child(
                    layout::full_column("query-favorite-sql-scroll")
                        .min_h(0.0)
                        .max_h(120.0)
                        .radius(6.0)
                        .fill(if dark {
                            colors.surface_alt
                        } else {
                            k.c.layer_02
                        })
                        .border(1.0, k.c.border_base)
                        .padding(9.0)
                        .scroll(ScrollSpec::default())
                        .child(
                            text(preview_paint(sql))
                                .key(SQL_KEY)
                                .label(sql)
                                .w_full()
                                .font(k.ty.mono.lh(16.0))
                                .color(k.c.text_muted)
                                .wrap_anywhere(),
                        ),
                ),
        );

    let footer_button = |label: &str, variant, disabled, action, key| {
        let callback = live_action.clone();
        let mut button = button::large(label, variant)
            .disabled(disabled)
            .on_press(move |s: &mut S, tx: &mut Tx| callback(s, action, tx));
        let label = label.to_owned();
        // React uses the same compact semibold footer controls in both themes.
        // Keep natural localized widths and the Kit's 28pt control height.
        button = button.label_with(move |_, ink| {
            styled_text(label, crate::ui::typography::SMALL_SEMIBOLD, ink).key("label")
        });
        button.build_keyed(k, key).px(12.0)
    };
    let cancel = footer_button(
        t("common.cancel"),
        ButtonVariant::GhostMuted,
        false,
        Action::FavoriteCancel,
        CANCEL_KEY,
    );
    let save = footer_button(
        t("common.save"),
        ButtonVariant::Submit,
        disabled,
        Action::FavoriteSave,
        SAVE_KEY,
    );
    let dialog = Dialog::new(FAVORITE_KEY, t("common.addToFavorites"))
        .open_at(epoch)
        .fit()
        .width(448.0)
        .header_pad((21.0, 17.5))
        .body_pad((21.0, 16.0))
        .footer_pad((21.0, 12.0))
        .footer_height(55.0)
        .body_max_height(280.0)
        .child(body)
        .footer(cancel)
        .footer(save);
    dialog
        .on_close_tx(move |s: &mut S, tx| live_action(s, Action::FavoriteCancel, tx))
        .build(k, layer);
}

#[cfg(test)]
mod tests {
    use super::preview_paint;

    #[test]
    fn favorite_paint_collapses_ascii_spacing_not_the_original_label_or_unicode() {
        let raw = "  SELECT 'first',\r\n\t'別の行' AS second;  ";
        assert_eq!(preview_paint(raw), "SELECT 'first', '別の行' AS second;");
        assert_eq!(raw, "  SELECT 'first',\r\n\t'別の行' AS second;  ");
        assert_eq!(preview_paint("a\u{00a0}b  c"), "a\u{00a0}b c");
    }
}
