//! Transfer selection, setup and review gates. Runtime geometry and the
//! destination controls are verified against the native migration wizard.

use datazen_ui::views::{DataTransferWindowVm, TransferPreviewVm, WizardStep, WriteMode};

fn conn(id: &str, db_type: &str) -> datazen_ui::views::TransferConnectionVm {
    datazen_ui::views::TransferConnectionVm {
        id: id.to_owned(),
        name: format!("n-{id}"),
        database_type: db_type.to_owned(),
        database: None,
        schema: None,
        read_only: false,
    }
}

fn base() -> DataTransferWindowVm {
    let mut vm = DataTransferWindowVm::default();
    vm.apply_connections_loaded(vec![conn("s", "mysql"), conn("t", "sqlite")]);
    vm.source_id = "s".to_owned();
    vm.target_id = "t".to_owned();
    vm.source_database = "sdb".to_owned();
    vm.target_database = "tdb".to_owned();
    vm
}

#[test]
fn the_experimental_pair_hint_is_attached_to_the_selectable_target() {
    let vm = base();
    let options = vm.target_options();
    assert_eq!(vm.source_conn().unwrap().id, "s");
    assert_eq!(vm.target_conn().unwrap().id, "t");
    let target = options.iter().find(|option| option.value == "t").unwrap();
    assert!(!target.disabled);
    assert_eq!(
        target.title.as_deref(),
        Some(datazen_ui::i18n::t("common.experimentalPairHint"))
    );
    assert!(vm.can_next());
}

#[test]
fn destructive_modes_require_confirmation_and_an_in_range_batch() {
    let mut vm = base();
    vm.step = WizardStep::Setup;
    assert!(vm.can_next());
    for mode in [WriteMode::TruncateInsert, WriteMode::DropCreateInsert] {
        vm.write_mode = mode;
        vm.confirmed_destructive = false;
        vm.batch_size_edit = "500".to_owned();
        assert!(!vm.can_next());
        vm.confirmed_destructive = true;
        assert!(vm.can_next());
        vm.batch_size_edit = "501".to_owned();
        assert!(!vm.can_next());
    }
}

#[test]
fn the_object_rows_carry_the_target_and_status() {
    let mut vm = base();
    vm.step = WizardStep::Objects;
    let row = datazen_ui::views::TransferTableRow {
        vm: datazen_ui::views::TransferTableVm {
            source_table: "src-t".to_owned(),
            target_table: "tgt-t".to_owned(),
            enabled: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let status = row.status();
    vm.apply_inspect_rows(vec![row]);
    assert_eq!(vm.tables.len(), 1);
    assert_eq!(vm.tables[0].source_table(), "src-t");
    assert_eq!(vm.tables[0].target_table(), "tgt-t");
    assert_eq!(vm.tables[0].status(), status);
    assert!(vm.can_next());
}

#[test]
fn execution_depends_on_the_review_and_target_permissions() {
    let mut vm = base();
    vm.step = WizardStep::Preview;
    vm.preview = Some(TransferPreviewVm {
        can_execute: false,
        ..Default::default()
    });
    assert!(!vm.can_execute());
    assert!(!vm.can_next());
    vm.preview.as_mut().unwrap().can_execute = true;
    assert!(vm.can_execute());
    vm.connections
        .iter_mut()
        .find(|c| c.id == "t")
        .unwrap()
        .read_only = true;
    assert!(vm.execute_read_only_blocked());
    assert!(!vm.can_execute());
}
