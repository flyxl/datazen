//! Temporal paint is strictly presentational. The optional in-process
//! host must supply exact per-cell storage and physical origin; stock has
//! no such producer. The grid never changes a raw read or saved value.

#[cfg(test)]
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
#[cfg(test)]
use std::num::NonZeroU64;

#[cfg(test)]
use datazen_ui_api::native_navigator_objects::Attachment;
use datazen_ui_api::{
    native_table_time_display::{Delivery, Owner, TemporalDeclaration},
    NativeCellCopyKind, NativeTablePage, NativeTableRowCount,
};

use crate::support::value_presentation::{
    temporal_math::parse_zoned_timestamp,
    timestamp_format::{
        format_timestamp_output, TimeZoneSpec, TimestampFormatOptions, TimestampOutputFormat,
    },
};

use super::DataGrid;
#[cfg(test)]
use {
    super::{freeze, view::GridSlot},
    crate::AppState,
};

const MAX_ROWS: u32 = 500;
const MAX_COLUMNS: u32 = 128;
// The retained host offers at most this many raw UTF-8 bytes per marker.
const MAX_MARKER_TEXT_BYTES: usize = 64;

fn agrees_with(declaration: TemporalDeclaration, declared_type: &str) -> bool {
    declared_type.eq_ignore_ascii_case(match declaration {
        TemporalDeclaration::DateTime => "DATETIME",
        TemporalDeclaration::Timestamp => "TIMESTAMP",
    })
}

#[derive(Clone)]
struct TemporalTextEvidence {
    raw_name: String,
    declaration: TemporalDeclaration,
    raw_text: String,
}

struct TemporalTextIndex(BTreeMap<(u32, u32), TemporalTextEvidence>);

#[cfg(test)]
impl TemporalTextIndex {
    fn from_markers(
        rows: u32,
        cols: u32,
        markers: impl IntoIterator<Item = ((u32, u32), TemporalTextEvidence)>,
    ) -> Option<Self> {
        if rows == 0 || rows > MAX_ROWS || cols == 0 || cols > MAX_COLUMNS {
            return None;
        }
        let mut cells = BTreeMap::new();
        for ((row, ordinal), evidence) in markers {
            if row >= rows
                || ordinal >= cols
                || !known_id(&evidence.raw_name)
                || !(20..=35).contains(&evidence.raw_text.len())
            {
                return None;
            }
            // Identical duplicate data is still an ambiguous receipt. Never
            // take the first or last marker, even when decoders agree.
            match cells.entry((row, ordinal)) {
                Entry::Vacant(slot) => {
                    slot.insert(evidence);
                }
                Entry::Occupied(_) => return None,
            }
        }
        (!cells.is_empty()).then_some(Self(cells))
    }
}

#[cfg(test)]
pub(super) struct QualifiedReceipt {
    attachment: Attachment,
    tab: u32,
    read_generation: u32,
    preference_epoch: NonZeroU64,
    catalog_database: String,
    // Receipt origin, NOT inferred from the Navigator's friendly schema label.
    physical_database: String,
    physical_namespace: Option<String>,
    raw_table: String,
    temporal_text: TemporalTextIndex,
}

#[cfg(test)]
#[derive(Clone, Copy)]
enum PreferenceState {
    Off,
    InvalidOrUnsupported,
    CanonicalNativeIsoEnabled,
}

#[cfg(test)]
struct CommittedPreference {
    // None is exhausted, irreversibly fail closed rather than recycling an epoch.
    revision: Option<u64>,
    state: PreferenceState,
}

#[cfg(test)]
impl Default for CommittedPreference {
    fn default() -> Self {
        Self {
            revision: Some(0),
            state: PreferenceState::Off,
        }
    }
}

#[cfg(test)]
impl CommittedPreference {
    fn transition(&mut self, committed: PreferenceState) {
        self.revision = self.revision.and_then(|epoch| epoch.checked_add(1));
        self.state = committed;
    }

    fn enabled_epoch(&self) -> Option<NonZeroU64> {
        if matches!(self.state, PreferenceState::CanonicalNativeIsoEnabled) {
            NonZeroU64::new(self.revision?)
        } else {
            None
        }
    }
}

#[cfg(test)]
#[derive(Default)]
pub(super) struct Fixture {
    committed_preference: CommittedPreference,
    receipt: Option<QualifiedReceipt>,
}

fn known_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 256 && !id.contains('\0')
}

#[cfg(test)]
pub(super) fn current_receipt<'a>(
    state: &AppState,
    grid: &'a DataGrid,
    slot: GridSlot,
) -> Option<&'a QualifiedReceipt> {
    // `GridSlot::Table` alone is insufficient: bound tables and other
    // surfaces share workspace plumbing, and pending reads retain old rows.
    if slot != GridSlot::Table
        || !std::ptr::eq(grid, &state.grid)
        || state.table_loading.is_some()
        || state.commit_loading.is_some()
        || state.connect_loading.is_some()
        || state.database_row_er_foreground()
        || !grid.temporal_paint_has_typed_page()
        || grid.rows > MAX_ROWS
        || grid.cols > MAX_COLUMNS
    {
        return None;
    }
    let fixture = grid.temporal_paint_fixture.as_ref()?;
    let enabled_epoch = fixture.committed_preference.enabled_epoch()?;
    let proof = fixture.receipt.as_ref()?;
    let owner = freeze::Owner::current(state)?;
    if proof.preference_epoch != enabled_epoch
        || proof.tab != owner.tab
        || state.table_page_size_control_owner()
            != Some((owner.tab, owner.session, state.read_generation))
        || proof.read_generation != state.read_generation
        || proof.raw_table != owner.table
        || proof.attachment.generation != owner.session
        || proof.attachment.connection != owner.connection
        || proof.attachment.engine != "sqlite"
        || !known_id(&proof.attachment.attachment_token)
        || !known_id(owner.connection)
        || !known_id(&proof.raw_table)
        || !known_id(&proof.catalog_database)
        || proof.physical_database != "main"
        || proof.physical_namespace.is_some()
        || proof.temporal_text.0.len() > (grid.rows as usize) * (grid.cols as usize)
        || proof.attachment.default_database.as_deref() != Some(proof.catalog_database.as_str())
        || state.desktop.native_navigator_objects_attachment().as_ref() != Some(&proof.attachment)
    {
        return None;
    }
    let db = state
        .desktop_catalog
        .as_ref()?
        .databases
        .iter()
        .find(|db| {
            db.schemas
                .iter()
                .any(|schema| schema.tables.iter().any(|table| table == owner.table))
        })?;
    (db.name == proof.catalog_database).then_some(proof)
}

#[cfg(test)]
impl QualifiedReceipt {
    pub(super) fn utc_label(
        &self,
        grid: &DataGrid,
        row: u32,
        raw_col: u32,
        raw_label: &str,
    ) -> Option<String> {
        let evidence = self.temporal_text.0.get(&(row, raw_col))?;
        let source = grid.temporal_paint_source_text(row, raw_col)?;
        if grid.column_name(raw_col) != Some(evidence.raw_name.as_str())
            || !agrees_with(evidence.declaration, grid.column_type(raw_col)?)
            || source != evidence.raw_text
            || source != raw_label
        {
            return None;
        }
        strict_utc_iso(source)
    }
}

pub(crate) struct AcceptedPaint {
    pub(crate) owner: Owner,
    temporal_text: TemporalTextIndex,
}

impl AcceptedPaint {
    pub(crate) fn validate(page: &NativeTablePage, proof: &Delivery) -> Option<Self> {
        let rows = u32::try_from(page.page.rows.len()).ok()?;
        let cols = u32::try_from(page.page.columns.len()).ok()?;
        if rows > MAX_ROWS
            || cols == 0
            || cols > MAX_COLUMNS
            || proof.cells.len() > rows as usize * cols as usize
            || page.cell_copy_kinds.len() != rows as usize
            || page.column_types.len() != cols as usize
            || (rows == 0
                && (page.row_count != NativeTableRowCount::Exact(0) || page.page.total_rows != 0))
            || page
                .page
                .rows
                .iter()
                .zip(&page.cell_copy_kinds)
                .any(|(raw, kinds)| raw.len() != cols as usize || kinds.len() != cols as usize)
        {
            return None;
        }
        // SQLite's declared temporal columns can contain arbitrary TEXT.
        // Authenticate every marker, even ones we cannot project. Filtering
        // before this check would hide a forged or duplicate proof.
        let mut seen = BTreeSet::new();
        for evidence in &proof.cells {
            let row = evidence.row as usize;
            let ordinal = evidence.ordinal as usize;
            if !known_id(&evidence.raw_name)
                || evidence.raw_text.len() > MAX_MARKER_TEXT_BYTES
                || page.page.columns.get(ordinal)?.as_str() != evidence.raw_name
                || !agrees_with(evidence.declaration, page.column_types.get(ordinal)?)
                || !matches!(
                    page.cell_copy_kinds.get(row)?.get(ordinal)?,
                    NativeCellCopyKind::Text
                )
                || page.page.rows.get(row)?.get(ordinal)? != &evidence.raw_text
                || !seen.insert((evidence.row, evidence.ordinal))
            {
                return None;
            }
        }
        // Authentic but unprojectable values stay raw. An authenticated
        // offer may also have no paintable cells; the exact worker ACK still
        // governs publication of its raw page.
        let temporal_text = TemporalTextIndex(
            proof
                .cells
                .iter()
                .filter(|e| strict_utc_iso(&e.raw_text).is_some())
                .map(|e| {
                    (
                        (e.row, e.ordinal),
                        TemporalTextEvidence {
                            raw_name: e.raw_name.clone(),
                            declaration: e.declaration,
                            raw_text: e.raw_text.clone(),
                        },
                    )
                })
                .collect(),
        );
        Some(Self {
            owner: proof.owner.clone(),
            temporal_text,
        })
    }

    pub(super) fn utc_label(
        &self,
        grid: &DataGrid,
        row: u32,
        raw_col: u32,
        raw_label: &str,
    ) -> Option<String> {
        let evidence = self.temporal_text.0.get(&(row, raw_col))?;
        let source = grid.temporal_paint_source_text(row, raw_col)?;
        if grid.column_name(raw_col) != Some(evidence.raw_name.as_str())
            || !agrees_with(evidence.declaration, grid.column_type(raw_col)?)
            || source != evidence.raw_text
            || source != raw_label
        {
            return None;
        }
        strict_utc_iso(source)
    }
}

fn strict_utc_iso(source: &str) -> Option<String> {
    // The shared temporal parser also accepts abbreviated times, offsets,
    // and signed/extended years. This native slice accepts only the strict
    // RFC 3339 profile below before delegating calendar/range and UTC math.
    let bytes = source.as_bytes();
    if !(20..=35).contains(&bytes.len())
        || bytes.get(10) != Some(&b'T')
        || bytes.get(16) != Some(&b':')
        || bytes.get(..4)?.iter().any(|b| !b.is_ascii_digit())
    {
        return None;
    }
    let mut at = 19;
    if bytes.get(at) == Some(&b'.') {
        at += 1;
        let start = at;
        while bytes.get(at).is_some_and(u8::is_ascii_digit) {
            at += 1;
        }
        if !(1..=9).contains(&(at - start)) {
            return None;
        }
    }
    match bytes.get(at..)? {
        b"Z" => {}
        b"-00:00" => return None, // RFC 3339's unknown local offset is deliberately excluded.
        [b'+' | b'-', h1, h2, b':', m1, m2]
            if [h1, h2, m1, m2].into_iter().all(u8::is_ascii_digit) => {}
        _ => return None,
    }
    let instant = parse_zoned_timestamp(source).ok()?;
    let iso = format_timestamp_output(
        &instant,
        &TimestampFormatOptions {
            format: TimestampOutputFormat::Iso,
            display_time_zone: &TimeZoneSpec::Utc,
            locale: "en-US",
        },
    )
    .ok()?;
    // Do not turn a strict input at the year boundary into a signed
    // extended-year label outside the same admitted ISO shape.
    (iso.as_bytes().get(4) == Some(&b'-')).then_some(iso)
}

#[cfg(test)]
mod tests;
