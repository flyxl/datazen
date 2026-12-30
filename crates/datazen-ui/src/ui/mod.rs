//! Reusable UI primitives for DataZen's Rune interface.
//!
//! Thin wrappers over `rune` primitives and shared theme/tokens, so feature
//! views (for example the connection navigator) compose consistent controls
//! instead of ad-hoc styling.

/// Shared by the Kit button metrics and custom-painted action buttons, in points.
pub(crate) const BUTTON_RADIUS: f32 = 9.0;

// Keep optional, shared handlers uniform across component builders. Event
// dispatch, state changes and nonstandard bindings stay in the component.
// A borrowed editor slot may bind its return lifetime to the state borrow.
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

/// Bind the two forms of one action to the same slot. A plain handler
/// ignores the runtime transaction. The second form can issue platform calls.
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

/// A single declaration for a view's optional handlers. The builder owns
/// `callbacks: Callbacks<S>`; action methods keep their public signatures.
/// Default does not require the application's state to implement Default.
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

/// The shared vocabulary of Rune view builders. Keep application state,
/// ports, domain models and feature components explicit at their call sites.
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

// Plain builder properties only. Apply the listed conversions in order.
// Validation, side effects and multi-field edits stay in explicit methods.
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

/// Apply native kit properties immediately. The wrapper keeps only the
/// bindings and behavior whose meaning depends on the complete control.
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

/// Bind an action to an optional component callback for a repeatable press.
/// The view owns the captured handler and a fresh action is delivered for every press.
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
