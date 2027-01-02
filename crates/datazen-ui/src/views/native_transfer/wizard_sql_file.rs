use crate::ui::layout::Flexible;
use crate::ui::typography::styled_text;
use datazen_ui_api::native_migration_profiles::TransferWriteMode;
use datazen_ui_api::native_transfer::{
    NativeSqlFileCompression as Compression, NativeSqlFileEncoding as Encoding,
    NativeSqlFileMode as Mode,
};
use rune::{col, row, El, TextEdit, TextStyle, Tx};

use crate::{
    i18n::t,
    native_transfer_sql_file::SqlFileSelect,
    state_def::AppState,
    ui::{dialog::focused_enter, field::TextField, kit::kit, select::Select, theme::colors},
};

use super::wizard_chrome::nav_button;

pub(super) fn destination(state: &AppState, dark: bool) -> El {
    let form = &state.tools.native_transfer.sql_file;
    let ready = !form.busy() && !state.tools.native_transfer.profiles.busy();
    let file_title = if form.destination.is_some() && form.active {
        "transfer.destination.sqlFileSelected"
    } else {
        "transfer.destination.sqlFile"
    };
    let c = colors(dark);
    crate::ui::layout::full_row("data-transfer-destination")
        .gap(8.0)
        .padding(8.0)
        .radius(12.0)
        .fill(c.surface_alt)
        .border(1.0, c.edge)
        .border_layout()
        .child(nav_button(
            "data-transfer-destination-database",
            t("transfer.destination.database"),
            None,
            !form.active,
            dark,
            ready.then_some(AppState::select_transfer_database),
        ))
        .child(nav_button(
            "data-transfer-destination-sql-file",
            t(file_title),
            None,
            form.active,
            dark,
            (ready && state.desktop.supports_native_transfer_sql_file())
                .then_some(AppState::choose_transfer_sql_file),
        ))
}

pub(super) fn fields(state: &AppState, source: El, dark: bool, layer: &mut Vec<El>) -> El {
    let form = &state.tools.native_transfer.sql_file;
    let engine = state
        .tools.native_transfer
        .source
        .catalog
        .as_ref()
        .and_then(|catalog| {
            catalog
                .sql_scope
                .as_ref()
                .map(|scope| scope.engine.as_str())
        })
        .unwrap_or("SQLite");
    let source_label = t("transfer.destination.sourceDialect").replace("{dialect}", engine);
    let dialect_ids: Vec<_> = std::iter::once(String::new())
        .chain(
            state
                .desktop
                .native_transfer_sql_dialects()
                .into_iter()
                .filter(|id| id != engine),
        )
        .collect();
    let labels: Vec<_> = std::iter::once(source_label.clone())
        .chain(
            dialect_ids
                .iter()
                .skip(1)
                .map(|id| crate::database_types::db_label(id)),
        )
        .collect();
    let names: Vec<_> = labels.iter().map(String::as_str).collect();
    let dialects: Vec<_> = dialect_ids.iter().map(String::as_str).collect();
    let selected = dialect_ids
        .iter()
        .position(|id| Some(id.as_str()) == form.dialect.as_deref())
        .unwrap_or(0);
    let encodings = [
        t("transfer.destination.sqlEncodingUtf8"),
        t("transfer.destination.sqlEncodingUtf8Bom"),
        t("transfer.destination.sqlEncodingUtf16Le"),
        t("transfer.destination.sqlEncodingUtf16Be"),
    ];
    let formats = [
        t("transfer.destination.sqlCompressionNone"),
        t("transfer.destination.sqlCompressionGzip"),
    ];
    let label = |key| {
        styled_text(
            t(key),
            TextStyle::new(13.0, 500.0).lh(18.0),
            colors(dark).fg,
        )
    };
    let display = form.destination.as_ref().map_or_else(
        || t("transfer.destination.chooseHint").to_owned(),
        |destination| destination.display_name.clone(),
    );
    super::wizard_chrome::card(dark)
        .key("data-transfer-sql-file-endpoints")
        .child(label("transfer.destination.sourceDatabase"))
        .child(source)
        .child(label("transfer.destination.sqlDialect"))
        .child(select(
            state,
            layer,
            dark,
            SqlFileSelect::Dialect,
            &names,
            &dialects,
            Some(names[selected]),
        ))
        .child(note(t("transfer.destination.sqlDialectHint"), dark))
        .child(label("transfer.destination.sqlEncoding"))
        .child(select(
            state,
            layer,
            dark,
            SqlFileSelect::Encoding,
            &encodings,
            &["utf8", "utf8Bom", "utf16Le", "utf16Be"],
            Some(
                encodings[match form.encoding {
                    Encoding::Utf8 => 0,
                    Encoding::Utf8Bom => 1,
                    Encoding::Utf16Le => 2,
                    Encoding::Utf16Be => 3,
                }],
            ),
        ))
        .child(label("transfer.destination.sqlCompression"))
        .child(select(
            state,
            layer,
            dark,
            SqlFileSelect::Compression,
            &formats,
            &["none", "gzip"],
            Some(formats[usize::from(form.compression == Compression::Gzip)]),
        ))
        .child(
            row()
                .w_full()
                .gap(12.0)
                .child(
                    col()
                        .w(0.0)
                        .grow(1.0)
                        .gap(4.0)
                        .child(label("transfer.destination.targetDatabase"))
                        .child(field(
                            "data-transfer-sql-file-target-database",
                            &form.database,
                            t("transfer.destination.targetDatabasePlaceholder"),
                            dark,
                            |s| &mut s.tools.native_transfer.sql_file.database,
                        )),
                )
                .child(
                    col()
                        .w(0.0)
                        .grow(1.0)
                        .gap(4.0)
                        .child(label("transfer.destination.targetSchema"))
                        .child(field(
                            "data-transfer-sql-file-target-schema",
                            &form.schema,
                            t("transfer.destination.targetSchemaPlaceholder"),
                            dark,
                            |s| &mut s.tools.native_transfer.sql_file.schema,
                        )),
                ),
        )
        .child(note(t("transfer.destination.targetScopeHint"), dark))
        .child(note(&display, dark).key("data-transfer-sql-file-destination-name"))
        .children(error(state, dark))
}

fn select(
    state: &AppState,
    layer: &mut Vec<El>,
    dark: bool,
    control: SqlFileSelect,
    labels: &[&str],
    values: &[&str],
    current: Option<&str>,
) -> El {
    let (key, label) = match control {
        SqlFileSelect::WriteMode => ("data-transfer-write-mode", "transfer.writeMode.label"),
        SqlFileSelect::Dialect => (
            "data-transfer-sql-file-dialect",
            "transfer.destination.sqlDialect",
        ),
        SqlFileSelect::Encoding => (
            "data-transfer-sql-file-encoding",
            "transfer.destination.sqlEncoding",
        ),
        SqlFileSelect::Compression => (
            "data-transfer-sql-file-compression",
            "transfer.destination.sqlCompression",
        ),
    };
    Select::new(key, labels)
        .values(values)
        .current(current)
        .label(t(label))
        .open(state.tools.native_transfer.sql_file.select == Some(control))
        .on_toggle(move |s: &mut AppState| {
            let form = &mut s.tools.native_transfer.sql_file;
            form.select = (form.select != Some(control)).then_some(control);
        })
        .on_close(|s: &mut AppState| s.tools.native_transfer.sql_file.select = None)
        .on_choose(move |s: &mut AppState, value, _| {
            let form = &mut s.tools.native_transfer.sql_file;
            form.select = None;
            match control {
                SqlFileSelect::WriteMode => {
                    let options = &mut s.tools.native_transfer.profiles.transfer_options;
                    options.write_mode = match value {
                        "truncateInsert" => TransferWriteMode::TruncateInsert,
                        "dropCreateInsert" => TransferWriteMode::DropCreateInsert,
                        _ => TransferWriteMode::Insert,
                    };
                    options.confirmed_destructive = false;
                }

                SqlFileSelect::Dialect => {
                    form.dialect = (!value.is_empty()).then(|| value.to_owned())
                }
                SqlFileSelect::Encoding => {
                    form.encoding = match value {
                        "utf8Bom" => Encoding::Utf8Bom,
                        "utf16Le" => Encoding::Utf16Le,
                        "utf16Be" => Encoding::Utf16Be,
                        _ => Encoding::Utf8,
                    }
                }
                SqlFileSelect::Compression => {
                    let compression = if value == "gzip" {
                        Compression::Gzip
                    } else {
                        Compression::None
                    };
                    if form.compression != compression {
                        form.compression = compression;
                        form.destination = None;
                    }
                }
            }
            s.desktop.discard_native_transfer_sql_file_review();
        })
        .build(kit(dark), layer)
        .h(36.0)
}

fn field(
    key: &str,
    edit: &TextEdit,
    placeholder: &str,
    dark: bool,
    projection: fn(&mut AppState) -> &mut TextEdit,
) -> El {
    TextField::standard(key, edit)
        .height(36.0)
        .pad_x(10.0)
        .placeholder(placeholder)
        .on_edit(projection)
        .build(dark)
}

pub(super) fn mode(state: &AppState, dark: bool, layer: &mut Vec<El>) -> El {
    let form = &state.tools.native_transfer.sql_file;
    let database = state.using_database_transfer();
    let mode_before = state.tools.native_transfer.profiles.transfer_options.mode;
    let mut rows = col()
        .w_full()
        .gap(8.0)
        .child(note(t("transfer.setup.modeSection"), dark));
    let c = colors(dark);
    let choices = [
        (
            Mode::Data,
            "data-transfer-mode-data",
            "common.dataOnly",
            "transfer.mode.dataHint",
        ),
        (
            Mode::Structure,
            "data-transfer-mode-structure",
            "common.structureOnly",
            "transfer.mode.structureHint",
        ),
        (
            Mode::StructureAndData,
            "data-transfer-mode-both",
            "transfer.mode.both",
            "transfer.mode.bothHint",
        ),
    ];
    for (mode, id, label, description) in choices {
        let selected = mode
            == if form.active {
                form.mode
            } else if database {
                mode_before
            } else {
                Mode::Data
            };
        let select = move |s: &mut AppState| {
            if s.tools.native_transfer.sql_file.active {
                s.tools.native_transfer.sql_file.mode = mode;
            } else if s.using_database_transfer() {
                let state = &mut s.tools.native_transfer;
                let options = &mut state.profiles.transfer_options;
                if options.mode != mode {
                    options.mode = mode;
                    if mode == Mode::Structure {
                        options.write_mode = TransferWriteMode::Insert;
                        options.confirmed_destructive = false;
                    }
                    state.database_transfer = Default::default();
                }
            }
        };
        let item = rune_kit::RadioItem::new(t(label), selected)
            .description(t(description))
            .disabled(!form.active && !database && !selected)
            .on_select(select)
            .build(kit(dark))
            .key(id)
            .w_full()
            .min_h(66.0)
            .px(16.0)
            .py(12.0)
            .radius(12.0)
            .fill(c.surface)
            .border(
                if selected { 2.0 } else { 1.0 },
                if selected { c.accent } else { c.edge },
            )
            .border_layout();
        rows = rows.child(focused_enter(
            item,
            id.to_owned(),
            move |s: &mut AppState, _: &mut Tx| select(s),
        ));
    }
    let draft = &state.tools.native_transfer.profiles.transfer_options;
    let modes = [
        t("transfer.writeMode.insert"),
        t("transfer.writeMode.truncateInsert"),
        t("transfer.writeMode.dropCreate"),
    ];
    let mode = if form.active || (database && mode_before != Mode::Structure) {
        let current = match draft.write_mode {
            TransferWriteMode::Insert => 0,
            TransferWriteMode::TruncateInsert => 1,
            TransferWriteMode::DropCreateInsert => 2,
        };
        select(
            state,
            layer,
            dark,
            SqlFileSelect::WriteMode,
            &modes,
            &["insert", "truncateInsert", "dropCreateInsert"],
            Some(modes[current]),
        )
    } else {
        Select::new("data-transfer-write-mode", &modes[..1])
            .current(Some(modes[0]))
            .disabled(true)
            .build(kit(dark), layer)
            .h(36.0)
    };
    let batch = TextField::standard("data-transfer-batch-size", &form.batch_size)
        .height(36.0)
        .pad_x(10.0)
        .label(t("transfer.batchSize"))
        .on_edit(|s: &mut AppState| &mut s.tools.native_transfer.sql_file.batch_size)
        .build(dark);
    let options = col()
        .mt(16.0)
        .pt(16.0)
        .gap(12.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], c.edge)
        .child(note(
            &t("transfer.setup.optionsSection").to_uppercase(),
            dark,
        ))
        .children(
            ((form.active || database)
                && (if form.active { form.mode } else { mode_before } != Mode::Data
                    || draft.write_mode == TransferWriteMode::DropCreateInsert))
                .then(|| {
                    row()
                        .fit_width()
                        .gap(8.0)
                        .items_start()
                        .padding(8.0)
                        .radius(5.0)
                        .border(1.0, kit(dark).c.warning.border)
                        .child(
                            crate::ui::toggle::Checkbox::new(
                                "data-transfer-use-target-default-collation",
                                draft.use_target_default_collation,
                            )
                            .on_toggle(|s: &mut AppState| {
                                let draft = &mut s.tools.native_transfer.profiles.transfer_options;
                                draft.use_target_default_collation =
                                    !draft.use_target_default_collation;
                            })
                            .build(kit(dark))
                            .label(t("transfer.mapping.targetDefaultCollation")),
                        )
                        .child(
                            col()
                                .w(0.0)
                                .flex_width()
                                .child(
                                    note(t("transfer.mapping.targetDefaultCollation"), dark).wrap(),
                                )
                                .child(
                                    note(t("transfer.mapping.targetDefaultCollationHint"), dark)
                                        .wrap(),
                                ),
                        )
                }),
        )
        .child(
            col()
                .gap(4.0)
                .child(note(t("transfer.writeMode.label"), dark))
                .child(mode),
        )
        .children(
            ((form.active || database) && draft.write_mode != TransferWriteMode::Insert).then(
                || {
                    crate::ui::toggle::Checkbox::new(
                        "data-transfer-destructive-confirm",
                        draft.confirmed_destructive,
                    )
                    .label(t("transfer.destructiveConfirm"))
                    .on_toggle(|s: &mut AppState| {
                        let draft = &mut s.tools.native_transfer.profiles.transfer_options;
                        draft.confirmed_destructive = !draft.confirmed_destructive;
                    })
                    .build(kit(dark))
                },
            ),
        )
        .child(
            col()
                .gap(4.0)
                .child(note(t("transfer.batchSize"), dark))
                .child(batch),
        )
        .children((form.valid_batch_size().is_none()).then(|| {
            note(t("transfer.batchSizeLimit"), dark)
                .color(c.danger)
                .key("data-transfer-batch-size-error")
        }))
        .child(note(t("transfer.resumeCapabilityHint"), dark))
        .child(
            crate::ui::toggle::Checkbox::new("data-transfer-stop-on-error", draft.stop_on_error)
                .label(t("transfer.stopOnError"))
                .on_toggle(|s: &mut AppState| {
                    let draft = &mut s.tools.native_transfer.profiles.transfer_options;
                    draft.stop_on_error = !draft.stop_on_error;
                })
                .build(kit(dark)),
        );
    rows.child(options)
}

pub(super) fn error(state: &AppState, dark: bool) -> Option<El> {
    state
        .tools.native_transfer
        .sql_file
        .error
        .as_deref()
        .map(|error| {
            note(error, dark)
                .color(colors(dark).danger)
                .role("status")
                .key("data-transfer-sql-file-error")
        })
}

fn note(message: &str, dark: bool) -> El {
    styled_text(message, crate::ui::typography::SMALL, colors(dark).fg_muted).wrap()
}
