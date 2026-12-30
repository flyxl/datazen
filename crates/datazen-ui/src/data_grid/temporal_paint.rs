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
mod tests {
    use super::*;
    use crate::{Section, TableView};
    use datazen_ui_api::{
        AdapterDelivery, AdapterJob, Catalog, ColumnFilter, ColumnSort, ConnectionProfile,
        DatabaseNode, DesktopAdapter, NativeCellCopyKind, NativeTablePage, NativeTableRowCount,
        SchemaNode, TabKind, TablePage,
    };
    use rune::{Env, Runtime};

    const RAW: &str = "2100-02-28T23:10:00.123456780-04:30";
    const UTC: &str = "2100-03-01T03:40:00.123456780Z";

    struct OrdinaryAdapter(Attachment);

    datazen_ui_api::default_desktop_ports!(OrdinaryAdapter, except QueryPort);

    impl datazen_ui_api::ports::ConnectionPort for OrdinaryAdapter {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(vec![])
        }

        fn native_navigator_objects_attachment(&self) -> Option<Attachment> {
            Some(self.0.clone())
        }
    }

    impl datazen_ui_api::ports::QueryPort for OrdinaryAdapter {
        fn native_editor_profile(
            &self,
            engine: &str,
        ) -> Option<datazen_ui_api::native_navigator_objects::EditorProfile<'_>> {
            crate::data_grid::tests::editor_profile(engine)
        }
    }

    impl datazen_ui_api::ports::TablePort for OrdinaryAdapter {
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            panic!("fixture uses an ordinary queued read only")
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("paint must not write")
        }
    }

    impl DesktopAdapter for OrdinaryAdapter {
        fn begin_job(&mut self, job: AdapterJob) -> bool {
            assert!(
                matches!(job, AdapterJob::ReadTable { .. }),
                "fixture only expects reads"
            );
            true
        }
    }

    fn page(page_size: u32) -> NativeTablePage {
        use NativeCellCopyKind::{Scalar, Text};
        NativeTablePage {
            page: TablePage {
                table: "events".into(),
                columns: vec!["id".into(), "instant".into(), "note".into(), "date".into()],
                rows: vec![
                    vec!["1".into(), RAW.into(), RAW.into(), RAW.into()],
                    vec!["2".into(), RAW.into(), RAW.into(), RAW.into()],
                    vec!["3".into(), RAW.into(), RAW.into(), RAW.into()],
                ],
                page: 0,
                page_size,
                total_rows: 3,
                sort: Some(ColumnSort {
                    column: "instant".into(),
                    descending: true,
                }),
                filter: None,
                primary_key: vec!["id".into()],
                read_only: None,
            },
            row_count: NativeTableRowCount::Exact(3),
            column_types: vec![
                "INTEGER".into(),
                "timestamp".into(),
                "TEXT".into(),
                "DATE".into(),
            ],
            bounded_offset: false,
            applied_plan: None,
            // Even a TIMESTAMP declaration does not prove the raw storage
            // class; the second row has a synthetic non-Text marker.
            cell_copy_kinds: vec![
                vec![Scalar, Text, Text, Text],
                vec![Scalar, Scalar, Text, Text],
                vec![Scalar, Text, Text, Text],
            ],
        }
    }

    fn instant_text() -> TemporalTextEvidence {
        TemporalTextEvidence {
            raw_name: "instant".into(),
            declaration: TemporalDeclaration::Timestamp,
            raw_text: RAW.into(),
        }
    }

    fn fixture() -> AppState {
        let mut state = AppState::default();
        let attachment = Attachment {
            connection: "fixture".into(),
            generation: 18,
            attachment_token: "fresh-open".into(),
            engine: "sqlite".into(),
            quote_char: '"',
            default_database: Some("catalog-db".into()),
            object_kinds: vec![],
            object_databases: vec![],
            database_counts: false,
            relation_reads: true,
            batch_export: false,
            file_csv_import: false,
            server_status: false,
            process_list: false,
            terminate_process: false,
            privileges: false,
            grant_options: Vec::new(),
            revoke_table_privilege: false,
            drop_privilege_role: false,
            document_reads: false,
            document_writes: false,
        };
        state.desktop = Box::new(OrdinaryAdapter(attachment.clone()));
        state.active = Section::Workspace;
        state.table_view = TableView::Data;
        state.desktop_connection = Some("fixture".into());
        state.desktop_connections = Some(vec![ConnectionProfile {
            id: "fixture".into(),
            name: "Fixture".into(),
            engine: "sqlite".into(),
            host: None,
        }]);
        state.navigator_value_search_session_generation = Some(18);
        state.desktop_catalog = Some(Catalog {
            databases: vec![DatabaseNode {
                name: "catalog-db".into(),
                schemas: vec![SchemaNode {
                    name: "friendly-label-is-not-physical-namespace".into(),
                    tables: vec!["events".into()],
                    views: vec![],
                }],
            }],
        });
        let tab = state
            .tabs
            .open(TabKind::Table, "events")
            .expect("ordinary tab");
        let mut committed = CommittedPreference::default();
        committed.transition(PreferenceState::CanonicalNativeIsoEnabled);
        let preference_epoch = committed.enabled_epoch().unwrap();
        assert!(state.show_table("events"));
        let generation = state.read_generation;
        let page = page(state.effective_table_page_size("events"));
        state.deliver_host_job(AdapterDelivery::NativeTablePage {
            generation,
            page: Ok(page),
        });
        state.grid.temporal_paint_fixture = Some(Fixture {
            committed_preference: committed,
            receipt: Some(QualifiedReceipt {
                attachment,
                tab,
                read_generation: generation,
                preference_epoch,
                catalog_database: "catalog-db".into(),
                physical_database: "main".into(),
                physical_namespace: None,
                raw_table: "events".into(),
                temporal_text: TemporalTextIndex::from_markers(
                    state.grid.rows,
                    state.grid.cols,
                    [
                        ((0, 1), instant_text()),
                        ((1, 1), instant_text()), // Generic page's real storage gate still rejects Scalar.
                    ],
                )
                .expect("unique in-bounds per-cell evidence"),
            }),
        });
        state
    }

    fn render_fixture(state: AppState) -> Runtime<AppState> {
        let mut rt = Runtime::new(
            state,
            crate::view,
            (1440.0, 900.0),
            Env {
                system_dark: false,
                scale: 1.0,
            },
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(0.0);
        rt
    }

    fn assert_cell(rt: &Runtime<AppState>, key: &str, label: &str, help: Option<&str>) {
        let elements = rt.elements();
        let cell = elements
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing mounted cell {key}"));
        assert_eq!(cell.help.as_deref(), help);
        assert!(
            elements.iter().any(|e| !e.exiting
                && e.path.starts_with(&format!("{}/", cell.path))
                && e.text.as_deref() == Some(label)),
            "{key} should paint {label}"
        );
    }

    #[test]
    fn strict_native_utc_iso_keeps_full_fraction_and_sign_aware_day_boundaries() {
        for (raw, expected) in [
            (RAW, UTC),
            (
                "2026-12-05T01:02:03.000000001+05:30",
                "2026-12-04T19:32:03.000000001Z",
            ),
            ("2024-02-29T12:00:00+00:00", "2024-02-29T12:00:00Z"),
            (
                "1969-12-31T23:59:59.123400000Z",
                "1969-12-31T23:59:59.123400000Z",
            ),
        ] {
            assert_eq!(strict_utc_iso(raw).as_deref(), Some(expected), "{raw}");
        }
        for raw in [
            "",
            "2030-01-01",
            "2030-01-01T02:03:04",
            "2030-01-01T02:03Z",
            "2030-01-01 02:03:04Z",
            "2030-01-01t02:03:04z",
            "2030-01-01T02:03:04-00:00",
            "2030-01-01T02:03:04+0000",
            "2030-01-01T02:03:04+02",
            "2030-01-01T02:03:04+24:00",
            "2030-01-01T02:03:04+05:60",
            "2030-01-01T02:03:04.1234567890Z",
            "2030-01-01T02:03:04.Z",
            "2030-02-29T02:03:04Z",
            "2032-01-01T02:03:60Z",
            "2030-01-01T24:00:00Z",
            "02030-01-01T02:03:04Z",
            "2030-01-01T02:03:04Z ",
            "2030-01-01T02:03:04Z\0",
            "0000-01-01T00:00:00+00:01",
            "9999-12-31T23:59:59-00:01",
        ] {
            assert_eq!(strict_utc_iso(raw), None, "{raw:?}");
        }
    }

    #[test]
    fn native_sqlite_time_display_mounts_the_real_sheet_and_leaves_raw_reads_alone() {
        let mut rt = render_fixture(fixture());
        let help = format!("UTC: {UTC}");
        assert_cell(&rt, "cell-0-1", UTC, Some(&help));
        assert_cell(&rt, "cell-0-2", RAW, None); // Identical raw text; no qualified cell receipt.
        assert_cell(&rt, "cell-0-3", RAW, None); // DATE is outside this slice.
        assert_cell(&rt, "cell-1-1", RAW, None); // Declared TIMESTAMP but not real storage Text.
        assert_cell(&rt, "cell-2-1", RAW, None); // Same TIMESTAMP and real Text, but a different row with no marker.
        assert_eq!(rt.state.grid.original(0, 1), RAW);
        assert_eq!(rt.state.grid.copy_source_cell(0, 1), Some(RAW));
        assert_eq!(rt.state.grid.sort(), Some((1, true)));
        rt.state.grid.select(0, 1);
        assert_eq!(rt.state.grid.copy_tsv(), RAW);
        rt.state.grid.begin_edit();
        assert!(rt.state.grid.is_editing());
        assert_eq!(rt.state.grid.editor.text.as_str(), RAW);
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("grid-editor").is_some());
        assert_eq!(
            rt.elements()
                .iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some("cell-0-1"))
                .expect("active editor cell")
                .help,
            None
        );

        // Once staged, even a lexically eligible replacement remains the
        // original edit text and never masquerades as fresh host data.
        const DRAFT: &str = "2030-08-01T02:03:04+03:00";
        rt.state.grid.editor = rune::TextEdit::new(DRAFT);
        rt.state.grid.commit_edit();
        rt.invalidate();
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(0.0);
        assert_cell(&rt, "cell-0-1", DRAFT, None);
        let batch = rt
            .state
            .grid
            .commit_batch()
            .expect("the original edit is intact");
        assert_eq!(
            batch.rows[0].changes[0],
            ("instant".into(), Some(RAW.into()), Some(DRAFT.into()))
        );
    }

    #[test]
    fn native_sqlite_time_display_uses_the_raw_ordinal_after_column_projection() {
        let mut state = fixture();
        let proof = state
            .grid
            .temporal_paint_fixture
            .as_mut()
            .unwrap()
            .receipt
            .as_mut()
            .unwrap();
        // These deliberately invalid side entries simulate a broken future
        // decoder. Exact type/name still protect the underlying columns.
        proof.temporal_text.0.insert(
            (0, 2),
            TemporalTextEvidence {
                raw_name: "note".into(),
                ..instant_text()
            },
        );
        proof.temporal_text.0.insert(
            (0, 3),
            TemporalTextEvidence {
                raw_name: "date".into(),
                declaration: TemporalDeclaration::DateTime,
                ..instant_text()
            },
        );
        state
            .grid
            .set_displayed_columns(Some(&["instant".into(), "note".into(), "date".into()]));
        let rt = render_fixture(state);
        assert!(rt.find("cell-0-0").is_none());
        assert_cell(&rt, "cell-0-1", UTC, Some(&format!("UTC: {UTC}")));
        assert_cell(&rt, "cell-0-2", RAW, None);
        assert_cell(&rt, "cell-0-3", RAW, None);
    }

    #[test]
    fn proof_index_and_preference_epoch_never_guess_duplicates_or_recycle() {
        assert!(
            TemporalTextIndex::from_markers(
                3,
                4,
                [((0, 1), instant_text()), ((0, 1), instant_text()),]
            )
            .is_none(),
            "even byte-identical duplicate marker poisons the receipt"
        );
        assert!(
            TemporalTextIndex::from_markers(
                3,
                4,
                [((0, 1), instant_text()), ((3, 1), instant_text()),]
            )
            .is_none(),
            "out-of-bounds row does not alias another cell"
        );
        assert!(
            TemporalTextIndex::from_markers(3, 4, [((0, 4), instant_text()),]).is_none(),
            "out-of-bounds ordinal does not alias another cell"
        );

        let mut pref = CommittedPreference::default();
        assert!(pref.enabled_epoch().is_none());
        pref.transition(PreferenceState::CanonicalNativeIsoEnabled);
        let first = pref.enabled_epoch().expect("new committed opt-in");
        for forbidden in [PreferenceState::Off, PreferenceState::InvalidOrUnsupported] {
            pref.transition(forbidden);
            assert!(pref.enabled_epoch().is_none());
            pref.transition(PreferenceState::CanonicalNativeIsoEnabled);
            assert_ne!(pref.enabled_epoch(), Some(first));
        }
        pref.revision = Some(u64::MAX);
        pref.transition(PreferenceState::Off);
        pref.transition(PreferenceState::CanonicalNativeIsoEnabled);
        assert!(
            pref.enabled_epoch().is_none(),
            "exhausted epoch can never be reused"
        );
    }

    #[test]
    fn native_sqlite_time_display_rejects_an_in_flight_receipt_from_before_off_or_invalid() {
        for disabled in [PreferenceState::Off, PreferenceState::InvalidOrUnsupported] {
            let mut state = fixture();
            let mut staged = state.grid.temporal_paint_fixture.take().unwrap();
            let before = staged.committed_preference.enabled_epoch();
            state.reload_table_page();
            let generation = state.read_generation;
            let queued = staged.receipt.as_mut().unwrap();
            queued.read_generation = generation;
            assert_eq!(Some(queued.preference_epoch), before);
            // Same final committed configuration but a different opt-in
            // epoch while the genuine ordinary read remains in flight.
            staged.committed_preference.transition(disabled);
            staged
                .committed_preference
                .transition(PreferenceState::CanonicalNativeIsoEnabled);
            assert_ne!(staged.committed_preference.enabled_epoch(), before);
            let delivery = page(state.effective_table_page_size("events"));
            state.deliver_host_job(AdapterDelivery::NativeTablePage {
                generation,
                page: Ok(delivery),
            });
            state.grid.temporal_paint_fixture = Some(staged);
            let rt = render_fixture(state);
            assert_cell(&rt, "cell-0-1", RAW, None);
        }
    }

    #[test]
    fn native_sqlite_time_display_rejects_the_previous_tab_with_identical_table_and_preference() {
        let mut state = fixture();
        let mut staged = state.grid.temporal_paint_fixture.take().unwrap();
        let old_tab = state.tabs.selected().unwrap().id;
        assert!(state.tabs.close(old_tab));
        let new_tab = state.tabs.open(TabKind::Table, "events").unwrap();
        assert_ne!(old_tab, new_tab);
        assert!(state.show_table("events"));
        let generation = state.read_generation;
        let delivery = page(state.effective_table_page_size("events"));
        state.deliver_host_job(AdapterDelivery::NativeTablePage {
            generation,
            page: Ok(delivery),
        });
        // Even if a decoder reports the newest generation for the same
        // table, the old tab's proof cannot be applied to the new tab.
        staged.receipt.as_mut().unwrap().read_generation = generation;
        state.grid.temporal_paint_fixture = Some(staged);
        let rt = render_fixture(state);
        assert_cell(&rt, "cell-0-1", RAW, None);
    }

    use datazen_ui_api::native_table_time_display::{
        Ack, Candidate, CellEvidence, Context, PreferenceEpoch, Ticket,
    };
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    #[derive(Clone)]
    enum BridgeCall {
        Stock,
        Structure { generation: u32, table: String },
        Scoped(Candidate),
        Ack(Ack),
        Retire(Candidate),
    }

    struct BridgePort {
        context: Rc<RefCell<Context>>,
        context_ready: Rc<Cell<bool>>,
        calls: Rc<RefCell<Vec<BridgeCall>>>,
        accept: Rc<Cell<bool>>,
    }

    datazen_ui_api::default_desktop_ports!(BridgePort, except QueryPort);

    impl datazen_ui_api::ports::ConnectionPort for BridgePort {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(vec![])
        }

        fn native_navigator_objects_attachment(&self) -> Option<Attachment> {
            Some(self.context.borrow().attachment.clone())
        }
    }

    impl datazen_ui_api::ports::QueryPort for BridgePort {
        fn native_editor_profile(
            &self,
            engine: &str,
        ) -> Option<datazen_ui_api::native_navigator_objects::EditorProfile<'_>> {
            crate::data_grid::tests::editor_profile(engine)
        }
    }

    impl datazen_ui_api::ports::TablePort for BridgePort {
        fn supports_native_table_transactions(&self) -> bool {
            true
        }

        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            panic!("only queued reads are expected")
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("Time Display cannot write")
        }

        fn native_table_time_display_context(&self) -> Option<Context> {
            self.context_ready
                .get()
                .then(|| self.context.borrow().clone())
        }

        fn begin_native_table_time_display(&mut self, candidate: Candidate) -> bool {
            self.calls.borrow_mut().push(BridgeCall::Scoped(candidate));
            true
        }

        fn retire_native_table_time_display(&mut self, candidate: &Candidate) {
            self.calls
                .borrow_mut()
                .push(BridgeCall::Retire(candidate.clone()));
        }

        fn accept_native_table_time_display(&mut self, ack: Ack) -> bool {
            if self.accept.get() {
                self.calls.borrow_mut().push(BridgeCall::Ack(ack));
                true
            } else {
                false
            }
        }
    }

    impl DesktopAdapter for BridgePort {
        fn begin_job(&mut self, job: AdapterJob) -> bool {
            let call = match job {
                AdapterJob::ReadTable { .. } => BridgeCall::Stock,
                AdapterJob::ReadStructure { generation, table } => {
                    assert_eq!(table, "events");
                    BridgeCall::Structure { generation, table }
                }
                other => panic!("unexpected bridge fixture job: {other:?}"),
            };
            self.calls.borrow_mut().push(call);
            true
        }
    }

    struct BridgeFixture {
        rt: Runtime<AppState>,
        context: Rc<RefCell<Context>>,
        context_ready: Rc<Cell<bool>>,
        calls: Rc<RefCell<Vec<BridgeCall>>>,
        accept: Rc<Cell<bool>>,
    }

    fn accepted_read_only_page(size: u32) -> NativeTablePage {
        let mut raw = page(size);
        raw.page.sort = None;
        raw.page.read_only = Some("Read-only fixture".into());
        raw
    }

    fn nonzero(value: u64) -> NonZeroU64 {
        NonZeroU64::new(value).unwrap()
    }

    fn bridge_fixture() -> BridgeFixture {
        let mut state = fixture();
        let current = state.desktop.native_navigator_objects_attachment().unwrap();
        let context = Rc::new(RefCell::new(Context {
            attachment: current,
            preference_epoch: PreferenceEpoch::new(nonzero(1)),
        }));
        let calls = Rc::new(RefCell::new(Vec::new()));
        let accept = Rc::new(Cell::new(true));
        let context_ready = Rc::new(Cell::new(true));
        state.desktop = Box::new(BridgePort {
            context: context.clone(),
            context_ready: context_ready.clone(),
            calls: calls.clone(),
            accept: accept.clone(),
        });
        assert!(state.show_table("events"));
        assert!(!state.can_request_table_time_display());
        let generation = state.read_generation;
        let page = accepted_read_only_page(state.effective_table_page_size("events"));
        state.deliver_host_job(AdapterDelivery::NativeTablePage {
            generation,
            page: Ok(page),
        });
        let rt = render_fixture(state);
        assert_cell(&rt, "cell-0-1", RAW, None);
        assert!(matches!(calls.borrow().as_slice(), [BridgeCall::Stock]));
        BridgeFixture {
            rt,
            context,
            context_ready,
            calls,
            accept,
        }
    }

    fn click(rt: &mut Runtime<AppState>, key: &str) {
        let (x, y) = rt
            .find(key)
            .unwrap_or_else(|| panic!("missing control {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.invalidate();
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(0.0);
    }

    fn assert_route_structure_jobs(calls: &[BridgeCall], before: u32) {
        assert!(matches!(calls, [
            BridgeCall::Structure { generation: ddl, table: ddl_table },
            BridgeCall::Structure { generation: data, table: data_table },
        ] if *ddl == before + 1 && *data == before + 2
            && ddl_table == "events" && data_table == "events"));
    }

    fn last_candidate(calls: &Rc<RefCell<Vec<BridgeCall>>>) -> Candidate {
        match calls.borrow().last() {
            Some(BridgeCall::Scoped(candidate)) => candidate.clone(),
            _ => panic!("no scoped call"),
        }
    }

    const FRESH_RAW: &str = "2030-08-01T02:03:04+03:00";
    const FRESH_UTC: &str = "2030-07-31T23:03:04Z";
    const NAIVE: &str = "2030-08-01T02:03:04";
    const NEAR_INVALID: &str = "2030-02-29T02:03:04Z";

    fn temporal_page(
        candidate: &Candidate,
        stamps: &[Option<&str>],
    ) -> (NativeTablePage, Delivery) {
        let mut page = accepted_read_only_page(candidate.owner.page_size);
        page.page.rows.clear();
        page.cell_copy_kinds.clear();
        page.page.total_rows = stamps.len() as u32;
        page.row_count = NativeTableRowCount::Exact(stamps.len() as u64);
        let mut cells = Vec::new();
        for (row, stamp) in stamps.iter().enumerate() {
            let kind = if let Some(raw_text) = stamp {
                cells.push(CellEvidence {
                    row: row as u32,
                    ordinal: 1,
                    raw_name: "instant".into(),
                    declaration: TemporalDeclaration::Timestamp,
                    raw_text: (*raw_text).into(),
                });
                NativeCellCopyKind::Text
            } else {
                NativeCellCopyKind::Null
            };
            page.page.rows.push(vec![
                (row + 1).to_string(),
                stamp.unwrap_or_default().into(),
                String::new(),
                String::new(),
            ]);
            page.cell_copy_kinds.push(vec![
                NativeCellCopyKind::Scalar,
                kind,
                NativeCellCopyKind::Text,
                NativeCellCopyKind::Text,
            ]);
        }
        (
            page,
            Delivery {
                owner: candidate.owner.clone(),
                ticket: Ticket::new(nonzero(42)),
                cells,
            },
        )
    }

    fn scoped_delivery(candidate: &Candidate, invalid_marker: bool) -> AdapterDelivery {
        let mut page = accepted_read_only_page(candidate.owner.page_size);
        page.page.rows[0][1] = FRESH_RAW.into();
        let marker = CellEvidence {
            row: 0,
            ordinal: 1,
            raw_name: "instant".into(),
            declaration: TemporalDeclaration::Timestamp,
            raw_text: FRESH_RAW.into(),
        };
        let cells = if invalid_marker {
            vec![marker.clone(), marker]
        } else {
            vec![marker]
        };
        AdapterDelivery::NativeTableTimeDisplay {
            generation: candidate.owner.read_generation,
            page: Ok(page),
            proof: Some(Delivery {
                owner: candidate.owner.clone(),
                ticket: Ticket::new(nonzero(42)),
                cells,
            }),
        }
    }

    fn scoped_commit(candidate: &Candidate, ticket: u64, committed: bool) -> AdapterDelivery {
        AdapterDelivery::NativeTableTimeDisplayCommitted {
            ack: Ack {
                owner: candidate.owner.clone(),
                ticket: Ticket::new(nonzero(ticket)),
            },
            committed,
        }
    }

    fn apply_delivery(rt: &mut Runtime<AppState>, delivery: AdapterDelivery) {
        rt.state.deliver_host_job(delivery);
        rt.invalidate();
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(0.0);
    }

    #[test]
    fn verified_cell_evidence_requires_exact_name_kind_row_ordinal_and_original_bytes() {
        let raw = accepted_read_only_page(25);
        let state = fixture();
        let attachment = state.desktop.native_navigator_objects_attachment().unwrap();
        let owner = Owner {
            context: Context {
                attachment,
                preference_epoch: PreferenceEpoch::new(nonzero(1)),
            },
            ui_tab: 1,
            read_generation: 2,
            catalog_database: "catalog-db".into(),
            catalog_schema: "friendly-label-is-not-physical-namespace".into(),
            physical_database: "main".into(),
            physical_namespace: None,
            table: "events".into(),
            page: 0,
            page_size: 25,
        };
        let marker = CellEvidence {
            row: 0,
            ordinal: 1,
            raw_name: "instant".into(),
            declaration: TemporalDeclaration::Timestamp,
            raw_text: RAW.into(),
        };
        let mut proof = Delivery {
            owner,
            ticket: Ticket::new(nonzero(42)),
            cells: vec![marker.clone()],
        };
        assert!(AcceptedPaint::validate(&raw, &proof).is_some());
        for cells in [
            vec![marker.clone(), marker.clone()],
            vec![CellEvidence {
                row: 1,
                ..marker.clone()
            }],
            vec![CellEvidence {
                ordinal: 4,
                ..marker.clone()
            }],
            vec![CellEvidence {
                declaration: TemporalDeclaration::DateTime,
                ..marker.clone()
            }],
            vec![CellEvidence {
                raw_name: "Instant".into(),
                ..marker.clone()
            }],
            vec![CellEvidence {
                raw_text: UTC.into(),
                ..marker.clone()
            }],
        ] {
            proof.cells = cells;
            assert!(AcceptedPaint::validate(&raw, &proof).is_none());
        }
    }

    #[test]
    fn authentic_mixed_or_empty_proof_paints_only_strict_values_and_checks_every_marker() {
        let BridgeFixture { mut rt, calls, .. } = bridge_fixture();
        click(&mut rt, "table-time-display-refresh");
        let candidate = last_candidate(&calls);
        let (page, proof) = temporal_page(
            &candidate,
            &[
                Some(FRESH_RAW),
                Some(NAIVE),
                Some(""),
                Some(NEAR_INVALID),
                None,
            ],
        );
        let paint = AcceptedPaint::validate(&page, &proof).expect("all markers are authentic");
        assert_eq!(
            paint.temporal_text.0.keys().copied().collect::<Vec<_>>(),
            [(0, 1)]
        );
        assert_eq!(paint.temporal_text.0[&(0, 1)].raw_text, FRESH_RAW);

        let naive = &proof.cells[1];
        let empty = &proof.cells[2];
        for extra in [
            naive.clone(),
            empty.clone(),
            CellEvidence {
                row: 4,
                ..empty.clone()
            }, // NULL, not empty TEXT
            CellEvidence {
                row: 5,
                ..empty.clone()
            }, // out of bounds
        ] {
            let mut forged = proof.clone();
            forged.cells.push(extra);
            assert!(AcceptedPaint::validate(&page, &forged).is_none());
        }
        for replacement in [
            CellEvidence {
                raw_text: "2030-08-01T02:03:05".into(),
                ..naive.clone()
            },
            CellEvidence {
                raw_name: "Instant".into(),
                ..naive.clone()
            },
            CellEvidence {
                declaration: TemporalDeclaration::DateTime,
                ..naive.clone()
            },
        ] {
            let mut forged = proof.clone();
            forged.cells[1] = replacement;
            assert!(AcceptedPaint::validate(&page, &forged).is_none());
        }
        let long = "x".repeat(MAX_MARKER_TEXT_BYTES + 1);
        let (oversized, proof) = temporal_page(&candidate, &[Some(FRESH_RAW), Some(&long)]);
        assert!(AcceptedPaint::validate(&oversized, &proof).is_none());

        let (null_only, proof) = temporal_page(&candidate, &[None]);
        assert!(proof.cells.is_empty());
        assert!(AcceptedPaint::validate(&null_only, &proof)
            .unwrap()
            .temporal_text
            .0
            .is_empty());
        let (mut empty_page, proof) = temporal_page(&candidate, &[]);
        assert!(proof.cells.is_empty());
        assert!(AcceptedPaint::validate(&empty_page, &proof)
            .unwrap()
            .temporal_text
            .0
            .is_empty());
        empty_page.row_count = NativeTableRowCount::Exact(1);
        assert!(AcceptedPaint::validate(&empty_page, &proof).is_none());
    }

    #[test]
    fn mixed_raw_and_empty_pages_replace_old_paint_only_after_exact_worker_commit() {
        let BridgeFixture { mut rt, calls, .. } = bridge_fixture();
        let mixed = [
            Some(FRESH_RAW),
            Some(NAIVE),
            Some(""),
            Some(NEAR_INVALID),
            None,
        ];
        let raw_only = [Some(NAIVE), Some(""), Some(NEAR_INVALID), None];
        let prior_generation = rt.state.read_generation;
        click(&mut rt, "table-time-display-refresh");
        let unproven = last_candidate(&calls);
        let (empty_page, _) = temporal_page(&unproven, &[]);
        apply_delivery(
            &mut rt,
            AdapterDelivery::NativeTableTimeDisplay {
                generation: unproven.owner.read_generation,
                page: Ok(empty_page),
                proof: None,
            },
        );
        assert_eq!(rt.state.read_generation, prior_generation);
        assert_eq!(rt.state.grid.copy_source_cell(0, 1), Some(RAW));
        assert!(matches!(calls.borrow().as_slice(),
            [BridgeCall::Stock, BridgeCall::Scoped(request), BridgeCall::Retire(retired)]
            if request == &unproven && retired == &unproven));

        for (stamps, old_first, new_first) in [
            (&mixed[..], RAW, Some(FRESH_RAW)),
            (&raw_only[..], FRESH_RAW, Some(NAIVE)),
            (&[][..], NAIVE, None),
        ] {
            let prior_generation = rt.state.read_generation;
            click(&mut rt, "table-time-display-refresh");
            let candidate = last_candidate(&calls);
            let (page, proof) = temporal_page(&candidate, stamps);
            apply_delivery(
                &mut rt,
                AdapterDelivery::NativeTableTimeDisplay {
                    generation: candidate.owner.read_generation,
                    page: Ok(page),
                    proof: Some(proof),
                },
            );
            assert_eq!(rt.state.grid.copy_source_cell(0, 1), Some(old_first));
            assert_eq!(rt.state.read_generation, prior_generation);
            assert!(matches!(calls.borrow().last(), Some(BridgeCall::Ack(ack))
                if ack.owner == candidate.owner));
            apply_delivery(&mut rt, scoped_commit(&candidate, 42, true));
            assert_eq!(rt.state.read_generation, candidate.owner.read_generation);
            assert_eq!(rt.state.grid.copy_source_cell(0, 1), new_first);
            assert_eq!(rt.state.grid.rows, stamps.len() as u32);
            assert!(rt.state.table_loading.is_none());
            match new_first {
                Some(FRESH_RAW) => {
                    assert_cell(
                        &rt,
                        "cell-0-1",
                        FRESH_UTC,
                        Some(&format!("UTC: {FRESH_UTC}")),
                    );
                    assert_cell(&rt, "cell-1-1", NAIVE, None);
                    assert_cell(&rt, "cell-3-1", NEAR_INVALID, None);
                    assert_eq!(rt.state.grid.copy_source_cell(2, 1), Some(""));
                    assert_eq!(rt.state.grid.copy_source_cell(4, 1), Some(""));
                }
                Some(NAIVE) => assert_cell(&rt, "cell-0-1", NAIVE, None),
                None => assert!(rt.find("cell-0-1").is_none()),
                _ => unreachable!(),
            }
        }
    }

    #[test]
    fn native_sqlite_time_display_explicit_control_acks_once_and_ordinary_refresh_stays_raw() {
        let BridgeFixture {
            mut rt,
            context,
            calls,
            ..
        } = bridge_fixture();
        click(&mut rt, "table-data-refresh");
        assert!(matches!(
            calls.borrow().as_slice(),
            [BridgeCall::Stock, BridgeCall::Stock]
        ));
        let generation = rt.state.read_generation;
        let page = accepted_read_only_page(rt.state.effective_table_page_size("events"));
        apply_delivery(
            &mut rt,
            AdapterDelivery::NativeTablePage {
                generation,
                page: Ok(page),
            },
        );
        click(&mut rt, "table-time-display-refresh");
        let candidate = last_candidate(&calls);
        assert_eq!(candidate.prior_read_generation, generation);
        assert_eq!(candidate.owner.context, *context.borrow());
        assert_eq!(candidate.owner.physical_database, "main");
        assert!(candidate.owner.physical_namespace.is_none());
        assert_eq!(candidate.primary_key, "id");
        assert!(matches!(
            calls.borrow().as_slice(),
            [BridgeCall::Stock, BridgeCall::Stock, BridgeCall::Scoped(_)]
        ));
        assert_cell(&rt, "cell-0-1", RAW, None);
        apply_delivery(&mut rt, scoped_delivery(&candidate, false));
        assert_cell(&rt, "cell-0-1", RAW, None);
        assert_eq!(rt.state.read_generation, generation);
        assert_eq!(rt.state.grid.copy_source_cell(0, 1), Some(RAW));
        apply_delivery(&mut rt, scoped_commit(&candidate, 43, true));
        assert_cell(&rt, "cell-0-1", RAW, None);
        assert_eq!(
            rt.state.table_loading,
            Some(candidate.owner.read_generation)
        );
        apply_delivery(&mut rt, scoped_delivery(&candidate, false));
        apply_delivery(&mut rt, scoped_commit(&candidate, 42, true));
        assert_cell(
            &rt,
            "cell-0-1",
            FRESH_UTC,
            Some(&format!("UTC: {FRESH_UTC}")),
        );
        assert_eq!(rt.state.read_generation, candidate.owner.read_generation);
        assert_eq!(rt.state.grid.original(0, 1), FRESH_RAW);
        assert_eq!(rt.state.grid.copy_source_cell(0, 1), Some(FRESH_RAW));
        assert!(matches!(calls.borrow().last(), Some(BridgeCall::Ack(ack))
            if ack.owner == candidate.owner && ack.ticket == Ticket::new(nonzero(42))));
        apply_delivery(&mut rt, scoped_delivery(&candidate, false));
        apply_delivery(&mut rt, scoped_commit(&candidate, 42, true));
        assert_eq!(
            calls
                .borrow()
                .iter()
                .filter(|e| matches!(e, BridgeCall::Ack(_)))
                .count(),
            1
        );
        context.borrow_mut().preference_epoch = PreferenceEpoch::new(nonzero(3));
        rt.invalidate();
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(0.0);
        assert_cell(&rt, "cell-0-1", FRESH_RAW, None);
        assert_eq!(rt.state.grid.original(0, 1), FRESH_RAW);
    }

    #[test]
    fn native_sqlite_time_display_bridge_refuses_stale_duplicate_and_unacknowledged_deliveries() {
        for (stale_epoch, duplicate_marker, ack_enqueue_failure) in [
            (true, false, false),
            (false, true, false),
            (false, false, true),
        ] {
            let BridgeFixture {
                mut rt,
                context,
                calls,
                accept,
                ..
            } = bridge_fixture();
            click(&mut rt, "table-time-display-refresh");
            let candidate = last_candidate(&calls);
            if stale_epoch {
                context.borrow_mut().preference_epoch = PreferenceEpoch::new(nonzero(3));
            }
            accept.set(!ack_enqueue_failure);
            apply_delivery(&mut rt, scoped_delivery(&candidate, duplicate_marker));
            apply_delivery(&mut rt, scoped_delivery(&candidate, false));
            assert_cell(&rt, "cell-0-1", RAW, None);
            assert_eq!(rt.state.grid.original(0, 1), RAW);
            assert!(rt.state.table_loading.is_none());
            assert!(matches!(calls.borrow().as_slice(),
                [BridgeCall::Stock, BridgeCall::Scoped(request), BridgeCall::Retire(retired)]
                if request == retired));
        }
    }

    #[test]
    fn native_sqlite_time_display_retires_actual_data_route_even_when_reselected_before_delivery() {
        let BridgeFixture { mut rt, calls, .. } = bridge_fixture();
        let stock_generation = rt.state.read_generation;
        let old_control = rt.state.table_time_display_control().unwrap();
        click(&mut rt, "table-time-display-refresh");
        let first = last_candidate(&calls);
        assert_eq!(rt.state.read_generation, stock_generation);
        let before_structure = rt.state.structure_generation;
        rt.state.set_table_view(TableView::Ddl);
        rt.state.set_table_view(TableView::Data);
        assert!(rt.state.table_loading.is_none());
        assert_eq!(rt.state.read_generation, stock_generation);
        assert!(rt.state.table_page_size_control_owner().is_some());
        rt.state
            .request_table_time_display(old_control.0, &old_control.1);
        apply_delivery(&mut rt, scoped_delivery(&first, false));
        assert_cell(&rt, "cell-0-1", RAW, None);
        {
            let calls = calls.borrow();
            let [BridgeCall::Stock, BridgeCall::Scoped(request), BridgeCall::Retire(retired), structure @ ..] =
                calls.as_slice()
            else {
                panic!("expected stock read, scoped request and retirement before structure reads");
            };
            assert_eq!(request, retired);
            assert_route_structure_jobs(structure, before_structure);
        }

        click(&mut rt, "table-time-display-refresh");
        let second = last_candidate(&calls);
        assert_ne!(first.owner.read_generation, second.owner.read_generation);
        assert_eq!(second.prior_read_generation, stock_generation);
        apply_delivery(&mut rt, scoped_delivery(&first, false));
        assert_eq!(rt.state.table_loading, Some(second.owner.read_generation));
        apply_delivery(&mut rt, scoped_delivery(&second, false));
        apply_delivery(&mut rt, scoped_commit(&second, 42, true));
        assert_cell(
            &rt,
            "cell-0-1",
            FRESH_UTC,
            Some(&format!("UTC: {FRESH_UTC}")),
        );
        assert_eq!(rt.state.grid.copy_source_cell(0, 1), Some(FRESH_RAW));
        assert!(matches!(calls.borrow().as_slice(),
            [BridgeCall::Stock, BridgeCall::Scoped(_), BridgeCall::Retire(_),
                BridgeCall::Structure { .. }, BridgeCall::Structure { .. },
                BridgeCall::Scoped(_), BridgeCall::Ack(ack)]
            if ack.owner == second.owner));
    }

    #[test]
    fn native_sqlite_time_display_worker_refusal_timeout_or_route_race_preserves_raw_owner() {
        for outcome in [
            "worker-refusal",
            "timeout",
            "late-after-route",
            "late-after-epoch",
        ] {
            let BridgeFixture {
                mut rt,
                context,
                calls,
                ..
            } = bridge_fixture();
            let published = rt.state.read_generation;
            click(&mut rt, "table-time-display-refresh");
            let candidate = last_candidate(&calls);
            // Success before a stage must not mint a page. Even real ACK
            // enqueue after the stage is not authority to publish one.
            apply_delivery(&mut rt, scoped_commit(&candidate, 42, true));
            apply_delivery(&mut rt, scoped_delivery(&candidate, false));
            assert_cell(&rt, "cell-0-1", RAW, None);
            assert_eq!(rt.state.read_generation, published);
            let before_structure = rt.state.structure_generation;
            match outcome {
                "worker-refusal" => apply_delivery(&mut rt, scoped_commit(&candidate, 42, false)),
                "timeout" => {
                    let mut tx = rune::Tx::default();
                    assert!(!rt.state.poll_table_time_display(1.0, &mut tx));
                    assert!(rt.state.poll_table_time_display(7.0, &mut tx));
                }
                "late-after-route" => {
                    rt.state.set_table_view(TableView::Ddl);
                    rt.state.set_table_view(TableView::Data);
                }
                "late-after-epoch" => {
                    context.borrow_mut().preference_epoch = PreferenceEpoch::new(nonzero(3));
                }
                _ => unreachable!(),
            }
            apply_delivery(&mut rt, scoped_commit(&candidate, 42, true));
            assert_eq!(rt.state.read_generation, published, "{outcome}");
            assert_eq!(rt.state.grid.copy_source_cell(0, 1), Some(RAW));
            assert!(rt.state.table_loading.is_none());
            assert_eq!(
                rt.state.table_page_size_control_owner().unwrap().2,
                published
            );
            assert_cell(&rt, "cell-0-1", RAW, None);
            {
                let calls = calls.borrow();
                let [BridgeCall::Stock, BridgeCall::Scoped(request), BridgeCall::Ack(_), BridgeCall::Retire(retired), structure @ ..] =
                    calls.as_slice()
                else {
                    panic!("expected exact stock, scoped, ACK and retirement sequence: {outcome}");
                };
                assert_eq!(request, retired);
                if outcome == "late-after-route" {
                    assert_route_structure_jobs(structure, before_structure);
                } else {
                    assert!(structure.is_empty(), "{outcome}");
                }
            }
            click(&mut rt, "table-time-display-refresh");
            let retry = last_candidate(&calls);
            assert_eq!(retry.prior_read_generation, published);
            assert!(retry.owner.read_generation > candidate.owner.read_generation);
        }
    }

    #[test]
    fn native_sqlite_time_display_transient_verification_waits_but_never_publishes_unverified() {
        for finish_verified in [true, false] {
            let BridgeFixture {
                mut rt,
                context_ready,
                calls,
                ..
            } = bridge_fixture();
            let published = rt.state.read_generation;
            click(&mut rt, "table-time-display-refresh");
            let candidate = last_candidate(&calls);
            let mut tx = rune::Tx::default();
            context_ready.set(false);
            assert!(!rt.state.poll_table_time_display(0.0, &mut tx));
            assert_eq!(
                rt.state.table_loading,
                Some(candidate.owner.read_generation)
            );
            context_ready.set(true);
            apply_delivery(&mut rt, scoped_delivery(&candidate, false));
            context_ready.set(false);
            assert!(!rt.state.poll_table_time_display(1.0, &mut tx));
            assert_eq!(rt.state.read_generation, published);
            assert_cell(&rt, "cell-0-1", RAW, None);

            context_ready.set(finish_verified);
            apply_delivery(&mut rt, scoped_commit(&candidate, 42, true));
            assert_eq!(
                rt.state.read_generation,
                if finish_verified {
                    candidate.owner.read_generation
                } else {
                    published
                }
            );
            assert_eq!(
                rt.state.grid.copy_source_cell(0, 1),
                Some(if finish_verified { FRESH_RAW } else { RAW })
            );
            assert!(rt.state.table_loading.is_none());
        }
    }

    #[test]
    fn native_sqlite_time_display_stays_raw_off_pending_stale_and_mismatched() {
        fn proof(state: &mut AppState) -> &mut QualifiedReceipt {
            state
                .grid
                .temporal_paint_fixture
                .as_mut()
                .unwrap()
                .receipt
                .as_mut()
                .unwrap()
        }
        let variants: [fn(&mut AppState); 14] = [
            |s| s.grid.temporal_paint_fixture = None,
            |s| {
                s.grid
                    .temporal_paint_fixture
                    .as_mut()
                    .unwrap()
                    .committed_preference
                    .transition(PreferenceState::Off)
            },
            |s| {
                s.reload_table_page();
            },
            |s| {
                proof(s).read_generation += 1;
            },
            |s| {
                proof(s).tab += 1;
            },
            |s| {
                proof(s).attachment.attachment_token.push('x');
            },
            |s| {
                proof(s).catalog_database.push('x');
            },
            |s| {
                proof(s).physical_database = "temp".into();
            },
            |s| {
                proof(s).physical_namespace = Some(String::new());
            },
            |s| {
                proof(s).raw_table = "Events".into();
            },
            |s| {
                proof(s).temporal_text.0.get_mut(&(0, 1)).unwrap().raw_name = "Instant".into();
            },
            |s| {
                proof(s)
                    .temporal_text
                    .0
                    .get_mut(&(0, 1))
                    .unwrap()
                    .declaration = TemporalDeclaration::DateTime;
            },
            |s| {
                proof(s).temporal_text.0.get_mut(&(0, 1)).unwrap().raw_text = UTC.into();
            },
            |s| {
                proof(s).temporal_text.0.remove(&(0, 1));
            },
        ];
        for variant in variants {
            let mut state = fixture();
            variant(&mut state);
            let rt = render_fixture(state);
            assert_cell(&rt, "cell-0-1", RAW, None);
        }
        let mut state = fixture();
        assert!(current_receipt(&state, &state.grid, GridSlot::Result).is_none());
        assert!(current_receipt(&state, &state.grid, GridSlot::SyncPreview).is_none());
        let fixture = state.grid.temporal_paint_fixture.take().unwrap();
        state.grid.load_page(&page(25).page);
        state.grid.temporal_paint_fixture = Some(fixture);
        let rt = render_fixture(state);
        assert_cell(&rt, "cell-0-1", RAW, None);
    }
}
