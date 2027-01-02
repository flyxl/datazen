use rune::{El, TextEdit};

use crate::components::connection::connection_advanced_settings::{AdvancedAction, TunnelSource};
use crate::components::connection::connection_defaults::{
    db_meta, ConnectionMode, DatabaseFieldType, DatabaseTypeMeta,
};
use crate::components::connection::connection_form_body::{FormAction, FormBodyVm, FormVariant};
use crate::components::connection::file_connection_fields::{
    FileFieldsAction, FileFieldsEvent, FileFieldsOutput,
};
use crate::i18n::t;
use crate::views::onboarding::steps::manual_connection_step::{ManualConnectionStep, ManualStepVm};
use crate::views::onboarding::wizard_state::{wizard_reducer, WizardAction};

use super::{Journey, Proof};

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

pub(super) fn fresh_form() -> FormBodyVm {
    let mut form = FormBodyVm::default();
    form.is_window = true;
    form.advanced.is_window = true;
    refresh_type_derived(&mut form);
    form
}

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

pub(super) fn reset(s: &mut Journey) {
    s.manual_vm = ManualStepVm::default();
    s.manual_form = fresh_form();
    s.manual_snapshots.clear();
    s.manual_proof = None;
    s.probe_epoch = s.probe_epoch.wrapping_add(1);
}

pub(super) fn step(s: &Journey, dark: bool, content_width: f32, layer: &mut Vec<El>) -> El {
    ManualConnectionStep::<Journey>::new(&s.manual_vm, &s.manual_form)
        .available_width(content_width)
        .on_step(|s: &mut Journey| &mut s.manual_vm)
        .on_form_vm(|s: &mut Journey| &mut s.manual_form)
        .on_action(on_action)
        .on_file_fields(on_file_fields)
        .on_test(on_test)
        .on_save(on_save)
        .build(dark, layer)
}

fn on_action(s: &mut Journey, action: FormAction) {
    match action {
        FormAction::DatabaseType(value) => change_type(s, &value),
        FormAction::ClearStoredCredentials(value) => s.manual_form.clear_stored_credentials = value,
        FormAction::Advanced(action) => on_advanced(s, action),
    }
}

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

fn apply_file_event(s: &mut Journey, event: FileFieldsEvent) {
    for output in s.manual_form.file_fields.apply(event) {
        match output {
            FileFieldsOutput::SetDatabase(path) => {
                s.manual_form.database = TextEdit::new(path);
            }
        }
    }
}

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
        AdvancedAction::Group(value) => adv.group = value,
        AdvancedAction::TunnelSource(TunnelSource::None) => {
            adv.tunnel_source = TunnelSource::None;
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
        AdvancedAction::TunnelKind(kind) => {
            adv.tunnel_kind = kind;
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

fn probe_target(form: &FormBodyVm) -> Option<(String, String)> {
    (form.database_type == "sqlite").then(|| {
        (
            form.name.text.trim().to_owned(),
            form.database.text.trim().to_owned(),
        )
    })
}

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

fn on_save(s: &mut Journey) {
    if !s.manual_vm.tested {
        return;
    }
    if !validate(&mut s.manual_form) {
        return;
    }
    let Some((name, path)) = probe_target(&s.manual_form) else {
        return;
    };
    if s.manual_proof
        .as_ref()
        .is_some_and(|(_, n, p)| n == &name && p == &path)
    {
        dispatch_save_success(s, name);
        return;
    }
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

fn dispatch_save_success(s: &mut Journey, name: String) {
    s.state = wizard_reducer(
        &s.state,
        &WizardAction::SaveSuccess {
            connection_name: name,
        },
    );
}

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
        s.manual_proof = Some((
            std::sync::Arc::new(()) as Proof,
            "Named".to_owned(),
            "/tmp/b.sqlite".to_owned(),
        ));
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
