//! The S1 manual body's host wiring: the ported `ManualConnectionStep` (T203)
//! over the T103 `ConnectionFormBody` VM. The window variant of the shared
//! connection form — the driver sidebar, the body and the Test/Save footer —
//! with the first-run window's real seams:
//!
//! - **The form machine**: React runs `useConnectionForm` (the full hook); the
//!   first-run window has no connection store, so the host owns the T103
//!   [`FormBodyVm`] directly and translates the body's actions onto it (the
//!   `connection_form_body.rs` L1 wiring note). Per-type drafts snapshot and
//!   restore exactly like the hook's `typeSnapshots`, and the type defaults
//!   mirror the hook's `applyTypeDefaults` over the stand-in meta table
//!   (`use_connection_form::db_meta`); types absent from the stand-in keep
//!   their fields (the `meta.rs` L1 note) — the selection still moves.
//! - **The available-driver load** stays in React's not-loaded state
//!   (`availableDrivers = null`): the first-run window has no driver registry
//!   to ask, so the UNFILTERED type list shows — exactly React's `null` arm.
//! - **Test** runs the window's only real verification: the read-only SQLite
//!   probe (the `probe` port, the one the commit re-verifies). A non-SQLite
//!   type answers the honest first-run boundary — the deferred commit
//!   publishes a read-only SQLite row only, so a server connection cannot be
//!   verified here (`onboarding.native.manualServerUnsupported`). The probe
//!   runs on its own thread (the established epoch-guarded pattern) and
//!   reports through both halves: the step VM's `tested`/`testResult`
//!   (React's `handleTest`) and the form's `test_ok`/`test_err` area.
//! - **Save** is the manual entry's single way forward (React's `onSave` →
//!   `onAfterSave` → the wizard's `SAVE_SUCCESS`). The durable write stays
//!   deferred to the commit (the window's documented semantics), so the
//!   proof the commit publishes must match the form: a type change re-locks
//!   Save, and a save whose name/path drifted from the tested proof
//!   re-verifies first — a late failure keeps step 1 (React's save cannot
//!   drift because its store write is immediate; the deferred port can, so
//!   this is the documented delta).
//! - **The advanced accordion** renders and responds (the VM's toggles,
//!   selects, read-only checkbox and colour tag all work), but the first-run
//!   commit publishes the fixed read-only row — the group, colour tag and
//!   tunnel selections are UI state only, and the tunnel-store actions
//!   (`CreateEntry` / `OpenSettings` / `SaveAs` / `Unbind`) are honest
//!   no-ops (there is no tunnel store before the profile exists).
//! - **The file-variant path picker** (`FileConnectionFields`' `PickPath`,
//!   T193) opens the system file dialog and fills the database path; the ADB
//!   half stays off (no ADB host in the first-run window — the toggle is an
//!   honest no-op).
use rune::{El, TextEdit};

use crate::components::connection::connection_advanced_settings::{AdvancedAction, TunnelSource};
use crate::components::connection::connection_form_body::{FormAction, FormBodyVm, FormVariant};
use crate::components::connection::file_connection_fields::{
    FileFieldsAction, FileFieldsEvent, FileFieldsOutput,
};
use crate::components::connection::use_connection_form::{
    db_meta, ConnectionMode, DatabaseFieldType, DatabaseTypeMeta,
};
use crate::i18n::t;
use crate::views::onboarding::steps::manual_connection_step::{ManualConnectionStep, ManualStepVm};
use crate::views::onboarding::wizard_state::{wizard_reducer, WizardAction};

use super::{Journey, Proof};

/// React's `useConnectionForm` per-type draft (`typeSnapshots`): the six text
/// fields the hook captures on a type switch and restores when the user
/// comes back to that type.
#[derive(Clone, Default)]
pub(super) struct ManualSnapshot {
    name: String,
    host: String,
    port: String,
    database: String,
    username: String,
    password: String,
}

impl ManualSnapshot {
    fn capture(form: &FormBodyVm) -> Self {
        Self {
            name: form.name.text.clone(),
            host: form.host.text.clone(),
            port: form.port.text.clone(),
            database: form.database.text.clone(),
            username: form.username.text.clone(),
            password: form.password.text.clone(),
        }
    }

    fn restore(&self, form: &mut FormBodyVm) {
        form.name = TextEdit::new(self.name.clone());
        form.host = TextEdit::new(self.host.clone());
        form.port = TextEdit::new(self.port.clone());
        form.database = TextEdit::new(self.database.clone());
        form.username = TextEdit::new(self.username.clone());
        form.password = TextEdit::new(self.password.clone());
    }
}

/// The manual entry's mount: the fresh add-mode form (the hook's initial
/// state — PostgreSQL selected, its defaults filled) with the window variant
/// pinned and the advanced accordion's window flag set.
pub(super) fn fresh_form() -> FormBodyVm {
    let mut form = FormBodyVm::default();
    form.is_window = true;
    form.advanced.is_window = true;
    refresh_type_derived(&mut form);
    form
}

/// The derived values a type switch owns (the hook computes them from the
/// registry): the form variant and the advanced accordion's ssl/lock flags.
fn refresh_type_derived(form: &mut FormBodyVm) {
    if let Some(meta) = db_meta(&form.database_type) {
        form.form_variant = FormVariant::from_value(meta.connection_form);
        form.advanced.supports_ssl = meta.supports_ssl;
        form.advanced.driver_read_only = meta.read_only;
        if meta.read_only {
            form.advanced.read_only = true;
        }
    }
}

/// Reset the manual halves: the S1 entry (and every exit) mounts the step
/// fresh, exactly like React's remount of the component and its hook.
pub(super) fn reset(s: &mut Journey) {
    s.manual_vm = ManualStepVm::default();
    s.manual_form = fresh_form();
    s.manual_snapshots.clear();
    s.manual_proof = None;
    s.probe_epoch = s.probe_epoch.wrapping_add(1);
}

/// The S1 manual seat: the ported step over the two persistent VMs, with the
/// host's action/test/save/file ports. `layer` is the wizard root's listbox
/// layer (the T103 convention).
pub(super) fn step(s: &Journey, layer: &mut Vec<El>) -> El {
    ManualConnectionStep::<Journey>::new(s.manual_vm.clone(), s.manual_form.clone())
        .on_step(|s: &mut Journey| &mut s.manual_vm)
        .on_form_vm(|s: &mut Journey| &mut s.manual_form)
        .on_action(on_action)
        .on_file_fields(on_file_fields)
        .on_test(on_test)
        .on_save(on_save)
        .build(false, layer)
}

/// The body/sidebar actions the host translates onto the form VM (the T103
/// "translate `FormAction` into the host's form mutations" wiring).
fn on_action(s: &mut Journey, action: FormAction) {
    match action {
        FormAction::DatabaseType(value) => change_type(s, &value),
        FormAction::Group(value) => {
            s.manual_form.group = value.clone();
            s.manual_form.advanced.group = value;
        }
        FormAction::ClearStoredCredentials(value) => s.manual_form.clear_stored_credentials = value,
        FormAction::OpenSelect(which) => s.manual_form.open_select = which,
        FormAction::Advanced(action) => on_advanced(s, action),
    }
}

/// The file-variant path actions (T193's `FileFieldsAction`s): the path
/// picker is real (the system dialog fills the database path); the ADB half
/// stays off — no ADB host exists before the profile does, so its presses
/// are honest no-ops.
fn on_file_fields(s: &mut Journey, action: FileFieldsAction) {
    match action {
        FileFieldsAction::PickPath => pick_database_path(s),
        FileFieldsAction::ToggleAdb
        | FileFieldsAction::ToggleSelect(_)
        | FileFieldsAction::SelectPackage(_)
        | FileFieldsAction::SelectDatabase(_)
        | FileFieldsAction::Pull => {}
    }
}

/// Apply a `FileFieldsEvent` (the port's answer) through the T193 machinery's
/// own translation — the dialog callback stays a one-liner.
fn apply_file_event(s: &mut Journey, event: FileFieldsEvent) {
    for output in s.manual_form.file_fields.apply(event) {
        match output {
            FileFieldsOutput::SetDatabase(path) => {
                s.manual_form.database = TextEdit::new(path);
            }
        }
    }
}

/// The database-path picker: the system file dialog over the SQLite filters,
/// answered through the child handle (the ported components' action seams
/// carry no `Tx`, so the request hops once through a spare thread — the
/// probe-thread precedent). A late answer the form no longer waits for is
/// dropped by the epoch guard.
fn pick_database_path(s: &mut Journey) {
    use rune::FileDialogOptions;
    let Some(child) = s.child.clone() else { return };
    s.probe_epoch = s.probe_epoch.wrapping_add(1);
    let epoch = s.probe_epoch;
    let title = t("onboarding.native.manualPath").to_owned();
    let _ = std::thread::Builder::new()
        .name("onboarding-sqlite-path".into())
        .spawn(move || {
            child.update(move |s: &mut Journey, tx: &mut rune::Tx| {
                if s.probe_epoch != epoch || !s.manual_active() {
                    return;
                }
                let options = FileDialogOptions {
                    title,
                    ..Default::default()
                }
                .filter("SQLite", &["sqlite", "sqlite3", "db", "db3"]);
                tx.open_file(options, move |s: &mut Journey, reply, _| {
                    if s.probe_epoch != epoch || !s.manual_active() {
                        return;
                    }
                    let path = reply.ok().flatten();
                    apply_file_event(
                        s,
                        FileFieldsEvent::PathPicked(
                            path.map(|path| path.to_string_lossy().into_owned()),
                        ),
                    );
                });
            });
        });
}

/// React's `handleDatabaseTypeChange`: snapshot the current draft under the
/// old type, then restore that type's saved draft or apply the hook's type
/// defaults. A type change also voids the verified proof — the deferred
/// commit publishes the proof, so it must match the form (React's immediate
/// store write cannot drift; the deferred port can, hence the re-lock).
fn change_type(s: &mut Journey, new_type: &str) {
    if s.manual_form.database_type == new_type {
        return;
    }
    s.manual_snapshots.insert(
        s.manual_form.database_type.clone(),
        ManualSnapshot::capture(&s.manual_form),
    );
    s.manual_form.database_type = new_type.to_owned();
    if let Some(saved) = s.manual_snapshots.get(new_type).cloned() {
        saved.restore(&mut s.manual_form);
    } else if let Some(meta) = db_meta(new_type) {
        apply_type_defaults(&mut s.manual_form, meta);
    }
    s.manual_form.host_error.clear();
    s.manual_form.port_error.clear();
    s.manual_form.database_error.clear();
    s.manual_form.test_ok.clear();
    s.manual_form.test_err.clear();
    refresh_type_derived(&mut s.manual_form);
    s.manual_proof = None;
    s.manual_vm.tested = false;
    s.manual_vm.test_result = None;
}

/// The hook's `applyTypeDefaults` over the body VM's fields (the subset the
/// T103 body renders).
fn apply_type_defaults(form: &mut FormBodyVm, meta: &DatabaseTypeMeta) {
    form.name = TextEdit::new(String::new());
    form.host = TextEdit::new(if meta.default_host.is_empty() {
        "127.0.0.1"
    } else {
        meta.default_host
    });
    form.port = TextEdit::new(if meta.default_port == 0 {
        String::new()
    } else {
        meta.default_port.to_string()
    });
    form.username = TextEdit::new(meta.default_user);
    form.database = TextEdit::new(match meta.database_field_type {
        DatabaseFieldType::Index => {
            if meta.default_database.is_empty() {
                "0"
            } else {
                meta.default_database
            }
        }
        _ if meta.connection_mode == ConnectionMode::File => "",
        _ => meta.default_database,
    });
}

/// The advanced accordion's actions: the VM-level toggles and selects respond
/// (React parity); the tunnel-store actions are honest no-ops (no store), and
/// with no saved tunnels the saved-source pick has nothing to bind.
fn on_advanced(s: &mut Journey, action: AdvancedAction) {
    let adv = &mut s.manual_form.advanced;
    match action {
        AdvancedAction::ToggleAdvanced => adv.show_advanced = !adv.show_advanced,
        AdvancedAction::ToggleTunnel => adv.show_tunnel = !adv.show_tunnel,
        AdvancedAction::OpenSelect(which) => adv.open = which,
        AdvancedAction::SslMode(value) => adv.ssl_mode = value,
        AdvancedAction::ReadOnly(value) => {
            adv.read_only = if adv.driver_read_only { true } else { value }
        }
        AdvancedAction::ColorTag(value) => adv.color_tag = value,
        AdvancedAction::Group(value) => {
            adv.group = value.clone();
            s.manual_form.group = value;
        }
        AdvancedAction::TunnelSource(TunnelSource::None) => {
            adv.tunnel_source = TunnelSource::None;
            adv.tunnel_kind = None;
            adv.tunnel_id = None;
            adv.effective_tunnel_kind = None;
        }
        AdvancedAction::TunnelSource(TunnelSource::Saved) => {
            adv.tunnel_source = TunnelSource::Saved;
            adv.effective_tunnel_kind = None;
        }
        AdvancedAction::TunnelSource(TunnelSource::Inline) => {
            if adv.tunnel_source != TunnelSource::Saved || adv.tunnel_id.is_none() {
                adv.tunnel_source = TunnelSource::Inline;
            }
        }
        AdvancedAction::TunnelKind(None) => {
            adv.tunnel_kind = None;
            adv.tunnel_id = None;
            adv.tunnel_source = TunnelSource::None;
            adv.effective_tunnel_kind = None;
        }
        AdvancedAction::TunnelKind(Some(kind)) => {
            adv.tunnel_kind = Some(kind);
            if adv.tunnel_source != TunnelSource::Saved {
                adv.tunnel_source = TunnelSource::Inline;
            }
            adv.effective_tunnel_kind = Some(kind);
        }
        AdvancedAction::TunnelId(_)
        | AdvancedAction::CreateEntry
        | AdvancedAction::OpenSettings
        | AdvancedAction::Unbind
        | AdvancedAction::SaveAs => {}
    }
}

/// The first-run window's real verification target: a SQLite connection's
/// name and database path. Every other type answers `None` — the honest
/// boundary (the commit publishes a read-only SQLite row only).
fn probe_target(form: &FormBodyVm) -> Option<(String, String)> {
    (form.database_type == "sqlite").then(|| {
        (
            form.name.text.trim().to_owned(),
            form.database.text.trim().to_owned(),
        )
    })
}

/// React's `handleTest` over the first-run seams: validate, then the
/// epoch-guarded probe thread. The failure arms cover the honest boundary
/// (non-SQLite), the validation failure and the probe's own verdict.
fn on_test(s: &mut Journey) {
    if s.manual_vm.testing {
        return;
    }
    s.manual_vm.begin_test();
    s.manual_form.test_ok.clear();
    s.manual_form.test_err.clear();
    if !validate(&mut s.manual_form) {
        s.manual_vm.test_failed();
        return;
    }
    let Some((name, path)) = probe_target(&s.manual_form) else {
        s.manual_form.test_err = t("onboarding.native.manualServerUnsupported").to_owned();
        s.manual_vm.test_failed();
        return;
    };
    let (Some(probe), Some(child)) = (s.probe.clone(), s.child.clone()) else {
        s.manual_form.test_err = t("onboarding.native.manualFailed").to_owned();
        s.manual_vm.test_failed();
        return;
    };
    s.probe_epoch = s.probe_epoch.wrapping_add(1);
    let epoch = s.probe_epoch;
    let spawned = std::thread::Builder::new()
        .name("onboarding-sqlite-probe".into())
        .spawn(move || {
            let result = probe(&name, &path);
            child.update(move |s: &mut Journey, _| {
                if s.probe_epoch != epoch || !s.manual_active() {
                    return;
                }
                match result {
                    Ok(proof) => {
                        s.manual_form.test_ok = "SQLite".to_owned();
                        s.manual_proof = Some((proof, name, path));
                        s.manual_vm.test_succeeded();
                    }
                    Err(()) => {
                        s.manual_form.test_err = t("onboarding.native.manualFailed").to_owned();
                        s.manual_vm.test_failed();
                    }
                }
            });
        });
    if spawned.is_err() {
        s.manual_form.test_err = t("onboarding.native.manualFailed").to_owned();
        s.manual_vm.test_failed();
    }
}

/// React's `form.onSave()`: validate, then the `SAVE_SUCCESS` dispatch (the
/// manual entry's single way forward). The durable write stays deferred to
/// the commit, so the proof must match the form — a drifted name/path
/// re-verifies first and a late failure keeps step 1.
fn on_save(s: &mut Journey) {
    if !s.manual_vm.tested {
        return; // the footer locks Save until a test passed
    }
    if !validate(&mut s.manual_form) {
        return;
    }
    let Some((name, path)) = probe_target(&s.manual_form) else {
        return; // tested implies SQLite; a type change re-locks Save first
    };
    if s.manual_proof
        .as_ref()
        .is_some_and(|(_, n, p)| n == &name && p == &path)
    {
        dispatch_save_success(s, name);
        return;
    }
    // The form drifted after the test: re-verify before the dispatch (the
    // deferred commit publishes the proof, so it must match the form).
    let (Some(probe), Some(child)) = (s.probe.clone(), s.child.clone()) else {
        s.manual_form.test_err = t("onboarding.native.manualFailed").to_owned();
        s.manual_vm.test_failed();
        return;
    };
    s.probe_epoch = s.probe_epoch.wrapping_add(1);
    let epoch = s.probe_epoch;
    let spawned = std::thread::Builder::new()
        .name("onboarding-sqlite-reverify".into())
        .spawn(move || {
            let result = probe(&name, &path);
            child.update(move |s: &mut Journey, _| {
                if s.probe_epoch != epoch || !s.manual_active() {
                    return;
                }
                match result {
                    Ok(proof) => {
                        s.manual_proof = Some((proof, name.clone(), path));
                        dispatch_save_success(s, name);
                    }
                    Err(()) => {
                        s.manual_form.test_err = t("onboarding.native.manualFailed").to_owned();
                        s.manual_vm.test_failed();
                    }
                }
            });
        });
    if spawned.is_err() {
        s.manual_form.test_err = t("onboarding.native.manualFailed").to_owned();
        s.manual_vm.test_failed();
    }
}

/// The `onAfterSave` → `onSaved(nameRef.current)` → `SAVE_SUCCESS` dispatch.
fn dispatch_save_success(s: &mut Journey, name: String) {
    s.state = wizard_reducer(
        &s.state,
        &WizardAction::SaveSuccess {
            connection_name: name,
        },
    );
}

/// The hook's `validate`, over the fields the T103 body renders: the host
/// and database are required (the file variant needs no host). An empty
/// name is not rejected here — React falls back to the unnamed label, and
/// the probe's own name gate answers it honestly.
fn validate(form: &mut FormBodyVm) -> bool {
    let mut ok = true;
    form.host_error.clear();
    form.port_error.clear();
    form.database_error.clear();
    if form.form_variant != FormVariant::File && form.host.text.trim().is_empty() {
        form.host_error = t("newConn.required").to_owned();
        ok = false;
    }
    if form.database.text.trim().is_empty() {
        form.database_error = t("newConn.required").to_owned();
        ok = false;
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::onboarding::wizard_state::WizardState;
    use crate::views::onboarding::{Entry, Step};

    fn manual_journey() -> Journey {
        Journey {
            state: WizardState {
                step: Step::S1,
                entry: Entry::Manual,
                ..WizardState::initial()
            },
            ..Journey::default()
        }
    }

    #[test]
    fn a_type_change_switches_the_variant_and_relocks_save() {
        let mut s = manual_journey();
        s.manual_form.name = TextEdit::new("My data".to_owned());
        s.manual_vm.tested = true;
        change_type(&mut s, "sqlite");
        assert_eq!(s.manual_form.database_type, "sqlite");
        assert_eq!(s.manual_form.form_variant, FormVariant::File);
        assert!(!s.manual_vm.tested, "a type change re-locks Save");
        assert!(s.manual_proof.is_none());
        assert!(
            !s.manual_form.advanced.supports_ssl,
            "sqlite has no ssl select"
        );
        // The stashed draft restores on the way back.
        change_type(&mut s, "postgresql");
        assert_eq!(s.manual_form.name.text, "My data");
        assert_eq!(s.manual_form.form_variant, FormVariant::Standard);
    }

    #[test]
    fn the_save_rejects_a_drifted_proof_by_reverifying() {
        let mut s = manual_journey();
        s.manual_vm.tested = true;
        s.manual_form.database_type = "sqlite".to_owned();
        s.manual_form.form_variant = FormVariant::File;
        s.manual_form.name = TextEdit::new("Named".to_owned());
        s.manual_form.database = TextEdit::new("/tmp/a.sqlite".to_owned());
        // The proof attests a different path — the save may not dispatch.
        s.manual_proof = Some((
            std::sync::Arc::new(()) as Proof,
            "Named".to_owned(),
            "/tmp/b.sqlite".to_owned(),
        ));
        // No probe port: the re-verify fails honestly and keeps step 1.
        on_save(&mut s);
        assert_eq!(s.state.step, Step::S1, "a failed re-verify keeps step 1");
        assert!(!s.manual_vm.tested);
        assert!(!s.manual_form.test_err.is_empty());
    }

    #[test]
    fn the_save_dispatches_when_the_proof_matches() {
        let mut s = manual_journey();
        s.manual_vm.tested = true;
        s.manual_form.database_type = "sqlite".to_owned();
        s.manual_form.form_variant = FormVariant::File;
        s.manual_form.name = TextEdit::new("Named".to_owned());
        s.manual_form.database = TextEdit::new("/tmp/a.sqlite".to_owned());
        s.manual_proof = Some((
            std::sync::Arc::new(()) as Proof,
            "Named".to_owned(),
            "/tmp/a.sqlite".to_owned(),
        ));
        on_save(&mut s);
        assert_eq!(
            s.state.step,
            Step::S2,
            "SAVE_SUCCESS advances to the AI step"
        );
        assert_eq!(s.state.connection_name.as_deref(), Some("Named"));
    }

    #[test]
    fn the_test_answers_the_honest_boundary_for_server_types() {
        let mut s = manual_journey();
        s.manual_form.database_type = "postgresql".to_owned();
        on_test(&mut s);
        assert!(!s.manual_vm.testing);
        assert_eq!(
            s.manual_vm.test_result,
            Some(crate::views::onboarding::steps::manual_connection_step::TestOutcome::Fail)
        );
        assert_eq!(
            s.manual_form.test_err,
            t("onboarding.native.manualServerUnsupported")
        );
    }
}
