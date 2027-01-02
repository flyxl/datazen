
use crate::ui::prelude::*;
use std::collections::HashMap;
use std::rc::Rc;

use rune::{Key, Mods, ScrollSpec};

type SelectFn<S> = Rc<dyn Fn(&mut S, String) + 'static>;

pub struct SchemaDiffTableListPanel<'a, S: 'static> {
    tables: &'a [String],
    selected_table: Option<&'a str>,
    table_has_diff: Option<&'a HashMap<String, bool>>,
    width: Option<f32>,
    on_select: Option<SelectFn<S>>,
}

impl<'a, S: 'static> SchemaDiffTableListPanel<'a, S> {
    pub fn new(tables: &'a [String], selected_table: Option<&'a str>) -> Self {
        Self {
            tables,
            selected_table,
            table_has_diff: None,
            width: None,
            on_select: None,
        }
    }

    crate::ui::setters! {
        pub table_has_diff: Option<&'a HashMap<String, bool>>;
        pub width: f32 => Some;
    }

    crate::ui::callbacks! {
        on_select(&mut S, String);
    }

    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        let mut panel = col()
            .key("schema-diff-table-list")
            .min_w(0.0)
            .min_h(0.0)
            .fill(k.c.surface_base)
            .border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_base);
        if let Some(width) = self.width {
            panel = panel.w(width);
        }

        panel = panel.child(
            col()
                .key("schema-diff-table-list-header")
                .pl(9.0)
                .pr(9.0)
                .pt(8.0)
                .pb(8.0)
                .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
                .child(
                    k.muted_text(t("schemaDiff.tables").to_uppercase(), header_type())
                        .key("schema-diff-table-list-header-label"),
                ),
        );

        let mut list = crate::ui::layout::vertical_pane("schema-diff-table-list-rows")
            .scroll(ScrollSpec::default());
        if self.tables.is_empty() {
            list = list.child(
                crate::ui::layout::full_column("schema-diff-table-list-empty")
                    .padding(12.0)
                    .center_y()
                    .child(
                        crate::ui::typography::caption(k, t("schemaDiff.tableRequired").to_owned())
                            .key("schema-diff-table-list-empty-hint"),
                    ),
            );
        } else {
            for name in self.tables {
                list = list.child(self.table_row(name, dark));
            }
        }
        panel.child(list)
    }

    fn table_row(&self, name: &str, dark: bool) -> El {
        let k = kit(dark);
        let active = self.selected_table == Some(name);
        let has_diff = self.table_has_diff.and_then(|map| map.get(name)).copied();

        let key = format!("schema-diff-table-row-{name}");
        let mut row_el = row()
            .key(key.clone())
            .role("button")
            .w_full()
            .center_y()
            .gap(6.0)
            .pl(9.0)
            .pr(9.0)
            .pt(8.0)
            .pb(8.0)
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
            .fill(if active {
                k.c.layer_01
            } else {
                rune::Color::TRANSPARENT
            });
        if !active {
            row_el = row_el.hover(k.c.hover);
        }
        if let Some(on_select) = &self.on_select {
            let on_click = Rc::clone(on_select);
            let click_name = name.to_owned();
            let on_key = Rc::clone(on_select);
            let key_name = name.to_owned();
            row_el = row_el
                .focusable(true)
                .on_press(move |s: &mut S| on_click(s, click_name.clone()))
                .on_key(move |s: &mut S, event, tx| {
                    let activate = event.key == Key::Enter
                        || matches!(&event.key, Key::Text(text) if text == " ");
                    if !activate
                        || event.mods != Mods::default()
                        || !tx.by_keys()
                        || tx.focused() != Some(key.as_str())
                    {
                        return false;
                    }
                    if !tx.key_repeat() {
                        on_key(s, key_name.clone());
                    }
                    true
                });
        }

        row_el = row_el.child(
            text(name.to_owned())
                .font(k.ty.text_xsmall.mono())
                .color(k.c.text_base)
                .flex_width()
                .truncate(),
        );
        if has_diff == Some(true) {
            row_el = row_el.child(
                text(t("schemaDiff.colChanged").to_uppercase())
                    .font(badge_type())
                    .color(k.c.warning.fg)
                    .pl(4.5)
                    .pr(4.5)
                    .pt(1.5)
                    .pb(1.5)
                    .radius(3.0)
                    .fill(k.alpha(k.c.warning.fg, 0.15)),
            );
        } else if has_diff == Some(false) {
            row_el = row_el.child(k.muted_text(t("schemaDiff.identical").to_owned(), badge_type()));
        }
        row_el
    }
}

fn header_type() -> TextStyle {
    TextStyle::new(8.25, 600.0).lh(16.5)
}

fn badge_type() -> TextStyle {
    TextStyle::new(7.5, 500.0)
}
