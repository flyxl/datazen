//! Keep the identifier and display string of a UI choice on the same row.
//! Parsing and unknown-value handling remain specific to each control.
macro_rules! choice_labels {
    (
        $(#[$a:meta])* $va:vis fn $value:ident;
        $(#[$b:meta])* $vb:vis fn $label:ident;
        { $($variant:ident => ($id:literal, $text:literal),)+ }
        $($order:tt)*
    ) => {
        $(#[$a])*
        $va fn $value(self) -> &'static str {
            match self { $(Self::$variant => $id,)+ }
        }
        $(#[$b])*
        $vb fn $label(self) -> &'static str {
            match self { $(Self::$variant => $text,)+ }
        }
        $crate::ui::choice_labels!(@order [$($variant,)+] $($order)*);
    };
    (@order [$($variant:ident,)+]) => {};
    (@order [$($variant:ident,)+] $(#[$attr:meta])* $vis:vis const ALL: $ty:ty;) => {
        $(#[$attr])*
        $vis const ALL: $ty = [$(Self::$variant,)+];
    };
}

pub(crate) use choice_labels;
