
use crate::ui::button::KeyedButton;
use crate::ui::kit::KitBorder;
use crate::ui::layout;
use crate::ui::layout::Flexible;
use crate::ui::typography::KitText;
use rune::{col, row, Color, El, ScrollSpec, TextStyle, Tx};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, Kit};

const PANEL_RADIUS: f32 = 12.0;
const PANEL_HEIGHT: f32 = 368.0;
const FOOTER_HEIGHT: f32 = 56.0;
const LAYER_PAD: f32 = 16.0;
const SCRIM_ALPHA: f32 = 0.5;

pub struct Dialog {
    key: String,
    title: String,
    description: Option<String>,
    open: bool,
    open_epoch: u64,
    width: f32,
    fit: bool,
    fill: bool,
    viewport_height: Option<f32>,
    height: Option<f32>,
    max_height: Option<f32>,
    body_max_height: Option<f32>,
    click_outside: bool,
    dividers: bool,
    header_pad: (f32, f32),
    body_pad: (f32, f32),
    footer_pad: (f32, f32),
    footer_height: f32,
    sidebar: Option<El>,
    body: Vec<El>,
    body_scrollbar: Option<Box<dyn FnOnce(El, &Kit) -> El>>,
    body_keyboard_scroll: Option<Box<dyn FnOnce(El) -> El>>,
    footer: Vec<El>,
    dismiss: Option<Box<dyn FnOnce(El) -> El>>,
    close: Option<Box<dyn FnOnce(El) -> El>>,
}

impl Dialog {
    pub fn new(key: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            title: title.into(),
            description: None,
            open: false,
            open_epoch: 0,
            width: 576.0,
            fit: false,
            fill: false,
            viewport_height: None,
            height: None,
            max_height: None,
            body_max_height: None,
            click_outside: false,
            dividers: true,
            header_pad: (20.0, 16.0),
            body_pad: (20.0, 16.0),
            footer_pad: (20.0, 12.0),
            footer_height: FOOTER_HEIGHT,
            sidebar: None,
            body: Vec::new(),
            body_scrollbar: None,
            body_keyboard_scroll: None,
            footer: Vec::new(),
            dismiss: None,
            close: None,
        }
    }

    crate::ui::setters! {
        pub open: bool;
        pub open_epoch: u64;
        pub width: f32;
        pub click_outside: bool;
        pub header_pad: (f32, f32);
        pub body_pad: (f32, f32);
        pub footer_pad: (f32, f32);
        pub footer_height: f32;
        pub description: impl Into<String> => Into::into => Some;
    }

    pub(crate) fn open_at(self, epoch: u64) -> Self {
        self.open(true).open_epoch(epoch)
    }

    pub(crate) fn fit_body(self, max_height: f32) -> Self {
        self.fit().body_max_height(max_height)
    }

    pub fn fit(mut self) -> Self {
        self.fit = true;
        self
    }

    pub fn fill_height(mut self) -> Self {
        self.fill = true;
        self
    }

    crate::ui::setters! {
        pub viewport_height: f32 => Some;
        pub height: f32 => Some;
        pub max_height: f32 => Some;
        pub body_max_height: f32 => Some;
        pub sidebar: El => Some;
    }

    pub(crate) fn without_dividers(mut self) -> Self {
        self.dividers = false;
        self
    }

    pub fn child(mut self, child: El) -> Self {
        self.body.push(child);
        self
    }

    pub(crate) fn body_scrollbar<S: 'static>(mut self, content_key: &str) -> Self {
        let viewport_key = format!("{}-body", self.key);
        let content_key = content_key.to_owned();
        self.body_scrollbar = Some(Box::new(move |viewport, kit| {
            crate::ui::scrollbars::vertical_panel::<S>(viewport, &viewport_key, &content_key, kit)
        }));
        self
    }

    pub(crate) fn body_keyboard_scroll<S: 'static>(mut self, label: &'static str) -> Self {
        let key = format!("{}-body", self.key);
        self.body_keyboard_scroll =
            Some(Box::new(move |body| keyboard_scroll::<S>(body, key, label)));
        self
    }

    pub fn footer(mut self, child: El) -> Self {
        self.footer.push(child);
        self
    }

    pub fn on_close<S: 'static>(mut self, f: impl Fn(&mut S) + Clone + 'static) -> Self {
        let button = f.clone();
        self.dismiss = Some(Box::new(move |e| e.on_press(button)));
        self.close = Some(Box::new(move |e| e.modal(true, f)));
        self
    }

    pub(crate) fn on_escape_only<S: 'static>(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.close = Some(Box::new(move |e| e.modal(false, f)));
        self
    }

    pub fn on_close_tx<S: 'static>(self, f: impl Fn(&mut S, &mut Tx) + Clone + 'static) -> Self {
        self.bind_close_tx(false, f)
    }

    pub(crate) fn on_close_tx_with_focused_enter<S: 'static>(
        self,
        f: impl Fn(&mut S, &mut Tx) + Clone + 'static,
    ) -> Self {
        self.bind_close_tx(true, f)
    }

    fn bind_close_tx<S: 'static>(
        mut self,
        keyboard_close: bool,
        f: impl Fn(&mut S, &mut Tx) + Clone + 'static,
    ) -> Self {
        let button = f.clone();
        self.dismiss = if keyboard_close {
            let close_key = format!("{}-close", self.key);
            let activated = f.clone();
            Some(Box::new(move |e| {
                focused_enter(e.on_press(button), close_key, activated)
            }))
        } else {
            Some(Box::new(move |e| e.on_press(button)))
        };
        self.close = Some(Box::new(move |e| e.modal_tx(true, f)));
        self
    }

    pub fn build(self, k: &Kit, layer: &mut Vec<El>) {
        if !self.open {
            return;
        }
        let Some(close) = self.close else {
            return;
        };

        let dismiss = self.dismiss.map(|handle| {
            let button = IconButton::new(k.glyph.close)
                .variant(IconButtonVariant::Ghost)
                .control_size(ControlSize::Regular)
                .label("Close")
                .build_keyed(k, format!("{}-close", self.key));
            handle(button).size(24.0, 24.0).mt(-2.0).mr(-2.0)
        });

        let title_font = match self.description {
            Some(_) => TextStyle {
                size: 15.0,
                tracking: -0.13,
                ..k.ty.ui_medium
            }
            .lh(20.0),
            None => k.ty.ui_medium.lh(20.0),
        };
        let mut title = col().flex_width().gap(2.0).child(
            k.base_text(self.title.clone(), title_font)
                .key(format!("{}-title", self.key))
                .truncate(),
        );
        if let Some(description) = self.description.clone() {
            title = title.child(
                k.muted_text(description, crate::ui::typography::SMALL)
                    .fit_width()
                    .wrap(),
            );
        }

        let header = layout::full_row(format!("{}-header", self.key))
            .px(self.header_pad.0)
            .py(self.header_pad.1)
            .gap(12.0)
            .child(title)
            .children(dismiss);
        let header = if self.dividers {
            header.border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_muted)
        } else {
            header
        };
        let header = if self.description.is_some() {
            header.items_start()
        } else {
            header.items_center()
        };

        let definite = !(self.fit && self.height.is_none());
        let flush = !self.footer.is_empty() && (definite || self.body_max_height.is_some());
        let mut body = layout::full_column(format!("{}-body", self.key))
            .px(self.body_pad.0)
            .pt(self.body_pad.1)
            .pb(if flush { 0.0 } else { self.body_pad.1 })
            .scroll(ScrollSpec::default())
            .children(self.body);
        if definite {
            body = body.flex_height();
        } else if let Some(max) = self.body_max_height {
            body = body.max_h(max);
        }
        if let Some(keyboard_scroll) = self.body_keyboard_scroll {
            body = keyboard_scroll(body);
        }
        if let Some(scrollbar) = self.body_scrollbar {
            body = scrollbar(body, k);
        }

        let mut content =
            layout::flexible_column(format!("{}-content-{}", self.key, self.open_epoch))
                .child(body);
        if definite {
            content = content.flex_height();
        }
        if !self.footer.is_empty() {
            let footer = layout::full_row(format!("{}-footer", self.key))
                .h(self.footer_height)
                .px(self.footer_pad.0)
                .py(self.footer_pad.1)
                .center_y()
                .justify_end()
                .gap(8.0)
                .children(self.footer);
            let footer = if self.dividers {
                footer.border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_muted)
            } else {
                footer
            };
            content = content.child(footer);
        }

        let mut panel = col()
            .key(self.key.clone())
            .role("dialog")
            .label(self.title.clone())
            .w_full()
            .max_w(self.width)
            .framed(k, PANEL_RADIUS, k.c.bg_base)
            .child(header);
        panel = match self.sidebar {
            Some(sidebar) => {
                panel.child(row().w_full().flex_height().child(sidebar).child(content))
            }
            None => panel.child(content),
        };
        panel = match (self.fit, self.height, self.viewport_height) {
            (true, _, _) => panel,
            (false, Some(height), _) => panel.h(height),
            (false, None, Some(fraction)) => panel.h_frac(fraction),
            (false, None, None) if self.fill => panel.h_full(),
            (false, None, None) => panel.h(PANEL_HEIGHT),
        };
        if let Some(max) = self.max_height {
            panel = panel.max_h(max);
        }
        let panel = k.elevate(panel, &k.elevation.overlay);
        let panel = close(panel).modal_click_outside(self.click_outside);

        layer.push(
            rune::el()
                .key(format!("{}-scrim", self.key))
                .cover_parent()
                .fill(Color::BLACK.alpha(SCRIM_ALPHA))
                .a11y_hidden(),
        );
        layer.push(
            rune::el()
                .key(format!("{}-layer", self.key))
                .cover_parent()
                .px(LAYER_PAD)
                .py(if self.viewport_height.is_some() {
                    0.0
                } else {
                    LAYER_PAD
                })
                .center()
                .child(panel),
        );
    }
}

pub(crate) fn on_activate<S: 'static>(
    el: El,
    key: String,
    action: impl Fn(&mut S, &mut Tx) + Clone + 'static,
) -> El {
    focused_enter(el.on_press(action.clone()), key, action)
}

pub(crate) fn focused_enter<S: 'static>(
    el: El,
    key: String,
    action: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    el.on_key(move |state: &mut S, event, tx| {
        if event.key != rune::Key::Enter
            || event.mods != rune::Mods::default()
            || !tx.by_keys()
            || tx.focused() != Some(key.as_str())
        {
            return false;
        }
        if !tx.key_repeat() {
            action(state, tx);
        }
        true
    })
}

pub(crate) fn keyboard_scroll<S: 'static>(viewport: El, key: String, label: &'static str) -> El {
    use rune::Key::{End, Home, PageDown, PageUp};

    viewport
        .role("region")
        .label(label)
        .focusable(true)
        .on_key(move |_state: &mut S, event, tx| {
            if event.mods != rune::Mods::default() || tx.focused() != Some(key.as_str()) {
                return false;
            }
            match event.key {
                PageUp => tx.scroll_page(key.clone(), -1),
                PageDown => tx.scroll_page(key.clone(), 1),
                Home => tx.scroll_to_y(key.clone(), 0.0),
                End => tx.scroll_to_bottom_instant(key.clone()),
                _ => return false,
            }
            true
        })
}
