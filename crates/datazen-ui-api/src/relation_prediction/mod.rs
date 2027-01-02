
pub mod from_er_catalog;
mod from_table_schema;
mod normalize;
mod predict_relations;
mod related_tables;

pub use from_table_schema::{
    to_prediction_table_from_schema, to_prediction_tables_from_schemas, DeclaredForeignKey,
    PredictionColumn, PredictionTable,
};
pub use normalize::{
    is_generic_key_name, normalize_data_type, normalize_identifier, singularize,
    split_identifier_words, type_family, TypeFamily,
};
pub use predict_relations::{
    predict_relations, ColumnPair, EvidenceWeights, PredictionEvidence, PredictionEvidenceCode,
    PredictionOptions, PredictionTier, RelationCandidate, DEFAULT_AMBIGUITY_MARGIN,
    DEFAULT_HIGH_THRESHOLD, DEFAULT_MEDIUM_THRESHOLD, EVIDENCE_WEIGHTS,
};
pub use related_tables::{
    related_table_boost_map, related_table_hints, RelatedTableHint, RelatedTableOrigin,
    DECLARED_RELATION_BOOST, PREDICTED_RELATION_BOOST,
};
