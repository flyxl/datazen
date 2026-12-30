//! Left search rail, result rows and per-mode controls.
use super::*;
use crate::ui::layout;
use crate::ui::layout::Flexible;
use crate::ui::typography;
use crate::ui::typography::styled_text;
use crate::ui::typography::KitText;

fn all_header(heading: AllHeading, dark: bool, actions: Option<El>) -> El {
    let k = crate::ui::kit::kit(dark);
    let facts = heading.facts.map(|(scanned, shown)| {
        layout::control_group("native-kv-search-all-facts", 8.0)
            .child(
                typography::muted_code(k, format!("{scanned} scanned"))
                    .key("native-kv-search-all-scanned"),
            )
            .child(
                k.muted_text(format!("{shown} hits shown"), type_::LABEL)
                    .key("native-kv-search-all-shown"),
            )
    });
    let status = row()
        .role("status")
        .fit_width()
        .gap(8.0)
        .center_y()
        .flex_wrap()
        .children(facts)
        .child(
            k.base_text(heading.status, type_::LABEL)
                .key("native-kv-value-status")
                .min_w(0.0)
                .shrink()
                .wrap(),
        )
        .children(heading.query_too_long.then(|| {
            k.warning_text(ALL_QUERY_TOO_LONG, type_::LABEL)
                .key("native-kv-search-all-query-length")
                .min_w(0.0)
                .wrap()
        }));
    layout::flexible_column("native-kv-search-all-header")
        .px(8.0)
        .py(4.0)
        .gap(3.0)
        .fill(k.c.layer_01)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .child(status)
        .children(actions)
}

fn all_result(
    key_id: &str,
    idx: usize,
    hit: &Hit,
    label: String,
    origin_label: &str,
    aria: String,
    theme: tok::Theme,
    dark: bool,
) -> El {
    let k = crate::ui::kit::kit(dark);
    let ink = match hit.origin {
        Origin::Key => k.c.text_accent,
        Origin::StringValue => k.c.success.fg,
    };
    let preview = preview_line(hit.preview.as_deref().unwrap_or_default());
    layout::flexible_column(key_id)
        .h(54.0)
        .px(12.0)
        .py(6.0)
        .gap(2.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .hover(k.c.surface_raised)
        .role("button")
        .focusable(true)
        .label(aria)
        .child(
            row()
                .fit_width()
                .gap(5.0)
                .center_y()
                .child(
                    styled_text(label, k.ty.mono, theme.text)
                        .min_w(0.0)
                        .grow(1.0)
                        .shrink()
                        .truncate(),
                )
                .child(
                    row()
                        .key(format!("native-kv-search-origin-chip-{idx}"))
                        .px(5.0)
                        .h(17.0)
                        .center_y()
                        .radius(4.0)
                        .fill(k.alpha(ink, 0.12))
                        .child(
                            styled_text(origin_label.to_owned(), k.ty.text_xsmall, ink)
                                .key(format!("native-kv-search-origin-{idx}")),
                        ),
                ),
        )
        .child(
            styled_text(preview, k.ty.mono, theme.text_secondary)
                .key(format!("native-kv-search-preview-{idx}"))
                .fit_width()
                .truncate(),
        )
}

pub(in crate::views::native_kv) fn left_view(
    vm: &KvWorkbench,
    theme: tok::Theme,
    dark: bool,
    console: bool,
    key_view: El,
    key_toggle: El,
) -> El {
    let search = &vm.string_search;
    let Some(owner) =
        pane_owner(vm).filter(|owner| search.attached && search.owner.as_ref() == Some(owner))
    else {
        return col()
            .h_full()
            .min_h(0.0)
            .gap(4.0)
            .child(row().child(key_toggle))
            .child(key_view.min_h(0.0).grow(1.0));
    };
    let mut controls = layout::flexible_row("native-kv-search-modes")
        .min_h(if search.mode == Mode::Key { 28.0 } else { 40.0 })
        .center_y()
        .gap(4.0)
        .flex_wrap();
    for (key, label, mode) in [
        ("native-kv-search-mode-key", "Key", Mode::Key),
        ("native-kv-search-mode-value", "String Value", Mode::Value),
        ("native-kv-search-mode-all", "All", Mode::All),
    ] {
        if mode == Mode::All && !search.all_supported {
            continue;
        }
        let owner = owner.clone();
        controls = controls.child(
            control(key, label, theme)
                .focus_selected(search.mode == mode)
                .on_press_tx(move |s: &mut AppState, tx| show_mode(s, tx, &owner, mode)),
        );
    }
    let base = col()
        .key("native-kv-search-pane")
        .w(if console { 248.0 } else { 310.0 })
        .h_full()
        .min_h(0.0)
        .gap(4.0);
    if search.mode == Mode::Key {
        let refresh = crate::ui::button::hinted_action("native-kv-key-refresh", "Refresh keys")
            .w(28.0)
            .h(28.0)
            .center()
            .radius(crate::ui::BUTTON_RADIUS)
            .fill(theme.control_off)
            .child(rune::icon(&crate::icons::ICON_REFRESH, 14.0).color(theme.text));
        let refresh = if vm.can_refresh_keys() {
            refresh.on_press(move |state: &mut AppState| {
                if mounted_owner(state).as_ref() != Some(&owner) {
                    return;
                }
                let request = state.native_kv.as_mut().and_then(|vm| {
                    (vm.string_search.mode == Mode::Key)
                        .then(|| vm.refresh_keys())
                        .flatten()
                });
                if let Some(request) = request {
                    state.dispatch_kv(request);
                }
            })
        } else {
            refresh.disabled(true).focusable(false)
        };
        return base
            .child(controls.child(key_toggle).child(refresh))
            .child(key_view.min_h(0.0).shrink().grow(1.0))
            .children(super::super::loaded_marks::refresh_hint(vm, dark));
    }
    let keydown_owner = owner.clone();
    let edit_owner = owner.clone();
    let run = search.run;
    let mode = search.mode;
    let (label, placeholder) = if mode == Mode::All {
        ("Search key names and String values", "Literal substring")
    } else {
        ("Search String values", "Value substring")
    };
    let field = TextField::new(QUERY, search.draft())
        .height(28.0)
        .label(label)
        .placeholder(placeholder)
        .on_edit(move |s: &mut AppState| {
            if current(s, &edit_owner) {
                if let Some(vm) = s
                    .native_kv
                    .as_mut()
                    .filter(|vm| vm.string_search.mode == mode)
                {
                    return vm.string_search.draft_mut();
                }
            }
            &mut s.detached_input
        })
        .on_key(move |s: &mut AppState, ev, tx| {
            if ev.mods != Mods::default()
                || !matches!(ev.key, Key::Enter | Key::Escape)
                || !current(s, &keydown_owner)
                || !s.native_kv.as_ref().is_some_and(|vm| {
                    vm.string_search.mode == mode
                        && vm.string_search.run == run
                        && !vm.string_search.draft().is_composing()
                })
            {
                return false;
            }
            if tx.key_repeat() {
                return true;
            }
            if s.native_kv.as_mut().is_some_and(|vm| {
                vm.string_search
                    .clear_completed_all_from_query(&keydown_owner, mode, run, &ev.key)
            }) {
                return true;
            }
            if ev.key == Key::Enter {
                start(s, &keydown_owner, mode, run);
            } else if s
                .native_kv
                .as_ref()
                .is_some_and(|vm| vm.string_search.stop_available())
            {
                stop(s, &keydown_owner, run);
            } else if let Some(vm) = s.native_kv.as_mut() {
                if vm.string_search.pending.is_none() {
                    vm.string_search.draft_mut().clear();
                }
            }
            true
        })
        .build(dark)
        .flex_width();
    let field = if mode == Mode::All {
        field.description(ALL_SCOPE).help(ALL_SCOPE)
    } else {
        field
    };
    let start_owner = owner.clone();
    let can_start = search.can_start();
    let start_button = control("native-kv-value-start", "Search", theme);
    let start_button = if can_start {
        start_button.on_press(move |s: &mut AppState| start(s, &start_owner, mode, run))
    } else {
        start_button.disabled(true).focusable(false)
    };
    let search_row = layout::flexible_row("native-kv-value-search-row")
        .center_y()
        .gap(4.0)
        .child(field)
        .child(start_button);
    let mut actions = row().gap(4.0).flex_wrap();
    let has_continue = search.phase == Phase::Partial && !search.local_limit;
    let has_stop = search.stop_available();
    if has_continue {
        let owner = owner.clone();
        actions = actions.child(
            control("native-kv-value-next", "Continue", theme)
                .on_press(move |s: &mut AppState| next(s, &owner, run)),
        );
    }
    if has_stop {
        let owner = owner.clone();
        actions = actions.child(
            control("native-kv-value-stop", "Stop", theme)
                .on_press(move |s: &mut AppState| stop(s, &owner, run)),
        );
    }
    let mut results = col()
        .gap(if mode == Mode::All { 0.0 } else { 4.0 })
        .w_full();
    for (idx, hit) in search.hits.iter().enumerate() {
        let owner = owner.clone();
        let key = hit.key.clone();
        let mut label = String::new();
        if key.is_empty() {
            label.push_str(r#""""#);
        } else {
            for ch in key.chars().take(128) {
                if ch.is_control() {
                    label.extend(ch.escape_default());
                } else {
                    label.push(ch);
                }
            }
        }
        let key_id = format!("native-kv-value-hit-{idx}");
        let origin = hit.origin;
        let origin_label = match origin {
            Origin::Key => "Key",
            Origin::StringValue => "String value",
        };
        let aria = if mode == Mode::All {
            format!("{label} ({origin_label})")
        } else {
            label.clone()
        };
        let item = if mode == Mode::All {
            all_result(&key_id, idx, hit, label, origin_label, aria, theme, dark)
        } else {
            layout::flexible_row(&key_id)
                .h(28.0)
                .px(8.0)
                .center_y()
                .fill(theme.control_off)
                .radius(6.0)
                .role("button")
                .focusable(true)
                .label(aria)
                .child(text(label).color(theme.text).min_w(0.0).truncate())
        };
        results = results.child(
            item.on_press(move |s: &mut AppState| open_hit(s, &owner, mode, run, &key, origin)),
        );
    }
    let panel = base.key("native-kv-list").child(controls).child(search_row);
    let panel = if let Some(heading) = all_heading(search) {
        panel.child(all_header(
            heading,
            dark,
            (has_continue || has_stop).then_some(actions),
        ))
    } else {
        panel
            .child(
                typography::secondary_label(
                    theme,
                    if search.draft().text.trim().len() > 256 {
                        "Enter at most 256 bytes."
                    } else {
                        "String values only. The scan and per-value sample are bounded."
                    },
                )
                .wrap(),
            )
            .child(
                text(status(search))
                    .key("native-kv-value-status")
                    .color(theme.text)
                    .wrap(),
            )
            .child(actions)
    };
    panel.child(
        layout::pane("native-kv-value-results")
            .scroll(rune::ScrollSpec {
                stick_bottom: false,
            })
            .child(results),
    )
}
