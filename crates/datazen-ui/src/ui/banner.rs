
use crate::ui::layout::Flexible;
use rune::{col, icon, row, El};
use rune_kit::Kit;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BannerVariant {
    Plain,
    Boxed,
    Strip,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BannerElement {
    Div,
    P,
    Span,
}

type Dismiss = Box<dyn FnOnce(El) -> El>;

pub struct Banner {
    key: String,
    message: String,
    variant: BannerVariant,
    as_: BannerElement,
    icon: Option<El>,
    dismiss: Option<(String, Dismiss)>,
}

impl Banner {
    pub fn new(key: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            message: message.into(),
            variant: BannerVariant::Plain,
            as_: BannerElement::Div,
            icon: None,
            dismiss: None,
        }
    }

    crate::ui::setters! {
        pub variant: BannerVariant;
    }

    pub fn as_element(mut self, as_: BannerElement) -> Self {
        self.as_ = as_;
        self
    }

    crate::ui::setters! {
        pub icon: El => Some;
    }

    pub fn on_dismiss<S: 'static>(
        mut self,
        label: &'static str,
        f: impl Fn(&mut S) + 'static,
    ) -> Self {
        self.dismiss = Some((label.to_owned(), Box::new(move |e: El| e.on_press(f))));
        self
    }

    pub fn build(self, k: &Kit) -> Option<El> {
        if self.message.is_empty() {
            return None;
        }

        let is_row = self.icon.is_some() || self.dismiss.is_some();

        let text_el = crate::ui::typography::error_caption(k, self.message.clone())
            .key(format!("{}-text", self.key))
            .selectable(true)
            .wrap_anywhere();
        let text_el = if is_row {
            text_el.flex_width()
        } else {
            text_el
        };

        let mut root = match self.as_ {
            BannerElement::Span => row().key(self.key.clone()),
            BannerElement::Div | BannerElement::P => col().key(self.key.clone()),
        };
        root = root.role("alert");

        match self.variant {
            BannerVariant::Plain => {
            }
            BannerVariant::Boxed => {
                root = root
                    .radius(k.radius.md)
                    .fill(k.c.danger.bg)
                    .border(1.0, k.c.danger.border)
                    .padding(8.0);
            }
            BannerVariant::Strip => {
                root = root
                    .fill(k.c.danger.bg)
                    .border_sides([0.0, 0.0, 1.0, 0.0], k.c.danger.border)
                    .border_layout()
                    .px(12.0)
                    .py(6.0);
            }
        }

        if is_row {
            let mut line = row().w_full().items_start().gap(8.0);
            if let Some(ic) = self.icon {
                line = line.child(ic);
            }
            line = line.child(text_el);
            if let Some((label, handle)) = self.dismiss {
                let mut btn = row()
                    .key(format!("{}-dismiss", self.key))
                    .focusable(true)
                    .shrink()
                    .radius(crate::ui::BUTTON_RADIUS)
                    .px(4.0)
                    .py(2.0)
                    .center()
                    .label(label)
                    .hover(k.alpha(k.c.danger.fg, 0.2))
                    .child(icon(k.glyph.close, 14.0).color(k.c.danger.fg).a11y_hidden());
                btn = handle(btn);
                line = line.child(btn);
            }
            root = root.child(line);
        } else {
            root = root.child(text_el);
        }

        Some(root)
    }
}
