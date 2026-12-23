use super::*;

#[test]
fn the_remove_success_transition_drops_the_row_and_refreshes() {
    // The store's remove success — the row leaves, the tabs close, and the
    // refresh runs (`WappManagementPage.tsx:196-198`:
    // `await remove(wapp.id)` then `await get().fetch()`) — is the
    // `wapp_removed` transition the host wiring will call; the refresh
    // lands the fetch's honest seam error in the store's error row.
    let mut rt = page_runtime_with_list(vec![wapp(), theme_wapp()], (1440.0, 900.0), true, false);
    rt.state.wapp_removed("acme.bill-audit");
    rt.invalidate();
    rt.frame(0.0);
    rt.frame(0.0);

    assert!(
        !has_key(&rt, "extension-card-acme.bill-audit-name"),
        "the removed wapp's card left the list"
    );
    assert_eq!(
        element(&rt, "extension-page-count").text.as_deref(),
        Some(t("extensions.page.count").replace("{count}", "1").as_str()),
        "the count header reads the shrunk list"
    );
    assert_eq!(
        element(&rt, "extension-page-error").text.as_deref(),
        Some("The installed Wapp registry is unavailable on this host."),
        "the refresh's seam error lands in the store's error row"
    );
}

#[test]
fn the_toggle_flips_the_switch_and_lands_the_seam_error() {
    // React (`WappManagementPage.test.tsx:251-282`): the toggle press runs
    // the store's `setEnabled`; a failure surfaces the store's error in the
    // page's catch slot. The optimistic flip survives, exactly as React's
    // does — observed through the Open action's enabled gate, the tree's
    // focusability channel.
    let mut rt = page_runtime(vec![wapp()], (1440.0, 900.0), true);

    assert!(element(&rt, "extension-card-acme.bill-audit-open").focusable);
    click(&mut rt, "extension-card-acme.bill-audit-toggle");
    assert_eq!(
        element(&rt, "extension-page-error").text.as_deref(),
        Some(t("extensions.native.actionFailed")),
        "a refused action lands in the page's action slot"
    );
    assert!(
        !element(&rt, "extension-card-acme.bill-audit-open").focusable,
        "the optimistic flip disabled the wapp: its Open action went inert"
    );

    // React's second branch (`WappManagementPage.test.tsx:262-270`):
    // enabling a disabled plugin runs the same store call without closing
    // tabs — here the flip back re-enables the Open action.
    click(&mut rt, "extension-card-acme.bill-audit-toggle");
    assert!(
        element(&rt, "extension-card-acme.bill-audit-open").focusable,
        "the flip back re-enabled the Open action"
    );
}

#[test]
fn api_mismatched_cards_are_dimmed_and_gated() {
    // React (`WappManagementPage.test.tsx:349-361`): an API-mismatched wapp
    // renders dimmed with the mismatch badge, and its toggle/open actions
    // are blocked. The dim is the tree's opacity channel; the gate is the
    // focusability channel (React asserts `disabled`).
    let mismatched = WappSummaryVm {
        api_version: WAPP_API_VERSION + 1,
        ..wapp()
    };
    let rt = page_runtime(vec![mismatched], (1440.0, 900.0), true);

    let card = element(&rt, "extension-card-acme.bill-audit");
    assert!(
        (card.opacity - 0.6).abs() < 0.01,
        "the whole card composites at React's 60% (opacity={})",
        card.opacity
    );
    assert_eq!(
        element(&rt, "extension-card-acme.bill-audit-badge-api-mismatch")
            .label
            .as_deref(),
        Some(t("extensions.page.apiMismatch")),
        "the mismatch badge renders"
    );
    assert!(
        !element(&rt, "extension-card-acme.bill-audit-toggle").focusable,
        "the toggle is blocked on a mismatch"
    );
    assert!(
        !has_key(&rt, "extension-card-acme.bill-audit-open"),
        "the Open action is not rendered on a mismatch"
    );
    assert!(
        has_key(&rt, "extension-card-acme.bill-audit-uninstall"),
        "uninstall stays"
    );
}

#[test]
fn a_disabled_wapp_is_dimmed_like_a_mismatched_one() {
    // React's dim has two halves (`WappManagementPage.tsx:211`:
    // `const dimmed = apiMismatch || !wapp.enabled`) — the mismatch half is
    // pinned above; the enabled half dims the disabled card at the same
    // 60%, its uninstall still live (React dims, it does not disable).
    let disabled = WappSummaryVm {
        enabled: false,
        ..wapp()
    };
    let rt = page_runtime(vec![disabled], (1440.0, 900.0), true);

    let card = element(&rt, "extension-card-acme.bill-audit");
    assert!(
        (card.opacity - 0.6).abs() < 0.01,
        "the disabled wapp's card composites at React's 60% (opacity={})",
        card.opacity
    );
    assert!(
        has_key(&rt, "extension-card-acme.bill-audit-uninstall"),
        "the dimmed card's uninstall stays live"
    );
}

#[test]
fn theme_only_cards_carry_the_hint_and_no_open_action() {
    // React (`WappManagementPage.test.tsx:329-347`): a theme-only wapp's
    // card carries the theme hint and badge and no Open action. The Theme
    // chip selects the view (the Workspace default hides theme-only wapps).
    let mut rt = page_runtime(vec![theme_wapp()], (1440.0, 900.0), true);
    click(&mut rt, "extension-filter-theme");

    assert_eq!(
        element(&rt, "extension-card-acme.midnight-theme-hint")
            .text
            .as_deref(),
        Some(t("extensions.page.themeHint")),
        "the settings hint renders"
    );
    assert_eq!(
        element(&rt, "extension-card-acme.midnight-badge-theme")
            .label
            .as_deref(),
        Some(t("extensions.page.themeBadge")),
        "the theme badge renders"
    );
    assert!(
        !has_key(&rt, "extension-card-acme.midnight-open"),
        "a theme-only wapp has no Open action"
    );
}

#[test]
fn the_open_action_switches_to_the_workspace_section() {
    // React (`WappManagementPage.test.tsx:311-327`): the Open press opens
    // the wapp's first workspace page and switches the view to the
    // workspace — the tabs seam carries the payload; the section switch is
    // what the Rune build lands.
    let mut rt = page_runtime(vec![wapp()], (1440.0, 900.0), true);
    assert_eq!(rt.state.active, Section::Wapps);

    click(&mut rt, "extension-card-acme.bill-audit-open");
    assert_eq!(
        rt.state.active,
        Section::WorkspacePages,
        "the Open press switches the window to the workspace"
    );
    assert!(
        !has_key(&rt, "extension-management-page"),
        "the management page left with the section"
    );

    // The gate: `open_wapp_page` answers false for a wapp with no pages
    // (the card renders no Open action for it either).
    let mut rt = page_runtime(vec![theme_wapp()], (1440.0, 900.0), true);
    assert!(
        !rt.state.open_wapp_page("acme.midnight"),
        "a wapp with no pages has nothing to open"
    );
}
