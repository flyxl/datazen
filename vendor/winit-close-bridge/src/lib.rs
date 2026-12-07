//! Winit adapter for the pinned Rune host. Remove once Rune exposes a
//! pre-close callback compatible with the Linux packaging provider.

pub use winit_upstream::*;

#[cfg(any(test, target_os = "linux", target_os = "windows"))]
pub mod close_request;

#[cfg(any(target_os = "linux", target_os = "windows"))]
pub mod event_loop;
