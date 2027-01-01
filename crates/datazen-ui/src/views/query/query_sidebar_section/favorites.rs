//! Shared painted Favorites root and row, driven by the mounted library owner.

use crate::ui::prelude::*;
use std::rc::Rc;

use super::{bottom_border, icon_button, FAVORITES_ROOT_KEY};
use crate::icons::ICON_TRASH;

pub(crate) fn root_hint(root: &str, dark: bool) -> El {
    let k = kit(dark);
    col()
        .w_full()
        .child(
            layout::flexible_row(FAVORITES_ROOT_KEY)
                .gap(4.0)
                .px(12.0)
                .py(6.0)
                .child(
                    typography::caption(k, t("query.favoritesRoot"))
                        .key("query-favorites-root-label"),
                )
                .child(
                    typography::muted_code(k, root.to_owned())
                        .key("query-favorites-root-path")
                        .grow(1.0)
                        .w_full()
                        .wrap_anywhere()
                        .min_w(0.0),
                ),
        )
        .child(bottom_border(dark))
}

pub(crate) fn favorite_row<S: 'static>(
    title: &str,
    sql: &str,
    at: usize,
    row_key: &str,
    on_open: Rc<dyn Fn(&mut S, &mut rune::Tx) + 'static>,
    on_delete: Option<Rc<dyn Fn(&mut S) + 'static>>,
    on_context: Rc<dyn Fn(&mut S, rune::PointerPress) + 'static>,
    dark: bool,
) -> El {
    let k = kit(dark);
    let open = col()
        .key(format!("favorite-row-{at}"))
        .role("button")
        .focusable(true)
        .fit_width()
        .grow(1.0)
        .gap(2.0)
        .px(12.0)
        .py(8.0)
        .child(
            typography::body(k, title.to_owned())
                .key(format!("favorite-title-{at}"))
                .truncate()
                .fit_width(),
        )
        .child(
            typography::muted_code(k, sql.to_owned())
                .key(format!("favorite-sql-{at}"))
                .truncate()
                .fit_width(),
        )
        .on_press(move |s: &mut S, tx: &mut rune::Tx| on_open(s, tx));

    let delete = on_delete.map(|on_delete| {
        icon_button::<S>(
            &format!("favorite-delete-{at}"),
            t("common.delete"),
            &ICON_TRASH,
            Some(on_delete),
            dark,
        )
        .group_opacity(0.0, 1.0)
    });

    layout::flexible_aligned_row(row_key.to_owned(), 4.0)
        .px(4.0)
        .hover_group()
        .hover(k.c.surface_raised)
        .child(open)
        .children(delete)
        .on_secondary_press(move |s: &mut S, press, _tx| on_context(s, press))
}
