//! State shared by the transfer and sync range editors.
use crate::ui::field::TextField;
use rune::TextEdit;
use std::rc::Rc;

type Change<S> = Rc<dyn Fn(&mut S, Option<TransferRecordset>)>;

/// One immutable, per-render owner moved from either editor's controlled VM.
/// Callbacks retain this snapshot, not unrelated render-only columns/options.
pub(crate) struct RecordsetSnapshot {
    pub primary_keys: Vec<String>,
    pub recordset: Option<TransferRecordset>,
}

/// Commit only the addressed host-owned draft. Each editor retains its
/// own read (raw vs display) and validation policy; None rejects the edit.
pub(crate) fn commit_field<'a, S: 'static>(
    field: TextField<'a>,
    bind: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + Clone + 'static,
    change: &Option<Change<S>>,
    disabled: bool,
    next: impl Fn(&TextEdit) -> Option<TransferRecordset> + 'static,
) -> TextField<'a> {
    let change = change.clone();
    field.on_edit(bind.clone()).on_submit(move |s: &mut S, _| {
        if !disabled {
            if let (Some(next), Some(change)) = (next(bind(s)), &change) {
                change(s, Some(next));
            }
        }
    })
}

/// React `TransferRecordsetBound` (`commands/transfer.ts:48-52`).
///
/// `inclusive` is optional in TypeScript; here it is a plain bool that
/// defaults to `true`, the value React substitutes with `?? true`
/// everywhere it reads the bound.
#[derive(Clone, Debug, PartialEq)]
pub struct TransferRecordsetBound {
    pub value: String,
    pub inclusive: bool,
}

impl Default for TransferRecordsetBound {
    fn default() -> Self {
        Self {
            value: String::new(),
            inclusive: true,
        }
    }
}

/// React `TransferRecordsetTupleBound` (`commands/transfer.ts:70-73`).
#[derive(Clone, Debug, PartialEq)]
pub struct TransferRecordsetTupleBound {
    pub values: Vec<String>,
    pub inclusive: bool,
}

impl Default for TransferRecordsetTupleBound {
    fn default() -> Self {
        Self {
            values: Vec::new(),
            inclusive: true,
        }
    }
}

/// React `TransferRecordsetTupleRange` (`commands/transfer.ts:64-68`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TransferRecordsetTupleRange {
    pub columns: Vec<String>,
    pub start: Option<TransferRecordsetTupleBound>,
    pub end: Option<TransferRecordsetTupleBound>,
}

/// React `TransferRecordset` (`commands/transfer.ts:54-62`).
///
/// `limit` is `f64` because React stores `Number(value)` — including
/// `NaN` for a non-numeric edit (see [`parse_limit`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TransferRecordset {
    pub order_by: Option<String>,
    pub start: Option<TransferRecordsetBound>,
    pub end: Option<TransferRecordsetBound>,
    pub tuple_range: Option<TransferRecordsetTupleRange>,
    pub limit: Option<f64>,
}

/// Which end of a range a patch addresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoundName {
    Start,
    End,
}

impl BoundName {
    pub(crate) fn pick<T>(self, start: T, end: T) -> T {
        match self {
            Self::Start => start,
            Self::End => end,
        }
    }
}

impl TransferRecordset {
    pub(crate) fn bound(&self, side: BoundName) -> Option<&TransferRecordsetBound> {
        side.pick(&self.start, &self.end).as_ref()
    }

    pub(crate) fn tuple_bound(&self, side: BoundName) -> Option<&TransferRecordsetTupleBound> {
        let range = self.tuple_range.as_ref()?;
        side.pick(&range.start, &range.end).as_ref()
    }

    /// Entering a tuple excludes scalar bounds. Clearing one end leaves
    /// the opposite end and any uncommitted scalar fields intact.
    pub(crate) fn set_tuple(
        &mut self,
        side: BoundName,
        columns: Vec<String>,
        bound: Option<TransferRecordsetTupleBound>,
    ) {
        if bound.is_some() {
            self.order_by = None;
            self.start = None;
            self.end = None;
        }
        let range = self.tuple_range.get_or_insert_with(Default::default);
        range.columns = columns;
        *side.pick(&mut range.start, &mut range.end) = bound;
    }
}

/// React `defaultOrder` (line 213): the single primary key, if the table
/// has exactly one; otherwise there is no automatic order.
pub fn default_order(primary_keys: &[String]) -> Option<String> {
    if primary_keys.len() == 1 {
        primary_keys.first().cloned()
    } else {
        None
    }
}

pub fn enable_recordset(primary_keys: &[String]) -> TransferRecordset {
    if primary_keys.len() > 1 {
        TransferRecordset {
            tuple_range: Some(TransferRecordsetTupleRange {
                columns: primary_keys.to_vec(),
                start: None,
                end: None,
            }),
            ..TransferRecordset::default()
        }
    } else {
        TransferRecordset {
            order_by: default_order(primary_keys),
            ..TransferRecordset::default()
        }
    }
}

pub fn format_limit(limit: Option<f64>) -> String {
    match limit {
        None => String::new(),
        Some(value) if value.is_finite() && value.fract() == 0.0 => {
            format!("{}", value as i64)
        }
        Some(value) => format!("{value}"),
    }
}

crate::state_macros::state_with_defaults! {
    /// The host-owned edit buffers for one recordset editor, mirroring
    /// `ColumnMappingRowHost`: the shell owns one and re-seeds it from the
    /// model whenever a patch lands (see [`RecordsetHost::resync`]).
    #[derive(Clone, Debug)]
    pub struct RecordsetHost {
        pub order_open: bool,
        pub start_edit: TextEdit = TextEdit::new(String::new()),
        pub end_edit: TextEdit = TextEdit::new(String::new()),
        pub tuple_start_edits: Vec<TextEdit>,
        pub tuple_end_edits: Vec<TextEdit>,
        pub limit_edit: TextEdit = TextEdit::new(String::new()),
    }
}

impl RecordsetHost {
    /// Re-seed every buffer from the model, mirroring React's controlled
    /// inputs (which re-render from `table.recordset` after every
    /// commit). The tuple buffers are re-sized to the primary keys, so a
    /// table whose keys change cannot leave a stale buffer behind.
    pub fn resync(&mut self, recordset: &Option<TransferRecordset>, primary_keys: &[String]) {
        let range = recordset.as_ref();
        for side in [BoundName::Start, BoundName::End] {
            let value = range
                .and_then(|r| r.bound(side))
                .map(|b| b.value.clone())
                .unwrap_or_default();
            side.pick(&mut self.start_edit, &mut self.end_edit)
                .replace_text(value);
            let tuple = range.and_then(|r| r.tuple_bound(side));
            let edits = side.pick(&mut self.tuple_start_edits, &mut self.tuple_end_edits);
            *edits = (0..primary_keys.len())
                .map(|i| {
                    TextEdit::new(
                        tuple
                            .and_then(|b| b.values.get(i))
                            .cloned()
                            .unwrap_or_default(),
                    )
                })
                .collect();
        }
        self.limit_edit
            .replace_text(format_limit(range.and_then(|r| r.limit)));
    }
}
