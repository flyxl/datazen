//! Typed integer and scalar projections of the bounded terminal report archive.
use super::{
    list_exact, list_matching, publish_checked, read_bounded, read_record, valid_names, Key,
    RunSummary, ScalarPayload, StoredScalar, Terminal, TerminalSeries,
};
use datazen_driver_api::retained_report::{
    IntegerReportProjection, IntegerReportTable, ReportScalar, ScalarReportProjection,
    ScalarReportTable,
};
use std::fs::File;
use uuid::Uuid;

// A checked driver identity is deliberately not the legacy SQLite identity.
// Keep the wire key unchanged; the driver domain-separates its digest.
pub(crate) struct IntegerTableHistory(Key);

impl IntegerTableHistory {
    pub(crate) fn from_verified(
        widget_birth: [u8; 32],
        workflow_revision: [u8; 32],
        connection_store_revision: [u8; 32],
        source_digest: [u8; 32],
    ) -> Self {
        Self(Key {
            widget_birth,
            workflow_revision,
            connection_store_revision,
            source_identity_digest: source_digest,
        })
    }

    pub(crate) fn publish(
        &self,
        root: &File,
        execution: Uuid,
        plan: &IntegerReportProjection,
        table: &IntegerReportTable,
        current: impl Fn() -> bool,
    ) -> Option<()> {
        let columns = std::iter::once(&plan.primary_key).chain(plan.additional.iter());
        if !current()
            || !(1..=7).contains(&plan.additional.len())
            || !(1..=256).contains(&plan.limit)
            || plan
                .additional
                .iter()
                .any(|c| c.eq_ignore_ascii_case(&plan.primary_key))
            || !columns.eq(table.columns.iter())
            || table.rows.len() > usize::from(plan.limit)
        {
            return None;
        }
        let mut keys = Vec::with_capacity(table.rows.len());
        let mut series: Vec<_> = plan
            .additional
            .iter()
            .map(|column| TerminalSeries {
                column: column.clone(),
                values: Vec::with_capacity(table.rows.len()),
            })
            .collect();
        for row in &table.rows {
            let (key, cells) = row.split_first()?;
            if cells.len() != series.len() {
                return None;
            }
            keys.push((*key)?);
            for (s, cell) in series.iter_mut().zip(cells) {
                s.values.push(*cell);
            }
        }
        let result = Terminal::from_projection(execution, self.0.clone(), keys, series).ok()?;
        publish_checked(root, result, &current).ok()?;
        current().then_some(())
    }

    pub(crate) fn list(
        &self,
        root: &File,
        plan: &IntegerReportProjection,
        current: impl Fn() -> bool,
    ) -> Option<Vec<RunSummary>> {
        if !current() {
            return None;
        }
        let runs = list_exact(root, &self.0, &plan.additional).ok()?;
        current().then_some(runs)
    }

    pub(crate) fn read(
        &self,
        root: &File,
        execution: Uuid,
        plan: &IntegerReportProjection,
        current: impl Fn() -> bool,
    ) -> Option<IntegerReportTable> {
        if !current() || execution.get_version_num() != 4 {
            return None;
        }
        let record = read_record(root, execution, &self.0).ok()?;
        if record.version != 3
            || !record.matches_series(&plan.additional)
            || record.integer_rows.len() > usize::from(plan.limit)
        {
            return None;
        }
        let columns = std::iter::once(plan.primary_key.clone())
            .chain(plan.additional.iter().cloned())
            .collect();
        let rows = record
            .integer_rows
            .into_iter()
            .enumerate()
            .map(|(i, key)| {
                std::iter::once(Some(key))
                    .chain(record.series.iter().map(|s| s.values[i]))
                    .collect()
            })
            .collect();
        current().then_some(IntegerReportTable { columns, rows })
    }
}

pub(crate) struct ScalarTableHistory {
    key: Key,
    columns: Vec<String>,
    limit: u16,
}

impl ScalarTableHistory {
    pub(crate) fn from_verified(
        widget_birth: [u8; 32],
        workflow_revision: [u8; 32],
        connection_store_revision: [u8; 32],
        source_digest: [u8; 32],
        plan: &ScalarReportProjection,
    ) -> Option<Self> {
        use sha2::{Digest, Sha256};
        if !(1..=256).contains(&plan.limit)
            || plan.table.is_empty()
            || plan.table.len() > 255
            || plan.table.contains('\0')
            || !(1..=7).contains(&plan.additional.len())
            || plan.primary_key.len() > 255
            || plan.additional.iter().any(|s| s.len() > 255)
        {
            return None;
        }
        let columns: Vec<_> = std::iter::once(&plan.primary_key)
            .chain(&plan.additional)
            .cloned()
            .collect();
        if !valid_names(&columns) {
            return None;
        }
        let mut hash = Sha256::new();
        hash.update(b"datazen-workflow-scalar-terminal-plan-v4");
        hash.update(source_digest);
        hash.update(plan.limit.to_be_bytes());
        for name in std::iter::once(&plan.table).chain(&columns) {
            hash.update((name.len() as u32).to_be_bytes());
            hash.update(name.as_bytes());
        }
        Some(Self {
            key: Key {
                widget_birth,
                workflow_revision,
                connection_store_revision,
                source_identity_digest: hash.finalize().into(),
            },
            columns,
            limit: plan.limit,
        })
    }

    pub(crate) fn publish(
        &self,
        root: &File,
        execution: Uuid,
        table: ScalarReportTable,
        current: impl Fn() -> bool,
    ) -> Option<()> {
        if !current()
            || execution.get_version_num() != 4
            || table.columns != self.columns
            || table.rows.len() > usize::from(self.limit)
        {
            return None;
        }
        let mut rows = Vec::with_capacity(table.rows.len());
        for row in table.rows {
            if row.len() != self.columns.len() {
                return None;
            }
            rows.push(
                row.into_iter()
                    .map(|cell| match cell {
                        ReportScalar::Null => StoredScalar::Null,
                        ReportScalar::Integer(n) => StoredScalar::Integer(n),
                        ReportScalar::Real(n) => StoredScalar::RealBits(n.to_bits()),
                        ReportScalar::Text(s) => StoredScalar::Text(s),
                    })
                    .collect(),
            );
        }
        let scalar = ScalarPayload {
            columns: table.columns,
            rows,
        };
        let completed_at_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_millis()
            .try_into()
            .ok()?;
        let terminal = Terminal {
            version: 4,
            key: self.key.clone(),
            execution,
            completed_at_ms,
            integer_rows: vec![],
            series: vec![],
            scalar: Some(scalar),
        };
        publish_checked(root, terminal, &current).ok()?;
        current().then_some(())
    }

    fn matches(&self, record: &Terminal) -> bool {
        record.version == 4
            && record.scalar.as_ref().is_some_and(|s| {
                s.columns == self.columns && s.rows.len() <= usize::from(self.limit)
            })
    }

    pub(crate) fn list(&self, root: &File, current: impl Fn() -> bool) -> Option<Vec<RunSummary>> {
        if !current() {
            return None;
        }
        let runs = list_matching(root, &self.key, true, |r| {
            self.matches(r).then_some(r.scalar.as_ref()?.rows.len())
        })
        .ok()?;
        current().then_some(runs)
    }

    pub(crate) fn read(
        &self,
        root: &File,
        execution: Uuid,
        current: impl Fn() -> bool,
    ) -> Option<ScalarReportTable> {
        if !current() || execution.get_version_num() != 4 {
            return None;
        }
        let record = read_bounded(root, execution, &self.key, true).ok()?;
        if !self.matches(&record) {
            return None;
        }
        let data = record.scalar?;
        let rows = data
            .rows
            .into_iter()
            .map(|row| {
                row.into_iter()
                    .map(|cell| match cell {
                        StoredScalar::Null => ReportScalar::Null,
                        StoredScalar::Integer(n) => ReportScalar::Integer(n),
                        StoredScalar::RealBits(b) => ReportScalar::Real(f64::from_bits(b)),
                        StoredScalar::Text(s) => ReportScalar::Text(s),
                    })
                    .collect()
            })
            .collect();
        current().then_some(ScalarReportTable {
            columns: data.columns,
            rows,
        })
    }
}
