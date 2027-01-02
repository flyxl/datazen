use crate::{BuiltinLanguage, NativeQueryDatabase};

pub struct NativeSqlGenerationRequest {
    pub language: BuiltinLanguage,
    pub target: NativeQueryDatabase,
    pub natural_language: String,
    pub current_table: Option<String>,
    pub recent_queries: Vec<String>,
    pub context_tables: Vec<String>,
    pub context_files: Vec<String>,
}

pub enum NativeSqlGenerationUpdate {
    Chunk {
        id: String,
        delta: String,
    },
    Finished {
        id: String,
        succeeded: bool,
        generated_sql: Option<String>,
    },
}
