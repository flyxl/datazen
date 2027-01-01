use super::*;

#[test]
fn the_header_counts_the_installed_and_renders_one_card_per_wapp() {
    // React's first contract (`WappManagementPage.test.tsx:139-152`): the
    // page with its title, the count beside it, one card per installed wapp,
    // and the card's permission badge.
    let rt = page_runtime(vec![wapp(), theme_wapp()], (1440.0, 900.0), true);

    assert!(has_key(&rt, "extension-management-page"));
    assert_eq!(
        element(&rt, "extension-page-title").text.as_deref(),
        Some(t("extensions.page.title")),
        "the title reads the zh-CN table"
    );
    assert_eq!(
        element(&rt, "extension-page-count").text.as_deref(),
        Some(t("extensions.page.count").replace("{count}", "2").as_str()),
        "the count names the whole installed list"
    );
    assert_eq!(
        cards(&rt).len(),
        1,
        "the default Workspace filter hides the theme-only wapp"
    );
    assert_eq!(
        element(&rt, "extension-card-acme.bill-audit-name")
            .text
            .as_deref(),
        Some("Bill Audit"),
        "the card carries the wapp's name"
    );
    assert_eq!(
        element(&rt, "extension-card-acme.bill-audit-version-text")
            .text
            .as_deref(),
        Some("v1.0.0"),
        "the version chip renders React's `v{{version}}`"
    );
    // The permission badge, one per requested permission string.
    assert_eq!(
        element(
            &rt,
            "extension-card-acme.bill-audit-badge-permission-context:connections"
        )
        .label
        .as_deref(),
        Some("context:connections"),
        "the permission badge renders the permission string"
    );
    // The description line React's `p.description` renders.
    assert_eq!(
        element(&rt, "extension-card-acme.bill-audit-description")
            .text
            .as_deref(),
        Some("Compare bills against quotas"),
    );
    // The byline with the manifest's author.
    assert_eq!(
        element(&rt, "extension-card-acme.bill-audit-byline")
            .text
            .as_deref(),
        Some("by Acme"),
    );
}

#[test]
fn shared_registry_summary_keeps_existing_permission_labels_without_exposing_ai_metadata() {
    use datazen_ui_api::types::wapp::WappAiToolSummary;

    let mut summary = wapp();
    let permissions = [
        (WappPermission::ContextConnections, "context:connections"),
        (WappPermission::CommandInvoke, "command:invoke"),
        (WappPermission::SessionStateful, "session:stateful"),
        (WappPermission::StorageLocal, "storage:local"),
        (WappPermission::UiNotify, "ui:notify"),
    ];
    summary.permissions = permissions.iter().map(|(value, _)| *value).collect();
    summary.ai_tools = Some(vec![WappAiToolSummary {
        name: "fixture-ai-summary-name".into(),
        description: Some("fixture-ai-summary-description".into()),
        read_only: true,
    }]);
    let mut rt = page_runtime(vec![summary.clone()], (1440.0, 900.0), true);
    assert_eq!(rt.state.wapps, vec![summary]);
    for (_, label) in permissions {
        assert_eq!(
            element(
                &rt,
                &format!("extension-card-acme.bill-audit-badge-permission-{label}"),
            )
            .label
            .as_deref(),
            Some(label),
        );
    }
    assert!(!rt.elements().iter().any(|node| {
        [node.text.as_deref(), node.label.as_deref(), node.key.as_deref()]
            .into_iter()
            .flatten()
            .any(|value| value.contains("fixture-ai-summary"))
    }));
    search(&mut rt, "fixture-ai-summary-name");
    assert!(
        cards(&rt).is_empty(),
        "search still covers only name/id/description"
    );
}

#[test]
fn a_wapp_without_an_author_shows_its_id_as_the_byline() {
    // React: `wapp.author ? `by ${wapp.author}` : wapp.id`
    // (`WappManagementPage.tsx:231-233`) — the missing and the empty author
    // both fall back to the id the card shows instead.
    let no_author = WappSummary {
        author: None,
        ..wapp()
    };
    let rt = page_runtime(vec![no_author], (1440.0, 900.0), true);
    assert_eq!(
        element(&rt, "extension-card-acme.bill-audit-byline")
            .text
            .as_deref(),
        Some("acme.bill-audit"),
        "a missing author falls back to the id"
    );

    let empty_author = WappSummary {
        author: Some(String::new()),
        ..wapp()
    };
    let rt = page_runtime(vec![empty_author], (1440.0, 900.0), true);
    assert_eq!(
        element(&rt, "extension-card-acme.bill-audit-byline")
            .text
            .as_deref(),
        Some("acme.bill-audit"),
        "an empty author falls back to the id"
    );
}

#[test]
fn the_chips_carry_the_counts_of_the_whole_installed_list() {
    // React renders each chip with its kind's count over the whole installed
    // list, whatever the search shows (`WappManagementPage.tsx:157-164`, the
    // `t(..., { count: counts[f] })` at `362-369`) — the fixture's three
    // wapps split 2 workspace / 1 theme so a swapped pair cannot pass.
    let afi = WappSummary {
        id: "acme.afi".into(),
        name: "AFI Pricing".into(),
        ..wapp()
    };
    let rt = page_runtime(vec![wapp(), afi, theme_wapp()], (1440.0, 900.0), true);

    assert_eq!(
        element(&rt, "extension-filter-all").label.as_deref(),
        Some(
            t("extensions.page.filterAll")
                .replace("{count}", "3")
                .as_str()
        ),
        "the all chip counts every installed wapp"
    );
    assert_eq!(
        element(&rt, "extension-filter-workspace").label.as_deref(),
        Some(
            t("extensions.page.filterWorkspace")
                .replace("{count}", "2")
                .as_str()
        ),
        "the workspace chip counts the workspace kind"
    );
    assert_eq!(
        element(&rt, "extension-filter-theme").label.as_deref(),
        Some(
            t("extensions.page.filterTheme")
                .replace("{count}", "1")
                .as_str()
        ),
        "the theme chip counts the theme kind"
    );
}

#[test]
fn the_filter_defaults_to_workspace_and_switches_through_all_and_theme_chips() {
    // React (`WappManagementPage.test.tsx:154-180`): the content body
    // defaults to the Workspace filter — theme-only wapps start hidden; the
    // chips switch the view; the selected chip is the accented one (the
    // tree's fill is the observation channel; React asserts bg-accent).
    let mut rt = page_runtime(vec![wapp(), theme_wapp()], (1440.0, 900.0), true);

    assert_eq!(
        cards(&rt).len(),
        1,
        "the default filter lists the workspace wapp only"
    );
    assert_ne!(
        element(&rt, "extension-filter-workspace").fill,
        rune::Color::TRANSPARENT,
        "the workspace chip is selected"
    );
    assert_eq!(
        element(&rt, "extension-filter-all").fill,
        rune::Color::TRANSPARENT,
        "the all chip is not selected"
    );
    assert_eq!(
        element(&rt, "extension-filter-theme").fill,
        rune::Color::TRANSPARENT,
        "the theme chip is not selected"
    );

    // Theme: the theme-only wapp, and only it.
    click(&mut rt, "extension-filter-theme");
    // React's `transition-colors`: the selected chip's fill rides a color
    // track that starts at the old value — a zero-delta frame holds it
    // there, so the selection reads once the transition settles.
    rt.settle_all();
    rt.frame(0.0);
    assert_eq!(
        cards(&rt).len(),
        1,
        "the theme view lists the theme-only wapp"
    );
    assert!(
        has_key(&rt, "extension-card-acme.midnight-name"),
        "the theme wapp is the one listed"
    );
    assert!(
        !has_key(&rt, "extension-card-acme.bill-audit-name"),
        "the workspace wapp is out"
    );
    assert_ne!(
        element(&rt, "extension-filter-theme").fill,
        rune::Color::TRANSPARENT,
        "the theme chip took the selection"
    );

    // All: both.
    click(&mut rt, "extension-filter-all");
    assert_eq!(cards(&rt).len(), 2, "the all view lists both wapps");
}

#[test]
fn the_all_view_groups_into_workspace_and_theme_sections() {
    // React (`WappManagementPage.test.tsx:182-211`): the "all" view's two
    // sections — the workspace pages first, then the theme-only wapps; a
    // wapp contributing both kinds belongs to the Workspace group and shows
    // exactly once.
    let both = WappSummary {
        id: "acme.both".into(),
        name: "Both".into(),
        themes: vec![WappThemeSummaryVm {
            id: "blue".into(),
            name: "Blue".into(),
            modes: vec!["light".into()],
        }],
        ..wapp()
    };
    let mut rt = page_runtime(vec![theme_wapp(), wapp(), both], (1440.0, 900.0), true);
    click(&mut rt, "extension-filter-all");

    assert!(
        has_key(&rt, "extension-group-workspace"),
        "the workspace group mounts"
    );
    assert_eq!(
        element(&rt, "extension-group-workspace-header")
            .text
            .as_deref(),
        Some(t("extensions.page.groupWorkspace")),
        "the workspace group's header reads the table"
    );
    assert!(
        has_key(&rt, "extension-group-theme"),
        "the theme group mounts"
    );
    assert_eq!(
        element(&rt, "extension-group-theme-header").text.as_deref(),
        Some(t("extensions.page.groupTheme")),
        "the theme group's header reads the table"
    );
    // Two cards in the workspace group (Bill Audit + Both), one in the theme
    // group (Midnight), Both shows exactly once.
    assert!(has_key(&rt, "extension-card-acme.bill-audit-name"));
    assert!(has_key(&rt, "extension-card-acme.both-name"));
    assert!(has_key(&rt, "extension-card-acme.midnight-name"));
    assert_eq!(cards(&rt).len(), 3, "each wapp shows exactly once");
}

#[test]
fn the_all_view_orders_the_workspace_group_above_the_theme_group() {
    // React's `allGroups` memo fixes the order — the workspace pages first,
    // then the theme-only wapps (`WappManagementPage.tsx:167-173`) — read
    // through the two headers' rects (the tree's geometry channel).
    let mut rt = page_runtime(vec![wapp(), theme_wapp()], (1440.0, 900.0), true);
    click(&mut rt, "extension-filter-all");

    let workspace = element(&rt, "extension-group-workspace-header").rect[1];
    let theme = element(&rt, "extension-group-theme-header").rect[1];
    assert!(
        workspace < theme,
        "the workspace group sits above the theme group ({workspace} vs {theme})"
    );
}

#[test]
fn empty_groups_stay_hidden_and_single_kind_filters_keep_the_flat_grid() {
    // React (`WappManagementPage.test.tsx:213-228`): a group with no wapps
    // renders nothing at all, and the non-"all" filters keep the flat grid
    // without headers.
    let mut rt = page_runtime(
        vec![
            wapp(),
            WappSummary {
                id: "acme.afi".into(),
                name: "AFI Pricing".into(),
                ..wapp()
            },
        ],
        (1440.0, 900.0),
        true,
    );

    click(&mut rt, "extension-filter-all");
    assert!(
        !has_key(&rt, "extension-group-theme"),
        "no theme contributions leaves the theme group out entirely"
    );
    assert!(has_key(&rt, "extension-group-workspace"));
    assert_eq!(cards(&rt).len(), 2);

    // Back on a single-kind filter: the flat grid, no group headers.
    click(&mut rt, "extension-filter-workspace");
    assert!(
        !has_key(&rt, "extension-group-workspace"),
        "the workspace filter renders no group headers"
    );
    assert_eq!(cards(&rt).len(), 2, "the flat grid still lists both");
}

#[test]
fn the_search_narrows_cards_across_name_id_and_description() {
    // React (`WappManagementPage.test.tsx:230-240`): the box narrows across
    // the name, the id and the description, case-insensitively.
    let mut rt = page_runtime(
        vec![
            wapp(),
            WappSummary {
                id: "acme.afi".into(),
                name: "AFI Pricing".into(),
                ..wapp()
            },
        ],
        (1440.0, 900.0),
        true,
    );

    // The name carries the match.
    search(&mut rt, "afi");
    assert_eq!(cards(&rt).len(), 1, "the name narrows the list");
    assert!(has_key(&rt, "extension-card-acme.afi-name"));

    // A needle nobody carries narrows to nothing (and the empty state takes
    // the grid's place, exactly as React's `filtered.length === 0`).
    search(&mut rt, "midnight");
    assert_eq!(
        cards(&rt).len(),
        0,
        "an id nobody carries narrows to nothing"
    );
    assert!(
        has_key(&rt, "extension-page-empty"),
        "the empty state mounts"
    );

    // The description carries the match, whatever the case.
    search(&mut rt, "QUOTAS");
    assert_eq!(
        cards(&rt).len(),
        2,
        "the search is case-insensitive over the description"
    );
}

#[test]
fn nothing_matching_renders_the_empty_state() {
    // React (`WappManagementPage.test.tsx:242-249`): an empty installed list
    // renders the empty state and no card.
    let rt = page_runtime(Vec::new(), (1440.0, 900.0), true);

    assert!(has_key(&rt, "extension-page-empty"));
    assert_eq!(
        element(&rt, "extension-page-empty-title").text.as_deref(),
        Some(t("extensions.page.emptyTitle")),
        "the empty title reads the table"
    );
    assert!(cards(&rt).is_empty(), "no card mounts");
    // The page still carries its header and search row.
    assert!(has_key(&rt, "extension-page-title"));
    assert!(has_key(&rt, "extension-search-input"));
}

#[test]
fn entering_the_section_fetches_the_unloaded_store_once() {
    // React's mount effect (`WappManagementPage.tsx:141-143`:
    // `useEffect(() => { if (!loaded) void fetch(); }, [loaded])`) — the
    // store fetches the moment the page mounts, which the rail's entry into
    // the section is here; the unwired adapter answers with the fetch's
    // honest seam error, which the page's error row renders. Once loaded,
    // re-entering fetches nothing (the `!loaded` guard).
    let mut state = AppState::default();
    state.select(Section::Wapps);
    assert!(
        state.wapps_loaded,
        "entering the section ran the store's fetch"
    );
    let mut rt = Runtime::new(
        state,
        view,
        (1440.0, 900.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    rt.frame(0.0);
    assert_eq!(
        element(&rt, "extension-page-error").text.as_deref(),
        Some("The installed Wapp registry is unavailable on this host."),
        "the fetch's seam error renders in the store's error row"
    );
    assert!(
        !has_key(&rt, "extension-page-empty"),
        "an unavailable list does not claim the registry is empty"
    );
    assert!(!has_key(&rt, "extension-page-count"));

    // The guard: a loaded store re-enters the section without refetching.
    rt.state.wapps_loaded(vec![wapp()]);
    rt.state.select(Section::Wapps);
    rt.invalidate();
    rt.frame(0.0);
    rt.frame(0.0);
    assert!(
        has_key(&rt, "extension-card-acme.bill-audit-name"),
        "the loaded list renders"
    );
    assert!(
        !has_key(&rt, "extension-page-error"),
        "a loaded store does not refetch on entry"
    );
}
