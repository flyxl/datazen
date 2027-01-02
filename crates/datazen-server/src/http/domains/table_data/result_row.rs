use datazen::execution::ResultChunk;
use datazen::shared::context::RequestContext;
use datazen::shared::error::ApiError;
use datazen::shared::id::{ArtifactId, Counter};
use datazen::table_editing::ArtifactChunkReader;
use serde_json::Value;

pub(super) async fn read_statement_row(
    reader: &dyn ArtifactChunkReader,
    ctx: &RequestContext,
    artifacts: &[ArtifactId],
    statement_index: u32,
    mut row_index: usize,
) -> Result<Option<Value>, ApiError> {
    let mut row = None;
    for artifact in artifacts {
        let first = reader.read_chunk(ctx, artifact, Counter::ZERO).await?;
        let count = first.published_chunk_count.get();
        if count == 0 {
            continue;
        }
        row = row.or_else(|| take_statement_row(first, statement_index, &mut row_index));
        for index in 1..count {
            let chunk = reader
                .read_chunk(ctx, artifact, Counter::new(index))
                .await?;
            row = row.or_else(|| take_statement_row(chunk, statement_index, &mut row_index));
        }
    }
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
