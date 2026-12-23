use super::*;

#[test]
fn the_uninstall_confirm_asks_by_name_and_the_answers_route() {
    // React (`WappManagementPage.test.tsx:284-309`): the uninstall press
    // asks with the title and the message naming the wapp; confirm runs
    // the store's remove, cancel keeps the wapp.
    let mut rt = page_runtime(vec![wapp()], (1440.0, 900.0), true);

    // No ask is pending: nothing over the page.
    assert!(!has_key(&rt, "wapp-remove-dialog"), "no ask, no dialog");

    click(&mut rt, "extension-card-acme.bill-audit-uninstall");
    assert!(
        has_key(&rt, "wapp-remove-dialog"),
        "the ask opened the confirm"
    );
    // The dialog's mount reveal has to land before a press reaches it, as
    // the live window's frames would (the rail-modals suite settles the
    // same way before pressing inside a dialog).
    rt.settle_all();
    rt.frame(0.0);
    assert_eq!(
        element(&rt, "wapp-remove-dialog-message").text.as_deref(),
        Some(
            t("extensions.page.uninstallMessage")
                .replace("{name}", "Bill Audit")
                .as_str()
        ),
        "the message names the wapp"
    );
    assert_eq!(
        element(&rt, "extension-remove-cancel").label.as_deref(),
        Some(t("common.cancel")),
        "the cancel answer carries the dialog default label"
    );
    assert_eq!(
        element(&rt, "extension-remove-confirm").label.as_deref(),
        Some(t("common.confirm")),
        "the confirm answer carries the confirm label"
    );

    // Cancel keeps the wapp: no error, the card stays, the dialog leaves.
    click(&mut rt, "extension-remove-cancel");
    assert!(
        !has_key(&rt, "wapp-remove-dialog"),
        "the cancel settled the ask"
    );
    assert!(
        has_key(&rt, "extension-card-acme.bill-audit-name"),
        "the wapp stays"
    );
    assert!(!has_key(&rt, "extension-page-error"), "cancel runs nothing");

    // Confirm runs the store's remove. This test adapter advertises the
    // action but declines to start its worker, so the guarded error lands in
    // the page's action slot. LiveAdapter success is covered separately.
    click(&mut rt, "extension-card-acme.bill-audit-uninstall");
    rt.settle_all();
    rt.frame(0.0);
    click(&mut rt, "extension-remove-confirm");
    assert!(
        !has_key(&rt, "wapp-remove-dialog"),
        "the confirm settled the ask"
    );
    assert_eq!(
        element(&rt, "extension-page-error").text.as_deref(),
        Some(t("extensions.native.actionFailed")),
        "a refused action lands in the page's action slot"
    );
}

#[test]
fn escape_is_the_cancel_answer_and_a_settled_ask_cannot_settle_twice() {
    // React wires `onClose={onCancel}`: the header close and Escape are the
    // cancel answer; and the promise resolves one value only — a stray
    // second answer changes nothing.
    let mut rt = page_runtime(vec![wapp()], (1440.0, 900.0), true);

    click(&mut rt, "extension-card-acme.bill-audit-uninstall");
    escape(&mut rt);
    assert!(
        !has_key(&rt, "wapp-remove-dialog"),
        "Escape took the ask down"
    );
    assert!(has_key(&rt, "extension-card-acme.bill-audit-name"));
    assert!(
        rt.state.wapp_remove_request.is_none(),
        "Escape answered cancel"
    );
    assert!(rt.state.wapp_action_error.is_none(), "Escape ran no remove");

    // A settled ask cannot settle twice: the stray answer lands on nothing.
    rt.state.answer_remove_wapp(true);
    assert!(
        rt.state.wapp_action_error.is_none(),
        "the second answer changed nothing"
    );
}

#[test]
fn install_dialog_keyboard_cancel_returns_focus_to_its_parent_action() {
    for size in [(960.0, 640.0), (760.0, 640.0)] {
        let mut rt = page_runtime(vec![sample_wapp()], size, false);
        tab_to(&mut rt, "extension-install-button");
        activate_focused(&mut rt);
        assert!(rt.state.install_wapp_open && has_key(&rt, "install-wapp-dialog"));
        assert_ne!(
            focused_key(&rt).as_deref(),
            Some("extension-install-button"),
            "focus moves into the modal while it is open"
        );

        tab_to(&mut rt, "extension-install-cancel");
        activate_focused(&mut rt);
        assert!(!rt.state.install_wapp_open);
        assert_eq!(
            focused_key(&rt).as_deref(),
            Some("extension-install-button"),
            "keyboard Cancel returns focus to the Install action at {size:?}"
        );
        assert!(rt.state.install_wapp_preview.is_none());
        assert!(!rt.state.install_wapp_installing);
        assert_eq!(
            rt.state.wapps.len(),
            1,
            "Cancel does not change the registry"
        );
    }
}

#[test]
fn uninstall_dialog_escape_returns_focus_without_starting_a_remove() {
    for size in [(960.0, 640.0), (760.0, 640.0)] {
        let mut rt = page_runtime(vec![sample_wapp()], size, false);
        tab_to(&mut rt, "extension-card-datazen.sample-uninstall");
        activate_focused(&mut rt);
        assert!(has_key(&rt, "wapp-remove-dialog"));
        assert_ne!(
            focused_key(&rt).as_deref(),
            Some("extension-card-datazen.sample-uninstall"),
            "focus moves into the confirmation while it is open"
        );

        key(&mut rt, Key::Escape);
        assert!(!has_key(&rt, "wapp-remove-dialog"));
        assert_eq!(
            focused_key(&rt).as_deref(),
            Some("extension-card-datazen.sample-uninstall"),
            "Escape returns focus to the Uninstall action at {size:?}"
        );
        assert!(rt.state.wapp_remove_request.is_none());
        assert!(has_key(&rt, "extension-card-datazen.sample-name"));
    }
}
