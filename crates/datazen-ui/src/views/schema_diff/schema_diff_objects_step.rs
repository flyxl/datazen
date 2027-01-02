
use crate::ui::prelude::*;
use std::rc::Rc;

use crate::ui::spinner::{Spinner, SpinnerSize, SpinnerTone};
use crate::ui::toggle::Checkbox;
use crate::views::schema_diff::schema_diff_table_names::{
    SchemaDiffTablePickVm, TablePickOriginVm,
};

type ToggleFn<S> = Rc<dyn Fn(&mut S) + 'static>;
type NameFn<S> = Rc<dyn Fn(&mut S, String) + 'static>;

pub struct SchemaDiffObjectsStep<'a, S: 'static> {
    loading: bool,
    tables: &'a [SchemaDiffTablePickVm],
    on_toggle: Option<NameFn<S>>,
    on_select_all: Option<ToggleFn<S>>,
    on_select_none: Option<ToggleFn<S>>,
}

impl<'a, S: 'static> SchemaDiffObjectsStep<'a, S> {
    pub fn new(loading: bool, tables: &'a [SchemaDiffTablePickVm]) -> Self {
        Self {
            loading,
            tables,
            on_toggle: None,
            on_select_all: None,
            on_select_none: None,
        }
    }

    crate::ui::callbacks! {
        on_toggle(&mut S, String);
        on_select_all(&mut S);
        on_select_none(&mut S);
    }

    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);

        if self.loading {
            return layout::full_row("schema-diff-objects-panel")
                .py(48.0)
                .justify_center()
                .child(
                    Spinner::new("schema-diff-objects-spinner")
                        .size(SpinnerSize::Xxl)
                        .tone(SpinnerTone::Accent)
                        .build(dark),
                );
        }

        if self.tables.is_empty() {
            return layout::full_column("schema-diff-objects-panel")
                .px(16.0)
                .py(32.0)
                .center_y()
                .radius(8.0)
                .border(1.0, k.c.border_base)
                .fill(k.c.layer_01)
                .child(
                    k.muted_text(t("schemaDiff.noTablesFound").to_owned(), type_sm())
                        .key("schema-diff-objects-empty"),
                );
        }

        let enabled_count = self.tables.iter().filter(|row| row.enabled).count();
        let mut panel = layout::stack("schema-diff-objects-panel", 12.0)
            .child(self.header_row(dark, enabled_count));

        let mut list = layout::full_column("schema-diff-objects-list")
            .radius(8.0)
            .border(1.0, k.c.border_base)
            .fill(k.c.layer_01);
        for (index, row) in self.tables.iter().enumerate() {
            list = list.child(self.table_row(index, row, dark));
        }
        panel = panel.child(list);
        panel
    }

    fn header_row(&self, dark: bool, enabled_count: usize) -> El {
        let k = kit(dark);
        let header = layout::full_row("schema-diff-objects-header")
            .center_y()
            .justify_between()
            .flex_wrap()
            .gap(8.0)
            .child(
                k.muted_text(
                    t("schemaDiff.objectsSelected")
                        .replace("{count}", &enabled_count.to_string())
                        .replace("{total}", &self.tables.len().to_string()),
                    type_sm(),
                )
                .key("schema-diff-objects-count"),
            );

        let mut buttons = row().key("schema-diff-objects-header-buttons").gap(8.0);
        for (key, label, callback) in [
            (
                "schema-diff-objects-select-all",
                "common.selectAll",
                self.on_select_all.clone(),
            ),
            (
                "schema-diff-objects-select-none",
                "common.deselectAll",
                self.on_select_none.clone(),
            ),
        ] {
            let button = row().key(key).role("button").child(
                k.accent_text(t(label), type_xs())
                    .key(format!("{key}-label")),
            );
            let button = match callback {
                Some(callback) => {
                    let press = move |state: &mut S, _: &mut rune::Tx| callback(state);
                    crate::ui::dialog::on_activate(button.focusable(true), key.to_owned(), press)
                }
                None => button,
            };
            buttons = buttons.child(button);
        }
        header.child(buttons)
    }

    fn table_row(&self, index: usize, pick: &SchemaDiffTablePickVm, dark: bool) -> El {
        let k = kit(dark);
        let mut row_el = layout::aligned_row(format!("schema-diff-table-row-{}", pick.name), 8.0)
            .pl(12.0)
            .pr(12.0)
            .pt(5.0)
            .pb(5.0)
            .font(type_sm());
        if index > 0 {
            row_el = row_el.border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_base);
        }

        let mut checkbox = Checkbox::new(
            format!("schema-diff-table-check-{}", pick.name),
            pick.enabled,
        );
        if let Some(on_toggle) = &self.on_toggle {
            let on_toggle = Rc::clone(on_toggle);
            let name = pick.name.clone();
            checkbox = checkbox.on_toggle(move |s: &mut S| on_toggle(s, name.clone()));
        }
        row_el = row_el
            .child(checkbox.build(k))
            .child(
                text(pick.name.clone())
                    .key(format!("schema-diff-table-name-{}", pick.name))
                    .font(type_xs().mono())
                    .color(k.c.text_base)
                    .flex_width()
                    .truncate(),
            )
            .child(origin_badge(&pick.name, pick.origin, dark));
        row_el
    }
}

fn origin_badge(name: &str, origin: TablePickOriginVm, dark: bool) -> El {
    let k = kit(dark);
    let (key, color) = match origin {
        TablePickOriginVm::TargetOnly => ("schemaDiff.targetOnly", k.c.danger.fg),
        TablePickOriginVm::SourceOnly => ("schemaDiff.sourceOnly", k.c.text_muted),
        TablePickOriginVm::Both => ("schemaDiff.sourceAndTarget", k.c.text_muted),
    };
    text(t(key).to_uppercase())
        .key(format!("schema-diff-table-origin-{name}"))
        .font(badge_type())
        .color(color)
}

fn badge_type() -> TextStyle {
    TextStyle::new(10.0, 500.0).lh(15.0)
}

fn type_sm() -> TextStyle {
    crate::ui::typography::BODY
}

fn type_xs() -> TextStyle {
    crate::ui::typography::SMALL
}
