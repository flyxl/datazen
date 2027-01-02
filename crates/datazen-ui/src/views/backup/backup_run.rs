
#![allow(dead_code)]

use crate::i18n::t;
use crate::views::{BackupProgress, BackupProgressPhase, BackupWindowVm};

use super::backup_progress::{format_backup_progress, format_restore_progress, BackupLogPump};

fn done_progress() -> BackupProgress {
    BackupProgress {
        current: 0,
        total: 0,
        object_name: String::new(),
        phase: BackupProgressPhase::Done,
    }
}

fn apply_pump(vm: &mut BackupWindowVm, pump: &BackupLogPump) {
    vm.progress_log = pump.lines().to_vec();
}

pub fn begin_backup(vm: &mut BackupWindowVm, pump: &mut BackupLogPump) {
    vm.backing = true;
    vm.progress = None;
    pump.reset(vec![t("backup.progressPreparing").to_owned()]);
    apply_pump(vm, pump);
    vm.status_message = t("backup.progressPreparing").to_owned();
}

pub(crate) fn apply_host_backup_progress(
    vm: &mut BackupWindowVm,
    pump: &mut BackupLogPump,
    percent: u32,
) {
    let current = u64::from(percent);
    if current == 0
        || vm
            .progress
            .as_ref()
            .is_some_and(|previous| previous.current == current)
    {
        return;
    }
    let line = t("backup.inProgress");
    vm.progress = Some(BackupProgress {
        current,
        total: 100,
        object_name: String::new(),
        phase: BackupProgressPhase::Object,
    });
    vm.status_message = line.to_owned();
    pump.push(line);
    apply_pump(vm, pump);
}

pub fn apply_backup_progress(
    vm: &mut BackupWindowVm,
    pump: &mut BackupLogPump,
    payload: &BackupProgress,
) {
    let line = format_backup_progress(payload);
    vm.progress = Some(payload.clone());
    vm.status_message = line.clone();
    pump.push(&line);
    apply_pump(vm, pump);
}

pub fn finish_backup(vm: &mut BackupWindowVm, pump: &mut BackupLogPump, saved: bool) {
    if !saved {
        vm.status_message.clear();
        vm.progress = None;
        pump.reset(Vec::new());
        apply_pump(vm, pump);
    } else {
        vm.status_message = t("backup.success").to_owned();
        vm.progress = Some(done_progress());
        pump.push(&t("backup.success").to_owned());
        pump.flush();
        apply_pump(vm, pump);
    }
    vm.backing = false;
}

pub fn begin_restore(vm: &mut BackupWindowVm, pump: &mut BackupLogPump) {
    vm.backing = true;
    vm.progress = None;
    pump.reset(vec![t("backup.restoring").to_owned()]);
    apply_pump(vm, pump);
    vm.status_message = t("backup.restoring").to_owned();
}

pub fn apply_restore_progress(
    vm: &mut BackupWindowVm,
    pump: &mut BackupLogPump,
    payload: Option<&BackupProgress>,
    line: &str,
) {
    if let Some(payload) = payload {
        vm.progress = Some(payload.clone());
    }
    vm.status_message = line.to_owned();
    pump.push(line);
    apply_pump(vm, pump);
}

pub fn finish_restore(vm: &mut BackupWindowVm, pump: &mut BackupLogPump, executed: bool) {
    if !executed {
        pump.reset(Vec::new());
        apply_pump(vm, pump);
        vm.status_message.clear();
        vm.progress = None;
    } else {
        let done = t("backup.restoreSuccess").to_owned();
        pump.push(&done);
        pump.flush();
        apply_pump(vm, pump);
        vm.progress = Some(done_progress());
        vm.status_message = done;
    }
    vm.backing = false;
}

pub fn abort_restore_before_execute(vm: &mut BackupWindowVm) {
    vm.backing = false;
}

pub fn fail_run(vm: &mut BackupWindowVm, pump: &mut BackupLogPump, message: &str) {
    vm.status_message = message.to_owned();
    vm.progress = None;
    pump.push(message);
    pump.flush();
    apply_pump(vm, pump);
    vm.backing = false;
}

pub fn restore_progress_line(payload: &BackupProgress) -> String {
    format_restore_progress(payload)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::backup_progress::backup_progress_ratio;

    #[test]
    fn host_backup_progress_stays_indeterminate_until_reported() {
        let mut vm = BackupWindowVm::new(false);
        let mut pump = BackupLogPump::new();
        begin_backup(&mut vm, &mut pump);

        apply_host_backup_progress(&mut vm, &mut pump, 0);
        assert!(vm.progress.is_none());
        assert_eq!(vm.status_message, t("backup.progressPreparing"));

        apply_host_backup_progress(&mut vm, &mut pump, 30);
        assert_eq!(vm.progress.as_ref().map(backup_progress_ratio), Some(0.30));
        assert_eq!(vm.status_message, t("backup.inProgress"));

        apply_host_backup_progress(&mut vm, &mut pump, 30);
        assert_eq!(vm.progress_log.len(), 2);
        finish_backup(&mut vm, &mut pump, true);
        assert_eq!(vm.progress.as_ref().map(backup_progress_ratio), Some(1.0));
    }
}
