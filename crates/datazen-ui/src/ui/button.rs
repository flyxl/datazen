//! Text buttons use the same Rune size scale in every view. Leave the
//! variant, events, icons, accessibility and enabled state to the caller.
use std::rc::Rc;

use rune::El;
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, Kit};

pub(crate) fn small(label: impl Into<String>, variant: ButtonVariant) -> Button {
    Button::new(label)
        .variant(variant)
        .control_size(ControlSize::Small)
}

pub(crate) fn regular(label: impl Into<String>, variant: ButtonVariant) -> Button {
    Button::new(label)
        .variant(variant)
        .control_size(ControlSize::Regular)
}

pub(crate) fn large(label: impl Into<String>, variant: ButtonVariant) -> Button {
    Button::new(label)
        .variant(variant)
        .control_size(ControlSize::Large)
}

pub(crate) fn extra_large(label: impl Into<String>, variant: ButtonVariant) -> Button {
    Button::new(label)
        .variant(variant)
        .control_size(ControlSize::ExtraLarge)
}

/// Base for custom button content. The view supplies the visuals, activation
/// handler and any disabled or expanded state.
pub(crate) fn action(key: impl Into<String>, label: impl Into<String>) -> rune::El {
    rune::row()
        .key(key.into())
        .role("button")
        .label(label)
        .focusable(true)
}

/// Icon controls that share one accessible name and hover hint.
pub(crate) fn hinted_action(key: impl Into<String>, label: impl Into<String>) -> rune::El {
    let label = label.into();
    action(key, label.clone()).help(label)
}

/// Give the outer button its stable interaction key. The kit owns its
/// contents, including any custom labels, icons and their child keys.
pub(crate) trait KeyedButton {
    fn build_keyed(self, kit: &Kit, key: impl Into<String>) -> El;
}

impl KeyedButton for Button {
    fn build_keyed(self, kit: &Kit, key: impl Into<String>) -> El {
        self.build(kit).key(key.into())
    }
}

impl KeyedButton for IconButton {
    fn build_keyed(self, kit: &Kit, key: impl Into<String>) -> El {
        self.build(kit).key(key.into())
    }
}

/// Leave an unbound control untouched. In particular, an absent callback
/// must not consume a click or replace an existing handler with a no-op.
pub(crate) trait OptionalPress: Sized {
    fn on_optional_press<S: 'static>(self, handler: &Option<Rc<dyn Fn(&mut S)>>) -> Self;
    fn on_optional_press_with<S: 'static, V: Clone + 'static>(
        self,
        handler: &Option<Rc<dyn Fn(&mut S, V)>>,
        value: &V,
    ) -> Self;
}

macro_rules! optional_press {
    ($control:ty) => {
        impl OptionalPress for $control {
            fn on_optional_press<S: 'static>(self, handler: &Option<Rc<dyn Fn(&mut S)>>) -> Self {
                let Some(handler) = handler.clone() else {
                    return self;
                };
                self.on_press(move |s: &mut S| handler(s))
            }

            fn on_optional_press_with<S: 'static, V: Clone + 'static>(
                self,
                handler: &Option<Rc<dyn Fn(&mut S, V)>>,
                value: &V,
            ) -> Self {
                let Some(handler) = handler.clone() else {
                    return self;
                };
                let value = value.clone();
                self.on_press(move |s: &mut S| handler(s, value.clone()))
            }
        }
    };
}

optional_press!(Button);
optional_press!(IconButton);
optional_press!(El);
optional_press!(rune_kit::headless::Button);

/// Bind the pointer action and the focused Return shortcut to one control.
/// Keep the pointer handler on the kit button so disabled controls stay inert.
pub(crate) fn activated<S: 'static>(
    button: Button,
    kit: &Kit,
    key: impl Into<String>,
    action: impl Fn(&mut S, &mut rune::Tx) + Clone + 'static,
) -> El {
    let key = key.into();
    let control = button.on_press(action.clone()).build_keyed(kit, &key);
    super::dialog::focused_enter(control, key, action)
}

#[cfg(test)]
mod activation_tests {
    use super::*;
    use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime};

    #[test]
    fn optional_handlers_preserve_existing_presses_and_repeat_the_bound_value() {
        type State = Vec<String>;
        let view = |_: &State, _: &mut Cx<State>| {
            let record: Rc<dyn Fn(&mut State, String)> = Rc::new(|s, value| s.push(value));
            let reset: Rc<dyn Fn(&mut State)> = Rc::new(|s| s.clear());
            let kit = crate::ui::kit::kit(false);
            rune::col()
                .child(
                    Button::new("existing")
                        .on_press(|s: &mut State| s.push("existing".into()))
                        .on_optional_press::<State>(&None)
                        .build_keyed(kit, "existing"),
                )
                .child(
                    Button::new("record")
                        .on_optional_press_with(&Some(record), &"row-7".to_owned())
                        .build_keyed(kit, "record"),
                )
                .child(
                    Button::new("reset")
                        .on_optional_press(&Some(reset))
                        .build_keyed(kit, "reset"),
                )
        };
        let mut rt = Runtime::new(State::new(), view, (380.0, 200.0), Env::new(false, 1.0));
        rt.frame(0.0);
        for (i, key) in ["existing", "record", "record", "reset"]
            .into_iter()
            .enumerate()
        {
            let (x, y) = rt.find(key).expect("visible button");
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.0);
            if key == "record" {
                assert_eq!(rt.state[0], "existing");
                assert_eq!(rt.state.len(), i + 1);
                assert_eq!(rt.state[i], "row-7");
            }
        }
        assert!(rt.state.is_empty());
    }

    fn view(_: &usize, _: &mut Cx<usize>) -> El {
        let button = |key, disabled| {
            activated(
                regular(key, ButtonVariant::Ghost).disabled(disabled),
                crate::ui::kit::kit(false),
                key,
                |count: &mut usize, _| *count += 1,
            )
        };
        rune::col()
            .child(button("disabled", true))
            .child(button("enabled", false))
    }

    #[test]
    fn pointer_and_focused_enter_share_a_single_activation() {
        let mut rt = Runtime::new(0usize, view, (380.0, 200.0), Env::new(false, 1.0));
        let key = |key| KeyEvent {
            key,
            mods: Mods::default(),
        };
        rt.frame(0.0);
        rt.key(key(Key::Enter));
        let (x, y) = rt.find("disabled").expect("disabled button");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        assert_eq!(rt.state, 0);
        rt.key(key(Key::Tab));
        rt.frame(0.0);
        assert!(rt
            .elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("enabled") && e.focused));
        rt.key(key(Key::Enter));
        rt.repeat_key(key(Key::Enter));
        rt.frame(0.0);
        assert_eq!(rt.state, 1);
        let (x, y) = rt.find("enabled").expect("enabled button");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        assert_eq!(rt.state, 2);
    }
}
