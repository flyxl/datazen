//! A tab owns its page's row identities and the corresponding fallback writes.
//! Returning to a draft must not re-run a filter or sort against changed data.
use super::{MemoryWorkspace, OpenTable};
use std::collections::HashMap;

pub struct MemoryTableDraft {
    open: OpenTable,
    staged: HashMap<(u32, usize), String>,
}

impl MemoryWorkspace {
    pub fn take_table_draft(&mut self) -> Option<MemoryTableDraft> {
        let open = self.open.take()?;
        let (_, table) = self
            .tables
            .iter_mut()
            .find(|(name, _)| *name == open.name)?;
        Some(MemoryTableDraft {
            open,
            staged: std::mem::take(&mut table.staged),
        })
    }

    pub fn restore_table_draft(&mut self, draft: MemoryTableDraft) {
        if let Some((_, table)) = self
            .tables
            .iter_mut()
            .find(|(name, _)| *name == draft.open.name)
        {
            table.staged = draft.staged;
            self.open = Some(draft.open);
            self.result_open = false;
        }
    }
}
