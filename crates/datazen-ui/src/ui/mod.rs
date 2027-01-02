
pub(crate) const BUTTON_RADIUS: f32 = 9.0;

macro_rules! callbacks {
    ($($(#[$doc:meta])* $name:ident $(< $($lt:lifetime),+ >)? ($($arg:ty),* $(,)?) $(-> $result:ty)?;)+) => {
        $(
            $(#[$doc])*
            pub fn $name(mut self, f: impl $(for<$($lt),+>)? Fn($($arg),*) $(-> $result)? + 'static) -> Self {
                self.$name = Some(::std::rc::Rc::new(f));
                self
            }
        )+
    };
}
pub(crate) use callbacks;

macro_rules! tx_callbacks {
    ($(
        $(#[$plain_doc:meta])*
        $name:ident($($arg:ident: $ty:ty),*)
        $(#[$tx_doc:meta])*
        $vis:vis $with_tx:ident;
    )+) => {
        $(
            $(#[$plain_doc])*
            pub fn $name(self, f: impl Fn(&mut S $(, $ty)*) + 'static) -> Self {
                self.$with_tx(move |state, $($arg,)* _| f(state $(, $arg)*))
            }

            $(#[$tx_doc])*
            $vis fn $with_tx(mut self, f: impl Fn(&mut S, $($ty,)* &mut rune::Tx) + 'static) -> Self {
                self.$name = Some(::std::rc::Rc::new(f));
                self
            }
        )+
    };
}
pub(crate) use tx_callbacks;

macro_rules! callback_group {
    ($group:ident<$state:ident> for $view:ty {
        $($(#[$doc:meta])* $name:ident $(< $($lt:lifetime),+ >)? ($($arg:ty),* $(,)?) $(-> $result:ty)?;)+
    }) => {
        struct $group<$state: 'static> {
            $($name: Option<::std::rc::Rc<dyn $(for<$($lt),+>)? Fn($($arg),*) $(-> $result)?>>,)*
        }

        impl<$state: 'static> Default for $group<$state> {
            fn default() -> Self {
                Self { $($name: None,)* }
            }
        }

        impl<$state: 'static> $view {
            $(
                $(#[$doc])*
                pub fn $name(mut self, f: impl $(for<$($lt),+>)? Fn($($arg),*) $(-> $result)? + 'static) -> Self {
                    self.callbacks.$name = Some(::std::rc::Rc::new(f));
                    self
                }
            )+
        }
    };
}
pub(crate) use callback_group;

pub(crate) mod prelude {
    pub(crate) use super::{
        button::{self, KeyedButton, OptionalPress},
        field::TextField,
        kit::{kit, KitBorder},
        layout::{self, Flexible, OptionalChildren},
        typography::{self, styled_text, KitText},
    };
    pub(crate) use crate::i18n::t;
    pub(crate) use rune::{col, icon, row, text, El, TextStyle, Tx};
    pub(crate) use rune_kit::{Button, ButtonVariant, ControlSize, Kit};
}

mod choice;
pub(crate) use choice::choice_labels;

macro_rules! setters {
    ($(
        $(#[$doc:meta])*
        $vis:vis $name:ident: $ty:ty $(=> $convert:path)*;
    )+) => {
        $(
            $(#[$doc])*
            $vis fn $name(mut self, value: $ty) -> Self {
                $(let value = $convert(value);)*
                self.$name = value;
                self
            }
        )+
    };
}
pub(crate) use setters;

macro_rules! kit_methods {
    ($($(#[$doc:meta])* $vis:vis $method:ident: $ty:ty;)+) => {
        $(
            $(#[$doc])*
            $vis fn $method(mut self, value: $ty) -> Self {
                self.inner = self.inner.$method(value);
                self
            }
        )+
    };
}
pub(crate) use kit_methods;

pub(crate) fn bind_action<S: 'static, A: Clone + 'static>(
    handler: &Option<std::rc::Rc<dyn Fn(&mut S, A)>>,
    action: A,
) -> impl Fn(&mut S) + Clone {
    let handler = handler.clone();
    move |state| {
        if let Some(callback) = &handler {
            callback(state, action.clone());
        }
    }
}

pub mod badge;
pub mod banner;
pub mod binary_viewer;
pub(crate) mod button;
pub mod confirm_dialog;
pub mod copyable;
pub mod dialog;
pub mod field;
pub mod json_viewer;
pub mod kit;
pub mod label;
pub(crate) mod layout;
pub mod menu;
pub mod nav;
pub mod palette;
pub mod path_input;
pub mod result_message;
pub(crate) mod scrollbars;
pub mod select;
pub mod slider;
pub mod spinner;
pub mod table;
pub mod tabs;
pub mod temporal_input;
pub mod theme;
pub mod toast;
pub mod toggle;
pub mod toolbar;
pub mod tooltip;
pub(crate) mod typography;
