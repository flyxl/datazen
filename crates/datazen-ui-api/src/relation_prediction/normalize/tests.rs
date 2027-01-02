use super::*;


#[test]
fn splits_camel_snake_and_acronym_identifiers_the_same_way() {
    assert_eq!(split_identifier_words("UserID"), vec!["user", "id"]);
    assert_eq!(split_identifier_words("user_id"), vec!["user", "id"]);
    assert_eq!(split_identifier_words("HTTPServer"), vec!["http", "server"]);
    assert_eq!(normalize_identifier("userId"), "user_id");
}

#[test]
fn acronym_boundaries_break_before_the_last_capital_of_a_run() {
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
    assert_eq!(normalize_identifier("USERID"), "userid");
}

#[test]
fn separators_split_and_empty_words_are_dropped() {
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
    for (plural, singular) in IRREGULAR_SINGULARS {
        assert_eq!(singularize(plural), *singular, "irregular {plural}");
    }
}

#[test]
fn leaves_words_that_merely_look_plural_alone() {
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
    assert_eq!(singularize("alias_"), "alias");
    assert_eq!(singularize("status_"), "status");
}

#[test]
fn singularize_folds_case_and_separators_through_the_split() {
    assert_eq!(singularize("OrderItems"), "order_item");
    assert_eq!(singularize("order items"), "order_item");
    assert_eq!(singularize("Alias"), "alias");
}

#[test]
fn singularize_tails_each_rule() {
    assert_eq!(singularize("cities"), "city");
    assert_eq!(singularize("boxes"), "box");
    assert_eq!(singularize("watches"), "watch");
    assert_eq!(singularize("bushes"), "bush");
    assert_eq!(singularize("buses"), "bus");
    assert_eq!(singularize("classes"), "class");
    assert_eq!(singularize("series"), "series");
    assert_eq!(singularize("ties"), "tie");
    assert_eq!(singularize("bus"), "bus");
    assert_eq!(singularize("data"), "data");
}

#[test]
fn singularize_without_words_returns_the_input_verbatim() {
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
    let spelling = "varchar unsigned (32)";
    assert_eq!(type_family(spelling), TypeFamily::String);
    assert_eq!(normalize_data_type(spelling), "varchar unsigned");
}

#[test]
fn a_line_terminator_inside_the_parens_blocks_the_strip() {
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
