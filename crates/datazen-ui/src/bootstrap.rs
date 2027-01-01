//! Port of `packages/frontend/src/bootstrap/startSharedApp.tsx` (host
//! boundary follow-up F2; T046).
//!
//! Native, browser and standalone demo launchers share the startup chain.
//! Only the demo initializes a sample workspace. Real Native and Web
//! adapters own business data even before they can answer:
//!
//! 1. the adapter seam (the host's use-case bundle; the demo/unwired
//!    fallback when none is given),
//! 2. `registerBundledValuePresentationContributions` (issue-32 T06): the
//!    core built-in presentation contributions activate once at startup —
//!    capability registration only, configuration loading stays with the
//!    settings layer; never unregistered,
//! 3. the connection sync before the first frame. Native can answer
//!    synchronously; the browser can deliver its inventory later.
//!
//! # Known elisions (web-host machinery with no Rust counterpart)
//!
//! - The `__DATAZEN_HOST__` module table exists so a blob-URL-loaded PRO
//!   extension can resolve bare specifiers inside a JS realm. The Rust
//!   host has no JS realm and no runtime-loaded extensions — extensions
//!   are compile-time contributions registered into the registry.
//! - The E2E store bridges (`__schemaStore`, `__tableDataStore`, …) are
//!   React test-build hooks; the Rust tests exercise state directly.
//! - Startup marks, the splash and the 2×rAF first-paint mark: the rune
//!   window system paints; there is no splash to hide or frame callback
//!   to schedule. The startup-timer infrastructure belongs to the web
//!   host's performance tooling.
//! - `startLocaleSync`: the Rust i18n is a compile-time table; the
//!   settings-driven locale switch lands with the settings hooks.
//! - The 3s settings preload race: the live host opens its repository
//!   *before* app construction (its `main`), so the shared chain receives
//!   an already-bound adapter — the timeout/continue shape is the web
//!   host's async-preload concern.
//! - `IS_DESKTOP_BUILD` probing: Rust host differences are compile-time
//!   (`cfg`) by construction; each bin binds what it has.

use crate::state_def::AppState;
use crate::support::value_presentation::register_bundled_contributions::register_bundled_value_presentation_contributions;
use crate::support::value_presentation::registry::ValuePresentationRegistry;
use crate::support::value_presentation::timestamp_contribution::TIMESTAMP_CONTRIBUTION_ID;
use datazen_ui_api::DesktopAdapter;

/// A real Native or Web adapter owns its data from the first frame.
/// Only explicit demo/unwired callers pass `None`.
pub fn start_shared_app_state(adapter: Option<Box<dyn DesktopAdapter>>) -> AppState {
    match adapter {
        Some(adapter) => start_main_window(adapter),
        None => finish_startup(AppState::default()),
    }
}

/// Normal launches and the window handed off by first-run onboarding share
/// this state. A host opening a specific tool can still select its own route.
pub(crate) fn start_main_window(adapter: Box<dyn DesktopAdapter>) -> AppState {
    let mut state = AppState::without_demo_data();
    state.desktop = adapter;
    finish_startup(state)
}

pub(crate) fn finish_startup(mut state: AppState) -> AppState {
    if let Some(version) = state.desktop.native_app_version() {
        state.settings_content.note_app_version(&version);
    }
    state.sync_native_theme_pack();
    // registerBundledValuePresentationContributions(): activation only
    // registers capability (design §6); the settings layer loads config.
    register_bundled_value_presentation_contributions(&mut state.value_presentation_registry);
    crate::data_grid::native_column_presentation::initialize(&mut state);
    // Ask the adapter before the first frame.
    state.ensure_desktop_connections();
    state
}

/// The registry the shared chain installed (testing/inspection seam).
pub fn bundled_registry_snapshot(
    state: &AppState,
) -> Option<
    std::rc::Rc<dyn crate::support::value_presentation::contracts::ValuePresentationContribution>,
> {
    state
        .value_presentation_registry
        .get(TIMESTAMP_CONTRIBUTION_ID)
}

/// Keep a reference alive for the Default-registry path (documentation:
/// the state's registry starts empty; only the shared chain fills it).
#[allow(dead_code)]
fn empty_registry() -> ValuePresentationRegistry {
    ValuePresentationRegistry::new()
}
