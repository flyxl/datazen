use super::*;

#[test]
fn the_install_press_hands_the_t022_dialog_the_page_hosts() {
    // React (`WappManagementPage.test.tsx:363-386`): the install press
    // opens the two-step dialog over the page; the flow itself is T022's
    // own suite (`install_wapp_dialog.rs`).
    let mut rt = page_runtime(vec![wapp()], (1440.0, 900.0), true);

    assert!(
        !has_key(&rt, "install-wapp-dialog"),
        "the dialog starts closed"
    );
    assert_eq!(
        element(&rt, "extension-install-button").label.as_deref(),
        Some(t("extensions.page.install")),
        "the install press carries its label"
    );
    click(&mut rt, "extension-install-button");
    assert!(
        has_key(&rt, "install-wapp-dialog"),
        "the install press opened it"
    );
    assert!(
        rt.state.install_wapp_open,
        "the open press landed in the state"
    );
}

#[test]
fn the_stock_extensions_install_button_keeps_the_primary_md_geometry_and_real_dialog() {
    for dark in [false, true] {
        let state = AppState::default();
        let mut rt = Runtime::new(
            state,
            view,
            (1440.0, 900.0),
            Env {
                system_dark: dark,
                scale: 1.0,
            },
        );
        rt.state
            .set_layout_size(SIDEBAR_RAIL_WIDTH_KEY, 40)
            .unwrap();
        rt.frame(0.0);
        // Exercise the mounted page and its honest stock-host failure branch.
        // Do not seed an installed list or pretend package installation works.
        click(&mut rt, "rail-wapps");
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.active, Section::Wapps);
        assert!(has_key(&rt, "extension-page-error"));
        assert!(!has_key(&rt, "extension-page-empty"));
        assert!(!has_key(&rt, "extension-page-count"));
        assert!(!has_key(&rt, "datazen-navigator"));
        let header = element(&rt, "extension-page-header").rect;
        let button = element(&rt, "extension-install-button");
        let glyph = element(&rt, "extension-install-button-icon");
        let label = element(&rt, "extension-install-button-label");
        let near = |a: f32, b: f32| (a - b).abs() <= 0.5;
        let [x, y, w, h] = button.rect;
        let [gx, gy, gw, gh] = glyph.rect;
        let [lx, _, lw, _] = label.rect;
        assert!(near(y, header[1]) && near(h, 36.0) && near(x + w, header[0] + header[2]));
        assert!(near(gw, 16.0) && near(gh, 16.0) && near(gy, y + 10.0));
        assert!(
            near(gx, x + 18.0) && near(lx, gx + gw + 8.0) && near(x + w, lx + lw + 18.0),
            "18px pads around the actual icon and label"
        );
        let theme = datazen_ui::ui::kit::kit(dark);
        assert_eq!(button.fill, theme.c.bg_accent);
        assert_eq!(label.text_color, Some(theme.c.submit_fg));
        assert!(button.focusable && button.role == "button");

        for dismiss_with_escape in [false, true] {
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            click(&mut rt, "extension-install-button");
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            assert!(rt.state.install_wapp_open && has_key(&rt, "install-wapp-dialog"));
            assert!(
                has_key(&rt, "extension-install-picks"),
                "real package-select stage"
            );
            if dismiss_with_escape {
                escape(&mut rt);
            } else {
                click(&mut rt, "extension-install-cancel");
            }
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            assert!(!rt.state.install_wapp_open && !has_key(&rt, "install-wapp-dialog"));
            assert_eq!(rt.state.active, Section::Wapps);
            assert!(has_key(&rt, "extension-page-error"));
            assert!(
                rt.state.wapps.is_empty(),
                "Cancel/Escape does not claim an install"
            );
        }
    }
}

#[test]
fn the_page_fits_both_window_sizes_and_both_themes() {
    // The DoD's geometry contract: at 960×640 and 1440×816, both themes,
    // every laid card stays inside the window horizontally, and the
    // centered content column caps at React's max-w-5xl (1024).
    for (w, h) in [(960.0, 640.0), (1440.0, 816.0)] {
        for dark in [true, false] {
            let mut rt = page_runtime(vec![wapp(), theme_wapp()], (w, h), dark);
            // The geometry contract walks both kinds of card, and the default
            // Workspace filter hides the theme-only wapp (the filter contract
            // above pins that), so the "all" view is what lays both out.
            click(&mut rt, "extension-filter-all");
            let content = element(&rt, "extension-page-content");
            assert!(
                content.rect[0] >= -0.5 && content.rect[0] + content.rect[2] <= w + 0.5,
                "content out of {w}x{h} (dark={dark}): {:?}",
                content.rect
            );
            assert!(
                content.rect[2] <= 1024.5,
                "the content column keeps React's max-w-5xl: {:?}",
                content.rect
            );
            for key in [
                "extension-card-acme.bill-audit",
                "extension-card-acme.midnight",
            ] {
                let card = element(&rt, key);
                assert!(
                    card.rect[0] >= -0.5 && card.rect[0] + card.rect[2] <= w + 0.5,
                    "{key} out of {w}x{h} (dark={dark}): {:?}",
                    card.rect
                );
                assert!(
                    card.rect[2] >= 259.5,
                    "{key} keeps the 260pt grid floor: {:?}",
                    card.rect
                );
            }
        }
    }
}

#[test]
fn the_remove_confirm_fits_both_window_sizes_and_both_themes() {
    for (w, h) in [(760.0, 640.0), (960.0, 640.0), (1440.0, 816.0)] {
        for dark in [true, false] {
            let mut state = AppState::default();
            state.desktop = Box::new(WappCapabilityAdapter {
                supports_list: false,
            });
            state.wapps_loaded(vec![sample_wapp()]);
            state.select(Section::Wapps);
            state.ask_remove_wapp("datazen.sample");
            let mut rt = Runtime::new(
                state,
                view,
                (w, h),
                Env {
                    system_dark: dark,
                    scale: 1.0,
                },
            );
            rt.frame(0.0);
            rt.frame(0.0);

            let panel = element(&rt, "wapp-remove-dialog");
            if (w - 760.0).abs() < 0.5 || (w - 960.0).abs() < 0.5 {
                let theme = if dark { "dark" } else { "light" };
                println!(
                    "WAPP_LAYOUT task=R75 phase=confirm theme={theme} fixture=datazen.sample@1.0.0 viewport={w}x{h} panel={:?} cancel={:?} confirm={:?}",
                    panel.rect,
                    element(&rt, "extension-remove-cancel").rect,
                    element(&rt, "extension-remove-confirm").rect
                );
            }
            assert_eq!(panel.role, "dialog", "the panel carries the dialog role");
            assert!(
                panel.rect[0] >= -0.5 && panel.rect[0] + panel.rect[2] <= w + 0.5,
                "panel out of {w}x{h} (dark={dark}): {:?}",
                panel.rect
            );
            assert!(
                panel.rect[1] >= -0.5 && panel.rect[1] + panel.rect[3] <= h + 0.5,
                "panel out of {w}x{h} vertically (dark={dark}): {:?}",
                panel.rect
            );
            assert!(
                panel.rect[2] <= 512.5,
                "the panel keeps React's max-w-lg: {:?}",
                panel.rect
            );
            let center = panel.rect[0] + panel.rect[2] / 2.0;
            assert!(
                (center - w / 2.0).abs() < 0.5,
                "the layer centers the panel at {center}, want {}: {:?}",
                w / 2.0,
                panel.rect
            );
            let cancel = element(&rt, "extension-remove-cancel");
            let confirm = element(&rt, "extension-remove-confirm");
            assert!(cancel.rect[0] < confirm.rect[0], "Cancel precedes Confirm");
            assert!(
                (cancel.rect[1] - confirm.rect[1]).abs() < 0.5,
                "actions share a row"
            );
            for action in [cancel, confirm] {
                assert!(
                    action.rect[0] >= panel.rect[0] - 0.5
                        && action.rect[0] + action.rect[2] <= panel.rect[0] + panel.rect[2] + 0.5,
                    "action remains inside the remove panel: {:?} / {:?}",
                    action.rect,
                    panel.rect
                );
            }
        }
    }
}

#[test]
fn no_i18n_key_echoes_into_the_rendered_tree() {
    // The zh-CN table backs every label; a raw key leaking through means a
    // missing entry, which the fallback would render as the key itself.
    let rt = page_runtime(vec![wapp(), theme_wapp()], (1440.0, 900.0), true);
    let leak = rt
        .elements()
        .iter()
        .filter(|e| !e.exiting)
        .filter(|e| {
            e.text.as_deref().is_some_and(|t| t.contains("extensions."))
                || e.label
                    .as_deref()
                    .is_some_and(|t| t.contains("extensions."))
        })
        .map(|e| e.key.clone().unwrap_or_default())
        .collect::<Vec<_>>();
    assert!(leak.is_empty(), "raw i18n keys leaked into: {leak:?}");
}
