use rune::{col, row, text, ChromeInsets, El, ScrollSpec, TextStyle, Tx};

use crate::{
    components::status_bar::StatusBar,
    data_grid::scrollbars,
    i18n::t,
    native_transfer_state::{MigrationStep, NativeTool},
    state_def::AppState,
    ui::{
        kit::kit,
        theme::{app_theme, colors},
    },
};

use super::{
    history, wizard_chrome, wizard_database, wizard_endpoints, wizard_schema, wizard_sql_file,
    wizard_sync, wizard_sync_objects, wizard_transfer_views,
};
use MigrationStep::*;

pub(crate) use super::wizard_chrome::TITLEBAR_HEIGHT;

const TRANSFER: &[MigrationStep] = &[Endpoints, Setup, Objects, Mapping, Preview, Result];
const SCHEMA: &[MigrationStep] = &[Endpoints, Objects, Compare, Plan, Deploy];
const SYNC: &[MigrationStep] = &[Endpoints, Setup, Objects, Compare, Preview, Result];

pub(super) fn steps(tool: NativeTool) -> &'static [MigrationStep] {
    match tool {
        NativeTool::Transfer => TRANSFER,
        NativeTool::SchemaDiff => SCHEMA,
        NativeTool::SyncPreview => SYNC,
    }
}

pub(super) fn prefix(tool: NativeTool) -> &'static str {
    match tool {
        NativeTool::Transfer => "data-transfer",
        NativeTool::SchemaDiff => "schema-diff",
        NativeTool::SyncPreview => "data-sync",
    }
}

pub(super) fn step_name(step: MigrationStep) -> &'static str {
    match step {
        Endpoints => "endpoints",
        Setup => "setup",
        Objects => "objects",
        Mapping => "mapping",
        Compare => "compare",
        Plan => "plan",
        Deploy => "deploy",
        Preview => "preview",
        Result => "result",
    }
}

fn domain(tool: NativeTool) -> &'static str {
    match tool {
        NativeTool::Transfer => "transfer",
        NativeTool::SchemaDiff => "schemaDiff",
        NativeTool::SyncPreview => "sync",
    }
}

pub(super) fn title(tool: NativeTool) -> &'static str {
    t(match tool {
        NativeTool::Transfer => "common.dataTransfer",
        NativeTool::SchemaDiff => "common.schemaDiff",
        NativeTool::SyncPreview => "common.dataSyncTitle",
    })
}

pub(crate) fn view(
    state: &AppState,
    root: &'static str,
    viewport: Option<[f32; 4]>,
    insets: ChromeInsets,
    dark: bool,
) -> El {
    let native = &state.native_transfer;
    let tool = native.tool;
    let step = visible_step(state);
    let c = colors(dark);
    let width = viewport.map_or(1000.0, |rect| rect[2]);
    let (history_button, mut layer) =
        history::header_action(state, dark, viewport.map(|rect| rect[3]));
    let height = viewport.map_or(640.0, |rect| rect[3]);
    let content = body(state, step, dark, width, height, &mut layer);
    let fill_selection_error = tool == NativeTool::SchemaDiff && step == Objects;
    let content = if fill_selection_error {
        content.min_h(0.0).grow(1.0)
    } else {
        content
    };
    super::wizard_profiles::mount_error(state, dark, &mut layer);
    if tool == NativeTool::Transfer {
        super::wizard_transfer_dialogs::operation_error(state, dark, &mut layer);
    }
    if tool == NativeTool::SyncPreview {
        super::wizard_sync::mount_dialogs(state, dark, height, &mut layer);
    }
    super::limitations::mount(state, dark, &mut layer);
    let compact = matches!(step, Endpoints | Setup)
        || (tool == NativeTool::SchemaDiff && step == Objects)
        || (tool == NativeTool::Transfer && step == Result);
    let pad_y = if tool == NativeTool::Transfer {
        32.0
    } else {
        24.0
    };
    let mut inner = col()
        .key("migration-wizard-content")
        .w_full()
        .min_w(0.0)
        .max_w(if compact { 672.0 } else { 1152.0 })
        .px(24.0)
        .py(pad_y)
        .child(content);
    if fill_selection_error {
        inner = inner.h_full();
    }
    let scroll = col()
        .key("migration-wizard-scroll")
        .w_full()
        .min_h(0.0)
        .grow(1.0)
        .shrink()
        .items_center()
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(inner);
    let scroll = if tool == NativeTool::Transfer {
        scrollbars::overlay_vertical_panel::<AppState>(
            scroll,
            "migration-wizard-scroll",
            "migration-wizard-content",
            kit(dark),
        )
    } else {
        scrollbars::vertical_panel::<AppState>(
            scroll,
            "migration-wizard-scroll",
            "migration-wizard-content",
            kit(dark),
        )
    }
    .fill(c.surface)
    .radius(0.0);
    let status = match tool {
        NativeTool::Transfer => "",
        NativeTool::SchemaDiff => t("common.schemaDiff"),
        NativeTool::SyncPreview => t("common.dataSync"),
    };
    let footer = StatusBar::new(format!("{}-status-bar", prefix(tool)))
        .left(
            text(status)
                .font(TextStyle::new(12.0, 400.0).lh(16.0))
                .color(c.fg_secondary)
                .truncate(),
        )
        .build(dark)
        .fill(c.surface_alt);
    rune_kit::root(
        col()
            .key(root)
            .w_full()
            .h_full()
            .min_h(0.0)
            .fill(c.surface)
            .child(wizard_chrome::title_bar(tool, history_button, insets, dark))
            .children(wizard_sync::apply_job_status(state, dark))
            .child(wizard_chrome::stepper(tool, step, dark))
            .children(
                (tool == NativeTool::SchemaDiff)
                    .then(|| wizard_schema::job_status(state, step, dark))
                    .flatten(),
            )
            .child(scroll)
            .children(
                (tool == NativeTool::SyncPreview
                    && step == Preview
                    && native.formal_sync.comparison.is_some())
                .then(|| wizard_sync::action_bar(state, dark)),
            )
            .child(navigation(state, step, dark))
            .child(footer),
        layer,
    )
}

#[cfg(test)]
#[path = "wizard_geometry_tests.rs"]
mod geometry_tests;

#[cfg(test)]
#[path = "wizard_window_tests.rs"]
mod window_tests;

fn visible_step(state: &AppState) -> MigrationStep {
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

fn body(
    state: &AppState,
    step: MigrationStep,
    dark: bool,
    width: f32,
    height: f32,
    layer: &mut Vec<El>,
) -> El {
    let theme = app_theme(dark);
    let native = &state.native_transfer;
    let tool = native.tool;
    match step {
        Endpoints => wizard_endpoints::view(state, prefix(tool), dark, width, layer),
        Setup => setup(state, dark, layer),
        Objects if state.using_database_transfer() => wizard_database::objects(state, dark),
        Mapping if state.using_database_transfer() => {
            wizard_database::mapping(state, dark, width, layer)
        }
        Preview if state.using_database_transfer() => wizard_database::preview(state, dark, layer),
        Result if state.using_database_transfer() => wizard_database::result(state, dark),
        Objects if tool == NativeTool::Transfer => wizard_transfer_views::objects(state, dark),
        Objects if tool == NativeTool::SyncPreview => wizard_sync_objects::view(state, dark, layer),
        Mapping if tool == NativeTool::Transfer => {
            wizard_transfer_views::mapping(state, dark, width, layer)
        }
        Preview if tool == NativeTool::Transfer => {
            wizard_transfer_views::preview(state, dark, layer)
        }
        Result if tool == NativeTool::Transfer => wizard_transfer_views::result(state, dark, layer),
        Objects => objects(state, dark, width),
        Compare if tool == NativeTool::SchemaDiff => {
            wizard_schema::compare(state, dark, height - 238.0, width < 768.0)
        }
        Plan if tool == NativeTool::SchemaDiff => wizard_schema::plan(state, dark, height, layer),
        Deploy if tool == NativeTool::SchemaDiff => wizard_schema::deploy(state, dark, height),
        Compare
            if tool == NativeTool::SyncPreview
                && state.using_formal_sync()
                && native.sync_preview.is_none() =>
        {
            wizard_sync::compare(state, dark, height)
        }
        Preview if tool == NativeTool::SyncPreview && native.formal_sync.comparison.is_some() => {
            wizard_sync::preview(state, dark, height, layer)
        }
        Result if tool == NativeTool::SyncPreview => wizard_sync::result(state, dark),
        Compare | Preview if tool == NativeTool::SyncPreview => {
            super::sync_preview_content(card(dark), state, theme, dark, false)
        }
        _ => {
            let (page, overlays) = super::transfer_content(card(dark), state, theme, dark, false);
            layer.extend(overlays);
            page
        }
    }
}

pub(super) fn card(dark: bool) -> El {
    let c = colors(dark);
    col()
        .w_full()
        .min_w(0.0)
        .gap(12.0)
        .padding(16.0)
        .radius(12.0)
        .fill(c.surface_alt)
        .border(1.0, c.edge)
        .border_layout()
}

fn setup(state: &AppState, dark: bool, layer: &mut Vec<El>) -> El {
    let tool = state.native_transfer.tool;
    if tool == NativeTool::Transfer {
        return card(dark)
            .key("data-transfer-setup")
            .padding(24.0)
            .child(wizard_sql_file::mode(state, dark, layer));
    }
    wizard_sync::setup(state, dark, layer)
}

fn objects(state: &AppState, dark: bool, width: f32) -> El {
    use crate::views::schema_diff::schema_diff_objects_step::SchemaDiffObjectsStep;
    let draft = &state.native_transfer;
    let picks = draft.schema_table_picks();
    let loading = draft.source.loading || draft.target.loading;
    let tools = SchemaDiffObjectsStep::<AppState>::new(loading, &picks)
        .on_toggle(|state, name| state.toggle_schema_table(&name))
        .on_select_all(|state| state.select_all_schema_tables(true))
        .on_select_none(|state| state.select_all_schema_tables(false))
        .build(dark);
    col()
        .key("schema-diff-objects")
        .w_full()
        .gap(12.0)
        .child(tools)
        .children(
            state
                .desktop
                .supports_native_schema_deploy()
                .then(|| super::wizard_schema_objects::picker(state, dark, width < 1024.0)),
        )
        .children(draft.schema_error.as_ref().map(|_| col().grow(1.0)))
        .children(
            draft
                .schema_error
                .as_deref()
                .map(|error| text(error).color(colors(dark).danger).wrap().role("status")),
        )
}

fn back_key(tool: NativeTool) -> &'static str {
    match tool {
        NativeTool::Transfer => "data-transfer-back",
        NativeTool::SchemaDiff => "schema-diff-back",
        NativeTool::SyncPreview => "data-sync-back",
    }
}

fn next_key(tool: NativeTool) -> &'static str {
    match tool {
        NativeTool::Transfer => "data-transfer-next",
        NativeTool::SchemaDiff => "schema-diff-next",
        NativeTool::SyncPreview => "data-sync-next",
    }
}

fn navigation(state: &AppState, step: MigrationStep, dark: bool) -> El {
    type Action = fn(&mut AppState, &mut Tx);
    let native = &state.native_transfer;
    let tool = native.tool;
    let busy = native.running
        || native.reviewing.is_some()
        || native.previewing_sync
        || native.comparing_schema
        || native.history_reconciling
        || native.database_transfer.busy()
        || native.sql_file.busy()
        || native.profiles.busy()
        || native.schema_deployment.busy()
        || native.schema_objects.busy()
        || native.formal_sync.busy();
    let file = tool == NativeTool::Transfer && native.sql_file.active;
    let database = state.using_database_transfer();
    let ready = native.source.catalog.is_some() && native.target.catalog.is_some();
    let endpoints = if tool == NativeTool::SyncPreview {
        state.native_sync_endpoints_ready()
    } else {
        native
            .source
            .catalog
            .as_ref()
            .zip(native.target.catalog.as_ref())
            .is_some_and(|(source, target)| {
                (source.identity != target.identity
                    || (database && source.sql_scope != target.sql_scope)
                    || (tool == NativeTool::SchemaDiff && native.schema_endpoints().is_some()))
                    && (tool != NativeTool::Transfer || !target.read_only)
            })
    };
    let reconciliation_required = database && native.database_transfer.reconciliation_required;
    let back =
        (!busy && !reconciliation_required && step != Endpoints).then_some(go_back as Action);
    let next_key = next_key(tool);
    let next_caption_key = format!("{}.next", domain(tool));
    let next_caption = t(&next_caption_key);
    let (key, label, direction, next): (_, _, _, Option<Action>) = match (tool, step) {
        (NativeTool::Transfer, Mapping) => (
            next_key,
            next_caption,
            Some(true),
            (if file {
                native.source.catalog.as_ref().is_some_and(|catalog| {
                    let mappings = native.sql_file.table_mappings(catalog);
                    !mappings.is_empty()
                        && mappings.iter().all(|mapping| {
                            mapping
                                .columns
                                .as_ref()
                                .is_none_or(|columns| !columns.is_empty())
                        })
                })
            } else if database {
                state.database_transfer_request().is_ok()
            } else {
                !native.pairs.is_empty()
            })
            .then_some(go_next),
        ),
        (NativeTool::Transfer, Preview) => (
            "data-transfer-execute",
            t("transfer.execute"),
            None,
            (native.confirming.is_some() || (file && native.sql_file.review.is_some())
                || (database && native.database_transfer.review.is_some()))
                .then_some(open_transfer_confirm),
        ),
        (NativeTool::Transfer, Result) => (
            next_key,
            t("migration.verdict.rereview"),
            None,
            (!reconciliation_required).then_some(go_back),
        ),
        (NativeTool::SchemaDiff, Objects) => (
            "native-schema-compare",
            t("schemaDiff.next"),
            Some(true),
            Some(go_next),
        ),
        (NativeTool::SchemaDiff, Compare) => (
            next_key,
            next_caption,
            Some(true),
            (native.schema_tables.active.is_some() && state.desktop.supports_native_schema_deploy())
                .then_some(go_next),
        ),
        (NativeTool::SchemaDiff, Plan) => (
            next_key,
            next_caption,
            Some(true),
            native
                .schema_deployment
                .review
                .as_ref()
                .is_some()
                .then_some(go_next),
        ),
        (NativeTool::SchemaDiff, Deploy) => (
            "schema-diff-execute",
            t("schemaDiff.deploy"),
            None,
            state
                .schema_deploy_ready()
                .then_some(|state: &mut AppState, _: &mut Tx| state.deploy_schema_plan()),
        ),
        (NativeTool::SyncPreview, Objects) => (
            "native-sync-compare",
            t("sync.next"),
            Some(true),
            wizard_sync_objects::object_selected(state).then_some(go_next),
        ),
        (NativeTool::SyncPreview, Compare) => (
            next_key,
            next_caption,
            Some(true),
            (native.sync_preview.is_some() || !native.formal_sync.selected.is_empty())
                .then_some(go_next),
        ),
        (_, Endpoints | Setup) => (
            next_key,
            next_caption,
            Some(true),
            (if file {
                native.source.catalog.is_some() && native.sql_file.destination.is_some()
                    && (step != Setup || (native.sql_file.valid_batch_size().is_some()
                        && (native.profiles.transfer_options.write_mode
                            == datazen_ui_api::native_migration_profiles::TransferWriteMode::Insert
                            || native.profiles.transfer_options.confirmed_destructive)))
            } else {
                ready
                    && endpoints
                    && (tool != NativeTool::Transfer
                        || step != Setup
                        || (native.sql_file.valid_batch_size().is_some()
                            && (!database
                                || native.profiles.transfer_options.write_mode
                                    == datazen_ui_api::native_migration_profiles::TransferWriteMode::Insert
                                || native.profiles.transfer_options.confirmed_destructive)))
            })
            .then_some(go_next),
        ),
        (NativeTool::Transfer, Objects) => (
            next_key,
            next_caption,
            Some(true),
            (if database { wizard_database::object_selected(state) }
                else { wizard_transfer_views::object_selected(state) }).then_some(go_next),
        ),
        _ => (next_key, next_caption, Some(true), None),
    };
    let next = if busy { None } else { next };
    let mut next = if direction.is_none() {
        wizard_chrome::execute_button(key, label, None, dark, next)
    } else {
        wizard_chrome::nav_button(key, label, direction, true, dark, next)
    };
    if tool == NativeTool::SchemaDiff && direction.is_some() {
        next = next.px(18.0);
    }
    if tool == NativeTool::SyncPreview && direction.is_some() {
        next = next.px(18.175);
    }
    let cancel_transfer = (tool == NativeTool::Transfer
        && (step == Preview
            || (file && native.sql_file.running)
            || (database && native.database_transfer.running)))
        .then(|| {
            let action: Option<Action> = if native.sql_file.running {
                Some(|state, _| {
                    let _ = state.desktop.cancel_native_transfer_sql_file();
                })
            } else if database && native.database_transfer.running {
                (!native.database_transfer.cancellation_requested).then_some(
                    |state: &mut AppState, _: &mut Tx| {
                        state.cancel_database_transfer();
                    },
                )
            } else {
                (!busy).then_some(|state: &mut AppState, tx: &mut Tx| {
                    go_back(state, tx);
                    tx.focus("data-transfer-next", true);
                })
            };
            wizard_chrome::nav_button(
                "data-transfer-cancel",
                t("common.cancel"),
                None,
                false,
                dark,
                action,
            )
        });
    let mut back_button = wizard_chrome::nav_button(
        back_key(tool),
        t(&format!("{}.back", domain(tool))),
        Some(false),
        false,
        dark,
        back,
    );
    if tool == NativeTool::SchemaDiff {
        back_button = back_button.px(18.0);
    }
    if tool == NativeTool::SyncPreview {
        back_button = back_button.px(18.38);
    }
    row()
        .key(format!("{}-wizard-nav", prefix(tool)))
        .w_full()
        .min_h(61.0)
        .center_y()
        .justify_between()
        .px(24.0)
        .py(12.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], colors(dark).edge)
        .border_layout()
        .child(back_button)
        .child(
            row()
                .gap(8.0)
                .center_y()
                .children(cancel_transfer)
                .children(
                    (tool != NativeTool::SyncPreview || !matches!(step, Preview | Result))
                        .then_some(next),
                ),
        )
}

fn go_next(state: &mut AppState, tx: &mut Tx) {
    let tool = state.native_transfer.tool;
    let locale = state.builtin_language();
    match state.native_transfer.step {
        Endpoints => {
            state.native_transfer.step = if tool == NativeTool::SchemaDiff {
                Objects
            } else {
                Setup
            };
            if tool == NativeTool::SchemaDiff {
                state.load_schema_objects(None, false);
            }
        }
        Setup => {
            if tool == NativeTool::Transfer {
                if let Some(batch_size) = state.native_transfer.sql_file.valid_batch_size() {
                    state.native_transfer.profiles.transfer_options.batch_size = batch_size;
                }
            }
            state.native_transfer.step = Objects;
            if tool == NativeTool::SyncPreview
                && state.using_formal_sync()
                && state.native_transfer.sync_recovery_scope.is_none()
            {
                let tables = wizard_sync_objects::selected_mapping_candidates(state);
                state.inspect_formal_sync_mappings(tables);
            }
        }
        Objects => match tool {
            NativeTool::Transfer => {
                state.native_transfer.step = Mapping;
                if state.native_transfer.sql_file.active {
                    if let Some(source) = &state.native_transfer.source.catalog {
                        if let Some(name) = source
                            .tables
                            .iter()
                            .find(|name| state.native_transfer.sql_file.table_selected(name))
                        {
                            let name = name.clone();
                            state.choose_sql_file_mapping_table(&name);
                        }
                    }
                }
                if state.using_database_transfer() {
                    wizard_database::enter_mapping(state);
                } else if !state.native_transfer.sql_file.active
                    && !state.native_transfer.mapping.open
                {
                    state.native_transfer.toggle_mapping_editor();
                }
            }
            NativeTool::SchemaDiff => {
                let has_selected_tables =
                    !state.native_transfer.selected_schema_tables().is_empty();
                let has_selected_objects = state.native_transfer.schema_objects.has_selection();
                if state.native_transfer.schema_cross_dialect() && has_selected_objects {
                    state.native_transfer.schema_error = Some(
                        crate::i18n::with_language(locale, || {
                            t("schemaDiff.crossDialectObjectBlocked")
                        })
                        .to_owned(),
                    );
                    return;
                }
                if !has_selected_tables && !has_selected_objects {
                    state.native_transfer.schema_error = Some(
                        crate::i18n::with_language(locale, || t("schemaDiff.selectionRequired"))
                            .to_owned(),
                    );
                    return;
                }
                state.native_transfer.schema_error = None;
                state.invalidate_schema_plan();
                if has_selected_tables {
                    state.native_transfer.step = Compare;
                    state.compare_native_schema();
                    if let Some(table) = &state.native_transfer.schema_tables.active {
                        tx.focus(format!("schema-diff-table-row-{table}"), true);
                    }
                } else if state.native_transfer.schema_objects.has_selection() {
                    state.native_transfer.step = Plan;
                    state.prepare_schema_plan();
                }
            }
            NativeTool::SyncPreview => {
                if !wizard_sync_objects::object_selected(state) {
                    return;
                }
                state.native_transfer.step = Compare;
                if state.native_transfer.sync_recovery_scope.is_some() {
                    state.preview_native_sync();
                } else {
                    state.native_transfer.sync_preview = None;
                    let tables = wizard_sync_objects::selected_tables(state);
                    state.compare_formal_sync(tables);
                }
            }
        },
        Mapping => {
            if state.native_transfer.sql_file.active {
                state.review_transfer_sql_file();
            } else if state.using_database_transfer() {
                state.native_transfer.step = Preview;
                state.review_database_transfer(tx);
            } else {
                state.native_transfer.step = Preview;
                state.review_native_transfer();
            }
        }
        Compare if tool == NativeTool::SyncPreview => {
            state.native_transfer.step = Preview;
            state.preview_formal_sync();
        }
        Compare if tool == NativeTool::SchemaDiff => {
            state.native_transfer.step = Plan;
            state.prepare_schema_plan();
        }
        Plan if tool == NativeTool::SchemaDiff => {
            state.native_transfer.schema_deployment.confirmation = Default::default();
            state.native_transfer.step = Deploy;
        }
        _ => {}
    }
    tx.scroll_to_y("migration-wizard-scroll", 0.0);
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

fn open_transfer_confirm(state: &mut AppState, tx: &mut Tx) {
    let native = &state.native_transfer;
    if native.sql_file.active {
        if native.profiles.transfer_options.write_mode
            == datazen_ui_api::native_migration_profiles::TransferWriteMode::Insert
        {
            state.run_transfer_sql_file();
        } else {
            state.native_transfer.confirm_open = true;
        }
    } else if state.using_database_transfer() {
        state.execute_database_transfer(tx);
    } else {
        state.start_transfer();
    }
}
