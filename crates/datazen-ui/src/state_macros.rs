macro_rules! state_with_defaults {
    (
        $(#[$attr:meta])*
        $visibility:vis struct $name:ident $(<$param:ident>)?
            $(($input:ident: $input_type:ty = $input_default:expr))?
        {
            $(
                $(#[doc = $doc:literal])*
                $(#[cfg($cfg:meta)])?
                $vis:vis $field:ident: $ty:ty $(= $initial:expr)?,
            )*
        }
    ) => {
        $(#[$attr])*
        $visibility struct $name $(<$param>)? {
            $(
                $(#[doc = $doc])*
                $(#[cfg($cfg)])?
                $vis $field: $ty,
            )*
        }

        impl $(<$param>)? Default for $name $(<$param>)? {
            fn default() -> Self {
                Self::initialize($($input_default)?)
            }
        }

        impl $(<$param>)? $name $(<$param>)? {
            fn initialize($($input: $input_type)?) -> Self {
                Self {
                    $(
                        $(#[cfg($cfg)])?
                        $field: $crate::state_macros::state_with_defaults!(@init $($initial)?),
                    )*
                }
            }
        }
    };
    (@init $initial:expr) => { $initial };
    (@init) => { Default::default() };
}

pub(crate) use state_with_defaults;

macro_rules! getters {
    ($($(#[$attr:meta])* $vis:vis $field:ident: $ty:ty $(=> $how:ident)?;)+) => {
        $(
            $(#[$attr])*
            $vis fn $field(&self) -> $ty {
                $crate::state_macros::getters!(@read self.$field $(, $how)?)
            }
        )+
    };
    (@read $field:expr) => { $field };
    (@read $field:expr, borrow) => { &$field };
    (@read $field:expr, as_ref) => { $field.as_ref() };
    (@read $field:expr, as_deref) => { $field.as_deref() };
}
pub(crate) use getters;

macro_rules! named_enum {
    (
        $(#[$meta:meta])*
        $vis:vis enum $name:ident {
            $($(#[$attr:meta])* $variant:ident => $text:literal,)+
        }
        $(#[$doc:meta])* $access:vis fn $get:ident;
        $($parse:tt)*
    ) => {
        $(#[$meta])*
        $vis enum $name {
            $($(#[$attr])* $variant,)+
        }
        impl $name {
            $(#[$doc])*
            $access fn $get(self) -> &'static str {
                match self { $(Self::$variant => $text,)+ }
            }
            $crate::state_macros::named_enum!(@parse [$($variant => $text,)+] $($parse)*);
        }
    };
    (@parse [$($pair:tt)*]) => {};
    (@parse [$($variant:ident => $text:literal,)+] $(#[$doc:meta])* $access:vis fn $parse:ident;) => {
        $(#[$doc])*
        $access fn $parse(value: &str) -> Option<Self> {
            match value {
                $($text => Some(Self::$variant),)+
                _ => None,
            }
        }
    };
}
pub(crate) use named_enum;
