
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextKind {
    File,
    Dir,
    Table,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextItem {
    pub kind: ContextKind,
    pub id: String,
    pub name: String,
    pub path: Option<String>,
    pub database: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SplitContextItems {
    pub context_files: Vec<String>,
    pub context_tables: Vec<String>,
}

pub fn split_context_items(items: &[ContextItem]) -> SplitContextItems {
    let mut context_files = Vec::new();
    let mut context_tables = Vec::new();
    for it in items {
        match it.kind {
            ContextKind::Table => context_tables.push(it.id.clone()),
            ContextKind::File | ContextKind::Dir => {
                context_files.push(it.path.clone().unwrap_or_else(|| it.id.clone()));
            }
        }
    }
    SplitContextItems {
        context_files,
        context_tables,
    }
}

#[cfg(test)]
mod tests;
