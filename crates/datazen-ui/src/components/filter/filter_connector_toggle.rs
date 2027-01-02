

use crate::ui::prelude::*;

use super::filter_types::FilterConnector;

pub trait FilterConnectorLabel {
    fn label(self) -> &'static str;
}

impl FilterConnectorLabel for FilterConnector {
    fn label(self) -> &'static str {
        match self {
            FilterConnector::And => t("filter.and"),
            FilterConnector::Or => t("filter.or"),
        }
    }
}

pub struct FilterConnectorToggle {
    key: String,
    index: usize,
    value: FilterConnector,
    explicit: bool,
    differs_from_global: bool,
    disabled: bool,
    on_and: Option<Box<dyn FnOnce(El) -> El>>,
    on_or: Option<Box<dyn FnOnce(El) -> El>>,
}

impl FilterConnectorToggle {
    pub fn new(
        key: impl Into<String>,
        index: usize,
        value: FilterConnector,
    ) -> FilterConnectorToggle {
        FilterConnectorToggle {
            key: key.into(),
            index,
            value,
            explicit: false,
            differs_from_global: false,
            disabled: false,
            on_and: None,
            on_or: None,
        }
    }

    crate::ui::setters! {
        pub explicit: bool;
        pub differs_from_global: bool;
        pub disabled: bool;
    }

    pub fn on_and<S: 'static>(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_and = Some(Box::new(move |e: El| e.on_press(f)));
        self
    }

    pub fn on_or<S: 'static>(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_or = Some(Box::new(move |e: El| e.on_press(f)));
        self
    }

    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        let accent = k.c.text_accent;
        let muted = k.c.text_muted;
        let inherited_help = (!self.explicit).then(|| t("filter.connectorInherited").to_owned());

        let mut root = row()
            .key(self.key.clone())
            .center_y()
            .radius(k.radius.sm)
            .border(
                1.0,
                if self.differs_from_global {
                    k.alpha(accent, 0.60)
                } else {
                    k.c.border_base
                },
            )
            .fill(if self.differs_from_global {
                k.alpha(k.c.bg_accent, 0.10)
            } else {
                rune::Color::TRANSPARENT
            });
        if !self.explicit {
            root = root.opacity(0.7);
        }
        if let Some(help) = inherited_help {
            root = root.help(help);
        }

        let and_active = self.value == FilterConnector::And;
        let or_active = self.value == FilterConnector::Or;
        let mut and = button::small(t("filter.and"), ButtonVariant::Ghost)
            .disabled(self.disabled)
            .label_with(move |font, _ink| {
                text(t("filter.and"))
                    .font(font)
                    .color(if and_active { accent } else { muted })
            })
            .build(k)
            .focus_selected(and_active)
            .key(format!("{}-and", self.key))
            .fill(if and_active {
                k.alpha(accent, 0.15)
            } else {
                rune::Color::TRANSPARENT
            });
        if let Some(act) = self.on_and {
            if !self.disabled {
                and = act(and);
            }
        }

        let mut or = button::small(t("filter.or"), ButtonVariant::Ghost)
            .disabled(self.disabled)
            .label_with(move |font, _ink| {
                text(t("filter.or"))
                    .font(font)
                    .color(if or_active { accent } else { muted })
            })
            .build(k)
            .focus_selected(or_active)
            .key(format!("{}-or", self.key))
            .fill(if or_active {
                k.alpha(accent, 0.15)
            } else {
                rune::Color::TRANSPARENT
            });
        if let Some(act) = self.on_or {
            if !self.disabled {
                or = act(or);
            }
        }

        let _ = self.index;
        root.child(and).child(or)
    }
}
