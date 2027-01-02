
use crate::ui::prelude::*;
use rune::ScrollSpec;

use crate::support::data_type_colors::data_type_color;
use crate::ui::toggle::Checkbox;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportColumnPickerColumn {
    pub name: String,
    pub col_type: Option<String>,
    pub is_primary_key: bool,
    identity: Option<String>,
}

impl ExportColumnPickerColumn {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            col_type: None,
            is_primary_key: false,
            identity: None,
        }
    }

    pub(crate) fn with_identity(mut self, identity: impl Into<String>) -> Self {
        self.identity = Some(identity.into());
        self
    }

    pub fn with_type(mut self, col_type: impl Into<String>) -> Self {
        self.col_type = Some(col_type.into());
        self
    }

    pub fn primary_key(mut self) -> Self {
        self.is_primary_key = true;
        self
    }
}

pub type IsSelectedFn<S> = fn(&S, &str) -> bool;

pub type ToggleColumnFn<S> = fn(&mut S, String);

pub type PickerActionFn<S> = fn(&mut S);

pub struct ExportColumnPicker<S: 'static> {
    key: String,
    columns: Vec<ExportColumnPickerColumn>,
    is_selected: IsSelectedFn<S>,
    on_toggle: ToggleColumnFn<S>,
    on_select_all: PickerActionFn<S>,
    on_clear_all: PickerActionFn<S>,
    on_reset_default: PickerActionFn<S>,
}

impl<S: 'static> ExportColumnPicker<S> {
    pub fn new(
        columns: Vec<ExportColumnPickerColumn>,
        is_selected: IsSelectedFn<S>,
        on_toggle: ToggleColumnFn<S>,
        on_select_all: PickerActionFn<S>,
        on_clear_all: PickerActionFn<S>,
        on_reset_default: PickerActionFn<S>,
    ) -> Self {
        Self {
            key: "export-column-picker".to_string(),
            columns,
            is_selected,
            on_toggle,
            on_select_all,
            on_clear_all,
            on_reset_default,
        }
    }

    crate::ui::setters! {
        pub key: impl Into<String> => Into::into;
    }

    pub fn build(self, s: &S, dark: bool) -> El {
        let k = kit(dark);
        layout::flexible_column(self.key.clone())
            .child(self.header(&k))
            .child(self.list(s, &k, dark))
    }

    fn header(&self, k: &Kit) -> El {
        let select_all = self.on_select_all;
        let clear_all = self.on_clear_all;
        let reset_default = self.on_reset_default;
        let action = |key: String, label: &str, run: PickerActionFn<S>| {
            row()
                .key(key.clone())
                .role("button")
                .focusable(true)
                .center_y()
                .child(typography::accent_caption(k, label.to_owned()).key(format!("{key}-label")))
                .on_press(move |state: &mut S| run(state))
        };
        layout::flexible_row(format!("{}-header", self.key))
            .items_center()
            .justify_between()
            .gap(8.0)
            .mb(4.0)
            .child(
                typography::caption(k, t("export.selectColumns"))
                    .key(format!("{}-label", self.key)),
            )
            .child(
                row()
                    .gap(12.0)
                    .shrink()
                    .child(action(
                        format!("{}-select-all", self.key),
                        t("common.selectAll"),
                        select_all,
                    ))
                    .child(action(
                        format!("{}-clear-all", self.key),
                        t("common.deselectAll"),
                        clear_all,
                    ))
                    .child(action(
                        format!("{}-reset-default", self.key),
                        t("export.resetColumns"),
                        reset_default,
                    )),
            )
    }

    fn list(&self, s: &S, k: &Kit, dark: bool) -> El {
        let mut list = layout::flexible_column(format!("{}-list", self.key))
            .max_h(160.0)
            .scroll(ScrollSpec::default())
            .framed(k, k.radius.md, k.c.surface_base)
            .padding(8.0);
        for col in &self.columns {
            list = list.child(self.row(s, k, col, dark));
        }
        list
    }

    fn row(&self, s: &S, k: &Kit, col: &ExportColumnPickerColumn, dark: bool) -> El {
        let identity = col.identity.as_deref().unwrap_or(&col.name);
        let base = format!("{}-column-{identity}", self.key);
        let checked = (self.is_selected)(s, identity);
        let toggle = self.on_toggle;

        let choice = identity.to_owned();
        let checkbox = Checkbox::new(format!("{base}-checkbox"), checked)
            .labelled_by(format!("{base}-name"))
            .on_toggle(move |state: &mut S| toggle(state, choice.clone()))
            .build(k);

        let toggle_name = identity.to_owned();
        let mut row_el = layout::aligned_row(base.clone(), 8.0)
            .px(4.0)
            .py(2.0)
            .radius(k.radius.sm)
            .hover(k.c.hover)
            .child(checkbox)
            .child(
                typography::caption(k, col.name.clone())
                    .key(format!("{base}-name"))
                    .on_press(move |state: &mut S| toggle(state, toggle_name.clone())),
            );
        if col.is_primary_key {
            row_el = row_el.child(
                row()
                    .key(format!("{base}-pk"))
                    .px(4.0)
                    .py(1.0)
                    .radius(4.0)
                    .fill(k.alpha(k.c.bg_accent, 0.15))
                    .child(
                        k.accent_text("PK", TextStyle::new(10.0, 500.0))
                            .key(format!("{base}-pk-text")),
                    ),
            );
        }
        row_el.push_some(col.col_type.as_ref(), |col_type| {
            text(col_type.clone())
                .key(format!("{base}-type"))
                .font(TextStyle::new(10.0, 400.0))
                .color(data_type_color(Some(col_type), None, dark))
        });
        row_el
    }
}
