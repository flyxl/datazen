use super::*;

#[derive(Default)]
struct Probe {
    remote: Option<bool>,
    calls: Vec<(Owner, Request)>,
    delivery: Option<datazen_ui_api::native_legacy_snippets::Delivery>,
}

struct Port(std::rc::Rc<std::cell::RefCell<Probe>>);
datazen_ui_api::default_desktop_ports!(Port, except SqlWorkspacePort);

impl datazen_ui_api::ports::ConnectionPort for Port {
    fn list_connections(&mut self) -> Result<Vec<datazen_ui_api::ConnectionProfile>, String> {
        panic!("snippet-only fixture unexpectedly listed connections")
    }
}

impl datazen_ui_api::ports::SqlWorkspacePort for Port {
    fn remote_snippets_login_current(&self) -> Option<bool> {
        self.0.borrow().remote
    }

    fn supports_native_legacy_snippets(&self) -> bool {
        true
    }

    fn begin_native_legacy_snippets(
        &mut self,
        owner: Owner,
        request: Request,
    ) -> Result<(), Error> {
        self.0.borrow_mut().calls.push((owner, request));
        Ok(())
    }

    fn poll_native_legacy_snippets(
        &mut self,
    ) -> Option<datazen_ui_api::native_legacy_snippets::Delivery> {
        self.0.borrow_mut().delivery.take()
    }
}

impl datazen_ui_api::ports::TablePort for Port {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&datazen_ui_api::ColumnSort>,
        _: Option<&datazen_ui_api::ColumnFilter>,
    ) -> Result<datazen_ui_api::TablePage, String> {
        panic!("snippet-only fixture unexpectedly read a table")
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        panic!("snippet-only fixture unexpectedly wrote table cells")
    }
}

impl datazen_ui_api::DesktopAdapter for Port {}

#[test]
fn async_editor_snippets_keep_stale_draft_and_drain_away_return_without_apply() {
    use datazen_ui_api::native_legacy_snippets::Delivery;
    let probe = std::rc::Rc::new(std::cell::RefCell::new(Probe::default()));
    let mut state = AppState::default();
    state.desktop = Box::new(Port(probe.clone()));
    state.workspace.save_snippet("same", "original").unwrap();
    let original = state.host_snippets().pop().unwrap();
    state.open_settings(Some("editor"));
    state.open_native_snippet_edit(&original);
    let epoch = state.query.native_snippet_add.epoch;
    state.query.native_snippet_add.sql = TextEdit::new("my draft".to_owned());
    state.submit_native_snippet_add(epoch);
    state.submit_native_snippet_add(epoch);
    let owner = {
        let observed = probe.borrow();
        assert_eq!(observed.calls.len(), 1);
        assert_eq!(
            observed.calls[0].1,
            Request::EditSettings {
                expected: original.clone(),
                prefix: original.name.clone(),
                sql: "my draft".into(),
                description: String::new()
            }
        );
        observed.calls[0].0
    };
    probe.borrow_mut().delivery = Some(Delivery {
        owner,
        result: Err(Error::Stale),
    });
    assert!(state.poll_native_legacy_snippets());
    assert!(state.query.native_snippet_add.open);
    assert_eq!(state.query.native_snippet_add.sql.text, "my draft");

    state.refresh_native_snippets(epoch, true);
    let refresh_owner = probe.borrow().calls[1].0;
    let replacement = Snippet {
        sql: "peer changed it".into(),
        ..original.clone()
    };
    probe.borrow_mut().delivery = Some(Delivery {
        owner: refresh_owner,
        result: Ok(Outcome::Refreshed(vec![replacement.clone()])),
    });
    assert!(state.poll_native_legacy_snippets());
    let shared = state.native_editor_snippets();
    assert!(Arc::ptr_eq(&shared, &state.native_editor_snippets()));
    assert_eq!(shared.as_slice(), std::slice::from_ref(&replacement));
    assert_eq!(
        state.query.native_snippet_add.edit_target.as_ref(),
        Some(&original)
    );
    assert_eq!(state.query.native_snippet_add.sql.text, "my draft");
    state.submit_native_snippet_add(epoch);
    assert_eq!(
        probe.borrow().calls.len(),
        2,
        "refresh must never rebase or submit a stale draft"
    );
    state.close_native_snippet_add(epoch);
    assert_eq!(
        probe.borrow().calls.len(),
        2,
        "Cancel never enqueues a mutation"
    );

    let list_epoch = state.query.native_snippet_add.epoch;
    state.refresh_native_snippets(list_epoch, false);
    assert_eq!(
        probe.borrow().calls.len(),
        2,
        "ordinary list has no refresh action"
    );
    state.request_snippet_delete(&original);
    state.answer_snippet_delete(state.query.native_snippet_delete.confirm.pending_id, true);
    let delete_owner = probe.borrow().calls[2].0;
    probe.borrow_mut().delivery = Some(Delivery {
        owner: delete_owner,
        result: Err(Error::Stale),
    });
    assert!(state.poll_native_legacy_snippets());
    assert!(state.native_snippet_list_recovery());
    state.refresh_native_snippets(list_epoch, false);
    let hidden_owner = probe.borrow().calls[3].0;
    state.set_settings_section("general");
    state.set_settings_section("editor");
    assert_ne!(state.query.native_snippet_add.epoch, list_epoch);
    probe.borrow_mut().delivery = Some(Delivery {
        owner: hidden_owner,
        result: Ok(Outcome::Refreshed(vec![replacement])),
    });
    assert!(state.poll_native_legacy_snippets());
    assert!(!state.native_snippets_busy());
    assert!(
        state.query.native_snippet_add.legacy.inventory.is_none(),
        "away-and-return must not publish a previous editor owner's reply"
    );
    assert_eq!(
        shared[0].sql, "peer changed it",
        "an existing view remains immutable"
    );
    assert!(!Arc::ptr_eq(&shared, &state.native_editor_snippets()));
}

#[test]
fn stale_request_and_changed_live_snippet_cannot_delete() {
    let mut state = AppState::default();
    state.workspace.save_snippet("saved", "SELECT 1;").unwrap();
    let original = state.host_snippets().into_iter().next().unwrap();

    state.request_snippet_delete(&original);
    assert!(
        !state.query.native_snippet_delete.confirm.is_open(),
        "outside owner"
    );
    state.open_settings(Some("editor"));
    state.request_snippet_delete(&original);
    let first = state.query.native_snippet_delete.confirm.pending_id;
    state.set_settings_section("general");
    assert!(!state.query.native_snippet_delete.confirm.is_open());
    state.set_settings_section("editor");
    state.request_snippet_delete(&original);
    let second = state.query.native_snippet_delete.confirm.pending_id;
    assert_ne!(first, second);
    state.answer_snippet_delete(first, true);
    assert!(state.query.native_snippet_delete.confirm.is_open());
    assert_eq!(state.host_snippets(), vec![original.clone()]);

    state
        .workspace
        .update_snippet("saved", "SELECT 2;")
        .unwrap();
    state.answer_snippet_delete(second, true);
    assert!(!state.query.native_snippet_delete.confirm.is_open());
    let current = state.host_snippets();
    assert_eq!(current.len(), 1);
    assert_eq!(current[0].sql, "SELECT 2;");
    assert_ne!(current[0], original);
}

#[test]
fn remote_inventory_is_confirmed_by_current_login_never_demo_and_exact_stale_draft_is_not_rebased()
{
    use datazen_ui_api::{native_legacy_snippets::Delivery, SnippetMetadata};
    let probe = std::rc::Rc::new(std::cell::RefCell::new(Probe {
        remote: Some(true),
        ..Default::default()
    }));
    let mut state = AppState::default();
    state.desktop = Box::new(Port(probe.clone()));
    state
        .workspace
        .save_snippet("memory-decoy", "SELECT 666")
        .unwrap();
    assert!(state.host_snippets().is_empty());
    assert!(!state.native_snippet_inventory_ready());
    state.open_settings(Some("editor"));
    assert!(state.native_snippets_busy());
    state.open_native_snippet_add();
    assert!(!state.query.native_snippet_add.open);
    let original = Snippet {
        name: "old".into(),
        sql: "SELECT 'old'".into(),
        metadata: Some(SnippetMetadata {
            id: "exact".into(),
            description: "query.custom.中文".into(),
        }),
    };
    let respond = |result| {
        let owner = probe.borrow().calls.last().unwrap().0;
        probe.borrow_mut().delivery = Some(Delivery { owner, result });
    };
    respond(Ok(Outcome::Refreshed(vec![original.clone()])));
    assert!(state.poll_native_legacy_snippets());
    assert!(state.native_snippet_inventory_ready());
    assert_eq!(state.host_snippets(), vec![original.clone()]);
    let shared = state.native_editor_snippets();
    assert!(Arc::ptr_eq(&shared, &state.host_snippets_snapshot()));

    state.open_native_snippet_edit(&original);
    let epoch = state.query.native_snippet_add.epoch;
    state.submit_native_snippet_add(epoch);
    assert!(
        matches!(
            probe.borrow().calls.last().unwrap().1,
            Request::EditSettings { .. }
        ),
        "even a no-op must prove the exact remote row"
    );
    assert!(!state.native_snippet_inventory_ready());
    respond(Err(Error::Stale));
    assert!(state.poll_native_legacy_snippets());
    assert!(state.query.native_snippet_add.open);
    assert!(state.query.native_snippet_add.may_refresh_after_error);
    state.query.native_snippet_add.sql = TextEdit::new("SELECT 'draft'".to_owned());
    state.refresh_native_snippets(epoch, true);
    let peer = Snippet {
        sql: "SELECT 'peer'".into(),
        ..original.clone()
    };
    respond(Ok(Outcome::Refreshed(vec![peer.clone()])));
    assert!(state.poll_native_legacy_snippets());
    let calls = probe.borrow().calls.len();
    state.submit_native_snippet_add(epoch);
    assert_eq!(probe.borrow().calls.len(), calls);
    assert_eq!(
        state.query.native_snippet_add.edit_target.as_ref(),
        Some(&original)
    );
    assert_eq!(state.query.native_snippet_add.sql.text, "SELECT 'draft'");
    state.close_native_snippet_add(epoch);
    assert!(!state.remote_snippet_row_current(&original));
    assert!(state.remote_snippet_row_current(&peer));
    assert_eq!(state.host_snippets(), vec![peer.clone()]);
    assert_eq!(shared.as_slice(), std::slice::from_ref(&original));
    state.request_snippet_delete(&peer);
    let pending = state.query.native_snippet_delete.confirm.pending_id;
    state.answer_snippet_delete(pending, false);
    assert_eq!(probe.borrow().calls.len(), calls, "Cancel never writes");
    state.request_snippet_delete(&peer);
    state.answer_snippet_delete(state.query.native_snippet_delete.confirm.pending_id, true);
    respond(Ok(Outcome::Applied(vec![])));
    assert!(state.poll_native_legacy_snippets());
    assert!(state.native_snippet_inventory_ready());
    assert!(
        state.host_snippets().is_empty(),
        "confirmed empty does not fall back to demo"
    );
    state.open_native_snippet_add();
    let epoch = state.query.native_snippet_add.epoch;
    state.query.native_snippet_add.name = TextEdit::new("newrow".to_owned());
    state.query.native_snippet_add.sql = TextEdit::new("SELECT 'new'".to_owned());
    state.submit_native_snippet_add(epoch);
    respond(Err(Error::Unavailable));
    assert!(state.poll_native_legacy_snippets());
    assert!(state.query.native_snippet_add.open);
    assert_eq!(state.query.native_snippet_add.sql.text, "SELECT 'new'");
    assert!(state.query.native_snippet_add.may_refresh_after_error);
    assert!(!state.native_snippet_inventory_ready());
    state.refresh_native_snippets(epoch, true);
    let late = Snippet {
        name: "newrow".into(),
        ..peer
    };
    probe.borrow_mut().remote = Some(false);
    respond(Ok(Outcome::Refreshed(vec![late])));
    assert!(state.poll_native_legacy_snippets());
    assert!(!state.query.native_snippet_add.open);
    assert!(state.host_snippets().is_empty());
    assert!(!state.native_snippet_inventory_ready());
    assert!(!state.poll_native_legacy_snippets());
}

#[test]
fn all_source_search_distinguishes_unconfirmed_snippets_without_hiding_other_hits() {
    use datazen_ui_api::{native_legacy_snippets::Delivery, BuiltinLanguage};
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    let probe = std::rc::Rc::new(std::cell::RefCell::new(Probe {
        remote: Some(true),
        ..Default::default()
    }));
    let mut state = AppState::default();
    state.desktop = Box::new(Port(probe.clone()));
    state.workspace.save_snippet("needle", "SELECT 666").unwrap();
    let tab = state.open_query_tab("needle").unwrap();
    state.query.active_editor.sql.insert("SELECT 'needle'");
    state.open_sql_search();

    let mut rt = Runtime::new(
        state,
        |s, _| crate::i18n::with_language(BuiltinLanguage::English, || {
            crate::views::navigator_panel(s, crate::ui::theme::app_theme(false), false)
        }),
        (960., 720.),
        Env { system_dark: false, scale: 1. },
    );
    let settle = |rt: &mut Runtime<AppState>| {
        rt.frame(0.);
        rt.settle_all();
        rt.frame(0.);
    };
    let click = |rt: &mut Runtime<AppState>, key: &str| {
        settle(rt);
        let (x, y) = rt.find(key).unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(rt);
    };
    let has = |rt: &Runtime<AppState>, key: &str| {
        rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
    };
    let shows = |rt: &Runtime<AppState>, key: &str| {
        crate::i18n::with_language(BuiltinLanguage::English, || {
            rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(t(key)))
        })
    };
    let respond = |rt: &mut Runtime<AppState>, result| {
        let owner = probe.borrow().calls.last().unwrap().0;
        probe.borrow_mut().delivery = Some(Delivery { owner, result });
        assert!(rt.state.poll_native_legacy_snippets());
        settle(rt);
    };

    assert_eq!(probe.borrow().calls.len(), 1);
    assert_eq!(probe.borrow().calls[0].1, Request::Refresh);
    click(&mut rt, "hub-search");
    rt.key(KeyEvent { key: Key::Text("needle".into()), mods: Mods::default() });
    settle(&mut rt);
    assert!(shows(&rt, "common.loading"));
    assert!(has(&rt, "hub-snippets-unconfirmed"));
    assert!(has(&rt, &format!("hub-tab-{tab}")));
    assert!(!has(&rt, "hub-snippet-0"));
    assert!(!shows(&rt, "hub.noMatches"));
    assert_eq!(probe.borrow().calls.len(), 1, "rendering/typing never starts another read");

    respond(&mut rt, Err(Error::Unavailable));
    assert!(shows(&rt, "settings.nativeSnippet.remoteUnavailable"));
    assert!(has(&rt, "hub-snippets-refresh"));
    assert!(has(&rt, &format!("hub-tab-{tab}")));
    assert!(rt.state.tabs.close(tab));
    settle(&mut rt);
    assert!(!shows(&rt, "hub.noMatches"), "unknown is not an empty result");

    click(&mut rt, "hub-snippets-refresh");
    assert_eq!(probe.borrow().calls.len(), 2);
    respond(&mut rt, Ok(Outcome::Refreshed(vec![])));
    assert!(rt.state.native_snippet_inventory_ready());
    assert!(shows(&rt, "hub.noMatches"));
    assert!(!has(&rt, "hub-snippets-unconfirmed"));
    assert!(!has(&rt, "hub-snippet-0"), "confirmed empty never shows a memory decoy");

    probe.borrow_mut().remote = Some(false);
    assert!(rt.state.poll_native_legacy_snippets());
    settle(&mut rt);
    assert!(shows(&rt, "settings.nativeSnippet.remoteUnavailable"));
    assert!(!shows(&rt, "hub.noMatches"));
    assert!(!has(&rt, "hub-snippets-refresh"));
    assert!(!has(&rt, "hub-snippet-0"));
    assert_eq!(probe.borrow().calls.len(), 2);
}
