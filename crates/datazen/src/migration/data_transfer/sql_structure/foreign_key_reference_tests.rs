use super::*;
use crate::migration::data_transfer::model::Endpoint;
use crate::migration::data_transfer::sql_structure_test_fixtures::job;
use std::collections::BTreeSet;

fn selected(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_string()).collect()
}

fn sqlserver_job() -> TransferJob {
    let mut job = job(Vec::new());
    job.source = Endpoint {
        db_session_id: "source".into(),
        database: "source_db".into(),
        schema: Some("dz_e2e_src".into()),
    };
    job
}

#[test]
fn a_bracketed_sqlserver_reference_resolves_to_its_bare_table_name() {
    let mapped = canonical_source_table_name(
        "[dz_e2e_src].[parent]",
        &sqlserver_job(),
        &selected(&["parent", "child"]),
    )
    .expect("bracketed reference resolves");

    assert_eq!(mapped, "parent");
}

#[test]
fn a_dot_inside_a_bracketed_identifier_is_not_a_qualifier_separator() {
    let error = canonical_source_table_name(
        "[my.schema].[parent]",
        &sqlserver_job(),
        &selected(&["parent"]),
    )
    .expect_err("a reference into another schema stays out of scope");

    assert!(format!("{error}").contains("unselected or out-of-scope"));
}

#[test]
fn an_unqualified_bracketed_reference_resolves_within_the_selected_schema() {
    let mapped =
        canonical_source_table_name("[parent]", &sqlserver_job(), &selected(&["parent"]))
            .expect("unqualified reference resolves");

    assert_eq!(mapped, "parent");
}

#[test]
fn a_postgres_reference_keeps_its_two_segment_reading() {
    let mut job = sqlserver_job();
    job.source.schema = Some("public".into());

    let mapped = canonical_source_table_name("public.parent", &job, &selected(&["parent"]))
        .expect("postgres reference resolves");

    assert_eq!(mapped, "parent");
}
