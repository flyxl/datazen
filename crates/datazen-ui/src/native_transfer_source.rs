use datazen_ui_api::{
    native_transfer_scope::{
        Bound, Condition, Predicate, Recordset, SourceSelection, TupleBound, TupleRange,
    },
    FilterConnector,
};
use rune::TextEdit;
use serde_json::Value;

use crate::{
    native_transfer_state::NativeTransferState,
    table_data_connection_state::{FilterCondition, FilterLogic},
    views::data_transfer::{
        recordset_editor::{
            parse_limit, RecordsetHost, TransferRecordset, TransferRecordsetBound,
            TransferRecordsetTupleBound, TransferRecordsetTupleRange,
        },
        source_filter_editor::{SourceFilterSelect, StructuredSourceFilter},
    },
};

#[derive(Default)]
pub(crate) struct SourceDraft {
    pub(crate) filter: Option<StructuredSourceFilter>,
    pub(crate) filter_edits: Vec<TextEdit>,
    pub(crate) filter_select: Option<SourceFilterSelect>,
    pub(crate) recordset: Option<TransferRecordset>,
    pub(crate) range: RecordsetHost,
    stored_recordset: Option<Recordset>,
}

impl SourceDraft {
    pub(crate) fn load(selection: &SourceSelection) -> Self {
        let mut draft = Self::default();
        draft.set_filter(selection.predicate.as_ref().map(|filter| {
            StructuredSourceFilter {
                filters: filter
                    .filters
                    .iter()
                    .map(|condition| FilterCondition {
                        column: condition.column.clone(),
                        operator: condition.operator.as_str().into(),
                        value: (!condition.value.is_null()).then(|| condition.value.clone()),
                        connector: None,
                    })
                    .collect(),
                logic: Some(match filter.logic {
                    FilterConnector::And => FilterLogic::And,
                    FilterConnector::Or => FilterLogic::Or,
                }),
                recordset: None,
            }
        }));
        if let Some(recordset) = &selection.recordset {
            let bound = |bound: &Bound| TransferRecordsetBound {
                value: filter_text(Some(&bound.value)),
                inclusive: bound.inclusive,
            };
            let values = |bound: &TupleBound| TransferRecordsetTupleBound {
                values: bound
                    .values
                    .iter()
                    .map(|value| filter_text(Some(value)))
                    .collect(),
                inclusive: bound.inclusive,
            };
            let range = TransferRecordset {
                order_by: recordset.order_by.clone(),
                start: recordset.start.as_ref().map(bound),
                end: recordset.end.as_ref().map(bound),
                tuple_range: recordset.tuple_range.as_ref().map(|range| {
                    TransferRecordsetTupleRange {
                        columns: range.columns.clone(),
                        start: range.start.as_ref().map(values),
                        end: range.end.as_ref().map(values),
                    }
                }),
                limit: recordset.limit.map(|value| value as f64),
            };
            let keys = recordset
                .tuple_range
                .as_ref()
                .map_or(&[][..], |range| range.columns.as_slice());
            draft.set_recordset(Some(range), keys);
            if let Some(limit) = recordset.limit {
                draft.range.limit_edit.replace_text(limit.to_string());
            }
            draft.stored_recordset = Some(recordset.clone());
        }
        draft
    }

    pub(crate) fn set_filter(&mut self, filter: Option<StructuredSourceFilter>) {
        self.filter_select = None;
        self.filter_edits = filter
            .iter()
            .flat_map(|filter| &filter.filters)
            .map(|condition| TextEdit::new(filter_text(condition.value.as_ref())))
            .collect();
        self.filter = filter;
    }

    pub(crate) fn filter_snapshot(&self) -> Option<StructuredSourceFilter> {
        let mut filter = self.filter.clone()?;
        for (condition, edit) in filter.filters.iter_mut().zip(&self.filter_edits) {
            if condition.operator != "isNull"
                && condition.operator != "isNotNull"
                && edit.text != filter_text(condition.value.as_ref())
            {
                condition.value = Some(Value::String(edit.text.clone()));
            }
        }
        Some(filter)
    }

    pub(crate) fn set_recordset(&mut self, recordset: Option<TransferRecordset>, keys: &[String]) {
        let current_limit = self.range.limit_edit.text.clone();
        let limit_unchanged = recordset
            .as_ref()
            .is_some_and(|recordset| recordset.limit == parse_limit(&current_limit));
        self.range.order_open = false;
        self.range.resync(&recordset, keys);
        if limit_unchanged {
            self.range.limit_edit.replace_text(current_limit);
        }
        self.recordset = recordset;
    }

    pub(crate) fn recordset_snapshot(&self) -> Option<TransferRecordset> {
        let mut recordset = self.recordset.clone()?;
        if let Some(tuple) = &mut recordset.tuple_range {
            tuple.start = tuple_bound(&self.range.tuple_start_edits, tuple.start.take());
            tuple.end = tuple_bound(&self.range.tuple_end_edits, tuple.end.take());
        } else {
            recordset.start = scalar_bound(&self.range.start_edit, recordset.start.take());
            recordset.end = scalar_bound(&self.range.end_edit, recordset.end.take());
        }
        recordset.limit = parse_limit(&self.range.limit_edit.text);
        Some(recordset)
    }

    pub(crate) fn request(&self) -> Result<SourceSelection, &'static str> {
        let predicate = self
            .filter_snapshot()
            .filter(|filter| !filter.filters.is_empty())
            .map(|filter| -> Result<_, &'static str> {
                let filters = filter
                    .filters
                    .into_iter()
                    .map(|condition| {
                        let operator = serde_json::from_value(Value::String(condition.operator))
                            .map_err(|_| "The source row filter has an unsupported operator.")?;
                        Ok(Condition {
                            column: condition.column,
                            operator,
                            value: condition.value.unwrap_or(Value::Null),
                        })
                    })
                    .collect::<Result<_, &'static str>>()?;
                Ok(Predicate {
                    logic: match filter.logic.unwrap_or_default() {
                        FilterLogic::And => FilterConnector::And,
                        FilterLogic::Or => FilterConnector::Or,
                    },
                    filters,
                })
            })
            .transpose()?;
        let recordset = self
            .recordset_snapshot()
            .map(|recordset| -> Result<_, &'static str> {
                let limit = exact_limit(&self.range.limit_edit.text, recordset.limit)?;
                let stored = self.stored_recordset.as_ref();
                let bound = |bound: TransferRecordsetBound, original: Option<&Bound>| Bound {
                    value: preserved_value(bound.value, original.map(|bound| &bound.value)),
                    inclusive: bound.inclusive,
                };
                let tuple_bound =
                    |bound: TransferRecordsetTupleBound, original: Option<&TupleBound>| {
                        TupleBound {
                            values: bound
                                .values
                                .into_iter()
                                .enumerate()
                                .map(|(index, value)| {
                                    preserved_value(
                                        value,
                                        original.and_then(|bound| bound.values.get(index)),
                                    )
                                })
                                .collect(),
                            inclusive: bound.inclusive,
                        }
                    };
                Ok(Recordset {
                    order_by: recordset.order_by,
                    start: recordset.start.map(|value| {
                        bound(value, stored.and_then(|recordset| recordset.start.as_ref()))
                    }),
                    end: recordset.end.map(|value| {
                        bound(value, stored.and_then(|recordset| recordset.end.as_ref()))
                    }),
                    tuple_range: recordset.tuple_range.map(|range| {
                        let original = stored
                            .and_then(|recordset| recordset.tuple_range.as_ref())
                            .filter(|stored| stored.columns == range.columns);
                        TupleRange {
                            columns: range.columns,
                            start: range.start.map(|value| {
                                tuple_bound(value, original.and_then(|range| range.start.as_ref()))
                            }),
                            end: range.end.map(|value| {
                                tuple_bound(value, original.and_then(|range| range.end.as_ref()))
                            }),
                        }
                    }),
                    limit,
                })
            })
            .transpose()?;
        Ok(SourceSelection {
            predicate,
            recordset,
        })
    }
}

impl NativeTransferState {
    pub(crate) fn source_selection(&self, table: &str) -> Result<SourceSelection, &'static str> {
        self.source_selections
            .get(table)
            .map_or_else(|| Ok(SourceSelection::default()), SourceDraft::request)
    }
}

fn exact_limit(raw: &str, parsed: Option<f64>) -> Result<Option<u64>, &'static str> {
    if let Ok(limit) = raw.trim().parse::<u64>() {
        if (1..=i64::MAX as u64).contains(&limit) {
            return Ok(Some(limit));
        }
    }
    parsed
        .map(|limit| {
            if limit.is_finite() && limit >= 1.0 && limit < i64::MAX as f64 && limit.fract() == 0.0
            {
                return Ok(limit as u64);
            }
            Err("The source row limit must be a positive whole number.")
        })
        .transpose()
}

fn preserved_value(value: String, original: Option<&Value>) -> Value {
    original
        .filter(|original| filter_text(Some(original)) == value)
        .cloned()
        .unwrap_or(Value::String(value))
}

fn filter_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(values)) => values
            .iter()
            .map(|value| filter_text(Some(value)))
            .collect::<Vec<_>>()
            .join(","),
        Some(value) if !value.is_null() => value.to_string(),
        _ => String::new(),
    }
}

fn scalar_bound(
    edit: &TextEdit,
    current: Option<TransferRecordsetBound>,
) -> Option<TransferRecordsetBound> {
    (!edit.text.is_empty() || current.as_ref().is_some_and(|bound| bound.value.is_empty())).then(
        || TransferRecordsetBound {
            value: edit.text.clone(),
            inclusive: current.is_none_or(|bound| bound.inclusive),
        },
    )
}

fn tuple_bound(
    edits: &[TextEdit],
    current: Option<TransferRecordsetTupleBound>,
) -> Option<TransferRecordsetTupleBound> {
    (current.is_some() || edits.iter().any(|edit| !edit.text.is_empty())).then(|| {
        TransferRecordsetTupleBound {
            values: edits.iter().map(|edit| edit.text.clone()).collect(),
            inclusive: current.is_none_or(|bound| bound.inclusive),
        }
    })
}
