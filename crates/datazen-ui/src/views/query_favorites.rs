use crate::i18n::t;
use crate::state_def::AppState;
use crate::ui::typography;
use crate::ui::{
    field::TextField,
    toolbar::{form_error, small_action},
};
use rune::tok::{self};
use rune::El;

/// The favorites section (T6): save the current query, list the host's
/// favorites, open one into a query tab, rename one (the file stays), delete
/// one (the bytes move to the store's trash).
pub fn favorites_section(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    let mut section = crate::ui::layout::stack("settings-favorites", 6.0)
        .child(typography::title(theme, t("query.favorites").to_owned()))
        .child(
            crate::ui::layout::full_row("favorite-form")
                .h(28.0)
                .gap(8.0)
                .center_y()
                .child(
                    TextField::new("favorite-title-input", &state.favorite_title)
                        .height(24.0)
                        .grow()
                        .min_width(0.0)
                        .on_edit(|state: &mut AppState| &mut state.favorite_title)
                        .build(dark),
                )
                .child(
                    crate::ui::toolbar::compact_action("favorite-save", theme)
                        .child(typography::label(theme, "Save current query".to_owned()))
                        .on_press(|state: &mut AppState| state.save_favorite_form()),
                ),
        );
    let favorites = state.host_favorites();
    if favorites.is_empty() {
        section = section.child(
            crate::ui::layout::full_row("favorite-empty")
                .h(24.0)
                .px(8.0)
                .center_y()
                .child(typography::secondary_label(
                    theme,
                    t("query.noFavorites").to_owned(),
                )),
        );
    }
    for (index, favorite) in favorites.iter().enumerate() {
        section = section.child(
            crate::ui::layout::full_row(format!("favorite-row-{index}"))
                .h(24.0)
                .gap(8.0)
                .center_y()
                .px(8.0)
                .radius(6.0)
                .fill(theme.control_off)
                .child(typography::label(theme, favorite.title.clone()))
                .child(typography::secondary_label(theme, favorite.sql.clone()))
                .child(
                    small_action(format!("favorite-open-{index}"), theme)
                        .child(typography::label(theme, "Open"))
                        .on_press(move |state: &mut AppState| state.open_favorite(index)),
                )
                .child(
                    small_action(format!("favorite-rename-{index}"), theme)
                        .child(typography::label(theme, t("filter.view.rename")))
                        .on_press(move |state: &mut AppState| state.rename_favorite_row(index)),
                )
                .child(
                    small_action(format!("favorite-delete-{index}"), theme)
                        .child(typography::secondary_label(theme, t("common.delete")))
                        .on_press(move |state: &mut AppState| state.delete_favorite_row(index)),
                ),
        );
    }
    if let Some(error) = &state.favorite_error {
        section = section.child(form_error("favorite-error", error, theme));
    }
    section
}
