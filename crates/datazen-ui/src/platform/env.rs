//! Build-form marker for the Rune native UI. Browser builds use the separate
//! React Web assembly, so this value is fixed for the native binary and never
//! inferred from runtime globals.

/// `IS_DESKTOP_BUILD`: this build is the desktop form.
pub const IS_DESKTOP_BUILD: bool = true;
