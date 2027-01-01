//! Settings navigation and active section composition.
use crate::ui::prelude::*;
use crate::{i18n::t, state_def::AppState};
use rune::tok::{self};

// The windows/settings/ai subtree port (T015: AiContextSettings). One mod
// line per ported React file; the ai/ directory mirrors the React layout.
pub mod ai;
#[cfg(any(
    test,
    all(target_os = "linux", feature = "native-settings-locale-render-witness")
))]
mod view_locale;
#[cfg(test)]
mod view_locale_test;
// T172: the AI settings section shell (context dir, models block,
// strict-egress safeguard).
pub mod ai_settings_section;
pub(crate) mod native_ai_profiles;
// T198: the AI tool bridge switches (plugins + workflows).
pub mod ai_tool_bridge_section;
// T222: the appearance section (color scheme, theme packs).
pub mod appearance_section;
mod data_browsing_live;
mod editor_keymap_live;
mod editor_syntax_live;
pub(crate) mod native_data_browsing_settings;
pub(crate) mod native_time_display_live;
mod native_update_section;
mod startup_diagnostics_live;
// T265: the driver settings section (per-driver blocks over the
// generated entries seam).
pub mod driver_settings_section;
// T285: the install-language-pack dialog (pick → review → install).
pub mod install_language_pack_dialog;
pub mod manual_update_section;
mod mcp_client_inventory_live;
pub(crate) mod mcp_client_live;
/// `windows/settings/McpClientSection.tsx` (T336, split): the MCP
/// client administration surface — the saved stdio server configs
/// (add/edit/delete/enable), the per-server connect/reconnect actions
/// with their error strips, and the runtime connected list with its
/// expandable tool inventories.
pub mod mcp_client_section;
pub(crate) mod mcp_server_live;
pub(crate) mod mcp_stdio_editor;
/// `windows/settings/MemorySection.tsx` (T360, split): the AI memory
/// administration surface — the settings card (the first-use privacy
/// gate, auto-learn, the cloud policy), the read-only org list and
/// the entries list (filters, candidates bar, merge, export).
pub mod memory_section;
/// T360's state half: the load walk, the deleted-ids tombstones, the
/// merge plan and the settings-draft rules (split for the file-size
/// rule).
pub mod memory_section_state;
pub(crate) mod native_appearance_live;

/// `windows/settings/McpSettingsSection.tsx` (T348, split): the MCP
/// host service's administration surface — the stdio toggle, the HTTP
/// listener block, the permission modes, the connection allowlist, the
/// scope textareas, the agent snippet card, the exposed tools and the
/// audit log.
pub mod mcp_settings_section;
/// T348's state half: the view-models, the flow plans, the scope and
/// tools rules and the carried mcpAgentConfig pure functions (split
/// for the file-size rule; T557 absorbs the carry).
pub mod mcp_settings_section_state;

pub(crate) mod installed_language_packs_live;
/// T336's state half: the view-models, the env converters, the form
/// draft and the section state machine (split for the file-size rule).
pub mod mcp_client_section_state;
/// `windows/settings/PromptSettingsSection.tsx` (T369): the AI prompt
/// template editor (the driver filter, the scenario cards with their
/// variables hints and source badges, the override save, the reset
/// confirm).
pub mod prompt_settings_section;
pub(crate) mod prompts_live;
// T381: the "?" help hint (hover/focus tooltip with the 120ms close
// grace and the focus-retention rule).
pub(super) mod behavior_live;
pub mod setting_hint;
pub(super) mod snippet_add_live;
// T434: the table-data settings section (the row count mode + the
// auto-only threshold, the default sort, the grid density + toggles)
// with T474's delegated slot.
pub mod table_data_settings_section;
// T459: the tunnel live-probe dialog (the target inputs, the
// kind-scoped honesty note, the elapsed/error answers).
pub mod tunnel_test_dialog;
pub(crate) mod tunnels_live;
mod value_presentation_controls;
// T469: the global value-presentation rule's edit form (the
// validated save, the same-road sample preview).
pub mod value_presentation_rule_editor;
// T474's split half: the draft / preview pure family (the stored
// read, the PRD §4 anchors, the same-road preview).
pub mod value_presentation_section_helpers;
// T474: the time-display settings section (the draft + explicit
// save, the T11 per-path sync, the editable rule list over T469's
// editor).
pub mod value_presentation_settings_section;
// T408: the AI skills settings panel (the opt-in switches, the
// custom directory, the discovered listing).
pub mod skills_section;
// Shared Settings nav and content pane, with live bodies for each route.
pub mod settings_content;
// T390: the shell's state (the section selection, the local settings
// mirror, the host reads, the keymap seam).
pub mod settings_content_state;
// T399: the settings subtree's shared primitives (SectionTitle,
// SettingRow, ToggleRow).
pub mod settings_ui;

mod logging_live;

fn settings_shell(
    content: &settings_content_state::SettingsContentState,
    dark: bool,
) -> settings_content::SettingsContent<'_, AppState> {
    settings_content::SettingsContent::new(content, dark)
        .nav_space_target(|state: &mut AppState| &mut state.settings_content.nav_space_target)
        .on_select_section(|state, section| state.set_settings_section(section))
}

/// A6: grouped settings navigation (2 groups, 12 sections) with deep-link
/// selection by section key. Only the active section's content renders so
/// navigation switching is observable and addressable.
pub fn settings_page(state: &AppState, theme: tok::Theme, dark: bool, layer: &mut Vec<El>) -> El {
    use settings_content_state::SettingsField;

    let active = state.settings_section();
    if active == "logging" {
        if let Some(view) = logging_live::view(state, theme, dark, layer) {
            return view;
        }
    }
    if active == "behavior" {
        let mut shell = settings_shell(&state.settings_content, dark);
        shell.behavior = Some(settings_content::Behavior {
            confirm_on_delete: state
                .desktop
                .read_native_confirm_row_delete()
                .unwrap_or(true),
            auto_commit: state.desktop.read_native_auto_commit().unwrap_or(true),
            safe_mode: state.desktop.read_native_safe_mode().unwrap_or(true),
            confirm_dangerous_execution: state
                .desktop
                .read_native_confirm_dangerous_execution()
                .unwrap_or(true),
        });
        return shell
            .on_update_field(save_native_behavior_field)
            .data_cleanup_section(Some(behavior_live::retention_view(state, dark)))
            .build();
    }
    let shell = settings_shell(&state.settings_content, dark);
    if active == "general" {
        #[cfg(all(
            target_os = "linux",
            feature = "native-settings-locale-render-witness",
            not(feature = "native-settings-locale-entry-witness")
        ))]
        let active_pack = state.desktop.native_active_custom_language();
        #[cfg(all(target_os = "linux", feature = "native-settings-locale-render-witness"))]
        let shell = {
            #[cfg(not(feature = "native-settings-locale-entry-witness"))]
            let (builtin, active) = (state.builtin_language(), active_pack.as_deref());
            #[cfg(feature = "native-settings-locale-entry-witness")]
            let (builtin, active) = state
                .general_locale_entry
                .cached
                .as_ref()
                .map(|delivery| (delivery.builtin, delivery.custom.as_deref()))
                .unwrap_or_else(|| (state.builtin_language(), None));
            let witness = view_locale::ViewLocale {
                builtin,
                verified: view_locale::match_catalog_entry(
                    active,
                    state.installed_language_packs.as_ref(),
                ),
            };
            installed_language_packs_live::mount_reviews(state, dark, layer, witness);
            shell.with_locale_witness(witness)
        };
        #[cfg(not(all(target_os = "linux", feature = "native-settings-locale-render-witness")))]
        installed_language_packs_live::mount_reviews(state, dark, layer);
        shell
            .builtin_language(state.builtin_language())
            .async_language(state.desktop.read_async_language_preference())
            .on_select_toggle(|state, which| {
                if state
                    .desktop
                    .read_async_language_preference()
                    .is_none_or(|status| {
                        status.phase == datazen_ui_api::ports::LanguagePreferencePhase::Ready
                    })
                {
                    state.settings_content.toggle_select(which);
                }
            })
            .on_select_close(|state| state.settings_content.close_select())
            .on_update_field(|state, field| {
                if let SettingsField::Language(code) = field {
                    state.save_builtin_language(&code);
                }
            })
            .language_packs_card(
                state
                    .installed_language_packs
                    .as_ref()
                    .filter(|result| {
                        !matches!(
                            result,
                            Err(datazen_ui_api::NativeInstalledLanguagePacksError::Unsupported)
                        )
                    })
                    .map(|_| installed_language_packs_live::view(state, theme, dark, layer)),
            )
            .update_section(Some(native_update_section::view(dark, layer)))
            .general_footer(general_settings_footer(state, theme, dark))
            .build()
    } else {
        shell
            .host_body(settings_content(state, theme, dark, active, layer))
            .build()
    }
}

fn save_native_behavior_field(state: &mut AppState, field: settings_content_state::SettingsField) {
    use settings_content_state::SettingsField;

    if !state.in_settings_section("behavior") {
        return;
    }
    let result = match &field {
        SettingsField::ConfirmOnDelete(enabled) => {
            state.desktop.write_native_confirm_row_delete(*enabled)
        }
        SettingsField::AutoCommit(enabled) => state.desktop.write_native_auto_commit(*enabled),
        SettingsField::SafeMode(enabled) => state.desktop.write_native_safe_mode(*enabled),
        SettingsField::ConfirmDangerousExecution(enabled) => state
            .desktop
            .write_native_confirm_dangerous_execution(*enabled),
        _ => return,
    };
    state.settings_error = result.err();
}

fn settings_content(
    state: &AppState,
    theme: tok::Theme,
    dark: bool,
    active: &str,
    layer: &mut Vec<El>,
) -> El {
    let body = match active {
        "appearance" => native_appearance_live::view(state, dark),
        "dataBrowsing" => data_browsing_live::view(state, theme, dark),
        "editor" => editor_section(state, theme, dark),
        "logging" => placeholder_section("logging", t("settings.logging"), theme),
        "ai" if state.desktop.supports_native_ai_profiles() => {
            native_ai_profiles::view(state, dark, layer)
        }
        "ai" => placeholder_section("ai", t("common.aiAssistant"), theme),
        "prompts" => prompts_live::view(state, dark),
        "mcpServer" if state.desktop.supports_native_mcp_stdio() => {
            layout::stack("settings-section-mcpServer", 12.0)
                .child(section_title(t("settings.mcp.title"), theme))
                .child(
                    text(t("settings.nativeMcpLaunch"))
                        .color(theme.text)
                        .w_full()
                        .wrap(),
                )
                .child(
                    text("datazen-native --mcp-server")
                        .key("native-mcp-command")
                        .color(theme.text)
                        .w_full()
                        .wrap(),
                )
                .child(
                    text(t("settings.nativeMcpConsent"))
                        .color(theme.text_secondary)
                        .w_full()
                        .wrap(),
                )
                .child(mcp_launch_controls(state, theme, dark))
                .child(
                    text("datazen-native --enable-mcp-server")
                        .key("native-mcp-enable-command")
                        .color(theme.text)
                        .w_full()
                        .wrap(),
                )
                .child(
                    text("datazen-native --disable-mcp-server")
                        .key("native-mcp-disable-command")
                        .color(theme.text)
                        .w_full()
                        .wrap(),
                )
                .child(
                    text(t("settings.nativeMcpScope"))
                        .color(theme.text_secondary)
                        .w_full()
                        .wrap(),
                )
        }
        "mcpServer" if state.desktop.supports_native_mcp_server_settings() => {
            mcp_server_live::view(state, dark, layer)
        }
        "mcpServer" => layout::stack("settings-section-mcpServer", 12.0)
            .child(section_title(t("settings.mcp.title"), theme))
            .child(
                text(t("settings.nativeMcpUnavailable"))
                    .color(theme.text_secondary)
                    .w_full()
                    .wrap(),
            ),
        "mcpClient" => mcp_client_live::view(state, theme, dark),
        "tunnels" if state.desktop.supports_native_saved_tunnels() => {
            tunnels_live::view(state, dark, layer)
        }
        "tunnels" => placeholder_section("tunnels", t("settings.tunnels.title"), theme),
        // Runtime contributions are distinct from workspace app management.
        "extensions" => layout::full_column("settings-section-extensions")
            .child(driver_settings_section::native_settings(state, dark, layer)),
        _ => placeholder_section(active, t("settings.title"), theme),
    };
    layout::stack(format!("settings-content-{active}"), 12.0).child(body)
}

fn editor_section(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    let k = crate::ui::kit::kit(dark);
    let mut overlays = Vec::new();
    let heading = settings_ui::plain_title(k, "settings-live-editor-title", t("settings.editor"));
    let preferences = state.editor_preferences();
    let font_size = font_size_row(preferences.font_size, dark, k, &mut overlays);
    let soft_wrap = state.native_editor_soft_wrap_policy().map(|checked| {
        settings_ui::toggle_row(
            k,
            &mut overlays,
            settings_ui::ToggleRow::new(
                "settings-editor-soft-wrap",
                t("settings.editorSoftWrap"),
                checked,
            )
            .hint(t("settings.editorSoftWrapHint")),
            std::rc::Rc::new(AppState::save_native_editor_soft_wrap),
        )
    });
    layout::stack("settings-section-editor", 20.0)
        .child(heading)
        .child(font_size)
        .child(editor_syntax_live::font_family_row(
            state,
            preferences.font_family,
            k,
            &mut overlays,
        ))
        .child(editor_syntax_live::row(
            state,
            preferences,
            dark,
            k,
            &mut overlays,
        ))
        .child(editor_syntax_live::completion_quote_policy_row(
            state,
            preferences.quote_policy,
            k,
            &mut overlays,
        ))
        .child(editor_syntax_live::completion_include_table_prefix_row(
            preferences.include_table_prefix,
            k,
            &mut overlays,
        ))
        .children(state.desktop.native_fk_prediction().map(|preference| {
            settings_ui::toggle_row(
                k,
                &mut overlays,
                settings_ui::ToggleRow::fk_prediction(preference.enabled),
                std::rc::Rc::new(move |state: &mut AppState, enabled| {
                    if state.in_settings_section("editor") {
                        state.settings_error = state.save_fk_prediction(preference, enabled).err();
                    }
                }),
            )
        }))
        .children(editor_keymap_live::view(state, k, &mut overlays))
        .children(
            state
                .settings_error
                .as_ref()
                .map(|_| settings_error_row(state, theme)),
        )
        // The custom list uses the native name/SQL store for Add, Edit and Delete.
        .child(snippet_add_live::section(state, k))
        // This Native-only preference follows every row shared with React.
        .children(soft_wrap)
        .children(overlays)
}

fn font_size_row(size: u32, dark: bool, k: &rune_kit::Kit, overlays: &mut Vec<El>) -> El {
    use crate::ui::slider::Slider;
    use datazen_ui_api::{MAX_EDITOR_FONT_SIZE, MIN_EDITOR_FONT_SIZE};

    let label = t("settings.fontSize");
    let slider = Slider::<AppState>::new("settings-font-size", f64::from(size))
        .min(f64::from(MIN_EDITOR_FONT_SIZE))
        .max(f64::from(MAX_EDITOR_FONT_SIZE))
        .step(1.0)
        .label(label)
        .surface_thumb()
        .on_change(|state, size| state.save_editor_font_size(size as u32))
        .build(dark);
    settings_ui::setting_row(
        k,
        overlays,
        "settings-font-size-row".into(),
        label,
        None,
        layout::aligned_row("settings-font-size-slider", 12.0)
            .child(col().flex_width().child(slider))
            .child(
                row().w(48.0).justify_end().child(
                    k.muted_text(format!("{size}px"), typography::BODY)
                        .key("settings-font-size-value"),
                ),
            ),
    )
}

fn section_title(label: &str, theme: tok::Theme) -> El {
    row()
        .w_full()
        .h(28.0)
        .center_y()
        .child(typography::title(theme, label.to_owned()))
}

fn placeholder_section(id: &str, label: &str, theme: tok::Theme) -> El {
    layout::stack(format!("settings-section-{id}"), 8.0)
        .child(section_title(label, theme))
        .child(
            typography::secondary_label(theme, format!("{label}设置在此 Rune 构建中尚不可用"))
                .w_full()
                .wrap(),
        )
}

/// Show only acknowledged/observed state, never the queued choice as saved.
fn general_settings_footer(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    use datazen_ui_api::ports::LanguagePreferencePhase as Phase;
    use rune_kit::Button;
    let Some(status) = state.desktop.read_async_language_preference() else {
        return settings_error_row(state, theme);
    };
    let label = match status.phase {
        Phase::Reading => "settings.webLanguageLoading",
        Phase::Saving => "settings.webLanguageSaving",
        Phase::ReadFailed => "settings.webLanguageReadFailed",
        Phase::WriteFailed => "settings.webLanguageWriteFailed",
        Phase::Ready if status.observed.is_none() => "settings.webLanguageUnsupported",
        Phase::Ready => return settings_error_row(state, theme),
    };
    let mut content = layout::stack("settings-web-language-state", 8.0).child(
        text(t(label))
            .key("settings-web-language-status")
            .role("status")
            .color(theme.text_secondary)
            .w_full()
            .wrap(),
    );
    if matches!(status.phase, Phase::ReadFailed | Phase::WriteFailed) {
        content = content.child(
            Button::new(t("settings.webLanguageRefresh"))
                .build(&kit(dark))
                .key("settings-web-language-refresh")
                .on_press(|state: &mut AppState| {
                    if state.in_settings_section("general") {
                        state.settings_content.close_select();
                        state.desktop.refresh_async_language_preference();
                    }
                }),
        );
    }
    content.child(settings_error_row(state, theme))
}

fn settings_error_row(state: &AppState, theme: tok::Theme) -> El {
    if let Some(error) = &state.settings_error {
        layout::full_row("settings-error")
            .h(24.0)
            .px(8.0)
            .center_y()
            .radius(6.0)
            .fill(theme.control_off)
            .child(typography::secondary_label(theme, error.clone()))
    } else {
        row().key("settings-error-empty").w(0.0).h(0.0)
    }
}

fn mcp_launch_controls(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    use datazen_ui_api::NativeMcpLaunchPermission as P;
    use rune_kit::Button;
    let permission = state.native_mcp_launch_permission;
    let status = match permission {
        P::Disabled => "settings.nativeMcpDisabled",
        P::Enabled => "settings.nativeMcpEnabled",
        P::Unavailable => "settings.nativeMcpProfileUnavailable",
        P::Invalid => "settings.nativeMcpInvalid",
    };
    let k = crate::ui::kit::kit(dark);
    let mut controls = layout::stack("native-mcp-permission", 8.0)
        .child(
            text(t(status))
                .key("native-mcp-permission-status")
                .role("status")
                .color(theme.text_secondary)
                .w_full()
                .wrap(),
        )
        .child(
            Button::new(t("settings.nativeMcpRefresh"))
                .build(&k)
                .key("native-mcp-refresh")
                .on_press(|state: &mut AppState| {
                    if state.in_settings_section("mcpServer") {
                        state.native_mcp_launch_permission =
                            state.desktop.native_mcp_launch_permission();
                        state.native_mcp_launch_saved = None;
                    }
                }),
        );
    if matches!(permission, P::Enabled | P::Disabled) {
        let enable = permission == P::Disabled;
        controls = controls.child(
            Button::new(t(if enable {
                "settings.nativeMcpEnable"
            } else {
                "settings.nativeMcpDisable"
            }))
            .build(&k)
            .key(if enable {
                "native-mcp-enable"
            } else {
                "native-mcp-disable"
            })
            .on_press(move |state: &mut AppState| {
                if !state.in_settings_section("mcpServer")
                    || state.native_mcp_launch_permission != permission
                {
                    return;
                }
                let saved = state
                    .desktop
                    .change_native_mcp_launch_permission(permission, enable);
                let latest = state.desktop.native_mcp_launch_permission();
                state.native_mcp_launch_permission = latest;
                state.native_mcp_launch_saved =
                    Some(saved && latest == if enable { P::Enabled } else { P::Disabled });
            }),
        );
    }
    if let Some(saved) = state.native_mcp_launch_saved {
        controls = controls.child(
            text(t(if saved {
                "settings.nativeMcpSaved"
            } else {
                "settings.nativeMcpSaveFailed"
            }))
            .key("native-mcp-permission-outcome")
            .role("status")
            .color(theme.text_secondary)
            .w_full()
            .wrap(),
        );
    }
    controls
}
