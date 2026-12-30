//! Navigation metadata shared by the Tools page and its detached windows.
//! The tool key, localization domain and host operation are distinct identities.
use crate::{
    native_transfer_state::{MigrationStep, NativeTool},
    AppState,
};
use datazen_ui_api::native_transfer::MigrationOperation;
use rune::Tx;
use MigrationStep::*;

pub(super) struct Wizard {
    pub prefix: &'static str,
    pub domain: &'static str,
    pub title: &'static str,
    pub steps: &'static [MigrationStep],
    pub next: &'static str,
    pub back: &'static str,
    pub operation: MigrationOperation,
    pub launcher: &'static str,
    pub caption: &'static str,
}

impl NativeTool {
    pub(super) fn wizard(self) -> &'static Wizard {
        // The same prefix identifies the forward/back buttons for keyboard
        // navigation, the progress strip and the endpoint pickers.
        macro_rules! wizard {
            ($prefix:literal, $domain:literal, $title:literal, $operation:ident,
             $launcher:literal, $caption:literal, [$($step:ident),+]) => {
                &Wizard {
                    prefix:$prefix, domain:$domain, title:$title,
                    steps:&[$($step),+],
                    next:concat!($prefix,"-next"), back:concat!($prefix,"-back"),
                    operation: MigrationOperation::$operation,
                    launcher: $launcher, caption:$caption,
                }
            }
        }
        match self {
            Self::Transfer => wizard!(
                "data-transfer",
                "transfer",
                "common.dataTransfer",
                DataTransfer,
                "native-tool-transfer",
                "Data Transfer",
                [Endpoints, Setup, Objects, Mapping, Preview, Result]
            ),
            Self::SchemaDiff => wizard!(
                "schema-diff",
                "schemaDiff",
                "common.schemaDiff",
                SchemaDiff,
                "native-tool-schema-diff",
                "Schema Diff",
                [Endpoints, Objects, Compare, Plan, Deploy]
            ),
            Self::SyncPreview => wizard!(
                "data-sync",
                "sync",
                "common.dataSyncTitle",
                DataSync,
                "native-tool-data-sync",
                "Data Sync",
                [Endpoints, Setup, Objects, Compare, Preview, Result]
            ),
        }
    }
}

pub(super) fn visible_step(state: &AppState) -> MigrationStep {
    let native = &state.native_transfer;
    if native.tool != NativeTool::Transfer
        || native.sql_file.active
        || state.using_database_transfer()
    {
        return native.step;
    }
    if native.running || native.inserted.is_some() {
        Result
    } else if native.confirming.is_some() || native.reviewing.is_some() {
        Preview
    } else {
        native.step
    }
}

pub(super) fn go_back(state: &mut AppState, tx: &mut Tx) {
    if state.using_database_transfer()
        && state
            .native_transfer
            .database_transfer
            .reconciliation_required
    {
        return;
    }
    let tool = state.native_transfer.tool;
    let step = visible_step(state);
    if tool == NativeTool::Transfer && matches!(step, Preview | Result) {
        if state.native_transfer.sql_file.active {
            state.native_transfer.sql_file.invalidate();
            state.desktop.discard_native_transfer_sql_file_review();
        } else {
            state.cancel_transfer_confirmation();
        }
        state.native_transfer.inserted = None;
    }
    state.native_transfer.step = match step {
        Setup => Endpoints,
        Objects => {
            if tool == NativeTool::SchemaDiff {
                Endpoints
            } else {
                Setup
            }
        }
        Mapping | Compare => Objects,
        Plan if tool == NativeTool::SchemaDiff
            && state.native_transfer.selected_schema_tables().is_empty() =>
        {
            Objects
        }
        Plan => Compare,
        Deploy => Plan,
        Preview | Result if tool == NativeTool::Transfer => Mapping,
        Preview => Compare,
        Result => Objects,
        _ => Endpoints,
    };
    if tool == NativeTool::Transfer
        && matches!(state.native_transfer.step, Objects | Setup | Endpoints)
    {
        if state.native_transfer.mapping.open {
            state.native_transfer.toggle_mapping_editor();
        }
    }
    if tool == NativeTool::SchemaDiff {
        match state.native_transfer.step {
            Objects => tx.focus("native-schema-compare", true),
            Compare => {
                if let Some(table) = &state.native_transfer.schema_tables.active {
                    tx.focus(format!("schema-diff-table-row-{table}"), true);
                }
            }
            Plan => tx.focus("schema-diff-next", true),
            _ => {}
        }
    }
    tx.scroll_to_y("migration-wizard-scroll", 0.0);
}
