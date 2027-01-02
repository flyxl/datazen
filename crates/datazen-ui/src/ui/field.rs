
use crate::ui::layout::Flexible;
use rune::tok::type_;
use rune::{Color, El, TextEdit, TextStyle};

use super::kit::kit;
use rune_kit::TextInput;

pub struct TextField<'a> {
    key: String,
    edit: &'a TextEdit,
    inner: TextInput,
    bound: bool,
    width: Option<f32>,
    grow: bool,
    min_width: Option<f32>,
    shrink: bool,
    pad_x: f32,
    embedded: bool,
    radius: Option<f32>,
    fill: Option<Color>,
    border: Option<(f32, Color)>,
    ink: Option<Color>,
    disabled: bool,
}

impl<'a> TextField<'a> {
    pub fn new(key: impl Into<String>, edit: &'a TextEdit) -> TextField<'a> {
        TextField {
            key: key.into(),
            edit,
            inner: TextInput::new(edit)
                .plain()
                .text_style(type_::LABEL)
                .height(28.0),
            bound: false,
            width: None,
            grow: false,
            min_width: None,
            shrink: false,
            pad_x: 0.0,
            embedded: true,
            radius: None,
            fill: None,
            border: None,
            ink: None,
            disabled: false,
        }
    }

    pub fn standard(key: impl Into<String>, edit: &'a TextEdit) -> Self {
        Self {
            embedded: false,
            ..Self::new(key, edit)
        }
    }

    crate::ui::kit_methods! {
        pub text_style: TextStyle;
        pub height: f32;
        pub placeholder: impl Into<String>;
        pub label: impl Into<String>;
    }

    crate::ui::setters! {
        pub pad_x: f32;
        pub disabled: bool;
        pub width: f32 => Some;
        pub min_width: f32 => Some;
        pub radius: f32 => Some;
        pub fill: Color => Some;
        pub ink: Color => Some;
    }

    pub fn w_full(mut self) -> Self {
        self.width = None;
        self
    }

    pub fn grow(mut self) -> Self {
        self.grow = true;
        self
    }

    pub fn shrink(mut self) -> Self {
        self.shrink = true;
        self
    }

    pub(crate) fn invalid(self, invalid: bool, color: Color) -> Self {
        if invalid {
            self.border(1.0, color)
        } else {
            self
        }
    }

    pub fn border(mut self, width: f32, color: Color) -> Self {
        self.border = Some((width, color));
        self
    }

    pub fn secure(mut self) -> Self {
        self.inner = self.inner.secure();
        self
    }

    pub fn on_edit<S: 'static>(
        mut self,
        f: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
    ) -> Self {
        self.bound = true;
        self.inner = self.inner.on_edit(f);
        self
    }

    pub fn on_submit<S: 'static>(mut self, f: impl Fn(&mut S, &mut rune::Tx) + 'static) -> Self {
        self.inner = self.inner.on_submit(f);
        self
    }

    pub fn on_key<S: 'static>(
        mut self,
        f: impl Fn(&mut S, &rune::KeyEvent, &mut rune::Tx) -> bool + 'static,
    ) -> Self {
        self.inner = self.inner.on_key(f);
        self
    }

    pub fn on_change<S: 'static>(mut self, f: impl Fn(&mut S, &mut rune::Tx) + 'static) -> Self {
        self.inner = self.inner.on_change(f);
        self
    }

    pub fn build(self, dark: bool) -> El {
        debug_assert!(
            self.bound || self.disabled,
            "a text field without on_edit cannot take focus"
        );

        let base = kit(dark);
        let mut tinted;
        let theme = if let Some(ink) = self.ink {
            tinted = base.clone();
            tinted.c.text_base = ink;
            tinted.c.text_faint = if dark { Color::WHITE } else { Color::BLACK }.alpha(0.45);
            &tinted
        } else {
            base
        };
        let mut e = self
            .inner
            .width(self.width)
            .disabled(self.disabled)
            .build(theme)
            .key(self.key);
        if self.disabled {
            e = e.disabled(true);
        }

        if !self.embedded {
            e = e.field_frame(base, self.edit.focused && !self.disabled);
        }
        if let Some(fill) = self.fill {
            e = e.fill(fill);
        }
        if let Some((width, color)) = self.border {
            e = e.border(width, color);
        }
        if let Some(radius) = self.radius {
            e = e.radius(radius);
        }
        if self.pad_x > 0.0 {
            e = e.px(self.pad_x);
        }
        if self.grow {
            e = e.flex_width();
        }
        if let Some(min) = self.min_width {
            e = e.min_w(min);
        }
        if self.shrink {
            e = e.shrink();
        }
        e
    }
}

pub(crate) const FIELD_RADIUS: f32 = 9.0;

pub(crate) trait FieldFrame {
    fn field_frame(self, k: &rune_kit::Kit, focused: bool) -> Self;
}

impl FieldFrame for El {
    fn field_frame(self, k: &rune_kit::Kit, focused: bool) -> Self {
        let edge = if focused {
            k.c.border_focus
        } else {
            k.c.border_base
        };
        self.radius(FIELD_RADIUS)
            .fill(k.c.surface_raised_base)
            .border(1.0, edge)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    #[test]
    fn fields_share_the_select_surface_and_keep_validation_and_embedded_states() {
        for dark in [false, true] {
            let k = kit(dark);
            const KEYS: [&str; 6] = ["standard", "password", "ink", "error", "inside", "disabled"];
            type State = ([TextEdit; 6], bool);
            let mut rt = Runtime::new(
                (std::array::from_fn(|_| TextEdit::new("")), dark),
                |(edits, dark): &State, _| {
                    let k = kit(*dark);
                    rune::col()
                        .w_full()
                        .children(KEYS.into_iter().enumerate().map(|(i, key)| {
                            let field = TextField::standard(key, &edits[i]);
                            let field = match key {
                                "password" => field.secure(),
                                "ink" => field.ink(k.c.text_base),
                                "error" => field.invalid(true, k.c.danger.border),
                                "inside" => TextField::new(key, &edits[i]),
                                "disabled" => field.disabled(true),
                                _ => field,
                            };
                            field
                                .label(key)
                                .on_edit(move |s: &mut State| &mut s.0[i])
                                .build(*dark)
                        }))
                },
                (320., 240.),
                Env::new(dark, 1.0),
            );
            for target in [
                None,
                Some("standard"),
                Some("password"),
                Some("ink"),
                Some("error"),
                Some("inside"),
            ] {
                if let Some(key) = target {
                    let (x, y) = rt.find(key).unwrap();
                    rt.pointer_down(x, y);
                    rt.pointer_up(x, y);
                }
                rt.frame(0.02);
                rt.frame(0.02);
                for (i, key) in KEYS.iter().enumerate() {
                    assert_eq!(
                        rt.state.0[i].focused,
                        target == Some(*key),
                        "{key} -> {target:?}"
                    );
                }
                let items = rt.elements();
                let get = |key: &str| {
                    items
                        .iter()
                        .find(|item| item.key.as_deref() == Some(key))
                        .unwrap()
                };
                for key in ["standard", "password", "ink", "disabled", "error"] {
                    let el = get(key);
                    assert_eq!(el.fill, k.c.bg_base, "{key}");
                    assert_eq!(el.radius, FIELD_RADIUS, "{key}");
                    let edge = match key {
                        "error" => k.c.danger.border,
                        "disabled" => k.c.border_base,
                        _ if target == Some(key) => k.c.border_focus,
                        _ => k.c.border_base,
                    };
                    assert_eq!(el.border_color, Some(edge), "{key}");
                }
                assert_eq!(get("inside").fill.a, 0.0);
                assert!(get("inside").border_color.is_none());
            }
        }
    }
}
