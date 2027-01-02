

use super::chat_actions::{send_or_stop, wire_button};
use crate::ui::field::FieldFrame;
use std::rc::Rc;

use crate::ui::prelude::*;
use rune::TextEdit;

use super::ai_chat_input_area_state::{AiChatInputAreaState, AiLoadedSkill, ConflictResolution};
use super::ai_chat_panel::AutoContextChip;
use crate::icons::ICON_BOOK_OPEN;
use crate::ui::palette::{ai_amber_border, ai_amber_fill, ai_amber_text};

pub struct AiChatInputArea<'a, S: 'static> {
    state: &'a AiChatInputAreaState,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for AiChatInputArea<'_, S> {
        on_input_edit<'b>(&'b mut S) -> &'b mut TextEdit;
        on_submit(&mut S);
        on_stop(&mut S);
        on_remove_snapshot_field(&mut S, &str);
        on_resolve_conflict(&mut S, ConflictResolution);
        on_dismiss_conflict(&mut S);
    }
}

impl<'a, S: 'static> AiChatInputArea<'a, S> {
    pub fn new(state: &'a AiChatInputAreaState) -> Self {
        Self {
            state,
            callbacks: Default::default(),
        }
    }

    pub fn build(self, dark: bool) -> El {
        let state = self.state;
        let k = kit(dark);
        let mut root = layout::flexible_column("ai-chat-input-area")
            .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_base)
            .padding(8.0)
            .gap(8.0);
        if state.show_egress_notice() || state.show_loaded_skills() {
            root = root.child(self.egress_wrap(dark));
        }
        root.push_if(state.show_auto_context(), || self.auto_context_row(dark));
        root.push_if(state.show_injection(), || self.injection_row(dark));
        root.push_if(state.show_kv_chip(), || self.kv_chip(dark));
        root.push_if(state.show_conflict_bar(), || self.conflict_bar(dark));
        root.child(self.input_row(dark))
    }

    fn egress_wrap(&self, dark: bool) -> El {
        let mut wrap = layout::flexible_stack("ai-chat-input-egress-wrap", 4.0);
        wrap.push_if(self.state.show_egress_notice(), || self.egress_notice(dark));
        wrap.push_if(self.state.show_loaded_skills(), || {
            self.loaded_skills_row(dark)
        });
        wrap
    }

    fn egress_notice(&self, dark: bool) -> El {
        let k = kit(dark);
        let state = self.state;
        let mut notice = layout::flexible_stack("ai-egress-notice", 2.0)
            .px(8.0)
            .py(6.0)
            .radius(k.radius.sm)
            .border(1.0, ai_amber_border(dark))
            .fill(ai_amber_fill(dark));
        notice.push_some(state.egress_summary_text(), |summary| {
            text(summary.to_string())
                .key("ai-egress-summary")
                .font(k.ty.text_xsmall_medium)
                .color(ai_amber_text(dark))
                .wrap()
        });
        notice.push_some(state.egress_database_label(), |database| {
            text(database)
                .key("ai-egress-database")
                .font(k.ty.text_xsmall)
                .color(k.alpha(ai_amber_text(dark), 0.70))
                .wrap()
        });
        for (index, message) in state.egress_messages().into_iter().enumerate() {
            notice = notice.child(
                text(message)
                    .key(format!("ai-egress-message-{index}"))
                    .font(k.ty.text_xsmall)
                    .color(ai_amber_text(dark))
                    .wrap(),
            );
        }
        notice
    }

    fn loaded_skills_row(&self, dark: bool) -> El {
        let k = kit(dark);
        let state = self.state;
        let count = state.loaded_skills().len().to_string();
        let label = t("chat.skillsLoaded").replacen("{count}", &count, 1);
        let mut row_el = layout::flexible_row("ai-loaded-skills")
            .center_y()
            .flex_wrap()
            .gap(6.0)
            .child(
                rune::icon(&ICON_BOOK_OPEN, 12.0)
                    .color(k.c.text_muted)
                    .key("ai-loaded-skills-icon"),
            )
            .child(typography::caption(k, label).key("ai-loaded-skills-label"));
        for skill in state.loaded_skills() {
            row_el = row_el.child(self.skill_chip(dark, skill));
        }
        row_el
    }

    fn skill_chip(&self, dark: bool, skill: &AiLoadedSkill) -> El {
        let k = kit(dark);
        row()
            .key(format!("ai-loaded-skill-{}", skill.key()))
            .center_y()
            .px(6.0)
            .py(2.0)
            .framed(k, k.radius.sm, k.c.layer_01)
            .child(
                typography::muted_code(k, skill.name.clone())
                    .key(format!("ai-loaded-skill-{}-label", skill.key())),
            )
    }

    fn auto_context_row(&self, dark: bool) -> El {
        let mut chips = layout::flexible_row("ai-auto-context-chips")
            .center_y()
            .flex_wrap()
            .gap(6.0);
        let snapshot = self.state.snapshot();
        let present = [
            (
                snapshot
                    .and_then(|s| s.editor_sql.as_deref())
                    .is_some_and(|v| !v.trim().is_empty()),
                t("chat.autoContext.sql"),
                "ai-auto-context-sql",
                "editorSql",
            ),
            (
                snapshot
                    .and_then(|s| s.selection.as_deref())
                    .is_some_and(|v| !v.trim().is_empty()),
                t("chat.autoContext.selection"),
                "ai-auto-context-selection",
                "selection",
            ),
            (
                snapshot
                    .and_then(|s| s.last_error.as_deref())
                    .is_some_and(|v| !v.trim().is_empty()),
                t("chat.autoContext.error"),
                "ai-auto-context-error",
                "lastError",
            ),
            (
                snapshot
                    .and_then(|s| s.result_preview.as_ref())
                    .is_some_and(|p| !p.columns.is_empty() || !p.rows.is_empty()),
                t("chat.autoContext.result"),
                "ai-auto-context-result",
                "resultPreview",
            ),
        ];
        for (shown, label, test_id, field) in present {
            if !shown {
                continue;
            }
            let mut chip = AutoContextChip::<S>::new(label, test_id);
            if let Some(on_remove) = &self.callbacks.on_remove_snapshot_field {
                let remove = Rc::clone(on_remove);
                let field = field.to_string();
                chip = chip.on_remove(move |state: &mut S, _test_id: &str| {
                    remove(state, &field);
                });
            }
            chips = chips.child(chip.build(dark));
        }
        chips
    }

    fn injection_row(&self, dark: bool) -> El {
        let injection = self.state.injection();
        let mut chips = layout::flexible_row("ai-injection-chips")
            .center_y()
            .flex_wrap()
            .gap(6.0);
        if let Some(template) = injection
            .and_then(|i| i.template_name.as_deref())
            .map(str::trim)
            .filter(|name| !name.is_empty())
        {
            let label = t("chat.injection.template").replacen("{name}", template, 1);
            chips = chips.child(self.injection_chip(
                dark,
                "ai-injection-template",
                label,
                t("chat.injection.readOnlyHint"),
            ));
        }
        chips.push_if(injection.is_some_and(|i| i.has_connection_notes), || {
            self.injection_chip(
                dark,
                "ai-injection-notes",
                t("chat.injection.notes").to_string(),
                t("chat.injection.readOnlyHint"),
            )
        });
        chips.push_if(injection.is_some_and(|i| i.shows_priority()), || {
            self.injection_chip(
                dark,
                "ai-injection-priority",
                t("chat.injection.priority").to_string(),
                t("chat.injection.priorityHint"),
            )
        });
        chips
    }

    fn injection_chip(&self, dark: bool, key: &str, label: String, hint: &str) -> El {
        let k = kit(dark);
        typography::caption(k, label)
            .key(key.to_string())
            .px(8.0)
            .py(2.0)
            .framed(k, 999.0, k.c.layer_01)
            .help(hint.to_string())
    }

    fn kv_chip(&self, dark: bool) -> El {
        let k = kit(dark);
        let key_name = self.state.kv_key_name().unwrap_or_default();
        layout::flexible_row("ai-kv-context-chip")
            .center_y()
            .gap(6.0)
            .px(8.0)
            .py(4.0)
            .framed(k, k.radius.sm, k.c.layer_01)
            .child(
                typography::caption(k, t("redis.ai.context.attached").to_string())
                    .key("ai-kv-context-chip-label"),
            )
            .child(
                typography::muted_code(k, key_name.to_string())
                    .key("ai-kv-context-chip-key")
                    .truncate()
                    .min_w(0.0)
                    .shrink(),
            )
    }

    fn conflict_bar(&self, dark: bool) -> El {
        let k = kit(dark);
        let mut bar = layout::flexible_row("draft-conflict-bar")
            .center_y()
            .gap(8.0)
            .px(8.0)
            .py(6.0)
            .radius(k.radius.sm)
            .border(1.0, ai_amber_border(dark))
            .fill(ai_amber_fill(dark))
            .child(
                text(t("chat.draft.conflict").to_string())
                    .key("draft-conflict-bar-text")
                    .font(k.ty.text_xsmall)
                    .color(ai_amber_text(dark))
                    .truncate()
                    .min_w(0.0)
                    .shrink(),
            );
        bar = bar.child(self.conflict_button(
            dark,
            "draft-replace",
            t("chat.draft.replace"),
            self.resolve_action(ConflictResolution::Replace),
        ));
        bar = bar.child(self.conflict_button(
            dark,
            "draft-append",
            t("chat.draft.append"),
            self.resolve_action(ConflictResolution::Append),
        ));
        bar = bar.child(self.conflict_button(
            dark,
            "draft-cancel",
            t("common.cancel"),
            self.callbacks.on_dismiss_conflict.clone(),
        ));
        bar
    }

    fn resolve_action(&self, strategy: ConflictResolution) -> Option<Rc<dyn Fn(&mut S)>> {
        let action = self.callbacks.on_resolve_conflict.as_ref()?;
        let action = Rc::clone(action);
        Some(Rc::new(move |state: &mut S| action(state, strategy)))
    }

    fn conflict_button(
        &self,
        dark: bool,
        key: &str,
        label: &str,
        action: Option<Rc<dyn Fn(&mut S)>>,
    ) -> El {
        let k = kit(dark);
        let button = button::small(label, ButtonVariant::Warning)
            .help(label.to_string())
            .build_keyed(k, key.to_string());
        wire_button(button, &action)
    }

    fn input_row(&self, dark: bool) -> El {
        let k = kit(dark);
        let state = self.state;
        let mut field = layout::flexible_row("ai-input-field")
            .center_y()
            .gap(6.0)
            .px(12.0)
            .py(8.0)
            .field_frame(k, state.input().focused);
        let mut text_field = TextField::new("ai-input-text", state.input())
            .height(36.0)
            .pad_x(8.0)
            .grow();
        if let Some(placeholder) = state.input_placeholder() {
            text_field = text_field.placeholder(placeholder);
        }
        if let Some(accessor) = &self.callbacks.on_input_edit {
            let accessor = Rc::clone(accessor);
            text_field = text_field.on_edit(move |state: &mut S| accessor(state));
        }
        if let Some(on_submit) = &self.callbacks.on_submit {
            let submit = Rc::clone(on_submit);
            text_field = text_field.on_submit(move |state: &mut S, _tx: &mut Tx| {
                submit(state);
            });
        }
        field = field.child(text_field.build(dark));
        field = field.child(send_or_stop(
            k,
            state.is_streaming(),
            &self.callbacks.on_stop,
            &self.callbacks.on_submit,
            || state.can_send(),
        ));
        layout::flexible_column("ai-input").child(field)
    }
}
