use super::*;
use crate::views::settings::settings_ui::plain_row;

impl<'a, S: 'static> SettingsContent<'a, S> {
    /// The editor section.
    pub(super) fn editor_section(&mut self, k: &Kit, layer: &mut Vec<El>) -> El {
        let mirror = &self.state.mirror;
        let mut body = Self::section_stack(k, "editor", t("settings.editor"));

        // The font size slider + its "{n}px" readout.
        let mut slider = Slider::<S>::new("settings-font-size", mirror.editor_font_size)
            .min(10.0)
            .max(24.0)
            .step(1.0);
        if let Some(f) = &self.callbacks.on_update_field {
            let f = Rc::clone(f);
            slider = slider.on_change(move |s: &mut S, v: f64| {
                f(s, SettingsField::EditorFontSize(v));
            });
        }
        let slider_row = layout::aligned_row("settings-font-size-slider", 12.0)
            .child(layout::split_column("settings-font-size-track").child(slider.build(self.dark)))
            .child(
                k.muted_text(format!("{}px", mirror.editor_font_size as i64), TEXT_SM)
                    .key("settings-font-size-value"),
            );
        body = body.child(plain_row(
            k,
            "settings-font-size-row",
            t("settings.fontSize"),
            slider_row,
        ));

        // The font family input.
        if let Some(lens) = &self.callbacks.font_family_edit {
            let lens = lens.clone();
            let field = self.edit_field(
                TextField::standard("settings-font-family", &self.state.font_family_edit)
                    .height(36.0),
                move |state| lens(state),
                |text| Some(SettingsField::EditorFontFamily(text.to_owned())),
            );
            body = body.child(plain_row(
                k,
                "settings-font-family-row",
                t("settings.fontFamily"),
                field,
            ));
        }

        // The SQL syntax theme select + preview slot.
        let select = self.field_select(
            Select::from_pairs(
                "settings-sql-syntax-theme",
                self.syntax_presets.iter().cloned(),
            )
            .selected(&mirror.sql_syntax_theme)
            .width(200.0),
            SettingsSelect::SyntaxTheme,
            |v| Some(SettingsField::SqlSyntaxTheme(v.to_owned())),
        );
        let mut theme_content = layout::stack("settings-sql-syntax-theme-content", 8.0);
        theme_content = theme_content.child(select.build(k, layer));
        theme_content = theme_content.children(self.sql_syntax_preview.take());
        body = body.child(setting_row(
            k,
            layer,
            "settings-sql-syntax-theme-row".to_owned(),
            t("settings.sqlSyntaxTheme"),
            Some(t("settings.sqlSyntaxThemeHint")),
            theme_content,
        ));

        // The completion quote policy select.
        let policy = datazen_ui_api::NativeEditorCompletionQuotePolicy::from_wire(
            &mirror.editor_completion_quote_policy,
        )
        .unwrap_or_default();
        let select = self.field_select(
            quote_policy_select("settings-quote-policy", policy).width(160.0),
            SettingsSelect::QuotePolicy,
            |v| Some(SettingsField::CompletionQuotePolicy(v.to_owned())),
        );
        let select_el = select.build(k, layer);
        body = body.child(setting_row(
            k,
            layer,
            "settings-quote-policy-row".to_owned(),
            t("settings.editorCompletionQuotePolicy"),
            Some(t("settings.editorCompletionQuotePolicyHint")),
            select_el,
        ));

        body = body.child(self.field_toggle(
            k,
            layer,
            ToggleRowSpec::table_prefix(mirror.editor_completion_include_table_prefix),
            SettingsField::CompletionIncludeTablePrefix,
        ));

        body = body.child(self.field_toggle(
            k,
            layer,
            ToggleRowSpec::fk_prediction(mirror.enable_fk_prediction),
            SettingsField::EnableFkPrediction,
        ));

        // The keymap preset select.
        let select = self.field_select(
            keymap_select(&mirror.keymap_preset).width(160.0),
            SettingsSelect::KeymapPreset,
            |v| Some(SettingsField::KeymapPreset(v.to_owned())),
        );
        let select_el = select.build(k, layer);
        body = body.child(plain_row(
            k,
            "settings-keymap-preset-row",
            t("settings.keymap.preset"),
            select_el,
        ));

        // The keymap customize card.
        body = body.child(self.keymap_card(k, layer));

        // The SQL snippets card slot.
        body = body.children(self.section.take());

        body = body.child(self.contributions_block(k, layer, ContributionTarget::Editor));

        body
    }

    /// The keymap customize card: the header with its reset button
    /// and one input + kbd chip row per `KEYMAP_ACTIONS` entry.
    fn keymap_card(&self, k: &Kit, _layer: &mut Vec<El>) -> El {
        let mirror = &self.state.mirror;
        // A reset is available only on the full keymap view, while a
        // custom entry exists.
        let mut header = shortcut_card_heading(k);
        if !mirror.custom_keymap.is_empty() {
            let mut reset = button::small(t("settings.keymap.resetCustom"), ButtonVariant::Ghost);
            if let Some(f) = &self.callbacks.on_update_field {
                let f = Rc::clone(f);
                reset = reset.on_press(move |s: &mut S| {
                    f(s, SettingsField::CustomKeymap(Vec::new()));
                });
            }
            header = header.child(reset.build_keyed(k, "settings-keymap-reset"));
        }
        // One row per action: the label, the input, the kbd chip.
        let mut rows = shortcut_card_rows();
        for (action, label_key) in KEYMAP_ACTIONS.iter() {
            let current = get_action_shortcut(action, &mirror.keymap_preset, &mirror.custom_keymap);
            let display = format_shortcut_for_display(&current, self.is_mac);
            let mut row_el = layout::full_row(format!("settings-keymap-row-{action}"))
                .gap(16.0)
                .justify_between()
                .center_y()
                .child(k.muted_text(t(label_key).to_owned(), TEXT_XS));
            let mut controls =
                layout::control_group(format!("settings-keymap-controls-{action}"), 8.0);
            if let Some(lens) = &self.callbacks.keymap_edit {
                let lens = lens.clone();
                let action = *action;
                let field = TextField::standard(
                    format!("settings-keymap-input-{action}"),
                    self.state.keymap_edit(action),
                )
                .height(28.0)
                .width(128.0)
                .text_style(TEXT_11_MONO.mono())
                .placeholder("e.g. Mod-Enter");
                controls = controls.child(self.edit_field(
                    field,
                    move |state| lens(state, action),
                    move |text| {
                        Some(SettingsField::CustomKeymapEdit {
                            action,
                            input: text.to_owned(),
                        })
                    },
                ));
            }
            controls = controls.child(
                row()
                    .key(format!("settings-keymap-kbd-{action}"))
                    .min_w(40.0)
                    .px(6.0)
                    .py(2.0)
                    .radius(4.0)
                    .fill(k.c.surface_raised) // bg-surface-raised
                    .border(1.0, k.c.border_muted)
                    .center()
                    .child(k.muted_text(display.clone(), TEXT_10_MONO.mono())),
            );
            row_el = row_el.child(controls);
            rows = rows.child(row_el);
        }
        shortcut_card(k, header, rows)
    }
}
