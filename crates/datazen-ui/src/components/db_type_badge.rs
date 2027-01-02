
use rune::{row, text, Color, El, TextStyle};

use crate::icons::driver_icon;
use crate::ui::badge::BadgeTone;
use crate::ui::kit::kit;
use crate::ui::typography::styled_text;

pub fn db_icon_parent(db_type: &str) -> Option<&'static str> {
    match db_type {
        "questdb" => Some("postgresql"),
        "cloudberry" => Some("postgresql"),
        "doris" => Some("mysql"),
        "starrocks" => Some("mysql"),
        "manticore" => Some("mysql"),
        "ob_oracle" => Some("mysql"),
        _ => None,
    }
}

use crate::database_types::canonical_db_type;
pub use crate::database_types::db_badge_meta;

pub fn badge_tone_fill(tone: BadgeTone, dark: bool) -> Color {
    let k = kit(dark);
    match tone {
        BadgeTone::Neutral => k.c.text_faint,
        BadgeTone::Success => k.c.success.fg,
        BadgeTone::Warning => k.c.warning.fg,
        BadgeTone::Danger => k.c.danger.fg,
        BadgeTone::Accent => k.c.bg_accent,
    }
}

pub fn badge_font_size(size: f32) -> f32 {
    if size <= 20.0 {
        9.0
    } else if size <= 24.0 {
        10.0
    } else {
        11.0
    }
}

pub fn corner_font_size(size: f32) -> f32 {
    (size * 0.38).round().clamp(8.0, 11.0)
}

#[derive(Clone, Debug)]
pub struct DbTypeBadge {
    key: String,
    database_type: String,
    size: f32,
}

impl DbTypeBadge {
    pub fn new(database_type: impl Into<String>) -> Self {
        Self {
            key: "db-type-badge".to_string(),
            database_type: database_type.into(),
            size: 24.0,
        }
    }

    crate::ui::setters! {
        pub key: impl Into<String> => Into::into;
        pub size: f32;
    }

    pub fn build(self, dark: bool) -> El {
        let (label, tone) = db_badge_meta(&self.database_type);
        let font = badge_font_size(self.size);
        row()
            .key(self.key)
            .w(self.size)
            .h(self.size)
            .center()
            .radius(8.0)
            .fill(badge_tone_fill(tone, dark))
            .a11y_hidden()
            .child(styled_text(
                label.to_owned(),
                TextStyle::new(font, 700.0).lh(font + 2.0),
                Color::WHITE,
            ))
    }
}

pub(crate) fn driver_badge(
    database_type: &str,
    key: impl Into<String>,
    size: f32,
    dark: bool,
) -> El {
    let engine = canonical_db_type(database_type);
    let Some(glyph) = driver_icon(&engine) else {
        return DbTypeBadge::new(engine).key(key).size(size).build(dark);
    };
    row()
        .key(key.into())
        .size(size, size)
        .center()
        .clip_rounded(8.0)
        .child(rune::icon(glyph, size).key(glyph.name))
        .a11y_hidden()
}

pub(crate) fn navigator_badge(database_type: &str, id: &str, dark: bool) -> El {
    driver_badge(database_type, format!("conn-engine-{id}"), 18.0, dark)
}
