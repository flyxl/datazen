
use crate::ui::button::KeyedButton;
use crate::ui::layout::Flexible;
use std::time::Duration;

use crate::ui::typography::{styled_text, KitText};
use rune::{icon, row, text, El, Icon, TextStyle, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

use crate::i18n;
use crate::icons::{ICON_CHECK, ICON_COPY};

const COPIED_FEEDBACK_MS: u64 = 1500;

pub const BUTTON_SM: f32 = 24.0;

#[derive(Default)]
pub struct CopyButton<'a> {
    key: String,
    text: &'a str,
    icon: Option<&'static Icon>,
    label: Option<&'a str>,
    label_style: Option<TextStyle>,
    height: f32,
    control_size: ControlSize,
    padding: Option<(f32, f32)>,
    copied: bool,
    help: Option<&'a str>,
    acts: Vec<Box<dyn FnOnce(El) -> El>>,
}

impl<'a> CopyButton<'a> {
    pub fn new(key: impl Into<String>, text: &'a str) -> Self {
        Self {
            key: key.into(),
            text,
            icon: None,
            label: None,
            label_style: None,
            height: BUTTON_SM,
            control_size: ControlSize::Small,
            padding: None,
            copied: false,
            help: None,
            acts: Vec::new(),
        }
    }

    crate::ui::setters! {
        pub icon: &'static Icon => Some;
        pub label: &'a str => Some;
        pub label_style: TextStyle => Some;
        pub help: &'a str => Some;
        pub height: f32;
        pub control_size: ControlSize;
        pub copied: bool;
    }

    pub fn padding(mut self, horizontal: f32, vertical: f32) -> Self {
        self.padding = Some((horizontal, vertical));
        self
    }

    pub fn on_copy_tx<S: 'static>(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        let text = self.text.to_owned();
        self.acts.push(Box::new(move |e: El| {
            e.on_press(move |s: &mut S, tx: &mut Tx| {
                tx.copy(text.clone());
                tx.wake_after(Duration::from_millis(COPIED_FEEDBACK_MS));
                f(s, tx);
            })
        }));
        self
    }

    pub fn on_copy_guarded_tx<S: 'static>(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.acts.push(Box::new(move |e: El| {
            e.on_press(move |state: &mut S, tx: &mut Tx| f(state, tx))
        }));
        self
    }

    pub fn build<S: 'static>(self, dark: bool) -> El {
        let k = crate::ui::kit::kit(dark);
        let label = if self.copied {
            i18n::t("common.copied")
        } else {
            self.label.unwrap_or_else(|| i18n::t("common.copy"))
        };
        let glyph = if self.copied {
            &ICON_CHECK
        } else {
            self.icon.unwrap_or(&ICON_COPY)
        };
        let mut btn = Button::new(label)
            .variant(ButtonVariant::Ghost)
            .control_size(self.control_size)
            .icon(glyph);
        if let Some(style) = self.label_style {
            let label_text = label.to_owned();
            btn = btn.label_with(move |_font, ink| styled_text(label_text, style, ink));
        }
        if let Some(help) = self.help {
            btn = btn.help(help);
        }
        let mut e = btn.build_keyed(&k, self.key.clone()).h(self.height);
        if let Some((horizontal, vertical)) = self.padding {
            e = e.px(horizontal).py(vertical);
        }
        if self.acts.is_empty() {
            let text = self.text.to_owned();
            e = e.on_press(move |_s: &mut S, tx: &mut Tx| {
                tx.copy(text.clone());
                tx.wake_after(Duration::from_millis(COPIED_FEEDBACK_MS));
            });
        } else {
            for bind in self.acts {
                e = bind(e);
            }
        }
        e
    }
}

type CopyBind = Box<dyn FnOnce(El) -> El>;

pub struct CopyableError {
    key: String,
    message: String,
    copy_button: bool,
    mono: bool,
    text_style: Option<TextStyle>,
    copied: bool,
    on_copy: Option<CopyBind>,
}

impl CopyableError {
    pub fn new(key: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            message: message.into(),
            copy_button: false,
            mono: false,
            text_style: None,
            copied: false,
            on_copy: None,
        }
    }

    crate::ui::setters! {
        pub copy_button: bool;
        pub mono: bool;
        pub copied: bool;
        pub text_style: TextStyle => Some;
    }

    pub fn on_copy_tx<S: 'static>(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        let message = self.message.clone();
        self.on_copy = Some(Box::new(move |e: El| {
            e.on_press(move |state: &mut S, tx: &mut Tx| {
                tx.copy(message.clone());
                tx.wake_after(Duration::from_millis(COPIED_FEEDBACK_MS));
                f(state, tx);
            })
        }));
        self
    }

    pub fn on_copy<S: 'static>(self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_copy_tx(move |state: &mut S, _tx: &mut Tx| f(state))
    }

    pub fn build<S: 'static>(self, k: &Kit) -> El {
        let text_key = format!("{}-text", self.key);

        let mut msg = text(self.message.clone())
            .key(text_key)
            .color(k.c.danger.fg)
            .selectable(true)
            .wrap_anywhere();

        msg = if self.mono {
            msg.font(self.text_style.unwrap_or(k.ty.mono))
        } else {
            msg.font(self.text_style.unwrap_or(k.ty.text_xsmall))
        };

        if self.copy_button {
            msg = msg.flex_width();
        }

        let root = if self.copy_button {
            let (label, glyph) = if self.copied {
                (i18n::t("common.copied"), k.glyph.check)
            } else {
                (i18n::t("common.copy"), k.glyph.copy)
            };
            let mut btn = row()
                .key(format!("{}-copy", self.key))
                .focusable(true)
                .shrink()
                .center_y()
                .gap(4.0)
                .radius(crate::ui::BUTTON_RADIUS)
                .px(8.0)
                .py(2.0)
                .label(label)
                .hover(k.alpha(k.c.danger.fg, 0.1))
                .child(icon(glyph, 12.0).color(k.c.text_muted).a11y_hidden())
                .child(k.muted_text(label, k.ty.small));

            if let Some(handle) = self.on_copy {
                btn = handle(btn);
            } else {
                let message = self.message.clone();
                btn = btn.on_press(move |_state: &mut S, tx: &mut Tx| {
                    tx.copy(message.clone());
                    tx.wake_after(Duration::from_millis(COPIED_FEEDBACK_MS));
                });
            }

            crate::ui::layout::full_row(self.key.clone())
                .items_start()
                .gap(8.0)
                .child(msg)
                .child(btn)
        } else {
            crate::ui::layout::full_column(self.key.clone()).child(msg)
        };

        if self.mono {
            root
        } else {
            root.role("alert")
        }
    }
}
