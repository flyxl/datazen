
use std::rc::Rc;

use crate::ui::typography::styled_text;
use rune::{el, icon, El, Image, SurfaceFit, TextStyle};

use crate::components::db_type_badge::{badge_font_size, badge_tone_fill};
pub use crate::icons::lucide_map_icon;
use crate::ui::badge::BadgeTone;
use crate::ui::kit::kit;

#[derive(Clone, Debug, PartialEq)]
pub enum ResolvedIcon {
    Lucide(String),
    Url(String),
    Placeholder { label: String, tone: BadgeTone },
}

pub type IconResolver = Rc<dyn Fn(&str) -> ResolvedIcon>;

pub fn default_resolver(semantic_id: &str) -> ResolvedIcon {
    if let Some(db_type) = semantic_id.strip_prefix("db.") {
        return ResolvedIcon::Placeholder {
            label: db_type.chars().take(2).collect(),
            tone: BadgeTone::Neutral,
        };
    }
    ui_placeholder()
}

fn ui_placeholder() -> ResolvedIcon {
    ResolvedIcon::Placeholder {
        label: "?".to_owned(),
        tone: BadgeTone::Neutral,
    }
}

pub type ThemedIconImages = Rc<dyn Fn(&str) -> Option<Image>>;

pub struct ThemedIcon<S: 'static> {
    key: String,
    id: String,
    size_pt: f32,
    resolver: Option<IconResolver>,
    fallback_icon: Option<&'static rune::Icon>,
    images: Option<ThemedIconImages>,
    on_pack_changed: Option<Rc<dyn Fn(&mut S)>>,
}

impl<S: 'static> ThemedIcon<S> {
    pub fn new(key: impl Into<String>, id: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            id: id.into(),
            size_pt: 16.0,
            resolver: None,
            fallback_icon: None,
            images: None,
            on_pack_changed: None,
        }
    }

    crate::ui::setters! {
        pub size_pt: f32;
        pub resolver: IconResolver => Some;
        pub fallback_icon: &'static rune::Icon => Some;
        pub images: ThemedIconImages => Some;
    }

    crate::ui::callbacks! {
        on_pack_changed(&mut S);
    }

    pub fn kind(&self) -> ResolvedIcon {
        match &self.resolver {
            Some(resolver) => resolver(&self.id),
            None => default_resolver(&self.id),
        }
    }

    pub fn build(self, dark: bool) -> El {
        match self.kind() {
            ResolvedIcon::Url(href) => {
                let picture = self.images.as_ref().and_then(|images| images(&href));
                let mut el = el()
                    .key(self.key)
                    .a11y_hidden()
                    .size(self.size_pt, self.size_pt);
                if let Some(image) = picture {
                    el = el.pixels_fit(image.pixels(), SurfaceFit::Fit);
                }
                el
            }
            ResolvedIcon::Lucide(name) => {
                match lucide_map_icon(&name).or(self.fallback_icon) {
                    Some(glyph) => icon(glyph, self.size_pt)
                        .key(self.key)
                        .a11y_hidden(),
                    None => badge_el(self.key, "?", dark, self.size_pt, BadgeTone::Neutral),
                }
            }
            ResolvedIcon::Placeholder { label, tone } => {
                badge_el(self.key, &label, dark, self.size_pt, tone)
            }
        }
    }
}

fn badge_el(key: String, label: &str, dark: bool, size: f32, tone: BadgeTone) -> El {
    let k = kit(dark);
    let label_key = format!("{key}-label");
    let font = TextStyle {
        size: badge_font_size(size),
        weight: 600.0,
        line_height: 0.0,
        ..k.ty.text_xsmall
    };
    rune::row()
        .key(key)
        .a11y_hidden()
        .size(size, size)
        .items_center()
        .justify_center()
        .radius(4.0)
        .fill(badge_tone_fill(tone, dark))
        .child(styled_text(label, font, k.c.white).key(label_key))
}
