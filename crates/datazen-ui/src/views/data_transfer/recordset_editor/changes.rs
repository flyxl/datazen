//! Transfer edits clear whitespace-only fields and use the current primary-key order.
use crate::components::migration::recordset::{
    default_order, BoundName, TransferRecordset, TransferRecordsetBound,
    TransferRecordsetTupleBound, TransferRecordsetTupleRange,
};

/// React `Partial<TransferRecordsetBound>` as the bound editors report it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RecordsetBoundPatch {
    pub value: Option<String>,
    pub inclusive: Option<bool>,
}

/// React `Partial<TransferRecordsetTupleBound>` as the tuple editors
/// report it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RecordsetTupleBoundPatch {
    pub values: Option<Vec<String>>,
    pub inclusive: Option<bool>,
}

/// React `Partial<TransferRecordset>` as the editor reports it.
///
/// Each field is `Option<Option<T>>` because React distinguishes
/// "leave it" (`None`) from "clear it" (`Some(None)`, e.g. choosing the
/// empty order option writes `orderBy: undefined`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RecordsetPatch {
    pub order_by: Option<Option<String>>,
    pub start: Option<Option<TransferRecordsetBound>>,
    pub end: Option<Option<TransferRecordsetBound>>,
    pub tuple_range: Option<Option<TransferRecordsetTupleRange>>,
    pub limit: Option<Option<f64>>,
}

impl RecordsetPatch {
    /// Apply the patch to a recordset, exactly as React's `update`
    /// spreads `{ ...(recordset ?? {}), ...patch }` over it.
    pub fn apply_to(&self, recordset: &mut TransferRecordset) {
        if let Some(order_by) = &self.order_by {
            recordset.order_by = order_by.clone();
        }
        if let Some(start) = &self.start {
            recordset.start = start.clone();
        }
        if let Some(end) = &self.end {
            recordset.end = end.clone();
        }
        if let Some(tuple_range) = &self.tuple_range {
            recordset.tuple_range = tuple_range.clone();
        }
        if let Some(limit) = &self.limit {
            recordset.limit = *limit;
        }
    }
}

/// React `orderBy` (line 216): the stored order, the single-PK default,
/// or `''` when neither exists.
pub fn effective_order(recordset: &TransferRecordset, primary_keys: &[String]) -> String {
    recordset
        .order_by
        .clone()
        .or_else(|| default_order(primary_keys))
        .unwrap_or_default()
}

/// React `updateBound` (lines 233–246): merge the patch over the stored
/// bound (defaulting to `{ value: '', inclusive: true }`), and drop the
/// bound entirely when the merged value is blank.
pub fn apply_bound_update(
    recordset: &TransferRecordset,
    name: BoundName,
    patch: RecordsetBoundPatch,
) -> TransferRecordset {
    let mut out = recordset.clone();
    let slot = name.pick(&mut out.start, &mut out.end);
    let mut next = slot.take().unwrap_or_default();
    if let Some(value) = patch.value {
        next.value = value;
    }
    if let Some(inclusive) = patch.inclusive {
        next.inclusive = inclusive;
    }
    *slot = (!next.value.trim().is_empty()).then_some(next);
    out
}

/// React `updateTupleBound` (lines 248–282): merge the patch over the
/// stored tuple bound (defaulting to blank values for every key,
/// `inclusive: true`).
///
/// * All-blank values drop the edited bound and keep the other one —
///   the scalar `orderBy` / `start` / `end` are untouched.
/// * Any non-blank value switches the recordset to tuple mode: the
///   scalar order and bounds are cleared and the tuple range carries
///   the edited bound plus the other bound, if it exists.
pub fn apply_tuple_bound_update(
    recordset: &TransferRecordset,
    primary_keys: &[String],
    name: BoundName,
    patch: RecordsetTupleBoundPatch,
) -> TransferRecordset {
    let mut out = recordset.clone();
    let mut bound =
        recordset
            .tuple_bound(name)
            .cloned()
            .unwrap_or_else(|| TransferRecordsetTupleBound {
                values: vec![String::new(); primary_keys.len()],
                inclusive: true,
            });
    if let Some(values) = patch.values {
        bound.values = values;
    }
    if let Some(inclusive) = patch.inclusive {
        bound.inclusive = inclusive;
    }
    let populated = bound.values.iter().any(|value| !value.trim().is_empty());
    out.set_tuple(name, primary_keys.to_vec(), populated.then_some(bound));
    out
}

/// React's limit commit (lines 417–421): a blank edit clears the limit,
/// anything else is `Number(value)` — including `NaN` for a
/// non-numeric edit.
pub fn parse_limit(raw: &str) -> Option<f64> {
    let value = raw.trim();
    if value.is_empty() {
        None
    } else {
        Some(value.parse::<f64>().unwrap_or(f64::NAN))
    }
}
