//! The favorites sidebar of `QuerySidebarSection`: a file-first list with a
//! rescan button, the sync-folder hint, empty state, per-row open/delete and a
//! native context menu. Every command goes through the shared host port.

use crate::ui::prelude::*;
use std::rc::Rc;

use crate::icons::{ICON_REFRESH, ICON_TRASH};

use super::{
    bottom_border, icon_button, QuerySidebarAction, QuerySidebarActionFn, SidebarSectionVm,
    FAVORITES_PANEL_KEY, FAVORITES_REFRESH_KEY, FAVORITES_ROOT_KEY,
};

/// Build the favorites aside into `layer`.
pub fn build<S: 'static>(
    vm: &SidebarSectionVm,
    on_action: &Option<QuerySidebarActionFn<S>>,
    dark: bool,
    layer: &mut Vec<El>,
) {
    let k = kit(dark);
    let refresh = icon_button::<S>(
        FAVORITES_REFRESH_KEY,
        t("query.favoritesRefresh"),
        &ICON_REFRESH,
        on_action.clone().map(|callback| {
            Rc::new(move |s: &mut S| callback(s, QuerySidebarAction::RefreshFavorites))
                as Rc<dyn Fn(&mut S)>
        }),
        dark,
    );
    let header = layout::flexible_aligned_row("query-favorites-header", 8.0)
        .justify_between()
        .px(12.0)
        .py(8.0)
        .child(typography::caption(k, t("query.favoritesTitle")).key("query-favorites-title"))
        .child(refresh);

    let mut aside = col()
        .key(FAVORITES_PANEL_KEY)
        .w(256.0)
        .shrink()
        .min_h(0.0)
        .fill(k.c.layer_02)
        .child(header)
        .child(bottom_border(dark));

    aside.push_some(vm.favorites_root.as_deref(), |root| root_hint(root, dark));

    aside.push_if(vm.favorites.is_empty(), || {
        layout::full_row("query-no-favorites")
            .px(12.0)
            .py(16.0)
            .child(typography::secondary(k, t("query.noFavorites")))
    });
    for (at, favorite) in vm.favorites.iter().enumerate() {
        let key = format!("favorite-item-{at}");
        let open = on_action.clone().map(|callback| {
            let favorite = favorite.clone();
            Rc::new(move |s: &mut S, _: &mut rune::Tx| {
                callback(s, QuerySidebarAction::OpenFavorite(favorite.clone()))
            }) as Rc<dyn Fn(&mut S, &mut rune::Tx)>
        });
        let delete = on_action.clone().map(|callback| {
            let id = favorite.id.clone();
            Rc::new(move |s: &mut S| callback(s, QuerySidebarAction::DeleteFavorite(id.clone())))
                as Rc<dyn Fn(&mut S)>
        });
        let context = on_action.clone().map(|callback| {
            let favorite = favorite.clone();
            Rc::new(move |s: &mut S, press| {
                callback(
                    s,
                    QuerySidebarAction::FavoriteContextMenu {
                        favorite: favorite.clone(),
                        press,
                    },
                )
            }) as Rc<dyn Fn(&mut S, rune::PointerPress)>
        });
        aside = aside.child(favorite_row(
            &favorite.title,
            &favorite.sql,
            at,
            &key,
            open,
            delete,
            context,
            true,
            dark,
        ));
    }
    layer.push(aside);
}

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
    on_open: Option<Rc<dyn Fn(&mut S, &mut rune::Tx) + 'static>>,
    on_delete: Option<Rc<dyn Fn(&mut S) + 'static>>,
    on_context: Option<Rc<dyn Fn(&mut S, rune::PointerPress) + 'static>>,
    include_delete: bool,
    dark: bool,
) -> El {
    let k = kit(dark);
    let mut open = col()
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
        );
    if let Some(callback) = on_open {
        open = open.on_press(move |s: &mut S, tx: &mut rune::Tx| callback(s, tx));
    }

    let delete = include_delete.then(|| {
        icon_button::<S>(
            &format!("favorite-delete-{at}"),
            t("common.delete"),
            &ICON_TRASH,
            on_delete,
            dark,
        )
        .group_opacity(0.0, 1.0)
    });

    let mut row_el = layout::flexible_aligned_row(row_key.to_owned(), 4.0)
        .px(4.0)
        .hover_group()
        .hover(k.c.surface_raised)
        .child(open)
        .children(delete);
    if let Some(callback) = on_context {
        row_el = row_el.on_secondary_press(move |s, press, _tx| callback(s, press));
    }
    row_el
}
