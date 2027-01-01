//! Sync edits preserve whitespace and the selected ordering of existing tuple bounds.
use crate::components::migration::recordset::{
    self, BoundName, TransferRecordset, TransferRecordsetTupleBound,
};

pub fn default_order(primary_keys: &[String]) -> String {
    recordset::default_order(primary_keys).unwrap_or_default()
}

/// React `tupleMode`: a tuple range exists, or a composite key sits on a
/// recordset with none of the scalar fields set.
pub fn tuple_mode(primary_keys: &[String], recordset: Option<&TransferRecordset>) -> bool {
    let Some(recordset) = recordset else {
        return false;
    };
    recordset.tuple_range.is_some()
        || (primary_keys.len() > 1
            && recordset.order_by.is_none()
            && recordset.start.is_none()
            && recordset.end.is_none())
}

/// React `update(patch)` over an absent base: `None` starts as an empty
/// recordset, existing fields stay.
fn with_base(recordset: Option<&TransferRecordset>) -> TransferRecordset {
    recordset.cloned().unwrap_or_default()
}

/// The toggle: drop the recordset, or create the right empty one.
pub fn toggle_recordset(
    primary_keys: &[String],
    recordset: Option<&TransferRecordset>,
) -> Option<TransferRecordset> {
    if recordset.is_some() {
        return None;
    }
    let mut range = recordset::enable_recordset(primary_keys);
    range.order_by = range.order_by.filter(|name| !name.is_empty());
    Some(range)
}

pub fn set_bound_value(
    recordset: Option<&TransferRecordset>,
    name: BoundName,
    value: &str,
) -> TransferRecordset {
    let mut next = with_base(recordset);

    let slot = name.pick(&mut next.start, &mut next.end);
    if value.is_empty() {
        *slot = None;
    } else {
        slot.get_or_insert_with(Default::default).value = value.to_owned();
    }
    next
}

pub fn set_bound_inclusive(
    recordset: Option<&TransferRecordset>,
    name: BoundName,
    inclusive: bool,
) -> TransferRecordset {
    let mut next = with_base(recordset);

    name.pick(&mut next.start, &mut next.end)
        .get_or_insert_with(Default::default)
        .inclusive = inclusive;
    next
}

/// The order-by edit: `value || undefined` (an empty choice clears it).
pub fn set_order_by(recordset: Option<&TransferRecordset>, order: &str) -> TransferRecordset {
    let mut next = with_base(recordset);
    next.order_by = (!order.is_empty()).then(|| order.to_owned());
    next
}

/// The base tuple range for an edit: the existing one, or one over the
/// current primary keys.

fn update_tuple(
    primary_keys: &[String],
    recordset: Option<&TransferRecordset>,
    name: BoundName,
    bound: Option<TransferRecordsetTupleBound>,
) -> TransferRecordset {
    let mut next = with_base(recordset);
    // Keep the order of an existing sync range, even if the current catalog changed.
    let columns = next
        .tuple_range
        .as_mut()
        .map(|range| std::mem::take(&mut range.columns))
        .unwrap_or_else(|| primary_keys.to_vec());
    next.set_tuple(name, columns, bound);
    next
}

pub fn set_tuple_bound(
    primary_keys: &[String],
    recordset: Option<&TransferRecordset>,
    name: BoundName,
    bound: TransferRecordsetTupleBound,
) -> TransferRecordset {
    update_tuple(primary_keys, recordset, name, Some(bound))
}

/// React `setTupleComponent`: one typed component of one tuple bound. The
/// values array is padded to the key count; all-empty deletes the bound.
pub fn set_tuple_component(
    primary_keys: &[String],
    recordset: Option<&TransferRecordset>,
    name: BoundName,
    index: usize,
    value: &str,
) -> TransferRecordset {
    let current = recordset.and_then(|r| r.tuple_bound(name));
    let mut values = current
        .map(|bound| bound.values.clone())
        .unwrap_or_default();
    values.resize(primary_keys.len(), String::new());
    if let Some(slot) = values.get_mut(index) {
        *slot = value.to_owned();
    }
    let bound =
        values
            .iter()
            .any(|value| !value.is_empty())
            .then_some(TransferRecordsetTupleBound {
                values,
                inclusive: current.is_none_or(|b| b.inclusive),
            });
    update_tuple(primary_keys, recordset, name, bound)
}

/// The legacy editable range limit is represented as f64; keep its exact integer bound.
fn decimal(text: &str) -> Option<u64> {
    const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let value = text.parse::<u64>().ok()?;
    (value <= MAX_SAFE_INTEGER).then_some(value)
}

pub fn set_limit(recordset: Option<&TransferRecordset>, value: &str) -> (TransferRecordset, bool) {
    let mut next = with_base(recordset);
    if value.is_empty() {
        next.limit = None;
        return (next, false);
    }

    let Some(limit) = decimal(value.trim()).filter(|n| *n > 0) else {
        return (next, true);
    };
    next.limit = Some(limit as f64);
    (next, false)
}
