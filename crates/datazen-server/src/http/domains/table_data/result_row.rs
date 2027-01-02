use datazen::execution::ResultChunk;
use datazen::shared::context::RequestContext;
use datazen::shared::error::ApiError;
use datazen::shared::id::ArtifactId;
use datazen::table_editing::{ports::visit_artifact_chunks, ArtifactChunkReader};
use serde_json::Value;

pub(super) async fn read_statement_row(
    reader: &dyn ArtifactChunkReader,
    ctx: &RequestContext,
    artifacts: &[ArtifactId],
    statement_index: u32,
    mut row_index: usize,
) -> Result<Option<Value>, ApiError> {
    let mut row = None;
    visit_artifact_chunks(reader, ctx, artifacts, |chunk| {
        if row.is_none() {
            row = take_statement_row(chunk, statement_index, &mut row_index);
        }
    })
    .await?;
    Ok(row)
}

fn take_statement_row(
    mut chunk: ResultChunk,
    statement_index: u32,
    remaining: &mut usize,
) -> Option<Value> {
    if chunk.source.statement_index != statement_index {
        return None;
    }
    let rows = if chunk
        .output
        .as_ref()
        .and_then(|output| output.get("kind"))
        .and_then(Value::as_str)
        == Some("rows")
    {
        chunk.output.as_mut()?.get_mut("rows")?.as_array_mut()?
    } else {
        &mut chunk.rows
    };
    if *remaining < rows.len() {
        Some(rows.swap_remove(*remaining))
    } else {
        *remaining -= rows.len();
        None
    }
}

#[cfg(test)]
#[path = "result_row/tests.rs"]
mod tests;
