use super::DataGrid;
use crate::components::data_table::detail_panel::OwnedValue;
use datazen_ui_api::{
    AiChatResultPreview, AiPreviewCell, NativeQueryArtifact, QueryExecutionStats,
};

impl DataGrid {
    pub(crate) fn ai_chat_preview_head(
        &self,
        max_columns: u32,
        max_rows: u32,
        max_chars: usize,
    ) -> Option<AiChatResultPreview> {
        self.source.as_ref()?;
        let raw = (0..self.displayed_count().min(max_columns))
            .map(|display| self.displayed_raw(display))
            .collect::<Option<Vec<_>>>()?;
        if raw.is_empty() {
            return None;
        }
        let columns = raw
            .iter()
            .map(|&raw| self.column_name(raw).map(str::to_owned))
            .collect::<Option<Vec<_>>>()?;
        let rows = (0..self.rows.min(max_rows))
            .map(|row| {
                let original = match &self.result_rows {
                    Some(rows) => *rows.get(row as usize)?,
                    None => row as usize,
                };
                raw.iter()
                    .map(|&column| match self.query_detail_value(original, column) {
                        OwnedValue::Null => Some(AiPreviewCell::Null),
                        OwnedValue::Scalar(text) => Some(AiPreviewCell::String(
                            text.chars().take(max_chars).collect(),
                        )),
                        _ => None,
                    })
                    .collect::<Option<Vec<_>>>()
            })
            .collect::<Option<Vec<_>>>()
            .unwrap_or_default();
        Some(AiChatResultPreview {
            columns,
            rows,
            row_count: None,
            elapsed_ms: None,
        })
    }

    pub(crate) fn ai_chat_complete_count(
        &self,
        artifact: Option<&NativeQueryArtifact>,
        stats: Option<QueryExecutionStats>,
    ) -> Option<u64> {
        if !self.source_complete
            || stats
                .is_some_and(|stats| stats.affected_rows.is_some() || stats.truncated_to.is_some())
        {
            return None;
        }
        let count = self.source.as_ref()?.len() as u64;
        (artifact.is_some_and(|source| {
            u64::from(source.row_count) == count && source.columns == self.columns
        }) || (count == 0 && stats.is_some()))
        .then_some(count)
    }
}

#[cfg(test)]
mod tests;
