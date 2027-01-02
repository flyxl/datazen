
use crate::ui::prelude::*;
use std::rc::Rc;

use rune::el;

use super::chart_canvas::{ChartConfig, ChartType, ALL_CHART_TYPES};
use crate::icons::{
    ICON_CHART_COLUMN, ICON_CHART_LINE, ICON_CHART_PIE, ICON_CHART_SCATTER, ICON_DOWNLOAD,
    ICON_MAXIMIZE_2, ICON_TRENDING_UP, ICON_WORKSPACE,
};

use crate::ui::menu::{Item, Menu, Placement};
use crate::ui::toggle::Checkbox;

pub const ROOT_KEY: &str = "chart-toolbar";
pub const TYPE_GROUP_KEY: &str = "chart-type-group";
pub const SEP_TYPES_KEY: &str = "chart-toolbar-sep-types";
pub const SEP_SPLIT_KEY: &str = "chart-toolbar-sep-split";
pub const SPLIT_KEY: &str = "chart-toolbar-split";
pub const SPACER_KEY: &str = "chart-toolbar-spacer";
pub const EXPAND_KEY: &str = "chart-toolbar-expand";
pub const EXPORT_KEY: &str = "chart-export";
pub const EXPORT_BUTTON_KEY: &str = "chart-export-button";

const SHELL_GAP: f32 = 4.0;
const SHELL_PAD_X: f32 = 8.0;
const SHELL_PAD_Y: f32 = 4.0;
const GROUP_GAP: f32 = 2.0;
const GROUP_PAD: f32 = 2.0;
const BUTTON_PAD_X: f32 = 8.0;
const BUTTON_PAD_Y: f32 = 4.0;
const ICON_SIZE: f32 = 14.0;
const SEP_H: f32 = 16.0;
const SEP_W: f32 = 1.0;
const SEP_MX: f32 = 4.0;
const TOGGLE_ML: f32 = 8.0;
const EXPORT_MENU_W: f32 = 128.0;
const EXPORT_GUTTER: f32 = 4.0;

fn chart_type_icon(chart_type: ChartType) -> &'static rune::Icon {
    match chart_type {
        ChartType::Bar => &ICON_CHART_COLUMN,
        ChartType::Line => &ICON_CHART_LINE,
        ChartType::Pie => &ICON_CHART_PIE,
        ChartType::Scatter => &ICON_CHART_SCATTER,
        ChartType::Area => &ICON_TRENDING_UP,
    }
}

fn chart_type_label_key(chart_type: ChartType) -> &'static str {
    match chart_type {
        ChartType::Bar => "chart.type.bar",
        ChartType::Line => "chart.type.line",
        ChartType::Pie => "chart.type.pie",
        ChartType::Scatter => "chart.type.scatter",
        ChartType::Area => "chart.type.area",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportFormat {
    Png,
    Svg,
}

impl ExportFormat {
    pub fn menu_label(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Svg => "SVG",
        }
    }
}

type ExportFn<S> = Rc<dyn Fn(&mut S, &mut rune::Tx, ExportFormat)>;

pub struct ChartToolbar<'a, S: 'static> {
    config: &'a ChartConfig,
    split_view: bool,
    export_open: bool,
    show_export: bool,
    on_export: Option<ExportFn<S>>,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for ChartToolbar<'_, S> {
        on_change(&mut S, ChartConfig);
        on_expand(&mut S);
        on_toggle_split(&mut S);
        on_export_toggle(&mut S);
        on_export_close(&mut S);
    }
}

impl<'a, S: 'static> ChartToolbar<'a, S> {
    pub fn new(config: &'a ChartConfig) -> Self {
        Self {
            config,
            split_view: false,
            export_open: false,
            show_export: true,
            callbacks: Default::default(),
            on_export: None,
        }
    }

    crate::ui::setters! {
        pub split_view: bool;
        pub export_open: bool;
        pub(super) show_export: bool;
    }

    pub fn on_export(mut self, f: impl Fn(&mut S, ExportFormat) + 'static) -> Self {
        self.on_export = Some(Rc::new(move |state, _, format| f(state, format)));
        self
    }

    pub fn on_export_tx(
        mut self,
        f: impl Fn(&mut S, &mut rune::Tx, ExportFormat) + 'static,
    ) -> Self {
        self.on_export = Some(Rc::new(f));
        self
    }

    pub fn build(self, dark: bool, layer: &mut Vec<El>) -> El {
        let k = kit(dark);
        let c = &k.c;
        let config = self.config;

        let mut group = crate::ui::layout::control_group(TYPE_GROUP_KEY, GROUP_GAP)
            .padding(GROUP_PAD)
            .radius(k.radius.md)
            .fill(c.layer_02);
        for chart_type in ALL_CHART_TYPES {
            group = group.child(self.type_button(k, chart_type));
        }

        let mut bar = crate::ui::layout::flexible_row(ROOT_KEY)
            .items_center()
            .gap(SHELL_GAP)
            .px(SHELL_PAD_X)
            .py(SHELL_PAD_Y)
            .border_sides([0.0, 0.0, 1.0, 0.0], c.border_base)
            .fill(c.layer_01)
            .child(group)
            .child(separator(SEP_TYPES_KEY, c.border_base));

        bar = bar.child(self.display_toggle(
            k,
            "chart-toolbar-legend",
            t("chart.legend"),
            config.show_legend,
            Toggle::Legend,
        ));
        bar = bar.child(
            self.display_toggle(
                k,
                "chart-toolbar-grid",
                t("chart.grid"),
                config.show_grid,
                Toggle::Grid,
            )
            .ml(TOGGLE_ML),
        );
        bar = bar.child(
            self.display_toggle(
                k,
                "chart-toolbar-values",
                t("chart.values"),
                config.show_values,
                Toggle::Values,
            )
            .ml(TOGGLE_ML),
        );

        if self.callbacks.on_toggle_split.is_some() && config.y_axes.len() > 1 {
            bar = bar
                .child(separator(SEP_SPLIT_KEY, c.border_base))
                .child(self.split_button(k));
        }

        bar = bar.child(el().key(SPACER_KEY).flex_width());

        if let Some(on_expand) = self.callbacks.on_expand.as_ref() {
            let on_expand = Rc::clone(on_expand);
            bar = bar.child(
                icon_button(k, EXPAND_KEY, t("chart.expand"), &ICON_MAXIMIZE_2)
                    .on_press(move |s: &mut S| on_expand(s)),
            );
        }

        if !self.show_export {
            return bar;
        }
        let mut menu = Menu::<S>::new(EXPORT_KEY)
            .trigger(self.export_trigger(k))
            .open(self.export_open)
            .placement(Placement::BottomEnd)
            .standard(true)
            .min_width(EXPORT_MENU_W)
            .gutter(EXPORT_GUTTER);
        for format in [ExportFormat::Png, ExportFormat::Svg] {
            let on_export = self.on_export.clone();
            menu = menu.item(
                Item::new(format.menu_label()).on_select_tx(move |s: &mut S, tx| {
                    if let Some(on_export) = &on_export {
                        on_export(s, tx, format);
                    }
                }),
            );
        }
        if let Some(on_close) = self.callbacks.on_export_close.as_ref() {
            let on_close = Rc::clone(on_close);
            menu = menu.on_close(move |s: &mut S| on_close(s));
        }
        bar.child(menu.build(k, layer))
    }

    fn type_button(&self, k: &Kit, chart_type: ChartType) -> El {
        let c = &k.c;
        let label = t(chart_type_label_key(chart_type));
        let selected = self.config.chart_type == chart_type;

        let mut glyph = icon(chart_type_icon(chart_type), ICON_SIZE)
            .key(format!("chart-type-{}-icon", chart_type.as_str()))
            .color(if selected {
                c.text_accent
            } else {
                c.text_muted
            });
        let mut button =
            crate::ui::button::hinted_action(format!("chart-type-{}", chart_type.as_str()), label)
                .items_center()
                .px(BUTTON_PAD_X)
                .py(BUTTON_PAD_Y)
                .radius(crate::ui::BUTTON_RADIUS)
                .focus_ring(2.0, 2.0, c.border_focus);

        if selected {
            button = button.fill(k.alpha(c.bg_accent, 0.2));
        } else {
            button = button.hover_group();
            glyph = glyph.group_color(c.text_weak);
        }
        button = button.child(glyph);

        if let Some(on_change) = self.callbacks.on_change.as_ref() {
            let on_change = Rc::clone(on_change);
            let mut new_config = self.config.clone();
            new_config.chart_type = chart_type;
            button = button.on_press(move |s: &mut S| on_change(s, new_config.clone()));
        }
        button
    }

    fn display_toggle(&self, k: &Kit, key: &str, label: &str, checked: bool, which: Toggle) -> El {
        let mut checkbox = Checkbox::new(key, checked).label(label);
        if let Some(on_change) = self.callbacks.on_change.as_ref() {
            let on_change = Rc::clone(on_change);
            let base = self.config.clone();
            checkbox = checkbox.on_toggle(move |s: &mut S| {
                let mut new_config = base.clone();
                which.apply(&mut new_config);
                on_change(s, new_config);
            });
        }
        checkbox.build(k)
    }

    fn split_button(&self, k: &Kit) -> El {
        let c = &k.c;
        let label = t("chart.splitView");
        let selected = self.split_view;

        let mut glyph = icon(&ICON_WORKSPACE, ICON_SIZE)
            .key(format!("{SPLIT_KEY}-icon"))
            .color(if selected {
                c.text_accent
            } else {
                c.text_muted
            });
        let mut button = crate::ui::button::hinted_action(SPLIT_KEY, label)
            .items_center()
            .gap(4.0)
            .px(BUTTON_PAD_X)
            .py(BUTTON_PAD_Y)
            .radius(crate::ui::BUTTON_RADIUS)
            .focus_ring(2.0, 2.0, c.border_focus);

        if selected {
            button = button.fill(k.alpha(c.bg_accent, 0.2));
        } else {
            button = button.hover_group().hover(c.hover);
            glyph = glyph.group_color(c.text_weak);
        }
        button = button.child(glyph);

        button = button.on_optional_press(&self.callbacks.on_toggle_split);
        button
    }

    fn export_trigger(&self, k: &Kit) -> El {
        let c = &k.c;
        let label = t("chart.export");
        let trigger = crate::ui::button::hinted_action(EXPORT_BUTTON_KEY, label)
            .items_center()
            .gap(4.0)
            .px(BUTTON_PAD_X)
            .py(BUTTON_PAD_Y)
            .radius(crate::ui::BUTTON_RADIUS)
            .focus_ring(2.0, 2.0, c.border_focus)
            .hover_group()
            .hover(c.hover)
            .child(
                icon(&ICON_DOWNLOAD, ICON_SIZE)
                    .key(format!("{EXPORT_BUTTON_KEY}-icon"))
                    .color(c.text_muted)
                    .group_color(c.text_weak),
            )
            .child(
                text(label)
                    .key(format!("{EXPORT_BUTTON_KEY}-label"))
                    .font(k.ty.text_xsmall)
                    .color(c.text_muted)
                    .group_color(c.text_weak),
            )
            .on_optional_press(&self.callbacks.on_export_toggle);
        trigger
    }
}

#[derive(Clone, Copy)]
enum Toggle {
    Legend,
    Grid,
    Values,
}

impl Toggle {
    fn apply(self, config: &mut ChartConfig) {
        match self {
            Self::Legend => config.show_legend = !config.show_legend,
            Self::Grid => config.show_grid = !config.show_grid,
            Self::Values => config.show_values = !config.show_values,
        }
    }
}

fn separator(key: &str, color: rune::Color) -> El {
    el().key(key)
        .ml(SEP_MX)
        .mr(SEP_MX)
        .h(SEP_H)
        .w(SEP_W)
        .fill(color)
        .a11y_hidden()
}

fn icon_button(k: &Kit, key: &str, label: &str, glyph: &'static rune::Icon) -> El {
    let c = &k.c;
    crate::ui::button::hinted_action(key, label)
        .items_center()
        .px(BUTTON_PAD_X)
        .py(BUTTON_PAD_Y)
        .radius(crate::ui::BUTTON_RADIUS)
        .focus_ring(2.0, 2.0, c.border_focus)
        .hover_group()
        .hover(c.hover)
        .child(
            icon(glyph, ICON_SIZE)
                .key(format!("{key}-icon"))
                .color(c.text_muted)
                .group_color(c.text_weak),
        )
}
