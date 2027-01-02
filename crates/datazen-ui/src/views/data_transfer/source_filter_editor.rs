

use crate::ui::prelude::*;
use std::rc::Rc;

use rune::TextEdit;

use crate::table_data_connection_state::{FilterCondition, FilterLogic};
use crate::ui::select::Select;
use crate::views::TransferRecordset;

pub const OPERATORS: [&str; 10] = [
    "eq",
    "ne",
    "gt",
    "lt",
    "gte",
    "lte",
    "like",
    "in",
    "isNull",
    "isNotNull",
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StructuredSourceFilter {
    pub filters: Vec<FilterCondition>,
    pub logic: Option<FilterLogic>,
    pub recordset: Option<TransferRecordset>,
}

fn value_for_operator_change(
    condition: &FilterCondition,
    operator: &str,
) -> Option<serde_json::Value> {
    if operator == "isNull" || operator == "isNotNull" {
        None
    } else {
        Some(
            condition
                .value
                .clone()
                .unwrap_or(serde_json::Value::String(String::new())),
        )
    }
}

pub struct ValueDrafts<S: 'static> {
    pub edits: Vec<TextEdit>,
    pub bind: Rc<dyn for<'b> Fn(&'b mut S, usize) -> &'b mut TextEdit>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceFilterSelect {
    Logic,
    Column(usize),
    Operator(usize),
}

pub struct SourceFilterEditor<S: 'static> {
    columns: Vec<String>,
    filter: Option<StructuredSourceFilter>,
    disabled: bool,
    open: Option<SourceFilterSelect>,
    on_toggle: Option<Rc<dyn Fn(&mut S, SourceFilterSelect)>>,
    on_close: Option<Rc<dyn Fn(&mut S)>>,
    on_change: Option<Rc<dyn Fn(&mut S, Option<StructuredSourceFilter>)>>,
    value_drafts: Option<ValueDrafts<S>>,
}

impl<S: 'static> SourceFilterEditor<S> {
    pub fn new(columns: Vec<String>, filter: Option<StructuredSourceFilter>) -> Self {
        Self {
            columns,
            filter,
            disabled: false,
            open: None,
            on_toggle: None,
            on_close: None,
            on_change: None,
            value_drafts: None,
        }
    }

    crate::ui::setters! {
        pub open: Option<SourceFilterSelect>;
        pub disabled: bool;
    }

    crate::ui::callbacks! {
        on_toggle(&mut S, SourceFilterSelect);
        on_close(&mut S);
        on_change(&mut S, Option<StructuredSourceFilter>);
    }

    crate::ui::setters! {
        pub value_drafts: ValueDrafts<S> => Some;
    }

    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        let mut layer = Vec::new();
        let root = self.build_inner(dark, &k, &mut layer);
        rune_kit::root(root, layer)
    }

    pub fn build_inner(self, dark: bool, k: &Kit, layer: &mut Vec<El>) -> El {
        let conditions = self
            .filter
            .as_ref()
            .map(|f| f.filters.clone())
            .unwrap_or_default();
        let mut root = crate::ui::layout::stack("data-transfer-source-filter", 8.0)
            .framed(k, k.radius.lg, k.c.surface_weak)
            .padding(12.0)
            .child(self.header(k));
        root.push_if(conditions.len() > 1, || {
            self.logic_row(k, layer, &conditions)
        });
        if conditions.is_empty() {
            root = root.child(
                typography::caption(k, t("transfer.mapping.noSourceFilter"))
                    .key("data-transfer-source-filter-empty"),
            );
        } else {
            let mut rows = col().key("data-transfer-source-filter-rows").gap(4.0);
            for (index, condition) in conditions.iter().enumerate() {
                rows = rows.child(self.condition_row(dark, k, layer, index, condition));
            }
            root = root.child(rows);
        }
        root
    }

    fn header(&self, k: &Kit) -> El {
        let key = "data-transfer-source-filter-add";
        let add = button::small(t("transfer.mapping.addFilter"), ButtonVariant::Ghost)
            .disabled(self.disabled || self.columns.is_empty());
        let add = if let Some(column) = self.columns.first().cloned().filter(|_| !self.disabled) {
            let filter = self.filter.clone();
            let on_change = self.on_change.clone();
            let action = move |s: &mut S, _: &mut Tx| {
                let mut conditions = filter
                    .as_ref()
                    .map(|f| f.filters.clone())
                    .unwrap_or_default();
                conditions.push(FilterCondition {
                    column: column.clone(),
                    operator: "eq".to_owned(),
                    value: Some(serde_json::Value::String(String::new())),
                    connector: None,
                });
                apply_change(on_change.as_ref(), s, &filter, conditions);
            };
            crate::ui::dialog::focused_enter(
                add.on_press(action.clone()).build_keyed(k, key),
                key.to_owned(),
                action,
            )
        } else {
            add.build_keyed(k, key)
        };
        crate::ui::layout::full_row("data-transfer-source-filter-header")
            .items_center()
            .justify_between()
            .gap(8.0)
            .child(
                col()
                    .key("data-transfer-source-filter-title")
                    .w(0.0)
                    .flex_width()
                    .child(typography::body(k, t("transfer.mapping.sourceFilter")))
                    .child(typography::caption(k, t("transfer.mapping.sourceFilterHint")).wrap()),
            )
            .child(add)
    }

    fn logic_row(&self, k: &Kit, layer: &mut Vec<El>, conditions: &[FilterCondition]) -> El {
        let and_label = t("transfer.mapping.filterAll");
        let or_label = t("transfer.mapping.filterAny");
        let current = match self.filter.as_ref().and_then(|f| f.logic) {
            Some(FilterLogic::Or) => or_label,
            _ => and_label,
        };
        let options = vec![and_label.to_owned(), or_label.to_owned()];
        let option_refs: Vec<&str> = options.iter().map(String::as_str).collect();
        let mut select = Select::new("data-transfer-source-filter-logic", &option_refs)
            .width(112.0)
            .disabled(self.disabled)
            .open(self.open == Some(SourceFilterSelect::Logic))
            .current(Some(current));
        if let Some(on_toggle) = &self.on_toggle {
            let on_toggle = on_toggle.clone();
            select = select.on_toggle(move |s: &mut S| on_toggle(s, SourceFilterSelect::Logic));
        }
        if let Some(on_close) = &self.on_close {
            let on_close = on_close.clone();
            select = select.on_close(move |s: &mut S| on_close(s));
        }
        if let Some(on_change) = &self.on_change {
            let filter = self.filter.clone();
            let conditions = conditions.to_vec();
            let on_change = on_change.clone();
            select = select.on_choose(move |s: &mut S, value: &str, _tx: &mut Tx| {
                let logic = if value == or_label {
                    FilterLogic::Or
                } else {
                    FilterLogic::And
                };
                if let Some(filter) = &filter {
                    on_change(
                        s,
                        Some(StructuredSourceFilter {
                            filters: conditions.clone(),
                            logic: Some(logic),
                            recordset: filter.recordset.clone(),
                        }),
                    );
                }
            });
        }
        crate::ui::layout::control_group("data-transfer-source-filter-logic-row", 8.0)
            .child(typography::caption(k, t("transfer.mapping.filterLogic")))
            .child(select.build(k, layer))
    }

    fn condition_row(
        &self,
        dark: bool,
        k: &Kit,
        layer: &mut Vec<El>,
        index: usize,
        condition: &FilterCondition,
    ) -> El {
        let base = format!("data-transfer-source-filter-row-{index}");
        let mut row_el = row().key(base.clone()).flex_wrap().items_center().gap(4.0);

        let column_refs: Vec<&str> = self.columns.iter().map(String::as_str).collect();
        let mut column_select = Select::new(format!("{base}-column"), &column_refs)
            .width(128.0)
            .disabled(self.disabled)
            .open(self.open == Some(SourceFilterSelect::Column(index)))
            .current(Some(condition.column.as_str()));
        if let Some(on_toggle) = &self.on_toggle {
            let on_toggle = on_toggle.clone();
            let slot = SourceFilterSelect::Column(index);
            column_select = column_select.on_toggle(move |s: &mut S| on_toggle(s, slot));
        }
        if let Some(on_close) = &self.on_close {
            let on_close = on_close.clone();
            column_select = column_select.on_close(move |s: &mut S| on_close(s));
        }
        if let Some(on_change) = &self.on_change {
            let filter = self.filter.clone();
            let on_change = on_change.clone();
            column_select = column_select.on_choose(move |s: &mut S, value: &str, _tx: &mut Tx| {
                let mut next = filter
                    .as_ref()
                    .map(|f| f.filters.clone())
                    .unwrap_or_default();
                if let Some(slot) = next.get_mut(index) {
                    slot.column = value.to_owned();
                }
                apply_change(Some(&on_change), s, &filter, next);
            });
        }
        row_el = row_el.child(column_select.build(k, layer));

        let operator_labels: Vec<String> = OPERATORS
            .iter()
            .map(|operator| t(&format!("filter.{operator}")).to_owned())
            .collect();
        let operator_refs: Vec<&str> = operator_labels.iter().map(String::as_str).collect();
        let current_label = OPERATORS
            .iter()
            .zip(operator_labels.iter())
            .find(|(operator, _)| **operator == condition.operator)
            .map(|(_, label)| label.as_str())
            .unwrap_or("");
        let mut operator_select = Select::new(format!("{base}-operator"), &operator_refs)
            .width(112.0)
            .disabled(self.disabled)
            .open(self.open == Some(SourceFilterSelect::Operator(index)))
            .current(Some(current_label));
        if let Some(on_toggle) = &self.on_toggle {
            let on_toggle = on_toggle.clone();
            let slot = SourceFilterSelect::Operator(index);
            operator_select = operator_select.on_toggle(move |s: &mut S| on_toggle(s, slot));
        }
        if let Some(on_close) = &self.on_close {
            let on_close = on_close.clone();
            operator_select = operator_select.on_close(move |s: &mut S| on_close(s));
        }
        if let Some(on_change) = &self.on_change {
            let filter = self.filter.clone();
            let on_change = on_change.clone();
            let condition = condition.clone();
            operator_select =
                operator_select.on_choose(move |s: &mut S, value: &str, _tx: &mut Tx| {
                    let operator = OPERATORS
                        .iter()
                        .zip(operator_labels.iter())
                        .find(|(_, label)| label.as_str() == value)
                        .map(|(operator, _)| *operator)
                        .unwrap_or("eq");
                    let mut next = filter
                        .as_ref()
                        .map(|f| f.filters.clone())
                        .unwrap_or_default();
                    if let Some(slot) = next.get_mut(index) {
                        slot.operator = operator.to_owned();
                        slot.value = value_for_operator_change(&condition, operator);
                    }
                    apply_change(Some(&on_change), s, &filter, next);
                });
        }
        row_el = row_el.child(operator_select.build(k, layer));

        let needs_value = condition.operator != "isNull" && condition.operator != "isNotNull";
        if needs_value {
            if let Some(drafts) = &self.value_drafts {
                if let Some(edit) = drafts.edits.get(index) {
                    let placeholder = if condition.operator == "in" {
                        "a,b,c"
                    } else {
                        t("filter.value")
                    };
                    let bind = drafts.bind.clone();
                    let on_change = self.on_change.clone();
                    let filter = self.filter.clone();
                    let field = TextField::standard(format!("{base}-value"), edit)
                        .min_width(128.0)
                        .grow()
                        .text_style(k.ty.text_xsmall)
                        .placeholder(placeholder)
                        .on_edit({
                            let bind = bind.clone();
                            move |s: &mut S| bind(s, index)
                        })
                        .on_submit(move |s: &mut S, _tx: &mut Tx| {
                            let value = bind(s, index).text.clone();
                            let mut next = filter
                                .as_ref()
                                .map(|f| f.filters.clone())
                                .unwrap_or_default();
                            if let Some(slot) = next.get_mut(index) {
                                slot.value = Some(serde_json::Value::String(value));
                            }
                            apply_change(on_change.as_ref(), s, &filter, next);
                        })
                        .build(dark);
                    let field = if self.disabled {
                        field.disabled(true)
                    } else {
                        field
                    };
                    row_el = row_el.child(field);
                }
            }
        }

        let mut remove =
            button::small(t("filter.remove"), ButtonVariant::Ghost).disabled(self.disabled);
        if let Some(on_change) = &self.on_change {
            let filter = self.filter.clone();
            let on_change = on_change.clone();
            remove = remove.on_press(move |s: &mut S| {
                let next: Vec<FilterCondition> = filter
                    .as_ref()
                    .map(|f| f.filters.clone())
                    .unwrap_or_default()
                    .into_iter()
                    .enumerate()
                    .filter(|(item_index, _)| *item_index != index)
                    .map(|(_, condition)| condition)
                    .collect();
                apply_change(Some(&on_change), s, &filter, next);
            });
        }
        row_el.child(remove.build_keyed(k, format!("{base}-remove")))
    }
}

pub fn rebuild_filter(
    filter: Option<&StructuredSourceFilter>,
    next: Vec<FilterCondition>,
) -> Option<StructuredSourceFilter> {
    let default_logic = FilterLogic::And;
    if !next.is_empty() {
        Some(StructuredSourceFilter {
            logic: filter.and_then(|f| f.logic).or(Some(default_logic)),
            recordset: filter.and_then(|f| f.recordset.clone()),
            filters: next,
        })
    } else if filter.map(|f| f.recordset.is_some()).unwrap_or(false) {
        Some(StructuredSourceFilter {
            filters: Vec::new(),
            logic: filter.and_then(|f| f.logic).or(Some(default_logic)),
            recordset: filter.and_then(|f| f.recordset.clone()),
        })
    } else {
        None
    }
}

fn apply_change<S: 'static>(
    on_change: Option<&Rc<dyn Fn(&mut S, Option<StructuredSourceFilter>)>>,
    s: &mut S,
    filter: &Option<StructuredSourceFilter>,
    next: Vec<FilterCondition>,
) {
    let Some(on_change) = on_change else {
        return;
    };
    on_change(s, rebuild_filter(filter.as_ref(), next));
}
