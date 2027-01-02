
use rune::{col, row, El};
use rune_kit::{popover, Kit, Placement, Tooltip as KitTooltip, TooltipAppearance, TooltipStyle};

const COMPACT_MAX_WIDTH: f32 = 320.0;

pub struct Tooltip {
    key: String,
    trigger: Option<El>,
    text: Option<String>,
    label: Option<String>,
    children: Vec<El>,
    appearance: TooltipAppearance,
    placement: Placement,
    open: bool,
}

impl Tooltip {
    pub fn new(key: impl Into<String>) -> Tooltip {
        Tooltip {
            key: key.into(),
            trigger: None,
            text: None,
            label: None,
            children: Vec::new(),
            appearance: TooltipAppearance::Compact,
            placement: Placement::Bottom,
            open: false,
        }
    }

    pub fn trigger(mut self, trigger: El) -> Tooltip {
        self.trigger = Some(trigger);
        self
    }

    crate::ui::setters! {
        pub text: impl Into<String> => Into::into => Some;
        pub label: impl Into<String> => Into::into => Some;
    }

    pub fn child(mut self, child: El) -> Tooltip {
        self.children.push(child);
        self
    }

    crate::ui::setters! {
        pub appearance: TooltipAppearance;
        pub placement: Placement;
        pub open: bool;
    }

    pub fn build(self, k: &Kit, layer: &mut Vec<El>) -> El {
        let mut kit = KitTooltip::new(&self.key)
            .appearance(self.appearance)
            .placement(self.placement)
            .open(self.open);
        if let Some(trigger) = self.trigger {
            kit = kit.trigger(trigger);
        }
        if let Some(text) = self.text {
            kit = kit.text(k, text);
        }
        if let Some(label) = self.label {
            kit = kit.label(label);
        }
        for child in self.children {
            kit = kit.child(child);
        }
        let style = TooltipStyle::from_kit(k, self.appearance);
        let style = if self.appearance == TooltipAppearance::Compact {
            style.max_width(COMPACT_MAX_WIDTH)
        } else {
            style
        };
        kit.render(&style, layer)
    }
}

pub struct HoverCard {
    key: String,
    trigger: Option<El>,
    body: Vec<El>,
    placement: Placement,
    open: bool,
}

impl HoverCard {
    pub fn new(key: impl Into<String>) -> HoverCard {
        HoverCard {
            key: key.into(),
            trigger: None,
            body: Vec::new(),
            placement: Placement::Bottom,
            open: false,
        }
    }

    pub fn trigger(mut self, trigger: El) -> HoverCard {
        self.trigger = Some(trigger);
        self
    }

    pub fn child(mut self, child: El) -> HoverCard {
        self.body.push(child);
        self
    }

    crate::ui::setters! {
        pub placement: Placement;
        pub open: bool;
    }

    pub fn build(self, k: &Kit, layer: &mut Vec<El>) -> El {
        let anchor_key = format!("{}-trigger", self.key);
        let anchor = row().key(anchor_key.clone()).children(self.trigger);
        let trigger = row().child(anchor);
        if !self.open {
            return trigger;
        }
        let content = col()
            .key(format!("{}-card", self.key))
            .min_w(200.0)
            .max_w(320.0)
            .child(col().padding(4.0).children(self.body));
        layer.push(popover::anchored(
            k,
            popover::raised(k, content, k.radius.lg),
            &anchor_key,
            self.placement,
            4.0,
        ));
        trigger
    }
}
