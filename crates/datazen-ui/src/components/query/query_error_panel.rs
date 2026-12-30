//! The query error panel, ported from
//! `packages/frontend/src/components/query/QueryErrorPanel.tsx` (128 lines,
//! T100 with `QueryContextSelectors`).
//!
//! A failed query's error message stays readable: the header ("execution
//! failed" + copy), the message as monospace wrapping text, and an optional
//! action row (explain / fix SQL / retry / ask in chat).
//!
//! ## Key convention
//!
//! React's `data-testid`s become the element keys:
//!
//! | part | key |
//! |---|---|
//! | root | `query-error-panel` (new; React gives the root none) |
//! | header | `query-error-header` (new) |
//! | copy control | `query-copy-error` |
//! | message | `query-error-message` |
//! | action row | `query-error-actions` (new) |
//! | explain / diagnose | `query-explain-error` |
//! | fix SQL | `query-fix-sql` |
//! | retry | `query-retry` |
//! | ask in chat | `query-ask-in-chat` |
//!
//! ## Deliberate boundaries
//!
//! * **The copy control is the `CopyButton` base** (`ui/copyable.rs`, the
//!   `packages/ui` `CopyableError` port): a press copies the message,
//!   schedules the 1500ms feedback wake, and invokes
//!   [`QueryErrorPanel::on_copy_tx`]. The caller owns `copied` state
//!   (`copied_until`), exactly like every other copyable port.
//! * **`explain` is `onExplain ?? onDiagnose`** (React's fallback): with
//!   only `onDiagnose` the row shows the stethoscope and
//!   `diagnosis.diagnose`; with `onExplain` the lightbulb and
//!   `query.explainError`.
//! * **Icons** come from the registry: `Check`/`Copy` (the CopyButton),
//!   `Lightbulb`/`Stethoscope`, `Wand2` (the registry's `wand-sparkles`,
//!   which `lucide-react@0.487.0` re-exports as `Wand2`), `RotateCcw`,
//!   `MessageSquare` — three new registry entries in this task.
//! * **Action buttons** are small ghost rows (React's `text-[11px]`
//!   `text-accent` `px-2 py-1`): the kit has no 11pt button, so the rows
//!   follow the CopyButton construction (ghost ink over accent, 11pt
//!   `k.ty.small`), with the accent colour React paints them in.
//! * **No `selectable` / `whitespace-pre-wrap` port surface.** Rune text
//!   wraps by default; selection is the runtime's text model, not a style.
//! * **`title` tooltips** become the row `label` (the a11y name) plus
//!   `help` where the kit carries it; there is no hover tooltip engine in
//!   the test surface.
//!
//! The query workspace mounts it on a failed execution. Unsupported AI
//! actions remain absent until the host provides a real implementation.

use std::rc::Rc;

use crate::ui::typography::KitText;
use rune::{col, icon, text, El, Tx};
use rune_kit::ControlSize;

use crate::i18n::t;
use crate::icons::{
    ICON_LIGHTBULB, ICON_MESSAGE_SQUARE, ICON_ROTATE_CCW, ICON_STETHOSCOPE, ICON_WAND_SPARKLES,
};
use crate::ui::copyable::CopyButton;
use crate::ui::kit::kit;

/// How long the "copied" label stays before reverting — React's
/// `COPIED_FEEDBACK_MS` (`QueryErrorPanel.tsx:7`).
pub const COPIED_FEEDBACK_MS: u64 = 1500;

/// The panel. Build it with the message and the caller's copy-feedback
/// state, then attach the optional actions.
pub struct QueryErrorPanel<'a, S: 'static> {
    message: &'a str,
    copied: bool,
    retry_key: &'static str,
    on_copy: Option<Rc<dyn Fn(&mut S, &mut Tx)>>,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for QueryErrorPanel<'_, S> {
        /// React's `onDiagnose` — the explain fallback.
        on_diagnose(&mut S);
        /// React's `onExplain`.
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
        /// Show `common.copied` + the check glyph instead of `common.copy`:
        /// the caller's `copied_until > now` evaluation.
        pub copied: bool;
        /// A host may retain a stable local key for a retry entry point while
        /// the default remains React's `query-retry` test id.
        pub retry_key: &'static str;
    }

    /// React's `onCopy`, invoked after the clipboard write and the wake.
    pub fn on_copy_tx(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.on_copy = Some(Rc::new(f));
        self
    }

    /// The panel. React: `rounded-md border border-danger/20 bg-danger/10
    /// px-4 py-3`.
    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        let c = &k.c;

        // The header: the uppercase danger label grows, the copy control
        // sits at the right (`flex items-center gap-2`).
        let header = crate::ui::layout::aligned_row("query-error-header", 8.0)
            .child(
                text(t("common.executionFailed"))
                    .key("query-error-title")
                    .grow(1.0)
                    .min_w(0.0)
                    .font(k.ty.text_xsmall_medium)
                    .color(c.danger.fg),
            )
            .child(self.copy_control(dark));

        // React's `<pre>`: `font-mono text-sm leading-relaxed`, wrapping;
        // the 10px gap aligns the message after Native's 20px copy button.
        let message = col().w_full().mt(10.0).pr(4.0).child(
            text(self.message)
                .key("query-error-message")
                .w_full()
                // Rune's platform mono is a little narrower than WebKit's
                // `font-mono`; this keeps the same words on each line.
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
        if let Some(actions) = self.action_row(dark) {
            panel = panel.child(actions);
        }
        panel
    }

    /// The header's copy control: the `CopyButton` base with the panel's
    /// message and copy callback (React's `handleCopyError`).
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

    /// The action row: `mt-3 flex flex-wrap items-center gap-1`, one small
    /// accent row per provided action. Absent when no action is provided.
    fn action_row(&self, dark: bool) -> Option<El> {
        // React's `explain = onExplain ?? onDiagnose`.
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
        if let Some(on_fix_sql) = &self.callbacks.on_fix_sql {
            row = row.child(action_button(
                "query-fix-sql",
                (&ICON_WAND_SPARKLES, t("query.fixSql").to_string()),
                Rc::clone(on_fix_sql),
                &k,
            ));
        }
        if let Some(on_retry) = &self.callbacks.on_retry {
            row = row.child(action_button(
                self.retry_key,
                (&ICON_ROTATE_CCW, t("common.retry").to_string()),
                Rc::clone(on_retry),
                &k,
            ));
        }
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

/// One action button: React's `inline-flex items-center gap-1 rounded
/// px-2 py-1 text-[11px] text-accent hover:bg-accent/10` around a 12pt
/// glyph. The kit has no 11pt button, so the row follows the
/// CopyButton's construction: ghost ink, small type, the accent colour.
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
