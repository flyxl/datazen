
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PredictionEvidenceCode {
    TargetIsPrimaryKey,
    TargetIsUnique,
    NameMatchesTable,
    NameMatchesTableStem,
    NameSuffixMatchesTable,
    NameMatchesKey,
    TypeExact,
    TypeCompatible,
    SourceIndexed,
    Ambiguous,
}

impl PredictionEvidenceCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TargetIsPrimaryKey => "target-is-primary-key",
            Self::TargetIsUnique => "target-is-unique",
            Self::NameMatchesTable => "name-matches-table",
            Self::NameMatchesTableStem => "name-matches-table-stem",
            Self::NameSuffixMatchesTable => "name-suffix-matches-table",
            Self::NameMatchesKey => "name-matches-key",
            Self::TypeExact => "type-exact",
            Self::TypeCompatible => "type-compatible",
            Self::SourceIndexed => "source-indexed",
            Self::Ambiguous => "ambiguous",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PredictionEvidence {
    pub code: PredictionEvidenceCode,
    pub weight: f64,
    pub detail: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PredictionTier {
    High,
    Medium,
}

impl PredictionTier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::High => "high",
            Self::Medium => "medium",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ColumnPair {
    pub left: String,
    pub right: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RelationCandidate {
    pub id: String,
    pub from_table: String,
    pub to_table: String,
    pub column_pairs: Vec<ColumnPair>,
    pub score: f64,
    pub tier: PredictionTier,
    pub evidence: Vec<PredictionEvidence>,
    pub ambiguous: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PredictionOptions {
    pub allow_cross_schema: Option<bool>,
    pub high_threshold: Option<f64>,
    pub medium_threshold: Option<f64>,
    pub ambiguity_margin: Option<f64>,
}
