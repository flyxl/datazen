use super::*;
use crate::sql_editor::builtin_snippets;

impl SqlEditor {
    fn legacy_field_changed(&mut self) {
        if self.document.has_history() {
            let mut before = self.document.clone();
            before.undo();
            self.document.clear_history();
            let after =
                std::mem::replace(&mut self.document.text, std::mem::take(&mut before.text));
            if let Some(phrase) = repeated_insert(self.doc(), &after, &self.selection) {
                self.commit(phrase);
                self.bound_document();
                self.refresh_completion_sources(true);
                return;
            }
            let (from, old_end, new_end) = changed_range(self.doc(), &after);
            self.push_history();
            self.splice_doc(from, old_end, &after[from..new_end]);
        }
        self.field_selection();
        self.refresh_completion_sources(true);
    }
}

fn assert_same_state(old: &SqlEditor, new: &SqlEditor) {
    assert_eq!(old.doc(), new.doc());
    assert_eq!(old.selection, new.selection);
    assert_eq!(old.bound_selection, new.bound_selection);
    assert_eq!(old.document.carets(), new.document.carets());
    assert_eq!(old.document.history_len(), new.document.history_len());
    assert_eq!(
        old.document.content_revision(),
        new.document.content_revision()
    );
    assert_eq!(old.document.affinity, new.document.affinity);
    assert_eq!(old.revision(), new.revision());
    assert_eq!(old.completion, new.completion);
    assert_eq!(old.composition(), new.composition());
    assert_eq!(old.preferred_columns, new.preferred_columns);
    assert_eq!(
        old.bracket_closers.snapshot(),
        new.bracket_closers.snapshot()
    );
    assert_eq!(old.snippet_session.is_some(), new.snippet_session.is_some());
    for (old, new) in [
        (&old.undo_stack, &new.undo_stack),
        (&old.redo_stack, &new.redo_stack),
    ] {
        assert_eq!(old.len(), new.len());
        for (old, new) in old.iter().zip(new) {
            assert_eq!(old.doc, new.doc);
            assert_eq!(old.selection, new.selection);
        }
    }
}

fn preedit_commit(field: &mut TextEdit, text: &str) {
    field.ime(&rune::Ime::Preedit("zhongwen".into(), None, Vec::new()));
    field.ime(&rune::Ime::Commit(text.into()));
}

#[test]
fn native_splice_retains_committed_buffer_and_matches_legacy_history() {
    let doc = "SELECT '界e\u{301}🙂';\r\n".repeat(8192);
    let mid = doc.len() / 2 + "SELECT '".len();
    for (anchor, head) in [(0, 0), (doc.len(), doc.len()), (mid + "界".len(), mid)] {
        let mut old = SqlEditor::from_doc(doc.clone());
        let mut new = SqlEditor::from_doc(doc.clone());
        for editor in [&mut old, &mut new] {
            editor.insert("redo seed");
            assert!(editor.undo());
            assert_eq!(editor.redo_stack.len(), 1);
            editor.set_main_selection(anchor, head);
            preedit_commit(editor.bound_document(), "猫");
            assert!(editor.document.has_history());
        }
        let revision = new.revision();
        let pending = new.document.text.as_ptr();
        let mut expected = doc.clone();
        expected.replace_range(anchor.min(head)..anchor.max(head), "猫");
        assert_eq!(new.doc(), expected);
        old.legacy_field_changed();
        new.field_changed();
        assert_eq!(new.doc(), expected);
        assert_eq!(new.document.text.as_ptr(), pending);
        assert_eq!(new.revision(), revision.wrapping_add(1));
        assert_eq!(new.undo_stack.len(), 1);
        assert!(new.redo_stack.is_empty());
        assert_eq!(new.undo_stack.last().unwrap().doc, doc);
        assert_eq!(
            new.undo_stack.last().unwrap().selection.main(),
            Sel { anchor, head }
        );
        assert_same_state(&old, &new);
        assert!(old.undo());
        assert!(new.undo());
        assert_eq!(new.doc(), doc);
        assert_eq!(new.selection.main(), Sel { anchor, head });
        assert_same_state(&old, &new);
        old.bound_document();
        new.bound_document();
        assert_same_state(&old, &new);
        assert!(old.redo());
        assert!(new.redo());
        assert_eq!(new.doc(), expected);
        assert_same_state(&old, &new);
        old.bound_document();
        new.bound_document();
        let revision = new.revision();
        old.legacy_field_changed();
        new.field_changed();
        assert_eq!(new.revision(), revision);
        assert_same_state(&old, &new);
    }
}

#[test]
fn native_splice_maps_bracket_and_snippet_metadata_like_legacy() {
    let mut old = SqlEditor::from_doc("");
    let mut new = SqlEditor::from_doc("");
    for editor in [&mut old, &mut new] {
        assert!(editor.type_query_bracket("("));
        preedit_commit(editor.bound_document(), "猫");
    }
    old.legacy_field_changed();
    new.field_changed();
    assert_eq!(new.doc(), "(猫)");
    assert_same_state(&old, &new);
    for editor in [&mut old, &mut new] {
        assert!(editor.type_query_bracket(")"));
        assert_eq!(editor.doc(), "(猫)");
        assert_eq!(editor.main_head(), "(猫)".len());
    }
    assert_same_state(&old, &new);

    let mut old = SqlEditor::from_doc("  sel*");
    let mut new = SqlEditor::from_doc("  sel*");
    for editor in [&mut old, &mut new] {
        editor.set_main_caret(editor.doc().len());
        assert!(builtin_snippets::expand_select_all(editor));
        assert_eq!(editor.selected_text(), "table_name");
        preedit_commit(editor.bound_document(), "猫");
    }
    old.legacy_field_changed();
    new.field_changed();
    assert_same_state(&old, &new);
    for editor in [&mut old, &mut new] {
        assert!(builtin_snippets::step(editor, false));
        assert_eq!(editor.selected_text(), "condition");
        assert!(builtin_snippets::step(editor, true));
        assert_eq!(editor.selected_text(), "猫");
        editor.set_main_caret(0);
        preedit_commit(editor.bound_document(), "列");
    }
    old.legacy_field_changed();
    new.field_changed();
    assert_same_state(&old, &new);
    assert!(new.snippet_session.is_none());
    assert!(!builtin_snippets::step(&mut new, false));
}

#[test]
fn native_splice_preserves_repeated_insert_and_history_limit() {
    let mut old = SqlEditor::from_doc("a; b;");
    let mut new = SqlEditor::from_doc("a; b;");
    for editor in [&mut old, &mut new] {
        editor.set_main_caret(1);
        editor.add_cursor(4);
        editor.bound_document().insert("猫");
        assert_eq!(editor.doc(), "a猫; b猫;");
        assert_eq!(
            repeated_insert("a; b;", editor.doc(), &editor.selection),
            Some("猫")
        );
    }
    old.legacy_field_changed();
    new.field_changed();
    assert_same_state(&old, &new);
    assert_eq!(new.doc(), "a; b猫;");
    assert!(old.undo());
    assert!(new.undo());
    assert_same_state(&old, &new);

    let mut old = SqlEditor::from_doc("");
    let mut new = SqlEditor::from_doc("");
    for editor in [&mut old, &mut new] {
        for _ in 0..crate::sql_editor::model::HISTORY_LIMIT {
            editor.insert("x");
        }
        assert!(editor.undo_stack[0].doc.is_empty());
        preedit_commit(editor.bound_document(), "猫");
    }
    old.legacy_field_changed();
    new.field_changed();
    assert_same_state(&old, &new);
    assert_eq!(
        new.undo_stack.len(),
        crate::sql_editor::model::HISTORY_LIMIT
    );
    assert_eq!(new.undo_stack[0].doc, "x");
}

#[test]
fn native_splice_leaves_preedit_cancel_and_no_history_unchanged() {
    let mut old = SqlEditor::from_doc("SELECT 1");
    let mut new = SqlEditor::from_doc("SELECT 1");
    for editor in [&mut old, &mut new] {
        editor.set_main_caret(editor.doc().len());
        editor
            .bound_document()
            .ime(&rune::Ime::Preedit("mao".into(), None, Vec::new()));
    }
    old.legacy_field_changed();
    new.field_changed();
    assert_same_state(&old, &new);
    assert_eq!(new.composition(), Some("mao"));
    let before = new.document.text.as_ptr();
    for editor in [&mut old, &mut new] {
        editor
            .bound_document()
            .ime(&rune::Ime::Preedit(String::new(), None, Vec::new()));
        assert!(!editor.document.has_history());
    }
    old.legacy_field_changed();
    new.field_changed();
    assert_same_state(&old, &new);
    assert_eq!(new.composition(), None);
    assert_eq!(new.doc(), "SELECT 1");
    assert_eq!(new.revision(), 0);
    assert_eq!(new.document.text.as_ptr(), before);
    assert!(new.undo_stack.is_empty());
}

#[test]
fn native_splice_same_buffer_uses_fewer_callback_allocations() {
    use crate::components::sql_code_block::borrowed_tests::measure;
    use std::time::Instant;

    fn sample(editor: &mut SqlEditor, callback: fn(&mut SqlEditor)) -> (u128, usize, usize) {
        let (elapsed, (calls, bytes)) = measure(|| {
            let start = Instant::now();
            callback(std::hint::black_box(editor));
            start.elapsed().as_nanos()
        });
        (elapsed, calls, bytes)
    }

    fn stats(mut samples: Vec<(u128, usize, usize)>) -> ((u128, u128), (usize, usize)) {
        let n = samples.len();
        samples.sort_unstable_by_key(|s| s.0);
        let timing = (samples[n / 2].0, samples[(n * 95).div_ceil(100) - 1].0);
        samples.sort_unstable_by_key(|s| s.1);
        let calls = samples[n / 2].1;
        samples.sort_unstable_by_key(|s| s.2);
        (timing, (calls, samples[n / 2].2))
    }

    const UNIT: &str = "SELECT '界e\u{301}🙂';\r\n";
    for bytes in [1024, 128 * 1024, 1024 * 1024] {
        let lines = bytes / UNIT.len();
        let mut doc = UNIT.repeat(lines);
        doc.extend(std::iter::repeat_n(' ', bytes - doc.len()));
        let at = (lines / 2) * UNIT.len() + "SELECT '".len();
        let mut expected = doc.clone();
        expected.insert_str(at, "猫");
        let mut old_samples = Vec::new();
        let mut new_samples = Vec::new();
        let mut capacities = Vec::new();

        for i in 0..11 {
            let mut old = SqlEditor::from_doc(doc.clone());
            let mut new = SqlEditor::from_doc(doc.clone());
            for editor in [&mut old, &mut new] {
                editor.set_main_caret(at);
                preedit_commit(editor.bound_document(), "猫");
                assert!(editor.document.has_history());
                assert_eq!(editor.doc(), expected);
            }
            let pointer = new.document.text.as_ptr();
            let (old_sample, new_sample) = if i % 2 == 0 {
                (
                    sample(&mut old, SqlEditor::legacy_field_changed),
                    sample(&mut new, SqlEditor::field_changed),
                )
            } else {
                let new_sample = sample(&mut new, SqlEditor::field_changed);
                let old_sample = sample(&mut old, SqlEditor::legacy_field_changed);
                (old_sample, new_sample)
            };
            assert_eq!(new.document.text.as_ptr(), pointer);
            assert_eq!(new.doc(), expected);
            assert_same_state(&old, &new);
            assert_eq!(new.undo_stack.last().unwrap().doc, doc);
            assert!(
                old_sample.1 > new_sample.1 && old_sample.2 >= new_sample.2 + bytes,
                "native callback should remove at least the prior-document allocation: {old_sample:?} -> {new_sample:?}"
            );
            old_samples.push(old_sample);
            new_samples.push(new_sample);
            capacities.push((
                old.document.text.capacity(),
                new.document.text.capacity(),
                old.undo_stack.last().unwrap().doc.capacity(),
                new.undo_stack.last().unwrap().doc.capacity(),
            ));
        }
        eprintln!(
            "native field_changed only, {bytes}B initial document, 11 alternating samples (ns, allocation calls, cumulative requested bytes): old={old_samples:?} new={new_samples:?}; per-sample String capacities (old current, new current, old undo, new undo)={capacities:?}"
        );
        eprintln!(
            "native field_changed only, {bytes}B: ((p50 ns, empirical p95 ns), (median alloc calls, median requested B)) old={:?} new={:?}",
            stats(old_samples),
            stats(new_samples)
        );
    }
}
