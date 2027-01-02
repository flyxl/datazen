//! Native settings controls and their scoped preference and authorization receipts.

use crate::{BuiltinLanguage, LanguagePackMessages};

/// Bounded choices consumed by the mounted worksheet New Query action.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NativeNewQueryShortcut {
    #[default]
    ModN,
    ModShiftF9,
}

impl NativeNewQueryShortcut {
    pub const OPTIONS: [Self; 2] = [Self::ModN, Self::ModShiftF9];

    pub const fn wire(self) -> &'static str {
        match self {
            Self::ModN => "Mod-n",
            Self::ModShiftF9 => "Mod-Shift-F9",
        }
    }

    pub fn from_wire(value: &str) -> Option<Self> {
        Self::OPTIONS
            .into_iter()
            .find(|binding| binding.wire().eq_ignore_ascii_case(value.trim()))
    }
}

/// Committed foreign-key prediction preference for one native settings owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeFkPrediction {
    pub enabled: bool,
    /// Opaque per-owner token replaced after each successful change.
    pub revision: u128,
}

/// Private native Settings-entry witness payload; deliberately no profile
/// path, revisions, or authority tokens cross the adapter boundary.
#[doc(hidden)]
pub struct NativeGeneralLocaleEntryDelivery {
    pub generation: u64,
    pub builtin: BuiltinLanguage,
    pub custom: Option<std::sync::Arc<LanguagePackMessages>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeMcpLaunchPermission {
    Disabled,
    Enabled,
    Unavailable,
    Invalid,
}
