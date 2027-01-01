//! Local measurement of the whole-VM copy stage removed from Backup rendering.
//! This deliberately measures snapshot construction, not frame latency or RSS.

use datazen_ui::views::{
    BackupConnection, BackupWindow, BackupWindowEdits, BackupWindowVm, DatabaseInfo,
};
use std::{hint::black_box, mem::size_of, time::Instant};

fn collection_capacity(vm: &BackupWindowVm) -> usize {
    // Count these actual owned collection capacities only, not allocator
    // metadata, tree nodes, scalar VM strings or any subsequent UI elements.
    vm.connections.capacity() * size_of::<BackupConnection>()
        + vm.connections
            .iter()
            .map(|c| {
                [&c.id, &c.name, &c.database_type]
                    .into_iter()
                    .map(String::capacity)
                    .sum::<usize>()
                    + [&c.host, &c.database, &c.group, &c.last_connected_at]
                        .into_iter()
                        .flatten()
                        .map(String::capacity)
                        .sum::<usize>()
            })
            .sum::<usize>()
        + vm.groups.capacity() * size_of::<String>()
        + vm.groups.iter().map(String::capacity).sum::<usize>()
        + vm.databases.capacity() * size_of::<DatabaseInfo>()
        + vm.databases
            .iter()
            .map(|db| db.name.capacity())
            .sum::<usize>()
        + vm.progress_log.capacity() * size_of::<String>()
        + vm.progress_log.iter().map(String::capacity).sum::<usize>()
}

#[test]
#[ignore = "local snapshot-copy measurement; not a CI timing gate"]
fn measure_backup_snapshot_copy_stage() {
    let mut vm = BackupWindowVm::new(false);
    vm.connections = (0..200)
        .map(|i| BackupConnection {
            id: format!("fixture-{i}"),
            name: format!("fixture connection {i}"),
            database_type: "sqlite".into(),
            database: Some(format!("db-{i}")),
            group: Some("fixture".into()),
            ..BackupConnection::default()
        })
        .collect();
    vm.groups = vec!["fixture".into()];
    vm.databases = (0..500)
        .map(|i| DatabaseInfo {
            name: format!("fixture-db-{i}"),
        })
        .collect();
    vm.progress_log = (0..10_000)
        .map(|i| format!("Synthetic backup log line {i}: fixture progress in this local test."))
        .collect();
    let mut edits = BackupWindowEdits::new(&vm);
    edits.search_conn.replace_text("fixture 2");
    edits.search_db.replace_text("db-2");

    // Reproduce exactly the former two clone passes: caller's owned VM and
    // builder's second copy for the three overlaid text fields.
    let clone_stage = || {
        let owned = vm.clone();
        let mut frame = owned.clone();
        frame.file_name = edits.file_name.text.clone();
        frame.search_conn = edits.search_conn.text.clone();
        frame.search_db = edits.search_db.text.clone();
        (owned, frame)
    };
    let (owned, frame) = clone_stage();
    let old_bytes = collection_capacity(&owned) + collection_capacity(&frame);
    assert_eq!(owned.progress_log, vm.progress_log);
    assert_eq!(frame.progress_log, vm.progress_log);
    assert_eq!(frame.search_db, edits.search_db.text);
    assert!(old_bytes > 1_000_000);
    drop((owned, frame));

    let mut old_ns = Vec::new();
    let mut borrowed_ns = Vec::new();
    for _ in 0..25 {
        // Alternating the two stages avoids assigning all warmup to one side.
        let start = Instant::now();
        black_box(clone_stage());
        old_ns.push(start.elapsed().as_nanos());

        let start = Instant::now();
        black_box(BackupWindow::<()>::new(&vm, &edits));
        borrowed_ns.push(start.elapsed().as_nanos());
    }
    old_ns.sort_unstable();
    borrowed_ns.sort_unstable();
    println!(
        "connections={} databases={} log_lines={} whole_vm_copies=2->0 collection_buffer_bytes={} -> 0 old_copy_stage_median_ns={} borrowed_builder_setup_median_ns={}",
        vm.connections.len(),
        vm.databases.len(),
        vm.progress_log.len(),
        old_bytes,
        old_ns[old_ns.len() / 2],
        borrowed_ns[borrowed_ns.len() / 2],
    );
}
