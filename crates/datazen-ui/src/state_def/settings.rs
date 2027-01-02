use rune::TextEdit;

crate::state_macros::state_with_defaults! {
    pub struct SettingsStore {
        pub(crate) native_driver_settings_error: Option<String>,
        pub value_presentation_registry:
            crate::support::value_presentation::registry::ValuePresentationRegistry,
        pub page_size_input: TextEdit = TextEdit::new(String::new()),
        pub max_rows_input: TextEdit = TextEdit::new(String::new()),
        pub settings_error: Option<String>,
        pub(crate) settings_content: crate::views::settings_content_state::SettingsContentState,
        pub(crate) native_mcp_launch_permission: datazen_ui_api::NativeMcpLaunchPermission = datazen_ui_api::NativeMcpLaunchPermission::Unavailable,
        pub(crate) native_mcp_launch_saved: Option<bool>,
        pub(crate) mcp_stdio_editor: crate::views::mcp_stdio_editor::Editor,
        pub(crate) native_mcp_inventory: Option<
            Result<
                datazen_ui_api::NativeMcpClientInventory,
                datazen_ui_api::NativeMcpClientInventoryError,
            >,
        >,
        pub(crate) native_mcp_client:
            crate::views::settings::mcp_client_section_state::McpClientSectionState,
        pub(crate) native_mcp_settings:
            crate::views::settings::mcp_settings_section_state::McpSettingsSectionState,
        pub(crate) native_tunnels: crate::views::tunnels_live::NativeTunnels,
        pub(crate) language_pack_preview: crate::views::LanguagePackPreviewState,
        #[cfg(all(target_os = "linux", feature = "native-settings-locale-entry-witness"))]
        pub(crate) general_locale_entry: crate::settings_state::GeneralLocaleEntryWitness,
        pub(crate) installed_language_packs: Option<
            Result<
                Vec<datazen_ui_api::NativeInstalledLanguagePack>,
                datazen_ui_api::NativeInstalledLanguagePacksError,
            >,
        >,
        pub(crate) prompt_settings: crate::views::prompts_live::LivePromptSettings,
        pub(crate) appearance_select: Option<usize>,
        pub(crate) appearance_error: Option<String>,
        pub theme_toggle_open: bool,
    }
}

impl SettingsStore {
    pub(crate) fn active_section(&self) -> &'static str {
        self.settings_content.active_section
    }

    pub(crate) fn begin_section_change(&mut self) {
        self.appearance_select = None;
        self.native_driver_settings_error = None;
        self.settings_content.close_select();
    }

    pub(crate) fn record_theme_result(&mut self, in_appearance: bool, error: Option<String>) {
        if in_appearance {
            self.appearance_error = error;
        } else {
            self.settings_error = error;
        }
    }
}
