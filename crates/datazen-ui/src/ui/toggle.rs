//! Shared DataZen checkbox, switch and radio group controls.
//!
//! Checkboxes match the compact native checkbox in the React views.
//! Switch and radio controls use kit components with stable DataZen keys.
//!
//! The radio group is assembled from kit `RadioItem`s rather than kit `RadioGroup`: the kit
//! group names its rows `item0`, `item1`, … which collides as soon as a view shows two groups.
//! The container mirrors `RadioGroup::build` (label, description, `items` column, spacing) and
//! names each row `{group}-item-{index}` instead.

// The views that call this land in later migration tasks; `tests/components.rs` is the only
// caller today, so the lib target would otherwise warn about every item.

use crate::ui::typography::styled_text;
use rune::{col, el, icon, El};
use rune_kit::{headless, Acts, ControlSize, Kit, RadioItem as KitRadioItem, Switch as KitSwitch};

type SwitchBind = Box<dyn FnOnce(KitSwitch) -> KitSwitch>;
type RadioBind = Box<dyn FnOnce(KitRadioItem) -> KitRadioItem>;

/// A row that toggles one boolean: a compact box and its label.
pub struct Checkbox {
    key: String,
    checked: bool,
    box_size: f32,
    indeterminate: bool,
    label: Option<String>,
    labelled_by: Option<String>,
    description: Option<String>,
    disabled: bool,
    acts: Acts,
}

impl Checkbox {
    pub fn new(key: impl Into<String>, checked: bool) -> Checkbox {
        Checkbox {
            key: key.into(),
            checked,
            box_size: 13.0,
            indeterminate: false,
            label: None,
            labelled_by: None,
            description: None,
            disabled: false,
            acts: Acts::new(),
        }
    }

    /// Set the square control dimensions. React-sized mapping rows use 14pt;
    /// existing consumers keep the shared 13pt default.
    pub fn box_size(mut self, size: f32) -> Checkbox {
        self.box_size = size.max(0.0);
        self
    }

    crate::ui::setters! {
        /// Partly on: the box draws a dash and the control reports `aria-checked="mixed"`
        /// (the "some rows are selected" header box in the React data table).
        pub indeterminate: bool;
        pub disabled: bool;
        pub label: impl Into<String> => Into::into => Some;
        /// Name the checkbox from an adjacent visible label.
        pub labelled_by: impl Into<String> => Into::into => Some;
        /// A second line under the label.
        pub description: impl Into<String> => Into::into => Some;
    }

    /// A press anywhere on the row (the box or the label) toggles it.
    pub fn on_toggle<S: 'static>(mut self, f: impl Fn(&mut S) + 'static) -> Checkbox {
        self.acts.press(f);
        self
    }

    pub fn build(self, k: &Kit) -> El {
        let active = self.checked || self.indeterminate;
        let c = &k.c;
        let (background, border) = if self.disabled {
            (c.surface_disabled, c.border_disabled)
        } else if active {
            (c.bg_accent, c.bg_accent)
        } else {
            (c.bg_base, c.text_faint)
        };
        let contrast = |foreground: rune::Color| {
            let fg = foreground.luminance();
            let bg = background.luminance();
            (fg.max(bg) + 0.05) / (fg.min(bg) + 0.05)
        };
        let ink = if self.disabled {
            c.text_faint
        } else if contrast(c.text_base) > contrast(c.text_inverse) {
            c.text_base
        } else {
            c.text_inverse
        };
        let mark = if self.indeterminate {
            el().size(7.0, 2.0).radius(1.0).fill(ink)
        } else {
            icon(k.glyph.check, 10.0).color(ink)
        };
        let box_el = el()
            .key("control")
            .size(self.box_size, self.box_size)
            .radius(2.5)
            .center()
            .fill(background)
            .border(1.0, border)
            .a11y_hidden()
            .children(active.then(|| mark.key("mark")));
        let mut root = crate::ui::layout::control_group(self.key, 8.0)
            .min_h(24.0)
            .focus_ring(2.0, 1.0, c.border_focus)
            .child(box_el);
        if let Some(labelled_by) = self.labelled_by {
            root = root.labelled_by(labelled_by);
        }
        if let Some(label) = self.label {
            root = root.label(label.clone()).child(
                col()
                    .key("content")
                    .a11y_hidden()
                    .child(styled_text(label, k.ty.text_xsmall, c.text_muted).key("label"))
                    .children(self.description.as_ref().map(|description| {
                        styled_text(description.as_str(), k.ty.text_xsmall, c.text_muted)
                            .key("description")
                    })),
            );
        }
        if let Some(description) = self.description {
            root = root.description(description);
        }
        let checkbox = headless::Checkbox::new(self.checked, root)
            .indeterminate(self.indeterminate)
            .disabled(self.disabled)
            .build();
        self.acts.apply(checkbox, !self.disabled)
    }
}

/// A row that toggles one boolean: a sliding control and its label.
pub struct Switch {
    key: String,
    checked: bool,
    label: Option<String>,
    description: Option<String>,
    disabled: bool,
    control_size: ControlSize,
    web: bool,
    standard: bool,
    hide_label: bool,
    binds: Vec<SwitchBind>,
}

impl Switch {
    pub fn new(key: impl Into<String>, checked: bool) -> Switch {
        Switch {
            key: key.into(),
            checked,
            label: None,
            description: None,
            disabled: false,
            control_size: ControlSize::Mini,
            web: false,
            standard: false,
            hide_label: false,
            binds: Vec::new(),
        }
    }

    crate::ui::setters! {
        pub label: impl Into<String> => Into::into => Some;
        /// A second line under the label.
        pub description: impl Into<String> => Into::into => Some;
    }

    /// Keep the label for accessibility only (the kit's `hide_label`):
    /// the row already shows it, as React's `aria-label`-only switches do.
    pub fn hide_label(mut self) -> Switch {
        self.hide_label = true;
        self
    }

    crate::ui::setters! {
        pub disabled: bool;
        /// The control's size; compact by default (a 36 × 16 track).
        pub control_size: ControlSize;
    }

    /// The web track (24 × 16 with a 12 point thumb) instead of the compact native one.
    pub fn web(mut self) -> Switch {
        self.web = true;
        self
    }

    /// The macOS standard control (28 × 16, its label in the standard ink).
    pub fn standard(mut self) -> Switch {
        self.standard = true;
        self
    }

    pub fn on_toggle<S: 'static>(mut self, f: impl Fn(&mut S) + 'static) -> Switch {
        self.binds.push(Box::new(move |s| s.on_toggle(f)));
        self
    }

    pub fn build(self, k: &Kit) -> El {
        let mut kit = KitSwitch::new(self.checked)
            .disabled(self.disabled)
            .control_size(self.control_size);
        if self.web {
            kit = kit.web();
        }
        if self.standard {
            kit = kit.standard();
        }
        if self.hide_label {
            kit = kit.hide_label();
        }
        if let Some(label) = self.label.as_deref() {
            kit = kit.label(label);
        }
        if let Some(description) = self.description.as_deref() {
            kit = kit.description(description);
        }
        let root = self
            .binds
            .into_iter()
            .fold(kit, |kit, bind| bind(kit))
            .build(k);
        root.key(self.key)
    }
}

/// One row of a [`RadioGroup`]: a circular control, its label and an optional description.
pub struct RadioItem {
    label: String,
    checked: bool,
    description: Option<String>,
    disabled: bool,
    binds: Vec<RadioBind>,
}

impl RadioItem {
    pub fn new(label: impl Into<String>, checked: bool) -> RadioItem {
        RadioItem {
            label: label.into(),
            checked,
            description: None,
            disabled: false,
            binds: Vec::new(),
        }
    }

    pub fn description(mut self, description: impl Into<String>) -> RadioItem {
        self.description = Some(description.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> RadioItem {
        self.disabled = disabled;
        self
    }

    /// A press anywhere on the row (the control or the label) selects it.
    pub fn on_select<S: 'static>(mut self, f: impl Fn(&mut S) + 'static) -> RadioItem {
        self.binds.push(Box::new(move |i| i.on_select(f)));
        self
    }

    fn into_kit(self, group_disabled: bool) -> KitRadioItem {
        let mut kit =
            KitRadioItem::new(self.label, self.checked).disabled(self.disabled || group_disabled);
        if let Some(description) = self.description.as_deref() {
            kit = kit.description(description);
        }
        self.binds.into_iter().fold(kit, |kit, bind| bind(kit))
    }
}

/// A labelled set of [`RadioItem`]s; exactly one is checked.
pub struct RadioGroup {
    key: String,
    label: Option<String>,
    description: Option<String>,
    disabled: bool,
    items: Vec<RadioItem>,
    spacing: (f32, f32),
}

impl RadioGroup {
    pub fn new(key: impl Into<String>) -> RadioGroup {
        RadioGroup {
            key: key.into(),
            label: None,
            description: None,
            disabled: false,
            items: Vec::new(),
            spacing: (8.0, 12.0),
        }
    }

    crate::ui::setters! {
        pub label: impl Into<String> => Into::into => Some;
        pub description: impl Into<String> => Into::into => Some;
    }

    pub fn disabled(mut self, disabled: bool) -> RadioGroup {
        self.disabled = disabled;
        self
    }

    pub fn item(mut self, item: RadioItem) -> RadioGroup {
        self.items.push(item);
        self
    }

    pub(crate) fn spacing(mut self, label: f32, options: f32) -> Self {
        self.spacing = (label, options);
        self
    }

    pub fn build(self, k: &Kit) -> El {
        let c = &k.c;
        let mut root = col()
            .key(&self.key)
            .role("radiogroup")
            .focus_group()
            .gap(self.spacing.0);
        if let Some(label) = self.label.as_deref() {
            root = root.label(label).child(
                styled_text(label, k.ty.small.lh(11.0), c.text_faint)
                    .key("label")
                    .a11y_hidden(),
            );
        }
        if let Some(description) = self.description.as_deref() {
            root = root.description(description).child(
                styled_text(description, k.ty.small.lh(13.2), c.text_faint)
                    .key("description")
                    .a11y_hidden(),
            );
        }
        let n = self.items.len();
        let mut items = col().key("items").gap(self.spacing.1);
        for (i, item) in self.items.into_iter().enumerate() {
            items = items.child(
                item.into_kit(self.disabled)
                    .build(k)
                    .key(format!("{}-item-{i}", self.key))
                    .position_in_set(i + 1, n),
            );
        }
        root.child(items).disabled(self.disabled)
    }
}
