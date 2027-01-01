//! Connection-bound input and output for a Native create-table preview.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub target: crate::NativeQueryToolTarget,
    pub schema: Option<String>,
    pub table: String,
    pub columns: Vec<Column>,
    pub indexes: Vec<Index>,
}

pub use datazen_sql::schema::StructureColumnDraft as Column;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Index {
    pub name: String,
    pub columns: Vec<String>,
    pub unique: bool,
    pub method: Option<String>,
}

pub use datazen_sql::schema::StructureChangePlan as Preview;

pub type Reply = std::sync::mpsc::Receiver<Result<Preview, String>>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setup {
    pub schemas: Vec<String>,
    pub primary_key: bool,
    pub unique: bool,
    pub index_methods: Vec<String>,
    pub comment: bool,
}

pub type SetupReply = std::sync::mpsc::Receiver<Result<Setup, String>>;
