
wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum TableSqlActionKind {
        OpenData => "openData",
        Select => "select",
        Insert => "insert",
        Update => "update",
        Ddl => "ddl",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ObjectKind {
    Function,
    Procedure,
    Trigger,
    Sequence,
    Type,
}

impl ObjectKind {
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "function" => Some(Self::Function),
            "procedure" => Some(Self::Procedure),
            "trigger" => Some(Self::Trigger),
            "sequence" => Some(Self::Sequence),
            "type" => Some(Self::Type),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Function => "function",
            Self::Procedure => "procedure",
            Self::Trigger => "trigger",
            Self::Sequence => "sequence",
            Self::Type => "type",
        }
    }
}

#[cfg(test)]
mod tests;
