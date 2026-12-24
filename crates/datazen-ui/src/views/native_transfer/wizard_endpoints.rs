use datazen_ui_api::native_transfer::TransferSide;
use datazen_ui_api::{resolve_action_note, ActivePairing, SyncPairingPath, TranslateFn};
use rune::{col, text, El, TextStyle};

use crate::{
    components::migration::migration_endpoints_bar::{
        EndpointOption, EndpointVm, EndpointsBarVm, EndpointsLayout, MigrationEndpointsBar,
    },
    i18n::t,
    native_transfer_state::NativeTool,
    state_def::AppState,
    ui::theme::colors,
};

use super::{wizard_profiles, wizard_sql_file};

pub(super) fn view(
    state: &AppState,
    prefix: &str,
    dark: bool,
    width: f32,
    layer: &mut Vec<El>,
) -> El {
    let transfer = &state.native_transfer;
    let is_transfer = transfer.tool == NativeTool::Transfer;
    let profiles = super::available_profiles(state);
    let file = is_transfer && transfer.sql_file.active;
    let is_sync = transfer.tool == NativeTool::SyncPreview;
    let labels = wizard_profiles::distinct_labels(
        profiles
            .iter()
            .map(|profile| profile.name.as_str())
            .collect(),
        is_transfer.then(|| t("common.selectConnection")),
    );
    let options: Vec<_> = profiles
        .iter()
        .zip(labels)
        .map(|(profile, label)| {
            EndpointOption::new(&profile.id, format!("{label} ({})", profile.engine))
        })
        .collect();
    let sync_source = transfer
        .source
        .active
        .as_ref()
        .and_then(|choice| {
            profiles
                .iter()
                .find(|profile| profile.id == choice.connection_id)
        })
        .filter(|_| is_sync);
    let supported_target = |engine: &str| {
        sync_source.is_none_or(|source| {
            state
                .desktop
                .supports_native_data_sync_pair(&source.engine, engine)
        })
    };
    let action_note = if is_sync {
        transfer
            .source
            .active
            .as_ref()
            .zip(transfer.target.active.as_ref())
            .and_then(|(source, target)| {
                let source = profiles
                    .iter()
                    .find(|profile| profile.id == source.connection_id)?;
                let target = profiles
                    .iter()
                    .find(|profile| profile.id == target.connection_id)?;
                let pairing = ActivePairing {
                    supported: state
                        .desktop
                        .supports_native_data_sync_pair(&source.engine, &target.engine),
                    path: SyncPairingPath::Direct,
                };
                let translate: &TranslateFn<'_> = &|key, _args| t(key).to_owned();
                resolve_action_note(Some(&pairing), false, translate)
            })
    } else {
        None
    };
    let target_options: Vec<_> = profiles
        .iter()
        .zip(&options)
        .map(|(profile, option)| option.clone().disabled(!supported_target(&profile.engine)))
        .collect();
    let endpoint = |side| {
        let endpoint = transfer.side(side);
        let connection_id = endpoint
            .active
            .as_ref()
            .map(|c| c.connection_id.clone())
            .unwrap_or_default();
        let catalog = endpoint.catalog.as_ref();
        let database = catalog.map(|c| {
            c.sql_scope
                .as_ref()
                .map_or("main", |scope| scope.database.as_str())
        });
        let schema = catalog.and_then(|catalog| catalog.sql_scope.as_ref()?.schema.as_deref());
        EndpointVm {
            options: if side == TransferSide::Target {
                target_options.clone()
            } else {
                options.clone()
            },
            session_error: endpoint.error.clone().or_else(|| {
                (side == TransferSide::Target
                    && target_options
                        .iter()
                        .any(|option| option.value == connection_id && option.disabled))
                .then(|| t("common.unsupportedPair").to_owned())
            }),
            connection_id,
            database: database.unwrap_or_default().to_owned(),
            databases: catalog
                .filter(|c| !c.scope_databases.is_empty())
                .map_or_else(
                    || database.into_iter().map(str::to_owned).collect(),
                    |c| c.scope_databases.clone(),
                ),
            schema: schema.unwrap_or_default().to_owned(),
            schemas: catalog.filter(|c| !c.scope_schemas.is_empty()).map_or_else(
                || schema.into_iter().map(str::to_owned).collect(),
                |c| c.scope_schemas.clone(),
            ),
            read_only_hint: (is_transfer || is_sync)
                && side == TransferSide::Target
                && catalog.is_some_and(|catalog| catalog.read_only),
        }
    };
    let (bar, overlays) = MigrationEndpointsBar::new(EndpointsBarVm {
        test_id_prefix: prefix.to_owned(),
        layout: EndpointsLayout::Grid,
        source: endpoint(TransferSide::Source),
        target: endpoint(TransferSide::Target),
        open: transfer.endpoint_picker,
        include_empty_connection_option: is_transfer,
        hide_database_until_connected: is_transfer,
        action_note,
        ..Default::default()
    })
    .stack_grid(width < 768.0)
    .source_only(file)
    .on_toggle(|s: &mut AppState, slot| {
        let open = &mut s.native_transfer.endpoint_picker;
        *open = if *open == Some(slot) {
            None
        } else {
            Some(slot)
        };
    })
    .on_close(|s| s.native_transfer.endpoint_picker = None)
    .on_source_change(|s, id| {
        if !s.native_transfer.profiles.busy() {
            s.choose_sql_file_source(id);
        }
    })
    .on_target_change(|s, id| {
        if !s.native_transfer.profiles.busy() {
            s.choose_migration_connection(TransferSide::Target, id);
        }
    })
    .on_source_database_change(|s, database| {
        s.choose_migration_namespace(TransferSide::Source, database, false)
    })
    .on_target_database_change(|s, database| {
        s.choose_migration_namespace(TransferSide::Target, database, false)
    })
    .on_source_schema_change(|s, schema| {
        s.choose_migration_namespace(TransferSide::Source, schema, true)
    })
    .on_target_schema_change(|s, schema| {
        s.choose_migration_namespace(TransferSide::Target, schema, true)
    })
    .build_inner(dark);
    layer.extend(overlays);

    let mut body = col().w_full().gap(16.0).min_w(0.0);
    if transfer.tool != NativeTool::SchemaDiff {
        body = body.child(wizard_profiles::view(state, prefix, dark, width, layer));
    }
    if is_transfer {
        body = body.child(wizard_sql_file::destination(state, dark));
    }
    if file {
        body = body.child(wizard_sql_file::fields(state, bar, dark, layer));
    } else {
        body = body.child(bar);
    }
    body.children(
        (transfer.source.loading || transfer.target.loading).then(|| {
            text(t("common.loading"))
                .role("status")
                .font(TextStyle::new(12.0, 400.0).lh(16.0))
                .color(colors(dark).fg_muted)
        }),
    )
}
