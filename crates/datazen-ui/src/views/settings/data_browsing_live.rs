//! The live native Data Browsing view presents only preferences with real host writes.

use crate::ui::kit::KitBorder;
use crate::ui::layout;
use crate::ui::typography::KitText;
use datazen_ui_api::types::WorkflowStepResultOrder;
use datazen_ui_api::{BuiltinLanguage, Setting};
use rune::{col, row, text, tok, Color, El, Shadow, TextEdit, TextStyle, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, Placement};

use super::settings_content_state::{SettingsContentState, SettingsSelect, RESULT_LIMIT_OPTIONS};
use super::settings_error_row;
use super::settings_ui::{plain_row, plain_title};
use crate::constants::TABLE_PAGE_SIZE;
use crate::i18n::t;
use crate::state_def::AppState;
use crate::ui::{field::TextField, kit::kit, select::Select};
use crate::views::transfer_forms::{export_section, import_section};

mod row_limits;
use row_limits::{mount_custom_rows, page_size_select, pool_default_row, result_limit_select};

const FIELD_HEIGHT: f32 = 36.0;

pub(super) fn view(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    let settings = state.ui_settings();
    let page_size = settings
        .iter()
        .find_map(|setting| match setting {
            Setting::TablePageSize { rows } => Some(*rows),
            _ => None,
        })
        .unwrap_or(TABLE_PAGE_SIZE);
    let legacy_max_rows = settings
        .iter()
        .find_map(|setting| match setting {
            Setting::QueryMaxRows { rows } => Some(*rows),
            _ => None,
        })
        .unwrap_or(100);
    let k = kit(dark);
    let mut overlays = Vec::new();
    let mut section = layout::stack("settings-section-dataBrowsing", 20.0).child(plain_title(
        &k,
        "settings-data-browsing-title",
        t("settings.dataBrowsing"),
    ));
    let presets = page_size_select(state, page_size, &k, &mut overlays);
    mount_custom_rows(state, dark, &k, &mut overlays);
    let select_limit = state.desktop.read_native_select_limit().ok();
    let auto_chart = state.desktop.read_native_auto_chart_on_query().ok();
    section = section.child(plain_row(
        &k,
        "settings-page-size-preset-row",
        t("settings.defaultPageSize"),
        presets,
    ));
    if let Some(table_settings) =
        super::native_data_browsing_settings::table_section(state, dark, &k, &mut overlays)
    {
        section = section.child(table_settings);
    }
    if let Some(value_presentation) =
        super::native_data_browsing_settings::value_presentation_section(
            state,
            dark,
            &k,
            &mut overlays,
        )
    {
        section = section.child(value_presentation);
    }
    if let Some(limit) = select_limit {
        section = section.child(select_limit_row(limit.effective_rows.is_some(), &k));
    }
    // No dormant editor when the switch is off. A legacy host without a
    // switch still supports its original numeric preference.
    if let Some(rows) = select_limit.map_or(Some(legacy_max_rows), |limit| limit.effective_rows) {
        let select = result_limit_select(state, rows, &k, &mut overlays);
        section = section.child(plain_row(
            &k,
            "settings-max-rows-row",
            t("settings.maxRows"),
            select,
        ));
    }
    if let Some(enabled) = auto_chart {
        let (label, hint) = match state.builtin_language() {
            BuiltinLanguage::English => (
                "Auto-switch to chart (simple results)",
                "Open Chart after a complete SELECT with 1–12 nonnegative whole-number values in its chart series.",
            ),
            BuiltinLanguage::SimplifiedChinese => (
                "查询后自动切换图表（简单结果）",
                "一条 SELECT 完整返回 1–12 个非负整数图表值时，自动打开图表。",
            ),
        };
        section = section.child(grid_appearance_toggle(
            "settings-auto-chart",
            label,
            hint,
            enabled,
            &k,
            |state| {
                let current = state.desktop.read_native_auto_chart_on_query()?;
                state.desktop.write_native_auto_chart_on_query(!current)
            },
        ));
    }
    let pool_default = &state.settings_content.pool_default_route;
    match pool_default {
        Ok(Some(size)) => section = section.child(pool_default_row(state, *size, &k)),
        Err(_) => {
            let unavailable = match state.builtin_language() {
                BuiltinLanguage::English => {
                    "Connection pool default unavailable: saved settings could not be verified."
                }
                BuiltinLanguage::SimplifiedChinese => {
                    "默认连接池大小不可用：无法验证已保存的设置。"
                }
            };
            section = section.child(
                k.muted_text(unavailable, k.ty.ui_compact)
                    .key("settings-new-profile-pool-unavailable")
                    .role("status")
                    .wrap(),
            );
        }
        Ok(None) => {}
    }
    section = section.child(workflow_step_order_row(state, &k, &mut overlays));
    let time_display = state.desktop.read_native_time_display_settings();
    if !super::native_data_browsing_settings::has_value_presentation_settings(state) {
        if let Some(status) = time_display {
            section = section.child(super::native_time_display_live::view(state, status, &k));
        }
    }
    if state.settings_error.is_some() {
        section = section.child(settings_error_row(state, theme));
    }

    let unavailable = match state.builtin_language() {
        BuiltinLanguage::English => {
            let mut fields = Vec::new();
            if time_display.is_none() {
                fields.push("time display");
            }
            if matches!(pool_default, Ok(None)) {
                fields.push("connection pool");
            }
            if !super::native_data_browsing_settings::has_table_settings(state) {
                fields.push("table and grid settings");
            }
            if !super::native_data_browsing_settings::has_value_presentation_settings(state)
                && time_display.is_none()
            {
                fields.push("value presentation");
            }
            if select_limit.is_none() {
                fields.push("the SELECT-limit toggle");
            }
            if auto_chart.is_none() {
                fields.push("auto-chart");
            }
            let message = if fields.is_empty() {
                String::new()
            } else {
                format!("Settings not available here: {}.", fields.join(", "))
            };
            message
        }
        BuiltinLanguage::SimplifiedChinese => {
            let mut fields = Vec::new();
            if time_display.is_none() {
                fields.push("时间显示");
            }
            if matches!(pool_default, Ok(None)) {
                fields.push("连接池");
            }
            if !super::native_data_browsing_settings::has_table_settings(state) {
                fields.push("表格与网格设置");
            }
            if !super::native_data_browsing_settings::has_value_presentation_settings(state)
                && time_display.is_none()
            {
                fields.push("值呈现");
            }
            if select_limit.is_none() {
                fields.push("SELECT 限制开关");
            }
            if auto_chart.is_none() {
                fields.push("自动图表");
            }
            let message = if fields.is_empty() {
                String::new()
            } else {
                format!("此处暂不支持{}设置。", fields.join("、"))
            };
            message
        }
    };
    // Backup has one live destination in Tools, not a demo job in Settings.
    let file_tools = layout::stack("settings-data-tools", 12.0)
        .pt(16.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_base)
        .child(export_section(state, theme, dark))
        .child(import_section(state, theme, dark));
    section
        .child(file_tools)
        .children((!unavailable.is_empty()).then(|| {
            k.muted_text(unavailable, tok::type_::LABEL)
                .key("settings-data-unsupported")
                .w_full()
                .wrap()
        }))
        .children(overlays)
}

fn select_limit_row(checked: bool, k: &Kit) -> El {
    let label = t("settings.limitSelect");
    let switch = row()
        .key("settings-limit-select-results")
        .size(36.0, 20.0)
        .shrink()
        .radius(10.0)
        .fill(if checked {
            k.c.bg_accent
        } else {
            k.c.border_base
        })
        .pl(if checked { 18.0 } else { 3.0 })
        .center_y()
        .role("switch")
        .label(label)
        .checked(checked)
        .focusable(true)
        .focus_ring(2.0, 1.0, k.c.border_focus)
        .child(
            col()
                .size(14.0, 14.0)
                .radius(7.0)
                .fill(rune::Color::WHITE)
                .a11y_hidden(),
        )
        .on_press(|state: &mut AppState| {
            if state.active == crate::types::Section::Settings
                && state.settings_section() == "dataBrowsing"
            {
                state.settings_error = match state.desktop.read_native_select_limit() {
                    Ok(limit) => state
                        .desktop
                        .write_native_select_limit(limit.effective_rows.is_none())
                        .err(),
                    Err(error) => Some(error),
                };
            }
        });
    layout::full_row("settings-limit-select-results-row")
        .justify_between()
        .center_y()
        .child(k.muted_text(label, crate::ui::typography::BODY))
        .child(switch)
}

fn grid_appearance_toggle(
    key: &str,
    label: &str,
    hint: &str,
    checked: bool,
    k: &Kit,
    toggle_preference: impl Fn(&mut AppState) -> Result<(), String> + 'static,
) -> El {
    // React's white ToggleRow knob uses Tailwind's two-layer `shadow`.
    let knob_shadow = Color::BLACK.alpha(26.0 / 255.0);
    let toggle = row()
        .key(key)
        .size(36.0, 20.0)
        .shrink()
        .radius(10.0)
        .fill(if checked {
            k.c.bg_accent
        } else {
            k.c.border_base
        })
        .pl(if checked { 18.0 } else { 3.0 })
        .center_y()
        .role("switch")
        .label(label)
        .checked(checked)
        .focusable(true)
        .focus_ring(2.0, 1.0, k.c.border_focus)
        .child(
            col()
                .size(14.0, 14.0)
                .radius(7.0)
                .fill(Color::WHITE)
                .shadow(1.0, 3.0, knob_shadow)
                .box_shadow(Shadow {
                    y: 1.0,
                    blur: 2.0,
                    spread: -1.0,
                    color: knob_shadow,
                    ..Shadow::default()
                })
                .a11y_hidden(),
        )
        .on_press(move |state: &mut AppState| {
            if state.active == crate::types::Section::Settings
                && state.settings_section() == "dataBrowsing"
            {
                state.settings_error = toggle_preference(state).err();
            }
        });
    layout::full_row(format!("{key}-row"))
        .justify_between()
        .center_y()
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(k.muted_text(label, crate::ui::typography::BODY))
                .child(data_hint(k, key, label, hint)),
        )
        .child(toggle)
}

fn workflow_step_order_row(state: &AppState, k: &Kit, overlays: &mut Vec<El>) -> El {
    let label = t("settings.workflowStepResultOrder");
    let select = super::settings_ui::workflow_order_select(state.workflow_step_order())
        .label(label)
        .open(state.settings_content.open_select == Some(SettingsSelect::WorkflowOrder))
        .on_toggle(|state: &mut AppState| {
            state
                .settings_content
                .toggle_select(SettingsSelect::WorkflowOrder);
        })
        .on_close(|state: &mut AppState| state.settings_content.close_select())
        .on_choose(|state: &mut AppState, value, _tx| {
            if state.active != crate::types::Section::Settings
                || state.settings_section() != "dataBrowsing"
                || state.settings_content.open_select != Some(SettingsSelect::WorkflowOrder)
            {
                return;
            }
            state.settings_content.close_select();
            if let Some(order) = WorkflowStepResultOrder::from_wire(value) {
                state.settings_error = state.save_workflow_step_order(order).err();
                if state.settings_error.is_none() {
                    state.workflow_step_order_error = None;
                }
            }
        })
        .build(&preset_field_kit(k), overlays)
        .h(FIELD_HEIGHT)
        .outlined(k, 9.0)
        .pl(3.0)
        .pr(8.0);
    hinted_setting_row(
        k,
        "settings-workflow-step-order-row",
        label,
        t("settings.workflowStepResultOrderHint"),
        select,
    )
}

/// The stock native help overlay is driven by actual pointer movement.
fn data_hint(k: &Kit, key: &str, label: &str, hint: &str) -> El {
    row()
        .key(format!("{key}-hint-tooltip-trigger"))
        .size(16.0, 16.0)
        .child(
            row()
                .key(format!("{key}-hint-mark"))
                .size(16.0, 16.0)
                .center()
                .outlined(k, 8.0)
                .help(hint)
                .help_above()
                .label(label)
                .description(hint)
                .focusable(true)
                .focus_ring(2.0, 1.0, k.c.border_focus)
                .child(
                    k.faint_text("?", TextStyle::new(11.0, 400.0).lh(16.5))
                        .a11y_hidden(),
                ),
        )
}

/// React wraps the label within its 160px column, reserving a nonshrinking
/// hint and the 4px row gap + 4px hint margin.
fn hinted_setting_row(k: &Kit, key: &str, label: &str, hint: &str, select: El) -> El {
    const LABEL_WIDTH: f32 = 160.0;
    const HINT_WIDTH: f32 = 16.0;
    const HINT_GAP: f32 = 8.0;
    layout::full_row(key)
        .gap(16.0)
        .items_start()
        .child(
            row()
                .key(format!("{key}-label"))
                .w(LABEL_WIDTH)
                .min_h(FIELD_HEIGHT)
                .gap(HINT_GAP)
                .center_y()
                .child(
                    k.muted_text(label.to_owned(), crate::ui::typography::BODY)
                        .key(format!("{key}-label-text"))
                        .min_w(0.0)
                        .max_w(LABEL_WIDTH - HINT_WIDTH - HINT_GAP)
                        .shrink()
                        .wrap(),
                )
                .child(data_hint(k, key, label, hint)),
        )
        .child(layout::split_column(format!("{key}-content")).child(select))
}

fn preset_field_kit(k: &Kit) -> Kit {
    let mut field = (*k).clone();
    // The actual React page-size field paints a 1px edge inside the
    // surface. An empty input shadow alone falls back to the neutral
    // button shadow. Remove both only for this Select.
    field.elevation = field.elevation.with_input(Vec::<rune::Shadow>::new());
    field.elevation.button_neutral.clear();
    field.ty.ui_compact = crate::ui::typography::BODY;
    field.c.icon_muted = k.c.text_faint;
    field
}
