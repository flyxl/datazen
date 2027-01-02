
use std::rc::Rc;

use crate::ui::prelude::*;

use crate::icons::{
    ICON_LIGHTBULB, ICON_MESSAGE_SQUARE, ICON_ROTATE_CCW, ICON_STETHOSCOPE, ICON_WAND_SPARKLES,
};
use crate::ui::copyable::CopyButton;

pub const COPIED_FEEDBACK_MS: u64 = 1500;

pub struct QueryErrorPanel<'a, S: 'static> {
    message: &'a str,
    copied: bool,
    retry_key: &'static str,
    on_copy: Option<Rc<dyn Fn(&mut S, &mut Tx)>>,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for QueryErrorPanel<'_, S> {
        on_diagnose(&mut S);
        on_explain(&mut S);
        on_fix_sql(&mut S);
        on_retry(&mut S);
        on_ask_in_chat(&mut S);
    }
}

impl<'a, S: 'static> QueryErrorPanel<'a, S> {
    pub fn new(message: &'a str) -> Self {
        Self {
            message,
            copied: false,
            callbacks: Default::default(),
            retry_key: "query-retry",
            on_copy: None,
        }
    }

    crate::ui::setters! {
        pub copied: bool;
        pub retry_key: &'static str;
    }

    pub fn on_copy_tx(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.on_copy = Some(Rc::new(f));
        self
    }

    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        let c = &k.c;

        let header = crate::ui::layout::aligned_row("query-error-header", 8.0)
            .child(
                text(t("common.executionFailed"))
                    .key("query-error-title")
                    .flex_width()
                    .font(k.ty.text_xsmall_medium)
                    .color(c.danger.fg),
            )
            .child(self.copy_control(dark));

        let message = col().w_full().mt(10.0).pr(4.0).child(
            text(self.message)
                .key("query-error-message")
                .w_full()
                .font(k.ty.body.mono().lh(22.0).tracking(0.15))
                .color(c.danger.fg)
                .wrap(),
        );

        let mut panel = crate::ui::layout::full_column("query-error-panel")
            .px(16.0)
            .py(12.0)
            .radius(k.radius.sm)
            .border(1.0, k.alpha(c.danger.fg, 0.2))
            .fill(k.alpha(c.danger.fg, 0.1))
            .items_stretch()
            .child(header)
            .child(message);
        panel.extend_children(self.action_row(dark));
        panel
    }

    fn copy_control(&self, dark: bool) -> El {
        let mut button = CopyButton::new("query-copy-error", self.message)
            .control_size(ControlSize::Mini)
            .label_style(kit(dark).ty.small)
            .height(20.0)
            .padding(8.0, 2.0)
            .copied(self.copied)
            .help(&t("common.copy"));
        if let Some(on_copy) = &self.on_copy {
            let on_copy = Rc::clone(on_copy);
            button = button.on_copy_tx(move |s: &mut S, tx: &mut Tx| on_copy(s, tx));
        }
        button.build::<S>(dark)
    }

    fn action_row(&self, dark: bool) -> Option<El> {
        let explain = match (&self.callbacks.on_explain, &self.callbacks.on_diagnose) {
            (Some(f), _) => Some((Rc::clone(f), true)),
            (None, Some(f)) => Some((Rc::clone(f), false)),
            (None, None) => None,
        };
        if explain.is_none()
            && self.callbacks.on_fix_sql.is_none()
            && self.callbacks.on_retry.is_none()
            && self.callbacks.on_ask_in_chat.is_none()
        {
            return None;
        }
        let k = kit(dark);
        let mut row = crate::ui::layout::full_row("query-error-actions")
            .mt(12.0)
            .items_center()
            .flex_wrap()
            .gap(4.0);
        if let Some((explain, is_explain)) = explain {
            row = row.child(action_button(
                "query-explain-error",
                if is_explain {
                    (&ICON_LIGHTBULB, t("query.explainError").to_string())
                } else {
                    (&ICON_STETHOSCOPE, t("diagnosis.diagnose").to_string())
                },
                explain,
                &k,
            ));
        }
        row.push_some(self.callbacks.on_fix_sql.as_ref(), |on_fix_sql| {
            action_button(
                "query-fix-sql",
                (&ICON_WAND_SPARKLES, t("query.fixSql").to_string()),
                Rc::clone(on_fix_sql),
                &k,
            )
        });
        row.push_some(self.callbacks.on_retry.as_ref(), |on_retry| {
            action_button(
                self.retry_key,
                (&ICON_ROTATE_CCW, t("common.retry").to_string()),
                Rc::clone(on_retry),
                &k,
            )
        });
        if let Some(on_ask_in_chat) = &self.callbacks.on_ask_in_chat {
            row = row
                .child(action_button(
                    "query-ask-in-chat",
                    (
                        &ICON_MESSAGE_SQUARE,
                        t("query.editor.askInChat").to_string(),
                    ),
                    Rc::clone(on_ask_in_chat),
                    &k,
                ))
                .help(t("query.editor.askInChatHint"));
        }
        Some(row)
    }
}

fn action_button<S: 'static>(
    key: &'static str,
    (glyph, label): (&'static rune::Icon, String),
    on_press: Rc<dyn Fn(&mut S)>,
    k: &rune_kit::Kit,
) -> El {
    let click = Rc::clone(&on_press);
    let enter = Rc::clone(&on_press);
    let button = crate::ui::button::hinted_action(key, label.clone())
        .focus_ring(2.0, 0.0, k.c.bg_accent)
        .items_center()
        .gap(4.0)
        .px(8.0)
        .py(4.0)
        .radius(crate::ui::BUTTON_RADIUS)
        .fill(k.alpha(k.c.bg_accent, 0.0))
        .child(
            icon(glyph, 12.0)
                .key("icon")
                .color(k.c.text_accent)
                .a11y_hidden(),
        )
        .child(k.accent_text(label, k.ty.small.lh(16.0)).key("label"))
        .on_press(move |s: &mut S| click(s));
    crate::ui::dialog::focused_enter(button, key.to_owned(), move |s: &mut S, _| enter(s))
}
