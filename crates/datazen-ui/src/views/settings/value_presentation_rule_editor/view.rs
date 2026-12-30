//! Render a rule draft. Every text field uses the same projection for reading and editing.
use super::*;
use crate::ui::button::{self, KeyedButton};
use crate::ui::kit::KitBorder;
use crate::ui::layout;
use crate::ui::toggle::Checkbox;
use crate::ui::typography::KitText;
use crate::views::settings::settings_ui::input;
use crate::views::settings::settings_ui::plain_row;
use crate::views::settings::value_presentation_controls::{
    save_button, MenuRows, Menus, TEXT_SM, TEXT_SM_MEDIUM, TEXT_SM_SEMIBOLD,
};
use rune::El;
use rune_kit::{ButtonVariant, Kit};

type Editor = ValuePresentationRuleEditorState;

#[derive(Clone, Copy)]
struct Field {
    read: fn(&RuleFormState) -> &TextEdit,
    edit: fn(&mut RuleFormState) -> &mut TextEdit,
}

macro_rules! field {
    ($field:ident, $key:literal, $label:literal) => {
        (
            concat!("value-presentation-rule-", $key),
            concat!("settings.valuePresentation.rules.editor.", $label),
            field!($field),
        )
    };
    ($field:ident) => {
        Field {
            read: |form| &form.$field,
            edit: |form| &mut form.$field,
        }
    };
}

struct Pattern {
    slot: EditorSelect,
    mode: PatternMode,
    set_mode: fn(&mut Editor, PatternMode),
    value: Field,
    ignore_case: bool,
    toggle: fn(&mut Editor),
}

fn group(k: &Kit, key: &str, title: &str) -> El {
    layout::stack(key, 8.0).child(k.base_text(t(title).to_owned(), TEXT_SM_MEDIUM))
}
/// `ValuePresentationRuleEditor({ initialRule, otherNames,
/// contribution, environment, onSave, onCancel })`: the form over
/// the state, the state lens and the host's action slots.
pub struct ValuePresentationRuleEditor<'a, S: 'static> {
    state: &'a ValuePresentationRuleEditorState,
    dark: bool,
    editor_edit: Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut ValuePresentationRuleEditorState>,
    /// The contribution the sample preview prepares through
    /// (React's `contribution` prop).
    contribution: Option<Rc<dyn ValuePresentationContribution>>,
    /// The environment snapshot (React's `environment` prop).
    environment: PresentationEnvironment<'a>,
    /// The other rules' names (React's `otherNames` prop — the
    /// duplicate check).
    other_names: Vec<String>,
    on_save: Option<Rc<dyn Fn(&mut S, ValuePresentationRule)>>,
    on_cancel: Option<Rc<dyn Fn(&mut S)>>,
}

impl<'a, S: 'static> ValuePresentationRuleEditor<'a, S> {
    pub fn new(
        state: &'a ValuePresentationRuleEditorState,
        dark: bool,
        editor_edit: impl for<'b> Fn(&'b mut S) -> &'b mut ValuePresentationRuleEditorState + 'static,
        contribution: Option<Rc<dyn ValuePresentationContribution>>,
        environment: PresentationEnvironment<'a>,
    ) -> Self {
        Self {
            state,
            dark,
            editor_edit: Rc::new(editor_edit),
            contribution,
            environment,
            other_names: Vec::new(),
            on_save: None,
            on_cancel: None,
        }
    }

    /// `otherNames` — the duplicate-name check's vocabulary.
    pub fn with_other_names(mut self, names: Vec<String>) -> Self {
        self.other_names = names;
        self
    }

    crate::ui::callbacks! {
        /// `onSave(rule)` — the validated rule back to the panel.
        on_save(&mut S, ValuePresentationRule);
        /// `onCancel`.
        on_cancel(&mut S);
    }

    fn menus(&self) -> Menus<'_, S, Editor, EditorSelect> {
        Menus {
            edit: &self.editor_edit,
            active: self.state.open_select,
            open: |editor| &mut editor.open_select,
        }
    }

    fn input(&self, k: &Kit, key: &str, label: &str, field: Field, placeholder: &str) -> El {
        let edit = self.editor_edit.clone();
        let changed = self.editor_edit.clone();
        input(k, key, label, (field.read)(&self.state.form))
            .placeholder(placeholder)
            .on_edit::<S>(move |s: &mut S| (field.edit)(&mut edit(s).form))
            .on_change::<S>(move |s: &mut S, _tx: &mut rune::Tx| changed(s).edit_landed())
            .build(self.dark)
    }

    fn input_row(&self, k: &Kit, key: &str, label: &str, field: Field, placeholder: &str) -> El {
        plain_row(
            k,
            format!("{key}-row"),
            t(label),
            self.input(k, key, label, field, placeholder),
        )
    }

    fn pattern_row(
        &self,
        k: &Kit,
        layer: &mut Vec<El>,
        key: &str,
        label: &str,
        pattern: Pattern,
    ) -> El {
        let menu = self
            .menus()
            .select(
                &format!("{key}-mode"),
                pattern.slot,
                pattern.mode,
                pattern.set_mode,
            )
            .width(110.0)
            .height(36.0)
            .label(t(label))
            .build(k, layer);
        let mut content = layout::aligned_row(format!("{key}-content"), 8.0)
            .child(menu)
            .child(
                self.input(k, &format!("{key}-value"), label, pattern.value, "")
                    .grow(1.0),
            );
        if pattern.mode == PatternMode::Regex {
            let edit = self.editor_edit.clone();
            let checkbox = Checkbox::new(format!("{key}-ignore-case"), pattern.ignore_case)
                .label(t("settings.valuePresentation.rules.editor.ignoreCase"))
                .on_toggle(move |s: &mut S| (pattern.toggle)(edit(s)));
            content = content.child(checkbox.build(k));
        }
        plain_row(k, format!("{key}-row"), t(label), content)
    }

    fn conditions(&self, k: &Kit, layer: &mut Vec<El>) -> El {
        let form = &self.state.form;
        let mut group = group(
            k,
            "value-presentation-rule-match-set",
            "settings.valuePresentation.rules.editor.matchTitle",
        );
        for (key, label, field) in [
            field!(connection_id, "connection", "connection"),
            field!(database, "database", "database"),
            field!(namespace, "namespace", "namespace"),
        ] {
            group = group.child(self.input_row(k, key, label, field, ""));
        }
        group = group.child(self.pattern_row(
            k,
            layer,
            "value-presentation-rule-table",
            "settings.valuePresentation.rules.editor.table",
            Pattern {
                slot: EditorSelect::TableMode,
                mode: form.table_mode,
                set_mode: Editor::set_table_mode,
                value: field!(table_value),
                ignore_case: form.table_ignore_case,
                toggle: |e| e.set_table_ignore_case(!e.form.table_ignore_case),
            },
        ));
        group = group.child(self.pattern_row(
            k,
            layer,
            "value-presentation-rule-column",
            "settings.valuePresentation.rules.editor.column",
            Pattern {
                slot: EditorSelect::ColumnMode,
                mode: form.column_mode,
                set_mode: Editor::set_column_mode,
                value: field!(column_value),
                ignore_case: form.column_ignore_case,
                toggle: |e| e.set_column_ignore_case(!e.form.column_ignore_case),
            },
        ));
        group = group.child(self.pattern_row(
            k,
            layer,
            "value-presentation-rule-type",
            "settings.valuePresentation.rules.editor.typeName",
            Pattern {
                slot: EditorSelect::TypeMode,
                mode: form.type_mode,
                set_mode: Editor::set_type_mode,
                value: field!(type_value),
                ignore_case: form.type_ignore_case,
                toggle: |e| e.set_type_ignore_case(!e.form.type_ignore_case),
            },
        ));
        group
    }

    fn options(&self, k: &Kit, layer: &mut Vec<El>) -> El {
        let form = &self.state.form;
        let mut rows = MenuRows {
            kit: k,
            layer,
            menus: self.menus(),
        };
        let mut options = group(
            k,
            "value-presentation-rule-options-set",
            "settings.valuePresentation.rules.editor.optionsTitle",
        );
        options = options.child(rows.row(
            "value-presentation-rule-interpretation",
            "settings.valuePresentation.rules.editor.interpretation",
            EditorSelect::Interpretation,
            form.interpretation,
            Editor::set_interpretation,
        ));
        options = options.child(rows.row(
            "value-presentation-rule-format",
            "settings.valuePresentation.format",
            EditorSelect::Format,
            form.format,
            Editor::set_format,
        ));
        options = options.child(rows.row(
            "value-presentation-rule-display-timezone",
            "settings.valuePresentation.displayTimeZone",
            EditorSelect::DisplayTimeZone,
            form.display_time_zone_kind,
            Editor::set_display_time_zone_kind,
        ));
        if form.display_time_zone_kind == TimeZoneKindChoice::Iana {
            options = options.child(self.input_row(
                k,
                "value-presentation-rule-display-iana-name",
                "settings.valuePresentation.ianaName",
                field!(display_iana_name),
                "Asia/Shanghai",
            ));
        }
        if self.state.show_source_time_zone() {
            options = options.child(rows.row(
                "value-presentation-rule-source-timezone",
                "settings.valuePresentation.rules.editor.sourceTimeZone",
                EditorSelect::SourceTimeZone,
                form.source_time_zone_kind,
                Editor::set_source_time_zone_kind,
            ));
            if form.source_time_zone_kind == SourceTimeZoneChoice::Iana {
                options = options.child(self.input_row(
                    k,
                    "value-presentation-rule-source-iana-name",
                    "settings.valuePresentation.ianaName",
                    field!(source_iana_name),
                    "Asia/Shanghai",
                ));
            }
        }
        options
    }

    fn sample(&self, k: &Kit) -> El {
        let mut sample = group(
            k,
            "value-presentation-rule-sample-set",
            "settings.valuePresentation.rules.editor.sampleTitle",
        );
        for (key, label, field) in [
            field!(sample_value, "sample-value", "sampleValue"),
            field!(sample_column, "sample-column", "column"),
            field!(sample_type, "sample-type", "typeName"),
            field!(sample_table, "sample-table", "table"),
            field!(sample_connection, "sample-connection", "connection"),
            field!(sample_database, "sample-database", "database"),
            field!(sample_namespace, "sample-namespace", "namespace"),
        ] {
            sample = sample.child(self.input_row(k, key, label, field, ""));
        }
        let preview = self
            .state
            .sample_preview(self.contribution.clone(), self.environment);
        let hint = |label: &str| k.muted_text(t(label).to_owned(), TEXT_SM);
        let hit = |value: El| {
            layout::aligned_row("value-presentation-rule-sample-match", 8.0)
                .child(k.base_text(
                    t("settings.valuePresentation.rules.editor.matchHit").to_owned(),
                    TEXT_SM,
                ))
                .child(value)
        };
        let result = match preview {
            RuleSamplePreview::NoSample => {
                hint("settings.valuePresentation.rules.editor.sampleHint")
            }
            RuleSamplePreview::Unavailable => {
                hint("settings.valuePresentation.preview.unavailable")
            }
            RuleSamplePreview::NotMatched => {
                hint("settings.valuePresentation.rules.editor.matchMiss")
                    .key("value-presentation-rule-sample-match")
            }
            RuleSamplePreview::Matched { text: value, .. } => {
                hit(crate::ui::typography::code(k, value))
            }
            RuleSamplePreview::MatchedUnchanged { reason } => {
                let mut line = t("settings.valuePresentation.preview.unchanged").to_owned();
                if let Some(reason) = reason {
                    line.push_str(": ");
                    line.push_str(&reason);
                }
                hit(k.muted_text(line, TEXT_SM))
            }
        };
        sample.child(
            layout::full_column("value-presentation-rule-sample-preview")
                .padding(12.0)
                .framed(k, 6.0, k.c.surface_weak)
                .child(result),
        )
    }

    /// The form card.
    pub fn build(self, k: &Kit, layer: &mut Vec<El>) -> El {
        let state = self.state;
        let form = &state.form;

        // `mt-2 space-y-3 rounded-md border border-edge bg-surface
        // p-3`.
        let mut card = layout::stack("value-presentation-rule-editor", 12.0) // space-y-3
            .padding(12.0)
            .framed(k, 6.0, k.c.surface_base);

        // The title.
        card = card.child(k.base_text(
            if state.is_new() {
                t("settings.valuePresentation.rules.editor.newTitle").to_owned()
            } else {
                t("settings.valuePresentation.rules.editor.editTitle").to_owned()
            },
            TEXT_SM_SEMIBOLD,
        ));

        let edit = self.editor_edit.clone();
        let enabled = Checkbox::new("value-presentation-rule-enabled", form.enabled)
            .label(t("settings.valuePresentation.rules.editor.enabled"))
            .on_toggle(move |s: &mut S| {
                let editor = edit(s);
                editor.set_enabled(!editor.form.enabled);
            });
        card = card
            .child(self.input_row(
                k,
                "value-presentation-rule-name",
                "settings.valuePresentation.rules.editor.name",
                field!(name),
                "",
            ))
            .child(enabled.build(k))
            .child(self.conditions(k, layer))
            .child(self.options(k, layer))
            .child(self.sample(k));
        // The error.
        if let Some(error) = &state.error {
            card = card.child(
                k.error_text(error.clone(), TEXT_SM)
                    .key("value-presentation-rule-error"),
            );
        }

        // The footer.
        let edit = self.editor_edit;
        let names = self.other_names;
        let save = save_button(
            k,
            "value-presentation-rule-save",
            "settings.valuePresentation.rules.editor.saveRule",
            false,
            move |s: &mut S| edit(s).begin_save(&names),
            self.on_save,
        );
        let mut cancel = button::extra_large(
            t("settings.valuePresentation.rules.editor.cancel"),
            ButtonVariant::Ghost,
        );
        if let Some(on_cancel) = &self.on_cancel {
            let on_cancel = Rc::clone(on_cancel);
            cancel = cancel.on_press(move |s: &mut S| on_cancel(s));
        }
        let footer = layout::full_row("value-presentation-rule-footer")
            .gap(8.0) // gap-2
            .center_y()
            .child(save)
            .child(cancel.build_keyed(k, "value-presentation-rule-cancel"));
        card.child(footer)
    }
}
