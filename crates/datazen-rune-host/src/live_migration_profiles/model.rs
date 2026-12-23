use chrono::{DateTime, SecondsFormat, Utc};
use datazen::migration::{
    data_sync as sync, data_transfer as transfer, schema_diff::SchemaDiffProfile,
};
use datazen_ui_api::{
    native_migration_profiles as api,
    native_transfer::{NativeSqlFileCompression, NativeSqlFileEncoding, NativeSqlFileMode},
};
use serde_json::Value;

pub(super) enum StoredProfile {
    Transfer(transfer::TransferProfile),
    Sync(sync::profile::SyncProfile),
    Schema(SchemaDiffProfile),
}

impl StoredProfile {
    pub(super) fn decode(kind: api::Kind, value: &Value) -> Result<Self, api::Error> {
        match kind {
            api::Kind::Transfer => {
                let profile: transfer::TransferProfile =
                    serde_json::from_value(value.clone()).map_err(|_| api::Error::Unreadable)?;
                profile.validate().map_err(|_| api::Error::Unreadable)?;
                Ok(Self::Transfer(profile))
            }
            api::Kind::Sync => {
                let profile: sync::profile::SyncProfile =
                    serde_json::from_value(value.clone()).map_err(|_| api::Error::Unreadable)?;
                profile.validate().map_err(|_| api::Error::Unreadable)?;
                Ok(Self::Sync(profile))
            }
            api::Kind::Schema => {
                let profile: SchemaDiffProfile =
                    serde_json::from_value(value.clone()).map_err(|_| api::Error::Unreadable)?;
                profile.validate().map_err(|_| api::Error::Unreadable)?;
                Ok(Self::Schema(profile))
            }
        }
    }

    pub(super) fn encode(&self) -> Result<Value, api::Error> {
        match self {
            Self::Transfer(profile) => serde_json::to_value(profile),
            Self::Sync(profile) => serde_json::to_value(profile),
            Self::Schema(profile) => serde_json::to_value(profile),
        }
        .map_err(|_| api::Error::Invalid)
    }

    pub(super) fn summary(&self) -> api::Summary {
        let (id, name, updated_at) = match self {
            Self::Transfer(profile) => (&profile.id, &profile.name, profile.updated_at),
            Self::Sync(profile) => (&profile.id, &profile.name, profile.updated_at),
            Self::Schema(profile) => (&profile.id, &profile.name, profile.updated_at),
        };
        api::Summary {
            name: name.clone(),
            revision: api::Revision {
                id: id.clone(),
                updated_at: updated_at.to_rfc3339_opts(SecondsFormat::AutoSi, true),
            },
        }
    }

    pub(super) fn dates(&self) -> (DateTime<Utc>, DateTime<Utc>) {
        match self {
            Self::Transfer(profile) => (profile.created_at, profile.updated_at),
            Self::Sync(profile) => (profile.created_at, profile.updated_at),
            Self::Schema(profile) => (profile.created_at, profile.updated_at),
        }
    }

    pub(super) fn from_draft(
        kind: api::Kind,
        id: String,
        draft: api::Draft,
        created_at: DateTime<Utc>,
        updated_at: DateTime<Utc>,
    ) -> Result<Self, api::Error> {
        let api::Draft {
            name,
            source,
            target,
            tables,
            options,
        } = draft;
        if kind == api::Kind::Schema
            && tables
                .iter()
                .any(|table| table.source_selection.has_selection())
        {
            return Err(api::Error::UnsupportedScope);
        }
        if tables.iter().any(|table| {
            table.source_table.trim().is_empty()
                || table.target_table.trim().is_empty()
                || table
                    .columns
                    .iter()
                    .any(|(left, right)| left.trim().is_empty() || right.trim().is_empty())
        }) {
            return Err(api::Error::Invalid);
        }
        match (kind, options) {
            (api::Kind::Transfer, api::Options::Transfer(options)) => {
                use api::TransferDestination::{Database, SqlFile};
                let file = matches!(options.destination, SqlFile { .. });
                if !file
                    && options.mode == NativeSqlFileMode::Data
                    && options.write_mode != api::TransferWriteMode::DropCreateInsert
                    && tables.iter().any(|table| table.enabled && table.create_new)
                {
                    return Err(api::Error::UnsupportedScope);
                }
                let target = match (file, target) {
                    (true, None) => None,
                    (false, Some(target)) => Some(target),
                    _ => return Err(api::Error::Invalid),
                };
                let mut profile = transfer::TransferProfile {
                    version: transfer::TransferProfile::CURRENT_VERSION,
                    id,
                    name,
                    source_connection_id: source.connection_id,
                    target_connection_id: target
                        .as_ref()
                        .map(|target| target.connection_id.clone()),
                    source_database: source.database,
                    target_database: target.as_ref().and_then(|target| target.database.clone()),
                    source_schema: source.schema,
                    target_schema: target.and_then(|target| target.schema),
                    destination_mode: if file { "sqlFile" } else { "database" }.to_owned(),
                    sql_file_dialect: None,
                    sql_file_encoding: None,
                    sql_file_compression: None,
                    sql_file_database: None,
                    sql_file_schema: None,
                    mode: match options.mode {
                        NativeSqlFileMode::Structure => transfer::TransferMode::Structure,
                        NativeSqlFileMode::Data => transfer::TransferMode::Data,
                        NativeSqlFileMode::StructureAndData => {
                            transfer::TransferMode::StructureAndData
                        }
                    },
                    write_mode: match options.write_mode {
                        api::TransferWriteMode::Insert => transfer::WriteMode::Insert,
                        api::TransferWriteMode::TruncateInsert => {
                            transfer::WriteMode::TruncateInsert
                        }
                        api::TransferWriteMode::DropCreateInsert => {
                            transfer::WriteMode::DropCreateInsert
                        }
                    },
                    tables: tables
                        .into_iter()
                        .map(|table| {
                            let mut mapping = transfer::TableMapping::auto(table.source_table);
                            mapping.target_table = table.target_table;
                            mapping.enabled = table.enabled;
                            mapping.create_new = table.create_new;
                            mapping.column_mappings = table
                                .columns
                                .into_iter()
                                .map(|(source_column, target_column)| {
                                    transfer::model::ColumnMapping {
                                        source_column,
                                        target_column,
                                        skip: false,
                                        target_native_type: None,
                                    }
                                })
                                .collect();
                            if !table.target_type_overrides.is_empty()
                                && (file || (!table.create_new && options.write_mode != api::TransferWriteMode::DropCreateInsert))
                            {
                                return Err(api::Error::UnsupportedScope);
                            }
                            for override_ in table.target_type_overrides {
                                datazen_driver_api::transfer_column_type::canonical_transfer_column_type(&override_.native_type)
                                    .map_err(|_| api::Error::Invalid)?;
                                let binding = mapping.column_mappings.iter_mut()
                                    .find(|column| column.source_column == override_.source_column)
                                    .ok_or(api::Error::Invalid)?;
                                if binding.target_native_type.replace(override_.native_type).is_some() {
                                    return Err(api::Error::Invalid);
                                }
                            }
                            if table.ddl_override.is_some()
                                && (file
                                    || (!table.create_new && options.write_mode != api::TransferWriteMode::DropCreateInsert)
                                    || (options.mode == NativeSqlFileMode::Data && options.write_mode != api::TransferWriteMode::DropCreateInsert))
                            {
                                return Err(api::Error::UnsupportedScope);
                            }
                            mapping.ddl_override = table.ddl_override;
                            super::super::live_transfer_scope::apply(&mut mapping, &table.source_selection)
                                .map_err(|_| api::Error::UnsupportedScope)?;
                            Ok(mapping)
                        })
                        .collect::<Result<_, api::Error>>()?,
                    options: transfer::model::TransferOptions {
                        batch_size: options.batch_size,
                        stop_on_error: options.stop_on_error,
                        // A later execution always obtains its own explicit consent.
                        confirmed_destructive: false,
                        use_target_default_collation: options.use_target_default_collation,
                    },
                    created_at,
                    updated_at,
                };
                match options.destination {
                    SqlFile {
                        dialect,
                        encoding,
                        compression,
                        database,
                        schema,
                    } => {
                        profile.sql_file_dialect = dialect.or_else(|| Some("source".to_owned()));
                        profile.sql_file_encoding = Some(
                            match encoding {
                                NativeSqlFileEncoding::Utf8 => "utf8",
                                NativeSqlFileEncoding::Utf8Bom => "utf8Bom",
                                NativeSqlFileEncoding::Utf16Le => "utf16Le",
                                NativeSqlFileEncoding::Utf16Be => "utf16Be",
                            }
                            .to_owned(),
                        );
                        profile.sql_file_compression = Some(
                            match compression {
                                NativeSqlFileCompression::None => "none",
                                NativeSqlFileCompression::Gzip => "gzip",
                            }
                            .to_owned(),
                        );
                        profile.sql_file_database = database;
                        profile.sql_file_schema = schema;
                    }
                    Database => {}
                }
                profile.validate().map_err(|_| api::Error::Invalid)?;
                Ok(Self::Transfer(profile))
            }
            (api::Kind::Sync, api::Options::Sync(options)) => {
                let target = target.ok_or(api::Error::Invalid)?;
                let profile = sync::profile::SyncProfile {
                    version: sync::profile::SyncProfile::CURRENT_VERSION,
                    id,
                    name,
                    source_connection_id: source.connection_id,
                    target_connection_id: target.connection_id,
                    source_database: source.database,
                    target_database: target.database,
                    source_schema: source.schema,
                    target_schema: target.schema,
                    tables: tables
                        .into_iter()
                        .map(|table| {
                            Ok(sync::TableMapping {
                                source_table: table.source_table,
                                target_table: table.target_table,
                                enabled: table.enabled,
                                matching_columns: table
                                    .columns
                                    .into_iter()
                                    .map(|(source_column, target_column)| sync::ColumnMapping {
                                        source_column,
                                        target_column,
                                    })
                                    .collect(),
                                source_filter: super::super::live_data_sync::scope::to_core(
                                    &table.source_selection,
                                )
                                .map_err(|_| api::Error::Invalid)?,
                            })
                        })
                        .collect::<Result<_, api::Error>>()?,
                    options: sync::SyncOptions {
                        insert: options.insert,
                        update: options.update,
                        delete: options.delete,
                        matching_strategy: match options.matching_strategy {
                            api::SyncMatchingStrategy::PrimaryKey => {
                                sync::MatchingStrategy::PrimaryKey
                            }
                        },
                        batch_size: options.batch_size,
                        large_value_mode: match options.large_value_mode {
                            api::SyncLargeValueMode::Full => sync::LargeValueMode::Full,
                            api::SyncLargeValueMode::Hash => sync::LargeValueMode::Hash,
                        },
                        conflict_policy: match options.conflict_policy {
                            api::SyncConflictPolicy::Abort => sync::ConflictPolicy::Abort,
                            api::SyncConflictPolicy::Skip => sync::ConflictPolicy::Skip,
                            api::SyncConflictPolicy::Force => sync::ConflictPolicy::Force,
                        },
                    },
                    created_at,
                    updated_at,
                };
                profile.validate().map_err(|_| api::Error::Invalid)?;
                Ok(Self::Sync(profile))
            }
            (api::Kind::Schema, api::Options::Schema(options)) => {
                let target = target.ok_or(api::Error::Invalid)?;
                let mut names = Vec::new();
                for table in tables.into_iter().filter(|table| table.enabled) {
                    // The shared setup is a list of object identities; it
                    // cannot represent arbitrary source/target renames.
                    if table.source_table != table.target_table || !table.columns.is_empty() {
                        return Err(api::Error::UnsupportedScope);
                    }
                    names.push(table.source_table);
                }
                let profile = SchemaDiffProfile {
                    version: SchemaDiffProfile::CURRENT_VERSION,
                    id,
                    name,
                    source_connection_id: source.connection_id,
                    target_connection_id: target.connection_id,
                    source_database: source.database.ok_or(api::Error::Invalid)?,
                    target_database: target.database.ok_or(api::Error::Invalid)?,
                    source_schema: source.schema,
                    target_schema: target.schema,
                    tables: names,
                    target_only_tables: options.target_only_tables,
                    source_objects: options
                        .source_objects
                        .into_iter()
                        .map(to_kernel_object)
                        .collect(),
                    target_objects: options
                        .target_objects
                        .into_iter()
                        .map(to_kernel_object)
                        .collect(),
                    allow_destructive: options.allow_destructive,
                    include_indexes: options.include_indexes,
                    require_rollback: options.require_rollback,
                    type_overrides: Vec::new(),
                    created_at,
                    updated_at,
                };
                profile.validate().map_err(|_| api::Error::Invalid)?;
                Ok(Self::Schema(profile))
            }
            _ => Err(api::Error::Invalid),
        }
    }

    pub(super) fn into_draft(self) -> Result<api::Draft, api::Error> {
        match self {
            Self::Transfer(profile) => transfer_draft(profile),
            Self::Sync(profile) => sync_draft(profile),
            Self::Schema(profile) => schema_draft(profile),
        }
    }
}

fn transfer_draft(profile: transfer::TransferProfile) -> Result<api::Draft, api::Error> {
    let file = profile.destination_mode == "sqlFile";
    let destination = if file {
        if profile.target_connection_id.is_some() {
            return Err(api::Error::UnsupportedScope);
        }
        let encoding = profile
            .sql_file_encoding
            .as_deref()
            .map(transfer::SqlFileEncoding::parse_profile)
            .transpose()
            .map_err(|_| api::Error::Unreadable)?
            .unwrap_or_default();
        let compression = profile
            .sql_file_compression
            .as_deref()
            .map(transfer::SqlFileCompression::parse_profile)
            .transpose()
            .map_err(|_| api::Error::Unreadable)?
            .unwrap_or_default();
        api::TransferDestination::SqlFile {
            dialect: profile
                .sql_file_dialect
                .filter(|dialect| dialect != "source"),
            encoding: match encoding {
                transfer::SqlFileEncoding::Utf8 => NativeSqlFileEncoding::Utf8,
                transfer::SqlFileEncoding::Utf8Bom => NativeSqlFileEncoding::Utf8Bom,
                transfer::SqlFileEncoding::Utf16Le => NativeSqlFileEncoding::Utf16Le,
                transfer::SqlFileEncoding::Utf16Be => NativeSqlFileEncoding::Utf16Be,
            },
            compression: match compression {
                transfer::SqlFileCompression::None => NativeSqlFileCompression::None,
                transfer::SqlFileCompression::Gzip => NativeSqlFileCompression::Gzip,
            },
            database: profile.sql_file_database,
            schema: profile.sql_file_schema,
        }
    } else {
        api::TransferDestination::Database
    };
    let tables = profile
        .tables
        .into_iter()
        .map(|table| {
            if table.ddl_override.is_some() && file {
                return Err(api::Error::UnsupportedScope);
            }
            // An explicitly skipped column cannot be turned into auto-mapping by the
            // port. An empty column list means metadata will choose the mappings.
            let source_selection = super::super::live_transfer_scope::read(&table)
                .map_err(|_| api::Error::UnsupportedScope)?;
            let target_type_overrides: Vec<_> = table
                .column_mappings
                .iter()
                .filter(|mapping| !mapping.skip)
                .filter_map(|mapping| {
                    mapping
                        .target_native_type
                        .as_ref()
                        .map(|native| (mapping, native))
                })
                .map(|(mapping, native)| {
                    datazen_driver_api::transfer_column_type::canonical_transfer_column_type(
                        native,
                    )
                    .map_err(|_| api::Error::UnsupportedScope)?;
                    Ok(
                        datazen_ui_api::native_database_transfer::TargetTypeOverride {
                            source_column: mapping.source_column.clone(),
                            native_type: native.clone(),
                        },
                    )
                })
                .collect::<Result<_, api::Error>>()?;
            if !target_type_overrides.is_empty()
                && (file
                    || (!table.create_new
                        && profile.write_mode != transfer::WriteMode::DropCreateInsert))
            {
                return Err(api::Error::UnsupportedScope);
            }
            let has_stored_columns = !table.column_mappings.is_empty();
            let columns: Vec<_> = table
                .column_mappings
                .into_iter()
                .filter(|mapping| !mapping.skip)
                .map(|mapping| (mapping.source_column, mapping.target_column))
                .collect();
            if table.enabled && has_stored_columns && columns.is_empty() {
                return Err(api::Error::UnsupportedScope);
            }
            Ok(api::Table {
                source_table: table.source_table,
                target_table: table.target_table,
                enabled: table.enabled,
                create_new: table.create_new,
                target_type_overrides,
                ddl_override: table.ddl_override,
                columns,
                source_selection,
            })
        })
        .collect::<Result<_, _>>()?;
    Ok(api::Draft {
        name: profile.name,
        source: api::Endpoint {
            connection_id: profile.source_connection_id,
            database: profile.source_database,
            schema: profile.source_schema,
        },
        target: profile
            .target_connection_id
            .map(|connection_id| api::Endpoint {
                connection_id,
                database: profile.target_database,
                schema: profile.target_schema,
            }),
        tables,
        options: api::Options::Transfer(api::TransferOptions {
            destination,
            mode: match profile.mode {
                transfer::TransferMode::Structure => NativeSqlFileMode::Structure,
                transfer::TransferMode::Data => NativeSqlFileMode::Data,
                transfer::TransferMode::StructureAndData => NativeSqlFileMode::StructureAndData,
            },
            write_mode: match profile.write_mode {
                transfer::WriteMode::Insert => api::TransferWriteMode::Insert,
                transfer::WriteMode::TruncateInsert => api::TransferWriteMode::TruncateInsert,
                transfer::WriteMode::DropCreateInsert => api::TransferWriteMode::DropCreateInsert,
            },
            batch_size: profile.options.batch_size,
            stop_on_error: profile.options.stop_on_error,
            // The profile is reusable settings, not the current run's consent.
            confirmed_destructive: false,
            use_target_default_collation: profile.options.use_target_default_collation,
        }),
    })
}

fn sync_draft(profile: sync::profile::SyncProfile) -> Result<api::Draft, api::Error> {
    let tables = profile
        .tables
        .into_iter()
        .map(|table| {
            let source_selection =
                super::super::live_data_sync::scope::from_core(table.source_filter)
                    .map_err(|_| api::Error::UnsupportedScope)?;
            Ok(api::Table {
                source_table: table.source_table,
                target_table: table.target_table,
                enabled: table.enabled,
                create_new: false,
                target_type_overrides: Vec::new(),
                ddl_override: None,
                columns: table
                    .matching_columns
                    .into_iter()
                    .map(|mapping| (mapping.source_column, mapping.target_column))
                    .collect(),
                source_selection,
            })
        })
        .collect::<Result<_, api::Error>>()?;
    Ok(api::Draft {
        name: profile.name,
        source: api::Endpoint {
            connection_id: profile.source_connection_id,
            database: profile.source_database,
            schema: profile.source_schema,
        },
        target: Some(api::Endpoint {
            connection_id: profile.target_connection_id,
            database: profile.target_database,
            schema: profile.target_schema,
        }),
        tables,
        options: api::Options::Sync(api::SyncOptions {
            insert: profile.options.insert,
            update: profile.options.update,
            delete: profile.options.delete,
            matching_strategy: match profile.options.matching_strategy {
                sync::MatchingStrategy::PrimaryKey => api::SyncMatchingStrategy::PrimaryKey,
            },
            batch_size: profile.options.batch_size,
            large_value_mode: match profile.options.large_value_mode {
                sync::LargeValueMode::Full => api::SyncLargeValueMode::Full,
                sync::LargeValueMode::Hash => api::SyncLargeValueMode::Hash,
            },
            conflict_policy: match profile.options.conflict_policy {
                sync::ConflictPolicy::Abort => api::SyncConflictPolicy::Abort,
                sync::ConflictPolicy::Skip => api::SyncConflictPolicy::Skip,
                sync::ConflictPolicy::Force => api::SyncConflictPolicy::Force,
            },
        }),
    })
}

fn schema_draft(profile: SchemaDiffProfile) -> Result<api::Draft, api::Error> {
    if !profile.type_overrides.is_empty() {
        return Err(api::Error::UnsupportedScope);
    }
    Ok(api::Draft {
        name: profile.name,
        source: api::Endpoint {
            connection_id: profile.source_connection_id,
            database: Some(profile.source_database),
            schema: profile.source_schema,
        },
        target: Some(api::Endpoint {
            connection_id: profile.target_connection_id,
            database: Some(profile.target_database),
            schema: profile.target_schema,
        }),
        tables: profile
            .tables
            .into_iter()
            .map(|table| api::Table {
                source_table: table.clone(),
                target_table: table,
                enabled: true,
                create_new: false,
                target_type_overrides: Vec::new(),
                ddl_override: None,
                columns: Vec::new(),
                source_selection: Default::default(),
            })
            .collect(),
        options: api::Options::Schema(api::SchemaOptions {
            allow_destructive: profile.allow_destructive,
            include_indexes: profile.include_indexes,
            require_rollback: profile.require_rollback,
            target_only_tables: profile.target_only_tables,
            source_objects: profile
                .source_objects
                .into_iter()
                .map(to_port_object)
                .collect(),
            target_objects: profile
                .target_objects
                .into_iter()
                .map(to_port_object)
                .collect(),
        }),
    })
}

fn to_kernel_object(
    object: datazen_ui_api::native_schema_deploy::SchemaObject,
) -> datazen_driver_api::DatabaseObject {
    datazen_driver_api::DatabaseObject {
        kind: object.kind,
        schema: object.schema,
        name: object.name,
        signature: object.signature,
        target_schema: object.target_schema,
        target_name: object.target_name,
    }
}

fn to_port_object(
    object: datazen_driver_api::DatabaseObject,
) -> datazen_ui_api::native_schema_deploy::SchemaObject {
    datazen_ui_api::native_schema_deploy::SchemaObject {
        kind: object.kind,
        schema: object.schema,
        name: object.name,
        signature: object.signature,
        target_schema: object.target_schema,
        target_name: object.target_name,
    }
}

/// Profiles share storage with the React tool. Save the scoped, serialized
/// CREATE, so loading the profile cannot carry executable comments or escapes.
pub(super) fn validate_ddl_edits(
    engine: &datazen_driver_api::DatabaseType,
    draft: &mut api::Draft,
) -> Result<(), api::Error> {
    let Some(target) = draft.target.as_ref() else {
        return Err(api::Error::UnsupportedScope);
    };
    if !matches!(draft.options, api::Options::Transfer(_)) {
        return Err(api::Error::UnsupportedScope);
    }
    let adapters =
        datazen::migration::data_transfer::transfer::adapter_registry::SyncAdapterRegistry::new();
    adapters
        .ensure_type(engine)
        .map_err(|_| api::Error::UnsupportedScope)?;
    let adapter = adapters
        .get_target(engine)
        .ok_or(api::Error::UnsupportedScope)?;
    for table in &mut draft.tables {
        let Some(ddl) = table.ddl_override.as_ref() else {
            continue;
        };
        let relation = adapter.qualify_relation(
            target
                .database
                .as_deref()
                .ok_or(api::Error::UnsupportedScope)?,
            target.schema.as_deref(),
            &table.target_table,
        );
        table.ddl_override = Some(
            datazen_driver_api::transfer_create_ddl::profile_transfer_create_ddl(
                engine, &relation, ddl,
            )
            .map_err(|_| api::Error::Invalid)?,
        );
    }
    Ok(())
}
