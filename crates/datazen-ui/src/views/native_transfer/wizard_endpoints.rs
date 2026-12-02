use datazen_ui_api::native_transfer::TransferSide;
use rune::{El, TextStyle, col, text};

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
        .map(|(profile, label)| EndpointOption::new(&profile.id, label))
        .collect();
    let endpoint = |side| {
        let state = transfer.side(side);
        let connection_id = state
            .active
            .as_ref()
            .map(|c| c.connection_id.clone())
            .unwrap_or_default();
        let catalog = state.catalog.as_ref();
        let database = catalog.map(|c| {
            c.sql_scope
                .as_ref()
                .map_or("main", |scope| scope.database.as_str())
        });
        EndpointVm {
            connection_id,
            options: options.clone(),
            database: database.unwrap_or_default().to_owned(),
            databases: database.into_iter().map(str::to_owned).collect(),
            session_error: state.error.clone(),
            read_only_hint: is_transfer
                && side == TransferSide::Target
                && catalog.is_some_and(|catalog| catalog.read_only),
            ..Default::default()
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
    .on_source_database_change(|s, _| s.native_transfer.endpoint_picker = None)
    .on_target_database_change(|s, _| s.native_transfer.endpoint_picker = None)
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
