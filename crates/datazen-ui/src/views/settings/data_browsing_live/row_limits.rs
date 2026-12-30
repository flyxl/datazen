//! Page size, query row limit and their shared numeric popover.
use super::super::settings_content_state::PAGE_SIZE_OPTIONS;
use super::*;
use crate::ui::button::{self, KeyedButton};
use crate::ui::kit::KitBorder;
use crate::ui::typography::KitText;

// Original presets stay in order; Native additionally discloses its existing
// validated custom size rather than placing a duplicate editor in the route.

const CUSTOM_VALUE: &str = "__custom_rows__";
const PAGE_SIZE_TRIGGER: &str = "settings-page-size-preset-trigger";
const PAGE_SIZE_INPUT: &str = "settings-page-size-input";

pub(super) fn page_size_select(
    state: &AppState,
    page_size: u32,
    k: &Kit,
    overlays: &mut Vec<El>,
) -> El {
    let caption = |rows| format!("{rows} {}", t("common.rows"));
    let field = row_choices(
        "settings-page-size-preset",
        CustomRows::Page.copy(state.builtin_language()).0,
        &PAGE_SIZE_OPTIONS,
        page_size,
        caption,
    )
    .label(t("settings.defaultPageSize"));
    preset(
        state,
        k,
        overlays,
        field,
        SettingsSelect::PageSize,
        PAGE_SIZE_TRIGGER,
        |state, value, tx| {
            if value == CUSTOM_VALUE {
                state.page_size_input = TextEdit::new(state.table_page_size().to_string());
                state.settings_content.open_select = Some(SettingsSelect::CustomPageSize);
                tx.focus(PAGE_SIZE_INPUT, tx.focus_visible());
                return;
            }
            if let Ok(rows) = value.parse::<u32>() {
                if PAGE_SIZE_OPTIONS.contains(&rows) {
                    state.settings_error = state
                        .write_ui_setting(Setting::TablePageSize { rows })
                        .err();
                    if state.settings_error.is_none() {
                        state.page_size_input = TextEdit::new(rows.to_string());
                    }
                }
            }
        },
    )
}

pub(super) fn result_limit_select(
    state: &AppState,
    rows: u32,
    k: &Kit,
    overlays: &mut Vec<El>,
) -> El {
    // The React reference also offers 50,000. The native result publisher
    // only admits 1..=10,000, including the lookahead row contract.
    let presets: Vec<_> = RESULT_LIMIT_OPTIONS
        .iter()
        .copied()
        .filter(|rows| (Setting::QueryMaxRows { rows: *rows }).validate().is_ok())
        .collect();
    let caption = |n| {
        format!(
            "{} {}",
            SettingsContentState::formatted_rows(n),
            t("common.rows")
        )
    };
    let field = row_choices(
        "settings-query-result-limit",
        CustomRows::Result.copy(state.builtin_language()).0,
        &presets,
        rows,
        caption,
    )
    .label(t("settings.maxRows"));
    preset(
        state,
        k,
        overlays,
        field,
        SettingsSelect::ResultLimit,
        CustomRows::Result.trigger(),
        move |state, value, tx| {
            let current = match state.desktop.read_native_select_limit() {
                Ok(limit) => match limit.effective_rows {
                    Some(rows) => rows,
                    None => return,
                },
                Err(_) => rows, // legacy host: no native toggle
            };
            if value == CUSTOM_VALUE {
                state.max_rows_input = TextEdit::new(current.to_string());
                state.settings_content.open_select = Some(SettingsSelect::CustomResultLimit);
                tx.focus(CustomRows::Result.input(), tx.focus_visible());
            } else if let Ok(rows) = value.parse::<u32>() {
                if presets.contains(&rows) {
                    state.settings_error =
                        state.write_ui_setting(Setting::QueryMaxRows { rows }).err();
                }
            }
        },
    )
}

fn row_choices(
    key: &str,
    custom_label: &str,
    presets: &[u32],
    current: u32,
    caption: impl Fn(u32) -> String,
) -> Select {
    let custom = (CUSTOM_VALUE.to_owned(), custom_label.to_owned());
    let options = presets
        .iter()
        .map(|&rows| (rows.to_string(), caption(rows)));
    Select::from_pairs(key, options.chain([custom])).current(Some(&caption(current)))
}

// A late event must not close a different picker or write to a previous route.
fn preset(
    state: &AppState,
    k: &Kit,
    overlays: &mut Vec<El>,
    field: Select,
    which: SettingsSelect,
    trigger: &'static str,
    choose: impl Fn(&mut AppState, &str, &mut Tx) + Clone + 'static,
) -> El {
    let open = move |state: &AppState| state.settings_content.open_select == Some(which);
    let field = field
        .open(open(state))
        .on_toggle(move |state: &mut AppState| {
            if data_browsing_route(state) {
                state.settings_content.toggle_select(which);
            }
        })
        .on_close(move |state: &mut AppState| {
            if open(state) {
                state.settings_content.close_select();
            }
        })
        .on_choose(move |state: &mut AppState, value, tx| {
            if data_browsing_route(state) && open(state) {
                state.settings_content.close_select();
                choose(state, value, tx);
            }
        })
        .build(&preset_field_kit(k), overlays)
        .h(FIELD_HEIGHT)
        .outlined(k, 9.0)
        .pl(3.0)
        .pr(8.0);
    if state.settings_content.open_select.is_some() {
        return field;
    }
    field.on_key(move |state: &mut AppState, event, tx| {
        if event.key != rune::Key::Enter
            || event.mods != rune::Mods::default()
            || tx.focused() != Some(trigger)
            || !data_browsing_route(state)
            || state.settings_content.open_select.is_some()
            || (which == SettingsSelect::ResultLimit
                && state
                    .desktop
                    .read_native_select_limit()
                    .is_ok_and(|limit| limit.effective_rows.is_none()))
        {
            return false;
        }
        if !tx.key_repeat() {
            state.settings_content.toggle_select(which);
        }
        true
    })
}

fn data_browsing_route(state: &AppState) -> bool {
    state.active == crate::types::Section::Settings && state.settings_section() == "dataBrowsing"
}

/// Both native number editors share the same modal behavior. Only the
/// active one owns focus, its own draft and a transient validation error.
#[derive(Clone, Copy)]
enum CustomRows {
    Page,
    Result,
    Pool,
}
impl CustomRows {
    fn open(state: &AppState) -> Option<Self> {
        if !data_browsing_route(state) {
            return None;
        }
        match state.settings_content.open_select? {
            SettingsSelect::CustomPageSize => Some(Self::Page),
            SettingsSelect::CustomResultLimit => Some(Self::Result),
            SettingsSelect::NativeNewProfilePoolDefault => Some(Self::Pool),
            _ => None,
        }
    }

    fn trigger(self) -> &'static str {
        match self {
            Self::Page => PAGE_SIZE_TRIGGER,
            Self::Result => "settings-query-result-limit-trigger",
            Self::Pool => "settings-new-profile-pool-trigger",
        }
    }

    fn input(self) -> &'static str {
        match self {
            Self::Page => PAGE_SIZE_INPUT,
            Self::Result => "settings-max-rows-input",
            Self::Pool => "settings-new-profile-pool-input",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Page => "settings-page-size-custom",
            Self::Result => "settings-result-limit-custom",
            Self::Pool => "settings-new-profile-pool-editor",
        }
    }

    fn draft(self, state: &AppState) -> &TextEdit {
        match self {
            Self::Page => &state.page_size_input,
            Self::Result => &state.max_rows_input,
            Self::Pool => &state.settings_content.pool_size_edit,
        }
    }

    fn copy(
        self,
        language: BuiltinLanguage,
    ) -> (&'static str, &'static str, &'static str, &'static str) {
        match (self, language) {
            (Self::Pool, BuiltinLanguage::English) => (
                "",
                "Default connection pool size",
                "Maximum connections per new profile (1–100)",
                "Save default connection pool size",
            ),
            (Self::Pool, BuiltinLanguage::SimplifiedChinese) => (
                "",
                "默认连接池大小",
                "新连接配置的连接数上限（1–100）",
                "保存默认连接池大小",
            ),
            (Self::Page, BuiltinLanguage::English) => (
                "Custom…",
                "Custom page size",
                "Rows per page (1–500)",
                "Set page size",
            ),
            (Self::Page, BuiltinLanguage::SimplifiedChinese) => (
                "自定义…",
                "自定义每页行数",
                "每页行数（1–500）",
                "设定每页行数",
            ),
            (Self::Result, BuiltinLanguage::English) => (
                "Custom…",
                "Custom result limit",
                "Maximum rows (1–10,000)",
                "Set result limit",
            ),
            (Self::Result, BuiltinLanguage::SimplifiedChinese) => (
                "自定义…",
                "自定义返回行数",
                "最大返回行数（1–10,000）",
                "设置返回行数",
            ),
        }
    }
}

pub(super) fn pool_default_row(state: &AppState, size: u32, k: &Kit) -> El {
    let label = CustomRows::Pool.copy(state.builtin_language()).1;
    let hint = match state.builtin_language() {
        BuiltinLanguage::English => {
            "Applies only to new PostgreSQL and MySQL connections created here. Existing profiles and sessions are unchanged."
        }
        BuiltinLanguage::SimplifiedChinese => {
            "仅用于此处新建的 PostgreSQL 和 MySQL 连接。已有连接配置和会话不变。"
        }
    };
    let button = button::regular(size.to_string(), ButtonVariant::Ghost)
        .build_keyed(k, CustomRows::Pool.trigger())
        .focusable(true)
        .label(format!("{label}: {size}"))
        .on_press_tx(|state: &mut AppState, tx| {
            if !data_browsing_route(state) || state.settings_content.open_select.is_some() {
                return;
            }
            let fresh = state.desktop.read_native_new_profile_pool_default();
            let Ok(Some(current)) = fresh else {
                state.settings_content.pool_default_route = fresh;
                return;
            };
            state.settings_content.pool_default_route = Ok(Some(current));
            state.settings_content.pool_size_edit = TextEdit::new(current.to_string());
            state.settings_content.pool_default_at_open = Some(current);
            state.settings_content.open_select = Some(SettingsSelect::NativeNewProfilePoolDefault);
            tx.focus(CustomRows::Pool.input(), tx.focus_visible());
        });
    hinted_setting_row(
        k,
        "settings-new-profile-pool-row",
        label,
        hint,
        col()
            .w_full()
            .gap(4.0)
            .child(button)
            .child(k.muted_text(hint, k.ty.ui_compact).wrap()),
    )
}

fn dismiss_custom_rows(state: &mut AppState, tx: &mut Tx) {
    if let Some(field) = CustomRows::open(state) {
        state.settings_content.close_select();
        if matches!(field, CustomRows::Pool) {
            state.settings_content.pool_default_route =
                state.desktop.read_native_new_profile_pool_default();
            if !matches!(state.settings_content.pool_default_route, Ok(Some(_))) {
                return;
            }
        }
        tx.focus(field.trigger(), tx.focus_visible());
    }
}

fn commit_custom_rows(state: &mut AppState, tx: &mut Tx) {
    let Some(field) = CustomRows::open(state) else {
        return;
    };
    // Reject stale events after disabling a live cap; a legacy host has
    // no separate switch. Both setters validate before a profile write.
    if matches!(field, CustomRows::Result)
        && state
            .desktop
            .read_native_select_limit()
            .is_ok_and(|limit| limit.effective_rows.is_none())
    {
        dismiss_custom_rows(state, tx);
        return;
    }
    if matches!(field, CustomRows::Pool) && state.settings_content.pool_default_at_open.is_none() {
        return;
    }
    let prior_error = state.settings_error.take();
    match field {
        CustomRows::Page => state.set_table_page_size(),
        CustomRows::Result => state.set_query_max_rows(),
        CustomRows::Pool => {
            let Some(expected) = state.settings_content.pool_default_at_open else {
                return;
            };
            let parsed = state
                .settings_content
                .pool_size_edit
                .text
                .trim()
                .parse::<u32>()
                .ok()
                .filter(|size| (1..=100).contains(size));
            state.settings_error = match parsed {
                Some(size) => state
                    .desktop
                    .write_native_new_profile_pool_default(expected, size)
                    .err(),
                None => Some(
                    match state.builtin_language() {
                        BuiltinLanguage::English => "Enter a whole number from 1 to 100.",
                        BuiltinLanguage::SimplifiedChinese => "请输入 1 到 100 的整数。",
                    }
                    .to_owned(),
                ),
            };
        }
    }
    let error = std::mem::replace(&mut state.settings_error, prior_error);
    if let Some(error) = error {
        state.settings_content.custom_number_error = Some(error);
        tx.focus(field.input(), tx.focus_visible());
    } else {
        dismiss_custom_rows(state, tx);
    }
}

pub(super) fn mount_custom_rows(state: &AppState, dark: bool, k: &Kit, overlays: &mut Vec<El>) {
    let Some(field) = CustomRows::open(state) else {
        return;
    };
    let (_, title, hint, save_label) = field.copy(state.builtin_language());
    let mut body = col()
        .key(field.key())
        .role("dialog")
        .label(title)
        .description(hint)
        .w(320.0)
        .padding(12.0)
        .gap(8.0)
        .modal_tx(true, dismiss_custom_rows)
        .child(k.base_text(title, k.ty.ui_medium))
        .child(k.muted_text(hint, k.ty.ui_compact))
        .child(
            TextField::new(field.input(), field.draft(state))
                .height(FIELD_HEIGHT)
                .framed(k, k.radius.md, k.c.bg_base)
                .label(match field {
                    CustomRows::Page => t("settings.defaultPageSize"),
                    CustomRows::Result => t("settings.maxRows"),
                    CustomRows::Pool => title,
                })
                .on_edit(move |state: &mut AppState| match field {
                    CustomRows::Page => &mut state.page_size_input,
                    CustomRows::Result => &mut state.max_rows_input,
                    CustomRows::Pool => &mut state.settings_content.pool_size_edit,
                })
                .on_submit(commit_custom_rows)
                .build(dark),
        );
    if let Some(error) = &state.settings_content.custom_number_error {
        body = body.child(
            text(error.clone())
                .key(format!("{}-error", field.key()))
                .role("alert")
                .wrap()
                .color(k.c.danger.fg),
        );
    }
    body = body.child(
        row()
            .w_full()
            .justify_end()
            .gap(8.0)
            .child(
                button::regular(t("common.cancel"), ButtonVariant::Ghost)
                    .build_keyed(k, format!("{}-cancel", field.key()))
                    .focusable(true)
                    .on_press_tx(dismiss_custom_rows),
            )
            .child(
                Button::new(t("common.save"))
                    .control_size(ControlSize::Regular)
                    .build_keyed(
                        k,
                        match field {
                            CustomRows::Page => "settings-page-size-set",
                            CustomRows::Result => "settings-max-rows-set",
                            CustomRows::Pool => "settings-new-profile-pool-set",
                        },
                    )
                    .focusable(true)
                    .label(save_label)
                    .on_press_tx(commit_custom_rows),
            ),
    );
    overlays.push(rune_kit::popover::anchored(
        k,
        rune_kit::popover::raised(k, body, k.radius.md),
        field.trigger(),
        Placement::BottomStart,
        4.0,
    ));
}
