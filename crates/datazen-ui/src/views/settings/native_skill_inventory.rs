//! Read-only, per-mount preview. No implicit reading or persisted grant.
use super::{owns_model_settings, AppState, El, t};
use std::sync::mpsc::{Receiver, TryRecvError};

#[derive(Default)]
pub(super) struct Panel {
    epoch: Option<u64>, sequence: u64, picking: bool,
    pending: Option<Receiver<Result<Vec<String>, ()>>>,
    result: Option<Result<Vec<String>, ()>>,
}
fn active(s: &AppState) -> bool {
    owns_model_settings(s) && s.desktop.supports_native_skill_inventory()
        && s.native_ai_profiles.settings.is_some()
}
impl AppState {
    pub(crate) fn retire_native_skill_inventory(&mut self) -> bool {
        let panel = &mut self.native_ai_profiles.skills;
        if panel.epoch.take().is_none() { return false; }
        panel.picking = false; panel.pending = None; panel.result = None;
        true
    }
    pub(crate) fn poll_native_skill_inventory(&mut self, tx: &mut rune::Tx) -> bool {
        let on = active(self);
        if !on { return self.retire_native_skill_inventory(); }
        let panel = &mut self.native_ai_profiles.skills;
        if panel.epoch.is_none() {
            let Some(id) = panel.sequence.checked_add(1) else { return false; };
            panel.sequence = id; panel.epoch = Some(id); return true;
        }
        let Some(rx) = &panel.pending else { return false; };
        match rx.try_recv() {
            Err(TryRecvError::Empty) => { tx.wake_after(std::time::Duration::from_millis(50)); false }
            reply => { panel.result = Some(reply.unwrap_or(Err(()))); panel.pending = None; true }
        }
    }
}
pub(super) fn view(s: &AppState, dark: bool) -> Option<El> {
    if !active(s) { return None; }
    let panel = &s.native_ai_profiles.skills;
    let epoch = panel.epoch?;
    let mut button = rune_kit::Button::new(t("settings.ai.skills.inspectFolder"));
    if !panel.picking && panel.pending.is_none() {
        button = button.on_press_tx(move |s: &mut AppState, tx| {
            if !active(s) { return; }
            let p = &mut s.native_ai_profiles.skills;
            if p.epoch != Some(epoch) || p.picking || p.pending.is_some() {return;}
            p.picking = true;
            tx.open_folder(rune::FileDialogOptions{title:t("settings.ai.skills.inspectFolder").to_owned(),..Default::default()},move |s: &mut AppState,outcome,tx|{
                if !active(s) {return;}
                let p = &mut s.native_ai_profiles.skills;
                if p.epoch != Some(epoch) || !p.picking {return;}
                p.picking=false;
                match outcome {
                    Ok(None)=>{},
                    Err(_)=>p.result=Some(Err(())),
                    Ok(Some(path))=>{
                        p.result=None;
                        p.pending=s.desktop.begin_native_skill_inventory(path);
                        if p.pending.is_none(){p.result=Some(Err(()));}
                        tx.wake_after(std::time::Duration::from_millis(25));
                    }
                }
            });
        });
    }
    let mut el=rune::col().w_full().gap(6.).key("ai-skills-preview")
        .child(rune::text(t("settings.ai.skills.title")))
        .child(button.build(&crate::ui::kit::kit(dark)).key("ai-skills-choose-folder"));
    if panel.pending.is_some(){el=el.child(rune::text(t("settings.ai.skills.inspectPending")).key("ai-skills-loading"));}
    match &panel.result {
        Some(Err(()))=>el=el.child(rune::text(t("settings.ai.skills.inspectFailed")).key("ai-skills-unavailable")),
        Some(Ok(names)) if names.is_empty()=>el=el.child(rune::text(t("settings.ai.skills.empty")).key("ai-skills-empty")),
        Some(Ok(names))=>{for (i,n) in names.iter().enumerate(){el=el.child(rune::text(n.as_str()).key(format!("ai-skills-preview-row-{i}")));}},
        None=>{}
    }
    Some(el)
}
