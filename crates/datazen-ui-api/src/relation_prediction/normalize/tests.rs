use super::*;

// The React suite for these functions lives in
// `relationPrediction/__tests__/predictRelations.test.ts`
// (`describe('normalize')`) — its cases are carried here; predictRelations
// itself is tasklist T082.

#[test]
fn splits_camel_snake_and_acronym_identifiers_the_same_way() {
    assert_eq!(split_identifier_words("UserID"), vec!["user", "id"]);
    assert_eq!(split_identifier_words("user_id"), vec!["user", "id"]);
    assert_eq!(split_identifier_words("HTTPServer"), vec!["http", "server"]);
    assert_eq!(normalize_identifier("userId"), "user_id");
}

#[test]
fn acronym_boundaries_break_before_the_last_capital_of_a_run() {
    // An acronym run followed by lowercase breaks before its last
    // capital (`HTTPs` → `htt` + `ps`); `UserIDs` composes both rules
    // (camel boundary first, then the acronym rule inside the tail);
    // `aBCd` breaks between the two capitals; a capital before a digit
    // does not (`AB1c` stays one word).
    assert_eq!(split_identifier_words("HTTPs"), vec!["htt", "ps"]);
    assert_eq!(split_identifier_words("UserIDs"), vec!["user", "i", "ds"]);
    assert_eq!(split_identifier_words("aBCd"), vec!["a", "b", "cd"]);
    assert_eq!(split_identifier_words("AB1c"), vec!["ab1c"]);
    assert_eq!(normalize_identifier("OrderID2"), "order_id2");
}

#[test]
fn digits_open_boundaries_like_lowercase() {
    assert_eq!(split_identifier_words("a1B2"), vec!["a1", "b2"]);
    assert_eq!(split_identifier_words("2"), vec!["2"]);
    // All-caps is one acronym word: no boundary rule fires without a
    // lowercase (or digit) somewhere in the run.
    assert_eq!(normalize_identifier("USERID"), "userid");
}

#[test]
fn separators_split_and_empty_words_are_dropped() {
    // JS `[^A-Za-z0-9]` treats every non-ASCII-alphanumeric char as a
    // separator — quoted and bracket-quoted identifiers included — and
    // runs of them produce no empty words.
    assert_eq!(split_identifier_words("\"Users\""), vec!["users"]);
    assert_eq!(
        split_identifier_words("`order items`"),
        vec!["order", "items"]
    );
    assert_eq!(
        split_identifier_words("[dbo].[users]"),
        vec!["dbo", "users"]
    );
    assert_eq!(
        split_identifier_words("public.users"),
        vec!["public", "users"]
    );
    assert_eq!(split_identifier_words("café_x"), vec!["caf", "x"]);
    assert!(split_identifier_words("").is_empty());
    assert!(split_identifier_words("___").is_empty());
    assert_eq!(normalize_identifier(""), "");
    assert_eq!(normalize_identifier("__--__"), "");
    assert_eq!(normalize_identifier("__user--ID__"), "user_id");
}

#[test]
fn singularizes_regular_and_irregular_plurals() {
    assert_eq!(singularize("users"), "user");
    assert_eq!(singularize("order_items"), "order_item");
    assert_eq!(singularize("categories"), "category");
    assert_eq!(singularize("people"), "person");
}

#[test]
fn every_irregular_plural_folds_to_its_listed_singular() {
    // Table-driven over the whole literal so a dropped entry cannot slip
    // through review.
    for (plural, singular) in IRREGULAR_SINGULARS {
        assert_eq!(singularize(plural), *singular, "irregular {plural}");
    }
}

#[test]
fn leaves_words_that_merely_look_plural_alone() {
    // `address` is not the plural of `addres`; guessing here would invent
    // names.
    assert_eq!(singularize("address"), "address");
    assert_eq!(singularize("status"), "status");
    assert_eq!(singularize("business"), "business");
    assert_eq!(singularize("analysis"), "analysis");
}

#[test]
fn every_separator_free_singular_looking_word_survives_unchanged() {
    for word in SINGULAR_LOOKING.iter().filter(|w| !w.contains('_')) {
        assert_eq!(singularize(word), *word, "singular-looking {word}");
    }
}

#[test]
fn the_underscored_singular_looking_entries_are_unreachable_as_words() {
    // `alias_`/`status_` are dead entries in React too: the last word of
    // a split never contains a separator. Folding them through anyway
    // lands on the separator-free spelling (and drops the underscore) —
    // the documented behavior, not a match.
    assert_eq!(singularize("alias_"), "alias");
    assert_eq!(singularize("status_"), "status");
}

#[test]
fn singularize_folds_case_and_separators_through_the_split() {
    // Words come back lowercased and joined on `_`, so the input casing
    // and the original separator spelling both normalize away.
    assert_eq!(singularize("OrderItems"), "order_item");
    assert_eq!(singularize("order items"), "order_item");
    assert_eq!(singularize("Alias"), "alias");
}

#[test]
fn singularize_tails_each_rule() {
    assert_eq!(singularize("cities"), "city"); // ies → y
    assert_eq!(singularize("boxes"), "box"); // xes
    assert_eq!(singularize("watches"), "watch"); // ches
    assert_eq!(singularize("bushes"), "bush"); // shes
    assert_eq!(singularize("buses"), "bus"); // ses
    assert_eq!(singularize("classes"), "class"); // ses beats the ss guard
    assert_eq!(singularize("series"), "series"); // singular-looking beats ies
    assert_eq!(singularize("ties"), "tie"); // 4-letter ies → the s rule
    assert_eq!(singularize("bus"), "bus"); // too short for the s rule
    assert_eq!(singularize("data"), "data"); // identity mapping
}

#[test]
fn singularize_without_words_returns_the_input_verbatim() {
    // Empty/separator-only names have no words, so React hands back the
    // input unchanged — punctuation included, no folding.
    assert_eq!(singularize(""), "");
    assert_eq!(singularize("!!!"), "!!!");
    assert_eq!(singularize("-"), "-");
}

#[test]
fn generic_key_names_match_after_normalization() {
    assert!(is_generic_key_name("id"));
    assert!(is_generic_key_name("UUID"));
    assert!(is_generic_key_name("pk"));
    assert!(is_generic_key_name("Pk"));
    // Separators fold away in the canonical form, so these are generic.
    assert!(is_generic_key_name("id_"));
    assert!(is_generic_key_name("ID "));
    assert!(!is_generic_key_name("user_id"));
    assert!(!is_generic_key_name(""));
}

#[test]
fn groups_type_spellings_into_families() {
    assert_eq!(type_family("INT"), TypeFamily::Numeric);
    assert_eq!(type_family("bigint"), TypeFamily::Numeric);
    assert_eq!(type_family("NUMERIC(10,2)"), TypeFamily::Numeric);
    assert_eq!(type_family("varchar(32)"), TypeFamily::String);
    assert_eq!(type_family("uuid"), TypeFamily::Uuid);
    assert_eq!(type_family("timestamptz"), TypeFamily::Temporal);
}

#[test]
fn every_listed_type_spelling_maps_to_its_family() {
    // Table-driven over the spelling lists (skipping the one dead entry
    // React carries) so a dropped alternative cannot slip through review.
    let lists: &[(&[&str], TypeFamily)] = &[
        (UUID_TYPE_SPELLINGS, TypeFamily::Uuid),
        (NUMERIC_TYPE_SPELLINGS, TypeFamily::Numeric),
        (BOOLEAN_TYPE_SPELLINGS, TypeFamily::Boolean),
        (TEMPORAL_TYPE_SPELLINGS, TypeFamily::Temporal),
        (JSON_TYPE_SPELLINGS, TypeFamily::Json),
        (BINARY_TYPE_SPELLINGS, TypeFamily::Binary),
        (STRING_TYPE_SPELLINGS, TypeFamily::String),
    ];
    for (spellings, family) in lists {
        for spelling in spellings.iter().filter(|s| **s != "unsigned big int") {
            assert_eq!(type_family(spelling), *family, "spelling {spelling}");
        }
    }
}

#[test]
fn unsigned_markers_strip_before_the_family_lookup() {
    assert_eq!(type_family("unsigned int"), TypeFamily::Numeric);
    assert_eq!(type_family("bigint unsigned"), TypeFamily::Numeric);
    assert_eq!(type_family("DOUBLE PRECISION"), TypeFamily::Numeric);
    assert_eq!(type_family("bool"), TypeFamily::Boolean);
    assert_eq!(type_family("bit"), TypeFamily::Boolean);
    assert_eq!(type_family("jsonb"), TypeFamily::Json);
    assert_eq!(type_family("bytea"), TypeFamily::Binary);
    assert_eq!(type_family("text"), TypeFamily::String);
}

#[test]
fn unlisted_and_malformed_spellings_fall_to_other() {
    assert_eq!(type_family(""), TypeFamily::Other);
    assert_eq!(type_family("weird"), TypeFamily::Other);
    // The dead-entry quirk: the unsigned strip runs before the lookup,
    // so SQLite's `unsigned big int` folds to `big int`, misses the
    // table, and lands in `Other` — exactly as React behaves.
    assert_eq!(type_family("unsigned big int"), TypeFamily::Other);
}

#[test]
fn whitespace_and_parens_normalize_before_the_lookup() {
    assert_eq!(type_family("  varchar(32)  "), TypeFamily::String);
    assert_eq!(type_family("varchar (32)"), TypeFamily::String);
    assert_eq!(type_family("decimal(10, 2)"), TypeFamily::Numeric);
    assert_eq!(type_family("double  precision"), TypeFamily::Numeric);
    assert_eq!(type_family("int unsigned "), TypeFamily::Numeric);
}

#[test]
fn type_family_and_normalize_data_type_keep_their_own_pipeline_orders() {
    // A faithful quirk: typeFamily trims between the whitespace collapse
    // and the unsigned strip, normalizeDataType only trims at the very
    // end — so a trailing marker left next to a stripped `(...)` suffix
    // stays in normalizeDataType's output while typeFamily loses it.
    let spelling = "varchar unsigned (32)";
    assert_eq!(type_family(spelling), TypeFamily::String);
    assert_eq!(normalize_data_type(spelling), "varchar unsigned");
}

#[test]
fn a_line_terminator_inside_the_parens_blocks_the_strip() {
    // JS `.` never crosses a line terminator, so `\(.*\)$` cannot match
    // when one sits inside the parentheses: the suffix survives verbatim
    // (whitespace-collapsed). A terminator *before* the `(` does not
    // block anything.
    let blocked = "a(\n1)";
    assert_eq!(normalize_data_type(blocked), "a( 1)");
    assert_eq!(type_family(blocked), TypeFamily::Other);
    assert_eq!(normalize_data_type("numeric\n(10,2)"), "numeric");
}

#[test]
fn normalize_data_type_folds_case_parens_and_whitespace() {
    assert_eq!(normalize_data_type("INT"), "int");
    assert_eq!(normalize_data_type("VarChar(32)"), "varchar");
    assert_eq!(normalize_data_type("  decimal(10,2)  "), "decimal");
    assert_eq!(normalize_data_type("unsigned int"), "int");
    assert_eq!(normalize_data_type("int unsigned"), "int");
    assert_eq!(normalize_data_type("DOUBLE  PRECISION"), "double precision");
    assert_eq!(normalize_data_type("unsigned"), "unsigned");
    assert_eq!(normalize_data_type(""), "");
}
