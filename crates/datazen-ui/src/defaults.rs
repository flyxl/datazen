//! Declare a state record and its initial values together. Use derive(Default)
//! for ordinary records. Here an initializer overrides Default for one field,
//! and the same platform gates apply to the declaration and construction.
//! One optional type parameter lets a view store callbacks on a state
//! without requiring that state itself to implement Default.
macro_rules! state_with_defaults {
    (
        $(#[$attr:meta])*
        $visibility:vis struct $name:ident $(<$param:ident>)? {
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
                Self {
                    $(
                        $(#[cfg($cfg)])?
                        $field: $crate::defaults::state_with_defaults!(@init $($initial)?),
                    )*
                }
            }
        }
    };
    (@init $initial:expr) => { $initial };
    (@init) => { Default::default() };
}

pub(crate) use state_with_defaults;
