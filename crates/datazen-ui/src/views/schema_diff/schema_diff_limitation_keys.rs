
pub const SCHEMA_DIFF_LIMITATION_KEYS: [&str; 6] = [
    "schemaDiff.limitations.noViews",
    "schemaDiff.limitations.noOnlineAlter",
    "schemaDiff.limitations.noRenameGuess",
    "schemaDiff.limitations.crossDialect",
    "schemaDiff.limitations.noAutoBackup",
    "schemaDiff.limitations.noMcpDeploy",
];

#[doc(hidden)]
pub mod tests {
    use super::*;

    #[test]
    fn the_six_keys_are_verbatim_and_ordered() {
        assert_eq!(
            SCHEMA_DIFF_LIMITATION_KEYS,
            [
                "schemaDiff.limitations.noViews",
                "schemaDiff.limitations.noOnlineAlter",
                "schemaDiff.limitations.noRenameGuess",
                "schemaDiff.limitations.crossDialect",
                "schemaDiff.limitations.noAutoBackup",
                "schemaDiff.limitations.noMcpDeploy",
            ]
        );
    }

    #[test]
    fn every_key_is_a_unique_limitations_key() {
        assert_eq!(SCHEMA_DIFF_LIMITATION_KEYS.len(), 6);
        for key in SCHEMA_DIFF_LIMITATION_KEYS {
            assert!(
                key.starts_with("schemaDiff.limitations."),
                "{key} is not a limitations key"
            );
            assert_eq!(
                SCHEMA_DIFF_LIMITATION_KEYS
                    .iter()
                    .filter(|k| **k == key)
                    .count(),
                1,
                "duplicate key {key}"
            );
        }
    }
}
