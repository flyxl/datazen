//! The actual relation-open search dialog, without the never-mounted React
//! projection for standalone objects, columns and fake SQL action callbacks.
use std::rc::Rc;

use datazen_ui_api::NativeRelationKind;

use super::{index::Relation, Scope, SearchState};
use crate::ui::dialog::Dialog;
use crate::{
    icons::{ICON_SEARCH, ICON_X},
    ui::prelude::*,
    AppState,
};

const ROOT: &str = "global-object-search";

pub(super) fn build(search: &SearchState, scope: &Rc<Scope>, dark: bool, layer: &mut Vec<El>) {
    let k = kit(dark);
    let epoch = search.epoch;
    let field = TextField::standard(format!("{ROOT}-input"), &search.query)
        .height(36.0)
        .grow()
        .pad_x(8.0)
        .text_style(TextStyle::new(14.0, 400.0))
        .placeholder(t("objectSearch.native.placeholder"))
        .label(t("objectSearch.native.placeholder"))
        .on_edit(|state: &mut AppState| &mut state.native_object_search.query);
    let mut input_row = layout::aligned_row(format!("{ROOT}-input-row"), 6.0)
        .child(icon(&ICON_SEARCH, 16.0).color(k.c.text_muted))
        .child(field.build(dark));
    if !search.query.text.is_empty() {
        let owner = Rc::clone(scope);
        input_row = input_row.child(
            icon(&ICON_X, 16.0)
                .key(format!("{ROOT}-clear"))
                .color(k.c.text_muted)
                .role("button")
                .focusable(true)
                .label(t("filter.clear"))
                .on_press(move |state: &mut AppState| {
                    if state.native_object_search_owns(epoch, &owner) {
                        state.native_object_search.query = rune::TextEdit::default();
                    }
                }),
        );
    }

    let mut list = layout::flexible_column(format!("{ROOT}-results"))
        .max_h(320.0)
        .border(1.0, k.c.border_muted)
        .radius(6.0)
        .scroll(rune::ScrollSpec::default());
    let mut results = search.index.matches(&search.query.text).peekable();
    if results.peek().is_none() {
        list = list.child(
            text(t(if search.index.is_empty() {
                "objectSearch.native.empty"
            } else {
                "objectSearch.noResults"
            }))
            .key(format!("{ROOT}-empty"))
            .color(k.c.text_muted)
            .wrap()
            .min_w(0.0),
        );
    }
    for (position, relation, reason) in results {
        let owner = Rc::clone(scope);
        list = list.child(result_row(
            relation,
            search.index.connection_name.as_deref(),
            reason,
            dark,
            move |state| state.open_native_object_search_result(epoch, &owner, position),
        ));
    }

    let owner = Rc::clone(scope);
    Dialog::new(ROOT, t("objectSearch.native.title"))
        .open(true)
        .open_epoch(epoch)
        .description(t("objectSearch.native.description"))
        .fit()
        .width(720.0)
        .body_max_height(420.0)
        .child(
            layout::flexible_stack(format!("{ROOT}-body"), 12.0)
                .child(input_row)
                .child(list),
        )
        .on_close::<AppState>(move |state| {
            if state.native_object_search_owns(epoch, &owner) {
                state.close_native_object_search();
            }
        })
        .build(k, layer);
}

fn result_row(
    relation: Relation<'_>,
    connection_name: Option<&str>,
    match_reason: Option<&str>,
    dark: bool,
    open: impl Fn(&mut AppState) + 'static,
) -> El {
    let k = kit(dark);
    // Identical lowercase byte encoding, including non-ASCII/slash names.
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut identity = String::with_capacity(relation.name.len().saturating_mul(2));
    for byte in relation.name.bytes() {
        identity.push(char::from(HEX[(byte >> 4) as usize]));
        identity.push(char::from(HEX[(byte & 0xf) as usize]));
    }
    let context = [
        connection_name,
        Some(relation.database),
        Some(relation.schema),
        Some(relation.name),
    ]
    .into_iter()
    .flatten()
    .filter(|value| !value.is_empty())
    .collect::<Vec<_>>()
    .join(" / ");
    let matched = t("objectSearch.matched").replace("{field}", match_reason.unwrap_or("name"));
    let label = text(relation.name)
        .key(format!("native-object-search-open-{identity}"))
        .color(k.c.text_base)
        .wrap()
        .flex_width()
        .role("button")
        .focusable(true)
        .on_press(open);
    let name_row = row().w_full().gap(8.0).center_y().child(label).child(
        text(t(if relation.kind == NativeRelationKind::Table {
            "objectSearch.type.table"
        } else {
            "objectSearch.type.view"
        }))
        .key(format!("{ROOT}-result-type"))
        .color(k.c.text_weak),
    );
    layout::flexible_stack(format!("{ROOT}-result-{identity}"), 2.0)
        .child(name_row)
        .child(
            text(format!("{context} · {matched}"))
                .key(format!("{ROOT}-result-context"))
                .color(k.c.text_muted)
                .wrap()
                .min_w(0.0),
        )
}
