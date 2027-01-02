use super::*;

fn row(id: &str, prefix: &str) -> SqlSnippet {
    SqlSnippet {
        id: id.into(),
        prefix: prefix.into(),
        description_key: "说明".into(),
        template: "SELECT 1".into(),
    }
}

#[test]
fn exact_id_row_cas_noop_and_conflict_never_mutate_unrelated_rows() {
    let a = row("a", "aa");
    let b = row("b", "bb");
    let mut rows = vec![a.clone()];
    assert_eq!(
        apply_snippet_mutation(&mut rows, SnippetMutation::Add { snippet: b.clone() }),
        Ok(true)
    );
    assert_eq!(
        apply_snippet_mutation(&mut rows, SnippetMutation::Add { snippet: b.clone() }),
        Ok(false)
    );
    let mut renamed = a.clone();
    renamed.prefix = "aa_new".into();
    assert_eq!(
        apply_snippet_mutation(
            &mut rows,
            SnippetMutation::Replace {
                expected: a.clone(),
                replacement: renamed.clone()
            }
        ),
        Ok(true)
    );
    assert_eq!(rows, vec![renamed.clone(), b.clone()]);
    assert_eq!(
        apply_snippet_mutation(
            &mut rows,
            SnippetMutation::Delete {
                expected: a.clone()
            }
        ),
        Err(SnippetMutationError::Changed)
    );
    assert_eq!(
        apply_snippet_mutation(&mut rows, SnippetMutation::Add { snippet: a }),
        Err(SnippetMutationError::Changed)
    );
    assert_eq!(rows, vec![renamed.clone(), b.clone()]);
    assert_eq!(
        apply_snippet_mutation(
            &mut rows,
            SnippetMutation::Replace {
                expected: b.clone(),
                replacement: b.clone()
            }
        ),
        Ok(false)
    );
    assert_eq!(
        apply_snippet_mutation(&mut rows, SnippetMutation::Delete { expected: renamed }),
        Ok(true)
    );
    assert_eq!(rows, vec![b]);
}

#[test]
fn invalid_write_is_fail_closed_but_older_prefix_and_id_can_be_retained() {
    let old = row("legacy-arbitrary-id", "older prefix");
    let b = row("b", "bb");
    let mut rows = vec![old.clone(), b.clone()];
    for invalid in [
        row("new", "BB"),
        row("new", "1bad"),
        row("new", "SEL*"),
        row("new", "Join"),
        row("", "good"),
        SqlSnippet {
            template: " ".into(),
            ..row("new", "good")
        },
    ] {
        assert_eq!(
            apply_snippet_mutation(&mut rows, SnippetMutation::Add { snippet: invalid }),
            Err(SnippetMutationError::Invalid)
        );
        assert_eq!(rows, vec![old.clone(), b.clone()]);
    }
    let mut corrected = old.clone();
    corrected.template = "SELECT 2".into();
    assert_eq!(
        apply_snippet_mutation(
            &mut rows,
            SnippetMutation::Replace {
                expected: old,
                replacement: corrected.clone()
            }
        ),
        Ok(true)
    );
    assert_eq!(rows, vec![corrected.clone(), b.clone()]);
    assert_eq!(
        apply_snippet_mutation(
            &mut rows,
            SnippetMutation::Replace {
                expected: corrected.clone(),
                replacement: row("forged", "different")
            }
        ),
        Err(SnippetMutationError::Invalid)
    );
    rows.push(b);
    assert_eq!(
        validate_inventory(&rows),
        Err(SnippetMutationError::InvalidInventory)
    );
    let before = rows.clone();
    assert_eq!(
        apply_snippet_mutation(
            &mut rows,
            SnippetMutation::Delete {
                expected: corrected
            }
        ),
        Err(SnippetMutationError::InvalidInventory)
    );
    assert_eq!(rows, before);
}
