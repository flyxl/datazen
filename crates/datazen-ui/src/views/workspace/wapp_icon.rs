
use std::rc::Rc;

use rune::{el, icon, El, Image, SurfaceFit};

use crate::icons::ICON_WAPPS;
use crate::ui::kit::kit;

pub type WappIconImages = Rc<dyn Fn(&str) -> Option<Image>>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WappIconState {
    broken: bool,
    last_icon: Option<String>,
}

impl WappIconState {
    pub fn sync_icon(&mut self, icon: Option<&str>) {
        if self.last_icon.as_deref() != icon {
            self.last_icon = icon.map(str::to_owned);
            self.broken = false;
        }
    }

    pub fn on_error(&mut self) {
        self.broken = true;
    }

    pub fn is_broken(&self) -> bool {
        self.broken
    }
}

pub fn build_icon_src(target_id: &str, icon: &str) -> String {
    format!("datazen://{}/{}", target_id, strip_leading_dot_slash(icon))
}

pub fn strip_leading_dot_slash(path: &str) -> &str {
    path.strip_prefix("./").unwrap_or(path)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WappIconKind {
    Fallback,
    Picture { src: String },
}

pub struct WappIcon {
    key: String,
    target_id: String,
    icon: Option<String>,
    size_pt: f32,
    broken: bool,
    images: Option<WappIconImages>,
}

impl WappIcon {
    pub fn new(wapp_id: Option<&str>, icon: Option<&str>) -> Self {
        Self {
            key: "wapp-icon".to_owned(),
            target_id: wapp_id
                .filter(|id| !id.is_empty())
                .unwrap_or_default()
                .to_owned(),
            icon: icon.filter(|icon| !icon.is_empty()).map(str::to_owned),
            size_pt: 16.0,
            broken: false,
            images: None,
        }
    }

    crate::ui::setters! {
        pub key: impl Into<String> => Into::into;
        pub size_pt: f32;
        pub broken: bool;
        pub images: WappIconImages => Some;
    }

    pub fn kind(&self) -> WappIconKind {
        match self.icon.as_deref() {
            None => WappIconKind::Fallback,
            Some(_) if self.broken => WappIconKind::Fallback,
            Some(icon) => WappIconKind::Picture {
                src: build_icon_src(&self.target_id, icon),
            },
        }
    }

    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        match self.kind() {
            WappIconKind::Fallback => self.puzzle(k),
            WappIconKind::Picture { src } => {
                let picture = self
                    .images
                    .as_ref()
                    .and_then(|images| images(&src))
                    .filter(|image| image.error().is_none());
                match picture {
                    None => self.puzzle(k),
                    Some(image) => el()
                        .key(format!("{}-picture", self.key))
                        .size(self.size_pt, self.size_pt)
                        .shrink()
                        .a11y_hidden()
                        .pixels_fit(image.pixels(), SurfaceFit::Fit),
                }
            }
        }
    }

    fn puzzle(&self, k: &'static rune_kit::Kit) -> El {
        icon(&ICON_WAPPS, self.size_pt)
            .key(self.key.clone())
            .color(k.c.text_muted)
            .shrink()
            .a11y_hidden()
    }
}
