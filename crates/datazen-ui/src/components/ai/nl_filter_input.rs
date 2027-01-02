
use crate::ui::prelude::*;
use std::collections::HashSet;
use std::rc::Rc;

use crate::hooks::use_ai_keyboard::AiKeyboardInput;
use crate::icons::{ICON_SPARKLES, ICON_X};
use crate::table_data_connection_state::ColumnSchema;
use crate::ui::banner::{Banner, BannerVariant};
use crate::ui::spinner::{Spinner, SpinnerSize};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilterCondition {
    pub column: String,
    pub operator: String,
    pub value: String,
}

#[derive(Clone, Debug, Default)]
pub struct NlFilterInputVm<'a> {
    pub is_configured: bool,
    pub input: &'a str,
    pub is_parsing: bool,
    pub parsed_count: Option<usize>,
    pub parse_error: Option<&'a str>,
    pub expanded: bool,
    pub validation_error: Option<&'a str>,
}

pub fn table_changed() -> NlFilterReset {
    NlFilterReset {
        clear_nl_filter: true,
        clear_validation_error: true,
        collapse: true,
        rearm_abort: true,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NlFilterReset {
    pub clear_nl_filter: bool,
    pub clear_validation_error: bool,
    pub collapse: bool,
    pub rearm_abort: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ParsedFilterOutcome {
    Stale,
    UnknownColumns(Vec<String>),
    Apply(Vec<FilterCondition>),
}

pub fn parsed_filter_outcome(
    filters: &[FilterCondition],
    columns: &[ColumnSchema],
    context_table: Option<&str>,
    context_db_session_id: Option<&str>,
    target_table: &str,
    target_db_session_id: &str,
) -> ParsedFilterOutcome {
    if context_table != Some(target_table) || context_db_session_id != Some(target_db_session_id) {
        return ParsedFilterOutcome::Stale;
    }
    if filters.is_empty() {
        return ParsedFilterOutcome::Apply(Vec::new());
    }
    if !columns.is_empty() {
        let known: HashSet<String> = columns
            .iter()
            .map(|column| column.name.to_lowercase())
            .collect();
        let mut seen: HashSet<String> = HashSet::new();
        let mut unknown: Vec<String> = Vec::new();
        for filter in filters {
            let column = filter.column.trim();
            if !column.is_empty()
                && !known.contains(&column.to_lowercase())
                && seen.insert(column.to_owned())
            {
                unknown.push(column.to_owned());
            }
        }
        if !unknown.is_empty() {
            return ParsedFilterOutcome::UnknownColumns(unknown);
        }
    }
    ParsedFilterOutcome::Apply(filters.to_vec())
}

pub fn unknown_columns_message(unknown: &[String]) -> String {
    t("smartFilter.invalidColumns").replace("{columns}", &unknown.join(", "))
}

pub struct NlFilterInput<'a, S: 'static> {
    vm: &'a NlFilterInputVm<'a>,
    input_edit: Option<&'a rune::TextEdit>,
    keyboard: Option<&'a AiKeyboardInput>,
    dark: bool,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for NlFilterInput<'_, S> {
        on_input_edit(&mut S) -> &mut rune::TextEdit;
        on_key(&mut S, rune::Key, bool);
        on_composition_start(&mut S);
        on_composition_end(&mut S);
        on_expand(&mut S);
        on_parse(&mut S);
        on_clear(&mut S);
        on_open_ai_settings(&mut S);
    }
}

impl<'a, S: 'static> NlFilterInput<'a, S> {
    pub fn new(vm: &'a NlFilterInputVm<'a>) -> Self {
        Self {
            vm,
            input_edit: None,
            keyboard: None,
            dark: true,
            callbacks: Default::default(),
        }
    }

    crate::ui::setters! {
        pub input_edit: &'a rune::TextEdit => Some;
        pub keyboard: &'a AiKeyboardInput => Some;
        pub dark: bool;
    }

    pub fn build(self, k: &Kit) -> El {
        let vm = self.vm;
        if !vm.is_configured {
            return self.not_configured(k);
        }
        if !vm.expanded {
            return self.collapsed_toggle(k);
        }
        let mut root = crate::ui::layout::split_column("nl-filter-input")
            .gap(4.0)
            .child(self.input_row(k));
        if let Some(banner) = Banner::new(
            "nl-filter-input-error",
            vm.parse_error.unwrap_or_default(),
        )
        .variant(BannerVariant::Plain)
        .build(k)
        {
            root = root.child(col().pl(36.0).child(banner));
        }
        root.push_some(vm.validation_error, |warning| {
            k.warning_text(warning, k.ty.text_xsmall)
                .key("nl-filter-input-validation")
                .role("alert")
                .wrap()
                .min_w(0.0)
        });
        match vm.parsed_count {
            Some(0) => root = root.child(
                typography::caption(k, t("smartFilter.noFilters")).key("nl-filter-input-empty"),
            ),
            Some(count) if vm.validation_error.is_none() => {
                let word = t("smartFilter.parsed").replace("{count}", &count.to_string());
                root = root.child(
                    k.success_text(word, k.ty.text_xsmall)
                        .key("nl-filter-input-parsed")
                        .role("status")
                        .pl(36.0)
                        .wrap()
                        .min_w(0.0),
                );
            }
            _ => {}
        }
        root
    }

    fn not_configured(&self, k: &Kit) -> El {
        let word = t("common.aiNotConfigured");
        let mut button = button::regular(word, ButtonVariant::Ghost)
            .icon(&ICON_SPARKLES)
            .help(t("common.aiNotConfigured"));
        if let Some(on_open) = &self.callbacks.on_open_ai_settings {
            let action = Rc::clone(on_open);
            button = button.on_press(move |s: &mut S| action(s));
        }
        row()
            .key("nl-filter-not-configured")
            .shrink()
            .h(28.0)
            .items_center()
            .gap(4.0)
            .px(6.0)
            .child(button.build(k))
    }

    fn collapsed_toggle(&self, k: &Kit) -> El {
        let label = t("smartFilter.title");
        let mut toggle = crate::ui::button::hinted_action("smart-filter-toggle", label)
            .size(28.0, 28.0)
            .center()
            .radius(crate::ui::BUTTON_RADIUS)
            .hover(k.c.surface_raised)
            .focus_ring(2.0, 1.0, k.c.border_focus)
            .child(rune::icon(&ICON_SPARKLES, 14.0).color(k.c.text_faint));
        if let Some(on_expand) = &self.callbacks.on_expand {
            let action = Rc::clone(on_expand);
            let expand = move |s: &mut S, _: &mut rune::Tx| action(s);
            toggle = crate::ui::dialog::on_activate(toggle, "smart-filter-toggle".into(), expand);
        }
        toggle
    }

    fn input_row(&self, k: &Kit) -> El {
        let vm = self.vm;
        let mut line = crate::ui::layout::full_row("nl-filter-input-row")
            .h(28.0)
            .min_w(0.0)
            .items_center()
            .gap(8.0)
            .child(
                row()
                    .key("nl-filter-input-glyph")
                    .size(28.0, 28.0)
                    .center()
                    .child(rune::icon(&ICON_SPARKLES, 14.0).color(k.c.text_accent)),
            );

        let input_el = match self.input_edit {
            Some(edit) => {
                let mut field =
                    crate::ui::field::TextField::standard("nl-filter-input-field", edit)
                        .pad_x(0.0)
                        .placeholder(t("smartFilter.placeholder"))
                        .disabled(vm.is_parsing);
                if let Some(on_input_edit) = &self.callbacks.on_input_edit {
                    let accessor = Rc::clone(on_input_edit);
                    field = field.on_edit(move |s: &mut S| accessor(s));
                }
                if let Some(on_parse) = &self.callbacks.on_parse {
                    let action = Rc::clone(on_parse);
                    field = field.on_submit(move |s: &mut S, _| action(s));
                }
                field.build(self.dark)
            }
            None => typography::body(k, vm.input)
                .key("nl-filter-input-field")
                .flex_width()
                .truncate(),
        };
        line = line.child(crate::ui::layout::split_column("nl-filter-input-slot").child(input_el));

        if vm.is_parsing {
            line = line.child(
                row()
                    .key("nl-filter-input-parsing")
                    .shrink()
                    .items_center()
                    .gap(4.0)
                    .child(
                        Spinner::new("nl-filter-input-spinner")
                            .size(SpinnerSize::Sm)
                            .build(self.dark),
                    )
                    .child(typography::caption(k, t("smartFilter.parsing"))),
            );
        } else {
            let label = t("smartFilter.parse");
            let disabled = vm.input.trim().is_empty();
            let key = "nl-filter-input-parse";
            let mut parse = row()
                .key(key)
                .role("button")
                .label(label)
                .h(20.0)
                .px(8.0)
                .center_y()
                .radius(crate::ui::BUTTON_RADIUS)
                .min_w(0.0)
                .fill(k.c.bg_accent)
                .hover(k.c.submit_hover)
                .disabled(disabled)
                .focusable(!disabled)
                .opacity(if disabled { 0.5 } else { 1.0 })
                .focus_ring(2.0, 1.0, k.c.border_focus)
                .child(styled_text(label, k.ty.text_xsmall, k.c.submit_fg));
            if let Some(on_parse) = &self.callbacks.on_parse {
                if !disabled {
                    let action = Rc::clone(on_parse);
                    let run = move |s: &mut S, _: &mut rune::Tx| action(s);
                    parse = crate::ui::dialog::on_activate(parse, key.into(), run);
                }
            }
            line = line.child(parse);
        }

        let label = t("smartFilter.clear");
        let mut clear = crate::ui::button::hinted_action("nl-filter-input-clear", label)
            .radius(crate::ui::BUTTON_RADIUS)
            .size(22.0, 28.0)
            .center()
            .focus_ring(2.0, 1.0, k.c.border_focus)
            .hover(k.c.surface_raised)
            .child(rune::icon(&ICON_X, 14.0).color(k.c.text_faint));
        if let Some(on_clear) = &self.callbacks.on_clear {
            let action = Rc::clone(on_clear);
            clear = clear.on_press(move |s: &mut S| action(s));
        }
        line.child(clear)
    }
}
