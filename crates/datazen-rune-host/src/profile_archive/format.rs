use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{copy, Read},
    path::{Path, PathBuf},
};

use datazen_infra::archive_extract::{
    extract_zip, ZipExtractLimits, MAX_UNCOMPRESSED_BYTES, MAX_ZIP_ENTRIES,
};
use datazen_ui_api::native_app_archive::Failure;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

use super::{checked_metadata, invalid, io_failure};

const MANIFEST: &str = "datazen-native-profile.json";
const FORMAT: &str = "datazen-native-profile";
const VERSION: u32 = 1;
const MANIFEST_LIMIT: u64 = 16 * 1024;

pub(super) const OWNED_ROOTS: &[&str] = &[
    "ai/profiles.enc",
    "connections.json",
    "dashboards.json",
    "favorites",
    "language-packs",
    "migration-runs.json",
    "prompt_overrides.json",
    "query-history.json",
    "schema_diff_profiles.enc",
    "settings.json",
    "snippets.json",
    "sync_profiles.json",
    "transfer_profiles.json",
    "tunnels.json",
    "workflow-run-history.json",
    "workflows.json",
];

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Manifest {
    format: String,
    version: u32,
    pub(super) roots: BTreeSet<String>,
}

impl Manifest {
    fn new(roots: BTreeSet<String>) -> Self {
        Self {
            format: FORMAT.to_owned(),
            version: VERSION,
            roots,
        }
    }
}

pub(super) fn manifest(root: &Path) -> Result<Manifest, Failure> {
    let file = File::open(root.join(MANIFEST)).map_err(invalid)?;
    let mut bytes = Vec::new();
    file.take(MANIFEST_LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(invalid)?;
    if bytes.len() as u64 > MANIFEST_LIMIT {
        return Err(Failure::InvalidArchive);
    }
    let manifest: Manifest = serde_json::from_slice(&bytes).map_err(invalid)?;
    if manifest.format != FORMAT
        || manifest.version != VERSION
        || !manifest
            .roots
            .iter()
            .all(|path| OWNED_ROOTS.contains(&path.as_str()))
    {
        return Err(Failure::InvalidArchive);
    }
    Ok(manifest)
}

pub(super) fn read_into(source: &Path, stage: &Path) -> Result<(), Failure> {
    let file = File::open(source).map_err(io_failure)?;
    let metadata = file.metadata().map_err(io_failure)?;
    // A stored archive also has central-directory overhead.
    if !metadata.is_file() || metadata.len() > MAX_UNCOMPRESSED_BYTES + 32 * 1024 * 1024 {
        return Err(Failure::InvalidArchive);
    }
    extract_zip(file, stage, ZipExtractLimits::default()).map_err(invalid)
}

pub(super) fn export(root: &Path, selected: &Path) -> Result<(), Failure> {
    let parent = selected.parent().ok_or(Failure::Unavailable)?;
    let parent = fs::canonicalize(parent).map_err(io_failure)?;
    let file_name = selected.file_name().ok_or(Failure::Unavailable)?;
    if parent.starts_with(fs::canonicalize(root).map_err(io_failure)?) {
        return Err(Failure::PathInsideProfile);
    }
    let destination = parent.join(file_name);
    let mut output = tempfile::NamedTempFile::new_in(&parent).map_err(io_failure)?;
    let limits = ZipExtractLimits::default();
    {
        let mut entries = BTreeSet::new();
        let mut files = Vec::new();
        for owned in OWNED_ROOTS {
            let owned = Path::new(owned);
            if checked_metadata(root, owned).map_err(io_failure)?.is_some() {
                entries.insert(archive_name(owned)?);
                collect(root, owned, &mut files)?;
            }
        }

        let mut archive = ZipWriter::new(output.as_file_mut());
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        archive.start_file(MANIFEST, options).map_err(invalid)?;
        serde_json::to_writer(&mut archive, &Manifest::new(entries)).map_err(invalid)?;
        let mut total = MANIFEST_LIMIT;
        for (relative, is_directory) in files {
            let name = archive_name(&relative)?;
            if is_directory {
                archive
                    .add_directory(format!("{name}/"), options)
                    .map_err(invalid)?;
                continue;
            }
            archive.start_file(name, options).map_err(invalid)?;
            let remaining = limits.max_uncompressed_bytes.saturating_sub(total);
            let file = File::open(root.join(&relative)).map_err(io_failure)?;
            let mut bounded = file.take(remaining + 1);
            let bytes = copy(&mut bounded, &mut archive).map_err(io_failure)?;
            if bytes > remaining {
                return Err(Failure::InvalidArchive);
            }
            total += bytes;
        }
        archive.finish().map_err(invalid)?;
    }
    output.as_file().sync_all().map_err(io_failure)?;
    // Validate the written bytes against the live credential keys before publishing.
    let verify = tempfile::tempdir_in(&parent).map_err(io_failure)?;
    read_into(output.path(), verify.path())?;
    validate(root, verify.path())?;
    output
        .persist(&destination)
        .map_err(|_| Failure::Unavailable)?;
    Ok(())
}

fn archive_name(path: &Path) -> Result<String, Failure> {
    let mut names = Vec::new();
    for component in path.components() {
        let component = component
            .as_os_str()
            .to_str()
            .ok_or(Failure::InvalidArchive)?;
        if component.contains(['\\', ':', '\0']) || transient(component) {
            return Err(Failure::InvalidArchive);
        }
        names.push(component);
    }
    Ok(names.join("/"))
}

fn transient(component: &str) -> bool {
    component.starts_with('.')
        || [".tmp", ".lock", "-wal", "-shm", "-journal"]
            .iter()
            .any(|s| component.ends_with(s))
}

fn collect(root: &Path, relative: &Path, files: &mut Vec<(PathBuf, bool)>) -> Result<(), Failure> {
    if files.len() >= MAX_ZIP_ENTRIES - 1 || relative.components().count() > 32 {
        return Err(Failure::InvalidArchive);
    }
    let metadata = checked_metadata(root, relative)
        .map_err(io_failure)?
        .ok_or(Failure::Unavailable)?;
    if !metadata.is_dir() && !metadata.is_file() {
        return Err(Failure::InvalidArchive);
    }
    files.push((relative.to_owned(), metadata.is_dir()));
    if metadata.is_dir() {
        for entry in fs::read_dir(root.join(relative)).map_err(io_failure)? {
            let entry = entry.map_err(io_failure)?;
            if !entry.file_name().to_str().is_some_and(transient) {
                collect(root, &relative.join(entry.file_name()), files)?;
            }
        }
    }
    Ok(())
}

pub(super) fn validate(profile: &Path, stage: &Path) -> Result<Manifest, Failure> {
    let manifest = manifest(stage)?;
    let mut entries = Vec::new();
    for entry in fs::read_dir(stage).map_err(invalid)? {
        let entry = entry.map_err(invalid)?;
        if entry.file_name() != MANIFEST {
            collect(stage, Path::new(&entry.file_name()), &mut entries)?;
        }
    }
    for (path, is_dir) in &entries {
        let name = archive_name(path)?;
        let allowed = manifest.roots.contains(&name)
            || (*is_dir && name == "ai" && manifest.roots.contains("ai/profiles.enc"))
            || (manifest.roots.contains("favorites") && name.starts_with("favorites/"))
            || (manifest.roots.contains("language-packs") && name.starts_with("language-packs/"));
        if !allowed
            || (manifest.roots.contains(&name)
                && *is_dir != matches!(name.as_str(), "favorites" | "language-packs"))
        {
            return Err(Failure::InvalidArchive);
        }
    }
    for owned in &manifest.roots {
        if checked_metadata(stage, Path::new(owned))
            .map_err(invalid)?
            .is_none()
        {
            return Err(Failure::InvalidArchive);
        }
    }

    crate::FileConnectionRepository::open(&stage.join("connections.json")).map_err(invalid)?;
    crate::FileWorkflowStore::open(&stage.join("workflows.json")).map_err(invalid)?;
    crate::FileDashboardStore::open(&stage.join("dashboards.json")).map_err(invalid)?;
    crate::snippets::FileSnippets::open(&stage.join("snippets.json")).map_err(invalid)?;
    crate::history::FileQueryHistory::open(&stage.join("query-history.json")).map_err(invalid)?;
    for path in manifest.roots.iter().filter(|path| path.ends_with(".json")) {
        let value: Value = serde_json::from_reader(File::open(stage.join(path)).map_err(invalid)?)
            .map_err(invalid)?;
        if !value.is_object() && !value.is_array() || path == "settings.json" && !value.is_object()
        {
            return Err(Failure::InvalidArchive);
        }
    }
    validate_keys(profile, stage, &manifest)?;
    Ok(manifest)
}

fn validate_keys(profile: &Path, stage: &Path, manifest: &Manifest) -> Result<(), Failure> {
    let mut key = None;
    if manifest.roots.contains("connections.json") {
        let config: Value =
            serde_json::from_reader(File::open(stage.join("connections.json")).map_err(invalid)?)
                .map_err(invalid)?;
        for connection in config
            .get("connections")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(sealed) = connection
                .get("password")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
            {
                verify_secret(profile, &mut key, sealed)?;
            }
        }
    }
    if manifest.roots.contains("tunnels.json") {
        let config: Value =
            serde_json::from_reader(File::open(stage.join("tunnels.json")).map_err(invalid)?)
                .map_err(invalid)?;
        scan_tunnel_keys(profile, &mut key, &config)?;
    }
    if manifest.roots.contains("schema_diff_profiles.enc") {
        let sealed = read_encrypted(&stage.join("schema_diff_profiles.enc"), 8 * 1024 * 1024)?;
        let decoded = unseal(profile, &mut key, &sealed)?;
        serde_json::from_str::<Vec<Value>>(&decoded).map_err(invalid)?;
    }
    if manifest.roots.contains("ai/profiles.enc") {
        let sealed = read_encrypted(&stage.join("ai/profiles.enc"), 1024 * 1024)?;
        let key = crate::secrets::read_archive_key(&profile.join("ai"), true)
            .map_err(|_| Failure::KeyUnavailable)?;
        let decoded = datazen::connection_import::decrypt_field(&sealed, &key)
            .map_err(|_| Failure::KeyUnavailable)?;
        serde_json::from_str::<datazen_ui_api::AiSettingsConfig>(&decoded).map_err(invalid)?;
    }
    Ok(())
}

fn scan_tunnel_keys(
    profile: &Path,
    key: &mut Option<[u8; 32]>,
    value: &Value,
) -> Result<(), Failure> {
    match value {
        Value::Array(items) => {
            for item in items {
                scan_tunnel_keys(profile, key, item)?;
            }
        }
        Value::Object(items) => {
            for (name, child) in items {
                if matches!(name.as_str(), "password" | "authToken" | "passphrase") {
                    if let Some(sealed) = child.as_str().filter(|value| !value.is_empty()) {
                        verify_secret(profile, key, sealed)?;
                    }
                } else if name != "headers" {
                    scan_tunnel_keys(profile, key, child)?;
                }
            }
        }
        _ => (),
    }
    Ok(())
}

fn read_encrypted(path: &Path, limit: u64) -> Result<String, Failure> {
    let mut contents = String::new();
    File::open(path)
        .map_err(invalid)?
        .take(limit + 1)
        .read_to_string(&mut contents)
        .map_err(invalid)?;
    if contents.len() as u64 > limit {
        return Err(Failure::InvalidArchive);
    }
    Ok(contents)
}

fn verify_secret(profile: &Path, slot: &mut Option<[u8; 32]>, sealed: &str) -> Result<(), Failure> {
    unseal(profile, slot, sealed).map(|_| ())
}

fn unseal(profile: &Path, slot: &mut Option<[u8; 32]>, sealed: &str) -> Result<String, Failure> {
    let key = match slot {
        Some(key) => key,
        None => slot.insert(
            crate::secrets::read_archive_key(profile, false)
                .map_err(|_| Failure::KeyUnavailable)?,
        ),
    };
    datazen::connection_import::decrypt_field(sealed, key).map_err(|_| Failure::KeyUnavailable)
}
