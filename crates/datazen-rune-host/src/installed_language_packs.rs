use datazen::language_packs::LanguagePackManager;
use datazen_ui_api::{NativeInstalledLanguagePack, NativeInstalledLanguagePacksError as Error};
use std::{fs, io, path::Path};

#[cfg(any(target_os = "linux", target_os = "macos"))]
use datazen_ui_api::NativeLanguagePackRemovalError as RemoveError;

pub(crate) fn list(profile: &Path) -> Result<Vec<NativeInstalledLanguagePack>, Error> {
    let dir = profile.join("language-packs");
    match fs::symlink_metadata(&dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Ok(m) if m.is_dir() => {}
        _ => return Err(Error::UnreadableDirectory),
    }
    let manager = LanguagePackManager::new(dir.clone());
    let mut rows = Vec::new();
    for entry in fs::read_dir(dir).map_err(|_| Error::UnreadableDirectory)? {
        let entry = entry.map_err(|_| Error::UnreadableDirectory)?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| Error::InvalidInstalledPack)?;
        if name.starts_with('.')
            || name.strip_suffix(".old.bak").is_some_and(|code| {
                datazen::language_packs::manifest::validate_locale_code(code).is_ok()
            })
        {
            continue;
        }
        let kind = entry.file_type().map_err(|_| Error::UnreadableDirectory)?;
        if kind.is_symlink() {
            return Err(Error::InvalidInstalledPack);
        }
        if !kind.is_dir() {
            continue;
        }
        if rows.len() >= 128 {
            return Err(Error::InvalidInstalledPack);
        }
        rows.push(installed_row(&manager, &name)?);
    }
    rows.sort_by(|a, b| a.code.cmp(&b.code));
    Ok(rows)
}

fn installed_row(
    manager: &LanguagePackManager,
    code: &str,
) -> Result<NativeInstalledLanguagePack, Error> {
    use datazen::language_packs::manifest::validate_locale_code;
    validate_locale_code(code).map_err(|_| Error::InvalidInstalledPack)?;

    let target = manager.packs_dir().join(code);
    let metadata = fs::symlink_metadata(&target).map_err(|_| Error::InvalidInstalledPack)?;
    if !metadata.is_dir() {
        return Err(Error::InvalidInstalledPack);
    }
    let verified = manager
        .summary(code)
        .map_err(|_| Error::InvalidInstalledPack)?;
    Ok(NativeInstalledLanguagePack {
        code: verified.code,
        label: verified.label,
        version: verified.version,
        message_count: verified.message_count,
        author: verified.author,
        removal_revision: removal_revision(&target, &metadata)
            .map_err(|_| Error::InvalidInstalledPack)?,
    })
}

fn removal_revision(_target: &Path, _metadata: &fs::Metadata) -> io::Result<Option<String>> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        use sha2::{Digest, Sha256};
        use std::os::unix::fs::MetadataExt;
        let mut hash = Sha256::new();
        hash.update(_metadata.dev().to_le_bytes());
        hash.update(_metadata.ino().to_le_bytes());
        let mut files = fs::read_dir(_target)?.collect::<io::Result<Vec<_>>>()?;
        files.sort_by_key(|entry| entry.file_name());
        for entry in files {
            let file = fs::symlink_metadata(entry.path())?;
            if !file.is_file() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "invalid installed pack file",
                ));
            }
            hash.update(entry.file_name().as_encoded_bytes());
            hash.update(file.ino().to_le_bytes());
            hash.update(file.len().to_le_bytes());
            hash.update(file.ctime().to_le_bytes());
            hash.update(file.ctime_nsec().to_le_bytes());
        }
        Ok(Some(format!("{:x}", hash.finalize())))
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    Ok(None)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn remove(
    profile: &Path,
    reviewed: &NativeInstalledLanguagePack,
    prepare: impl FnOnce() -> Result<(), RemoveError>,
) -> Result<(), RemoveError> {
    use datazen::language_packs::manager::CheckedRemovalError;
    use std::os::unix::fs::PermissionsExt;

    if reviewed.removal_revision.is_none()
        || datazen_ui_api::BUILTIN_LOCALES
            .iter()
            .any(|code| code.eq_ignore_ascii_case(&reviewed.code))
    {
        return Err(RemoveError::StaleReview);
    }
    let catalog = profile.join("language-packs");
    if !fs::symlink_metadata(&catalog)
        .is_ok_and(|meta| meta.is_dir() && meta.permissions().mode() & 0o022 == 0)
    {
        return Err(RemoveError::CatalogUnavailable);
    }
    LanguagePackManager::new(catalog)
        .remove_checked(&reviewed.code, |manager| {
            if installed_row(manager, &reviewed.code).as_ref() != Ok(reviewed) {
                return Err(RemoveError::StaleReview);
            }
            let backup = manager
                .packs_dir()
                .join(format!("{}.old.bak", reviewed.code));
            match fs::symlink_metadata(backup) {
                Ok(meta) if meta.is_dir() && meta.permissions().mode() & 0o022 == 0 => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                _ => return Err(RemoveError::CatalogUnavailable),
            }
            prepare()
        })
        .map_err(|error| match error {
            CheckedRemovalError::Check(error) => error,
            CheckedRemovalError::Catalog(_) => RemoveError::CatalogUnavailable,
        })
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn prepare_removal_settings(
    profile: &Path,
    code: &str,
    was_active: bool,
) -> Result<Option<serde_json::Value>, RemoveError> {
    use crate::settings::{settings_path, FileSettingsRepository};
    let repository = FileSettingsRepository::open(&settings_path(profile));
    if !was_active {
        let document = repository
            .strict_document()
            .map_err(|_| RemoveError::SettingsUnavailable)?;
        let object = document
            .as_object()
            .ok_or(RemoveError::SettingsUnavailable)?;
        if let Some(ui) = object.get("ui") {
            let ui = ui.as_object().ok_or(RemoveError::SettingsUnavailable)?;
            if ui
                .get("nativeCustomLanguage")
                .and_then(serde_json::Value::as_str)
                == Some(code)
            {
                return Err(RemoveError::StaleReview);
            }
        }
        return Ok(None);
    }
    let mut stale = false;
    let updated = repository.update_strict(|object| {
        let ui = object
            .get_mut("ui")
            .and_then(serde_json::Value::as_object_mut)
            .ok_or("The UI settings are invalid.")?;
        if ui
            .get("nativeCustomLanguage")
            .and_then(serde_json::Value::as_str)
            != Some(code)
        {
            stale = true;
            return Err("The active language changed.");
        }
        ui.insert("language".into(), serde_json::json!("en"));
        ui.remove("nativeCustomLanguage");
        Ok(())
    });
    updated.map(Some).map_err(|_| {
        if stale {
            RemoveError::StaleReview
        } else {
            RemoveError::SettingsUnavailable
        }
    })
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn read_messages(
    profile: &Path,
    code: &str,
) -> Result<datazen_ui_api::LanguagePackMessages, Error> {
    verify_custom_locale_code(code)?;
    let root = profile.join("language-packs");
    if !fs::symlink_metadata(&root).is_ok_and(|m| m.is_dir()) {
        return Err(Error::UnreadableDirectory);
    }
    let pack = LanguagePackManager::new(root)
        .read_messages(code)
        .map_err(|_| Error::InvalidInstalledPack)?;
    Ok(project_messages(pack))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn verify_custom_locale_code(code: &str) -> Result<(), Error> {
    use datazen::language_packs::manifest::validate_locale_code;
    validate_locale_code(code).map_err(|_| Error::InvalidInstalledPack)?;
    if datazen_ui_api::BUILTIN_LOCALES
        .iter()
        .any(|reserved| reserved.eq_ignore_ascii_case(code))
    {
        return Err(Error::InvalidInstalledPack);
    }
    Ok(())
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn project_messages(
    pack: datazen::language_packs::LanguagePackMessages,
) -> datazen_ui_api::LanguagePackMessages {
    datazen_ui_api::LanguagePackMessages {
        code: pack.code,
        label: pack.label,
        messages: pack.messages,
    }
}

/// Keep positive selection and its dependent settings edit inside the same
/// checked Linux catalog scope as removal. A busy catalog is not retried.
#[cfg(target_os = "linux")]
pub(crate) fn with_selection_messages<T>(
    profile: &Path,
    code: &str,
    select: impl FnOnce(datazen_ui_api::LanguagePackMessages) -> Result<T, String>,
) -> Result<T, String> {
    use datazen::language_packs::CatalogWriteError;
    const BAD_PACK: &str = "The installed language could not be verified.";
    verify_custom_locale_code(code).map_err(|_| BAD_PACK.to_owned())?;
    LanguagePackManager::new(profile.join("language-packs"))
        .with_checked_catalog(|catalog| {
            let pack = catalog
                .read_messages(code)
                .map_err(|_| BAD_PACK.to_owned())?;
            select(project_messages(pack))
        })
        .map_err(|error| match error {
            CatalogWriteError::Busy => "The language pack catalog is busy.".to_owned(),
            _ => BAD_PACK.to_owned(),
        })?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verified_native_language_inventory_uses_only_isolated_profile() {
        let tmp = tempfile::tempdir().unwrap();
        let packs = tmp.path().join("language-packs");
        assert_eq!(list(tmp.path()), Ok(Vec::new()));
        assert!(!packs.exists());
        let ja = packs.join("ja");
        fs::create_dir_all(&ja).unwrap();
        let manifest = br#"{"packVersion":1,"code":"ja","label":"Japanese","version":"1.2.3","author":"Fixture Author"}"#;
        let core = br#"{"common.ok":"OK"}"#;
        fs::write(ja.join("manifest.json"), manifest).unwrap();
        fs::write(ja.join("core.json"), core).unwrap();
        fs::write(ja.join("connection.json"), br#"{"common.ok":"Also OK"}"#).unwrap();
        assert_eq!(
            list(tmp.path()).unwrap(),
            vec![NativeInstalledLanguagePack {
                code: "ja".into(),
                label: "Japanese".into(),
                version: "1.2.3".into(),
                message_count: 2,
                author: Some("Fixture Author".into()),
                removal_revision: removal_revision(&ja, &fs::symlink_metadata(&ja).unwrap())
                    .unwrap(),
            }]
        );
        assert_eq!(
            fs::read(ja.join("manifest.json")).unwrap(),
            manifest.to_vec()
        );
        assert_eq!(fs::read(ja.join("core.json")).unwrap(), core.to_vec());
        fs::write(ja.join("core.json"), br#"{"common.ok":[]}"#).unwrap();
        assert_eq!(list(tmp.path()), Err(Error::InvalidInstalledPack));
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn reviewed_removal_rejects_replaced_content_and_keeps_other_packs() {
        let profile = tempfile::tempdir().unwrap();
        let catalog = profile.path().join("language-packs");
        let write =
            |code: &str| {
                let pack = catalog.join(code);
                fs::create_dir_all(&pack).unwrap();
                fs::write(pack.join("manifest.json"), format!(
                r#"{{"packVersion":1,"code":"{code}","label":"Fixture","version":"1.2.3"}}"#,
            )).unwrap();
                fs::write(pack.join("core.json"), br#"{"common.ok":"Old"}"#).unwrap();
                pack
            };
        let target = write("ja");
        let other = write("ko");
        let original = list(profile.path()).unwrap().remove(0);
        let moved = profile.path().join("previous.json");
        fs::rename(target.join("core.json"), &moved).unwrap();
        fs::write(target.join("core.json"), br#"{"common.ok":"New"}"#).unwrap();
        assert_eq!(
            remove(profile.path(), &original, || panic!(
                "stale review must not change settings"
            )),
            Err(RemoveError::StaleReview)
        );
        assert_eq!(
            fs::read(target.join("core.json")).unwrap(),
            br#"{"common.ok":"New"}"#
        );
        let current = list(profile.path()).unwrap().remove(0);
        assert_eq!(
            remove(profile.path(), &current, || Err(
                RemoveError::SettingsUnavailable
            )),
            Err(RemoveError::SettingsUnavailable)
        );
        assert!(target.is_dir());
        assert_eq!(remove(profile.path(), &current, || Ok(())), Ok(()));
        assert!(!target.exists());
        assert_eq!(
            fs::read(other.join("core.json")).unwrap(),
            br#"{"common.ok":"Old"}"#
        );
    }
}

#[cfg(unix)]
pub(crate) fn preview(
    picked: &Path,
) -> Result<datazen_ui_api::NativeLanguagePackPreview, datazen_ui_api::NativeLanguagePackPreviewError>
{
    inspect_picked(picked).map(|(summary, _)| summary)
}

#[cfg(unix)]
fn inspect_picked(
    picked: &Path,
) -> Result<
    (datazen_ui_api::NativeLanguagePackPreview, Vec<u8>),
    datazen_ui_api::NativeLanguagePackPreviewError,
> {
    use datazen_ui_api::{NativeLanguagePackPreview, NativeLanguagePackPreviewError as E};
    use rustix::fs::{Mode, OFlags};
    use sha2::{Digest, Sha256};
    use std::io::Read;

    const ARCHIVE_LIMIT: usize = 4 * 1024 * 1024;
    const EXPANDED_LIMIT: u64 = 32 * 1024 * 1024;
    if !picked.is_absolute()
        || !picked
            .extension()
            .and_then(|value| value.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
        || !fs::symlink_metadata(picked).is_ok_and(|m| m.is_file())
    {
        return Err(E::Unreadable);
    }
    // Open one user-selected descriptor. Reject a final-component symlink
    // racing the precheck and never reopen the selected path for inspection.
    let fd = rustix::fs::open(
        picked,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|_| E::Unreadable)?;
    let file = fs::File::from(fd);
    if !file
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= ARCHIVE_LIMIT as u64)
    {
        return Err(E::Unreadable);
    }
    let mut bytes = Vec::new();
    file.take(ARCHIVE_LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| E::Unreadable)?;
    if bytes.len() > ARCHIVE_LIMIT {
        return Err(E::Invalid);
    }
    let scratch = tempfile::tempdir().map_err(|_| E::Unreadable)?;
    let hash = format!("{:x}", Sha256::digest(&bytes));
    let review = datazen::language_packs::inspect_language_pack_bytes(
        &bytes,
        scratch.path(),
        ARCHIVE_LIMIT,
        EXPANDED_LIMIT,
    )
    .map_err(|_| E::Invalid)?;
    Ok((
        NativeLanguagePackPreview {
            code: review.manifest.code,
            label: review.manifest.label,
            version: review.manifest.version,
            author: review.manifest.author,
            messages: review
                .domains
                .iter()
                .map(|domain| domain.message_count)
                .sum(),
            domains: review
                .domains
                .into_iter()
                .map(|domain| (domain.domain, domain.message_count))
                .collect(),
            sha256: hash,
        },
        bytes,
    ))
}

#[cfg(all(unix, test))]
#[test]
fn native_preview_requires_a_regular_selected_zip_and_never_rewrites_it() {
    use datazen_ui_api::NativeLanguagePackPreviewError as E;
    let root = tempfile::tempdir().unwrap();
    let bad = root.path().join("bad.zip");
    fs::write(&bad, b"invalid bytes").unwrap();
    assert_eq!(preview(&bad), Err(E::Invalid));
    assert_eq!(fs::read(&bad).unwrap(), b"invalid bytes".to_vec());
    let alias = root.path().join("alias.zip");
    std::os::unix::fs::symlink(&bad, &alias).unwrap();
    assert_eq!(preview(&alias), Err(E::Unreadable));
    assert_eq!(preview(Path::new("relative.zip")), Err(E::Unreadable));
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 2);
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
use datazen_ui_api::{
    NativeLanguagePackInstallError as InstallError,
    NativeLanguagePackInstallReview as InstallReview,
};

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[derive(Default)]
pub(crate) struct InstallReviewSlot {
    pending: Option<(InstallReview, Vec<u8>, std::time::Instant)>,
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl InstallReviewSlot {
    pub(crate) fn review(&mut self, picked: &Path) -> Result<InstallReview, InstallError> {
        self.pending = None;
        let (preview, bytes) = inspect_picked(picked).map_err(|error| match error {
            datazen_ui_api::NativeLanguagePackPreviewError::Unreadable => InstallError::Unreadable,
            _ => InstallError::Invalid,
        })?;
        if datazen_ui_api::BUILTIN_LOCALES
            .iter()
            .any(|reserved| reserved.eq_ignore_ascii_case(&preview.code))
        {
            return Err(InstallError::Invalid);
        }
        let review = InstallReview {
            token: uuid::Uuid::new_v4().to_string(),
            preview,
        };
        self.pending = Some((review.clone(), bytes, std::time::Instant::now()));
        Ok(review)
    }

    pub(crate) fn cancel(&mut self, token: &str) {
        if self
            .pending
            .as_ref()
            .is_some_and(|(review, _, _)| review.token == token)
        {
            self.pending = None;
        }
    }

    pub(crate) fn confirm(
        &mut self,
        token: &str,
        profile: &Path,
    ) -> Result<NativeInstalledLanguagePack, InstallError> {
        if !self
            .pending
            .as_ref()
            .is_some_and(|(review, _, _)| review.token == token)
        {
            return Err(InstallError::StaleReview);
        }
        let (review, bytes, opened) = self.pending.take().ok_or(InstallError::StaleReview)?;
        if opened.elapsed() > std::time::Duration::from_secs(300) {
            return Err(InstallError::StaleReview);
        }
        publish_review(profile, review, &bytes)
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn publish_review(
    profile: &Path,
    review: InstallReview,
    bytes: &[u8],
) -> Result<NativeInstalledLanguagePack, InstallError> {
    use rustix::{
        fs::{mkdirat, open, openat, renameat_with, Mode, OFlags, RenameFlags},
        io::Errno,
    };
    let directory_flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::DIRECTORY | OFlags::CLOEXEC;
    let profile_dir =
        open(profile, directory_flags, Mode::empty()).map_err(|_| InstallError::Unreadable)?;

    // The shared installer may replace a previous install, so confine it to
    // a fresh, private scratch directory. It never opens the original pick
    // again, nor does it manage replacement policy for the user's catalog.
    let scratch = tempfile::tempdir_in(profile).map_err(|_| InstallError::Unreadable)?;
    let zip = scratch.path().join("reviewed.zip");
    fs::write(&zip, bytes).map_err(|_| InstallError::Unreadable)?;
    let stage = scratch.path().join("verified");
    let validated = datazen::language_packs::install_from_zip(&zip, &stage)
        .map_err(|_| InstallError::Invalid)?;
    if validated.manifest.code != review.preview.code
        || validated.manifest.label != review.preview.label
        || validated.manifest.version != review.preview.version
    {
        return Err(InstallError::Invalid);
    }
    let message_count = validated
        .domains
        .iter()
        .try_fold(0usize, |total, domain| {
            total.checked_add(domain.message_count)
        })
        .ok_or(InstallError::Invalid)?;
    let code = validated.manifest.code;
    let installed_target = stage.join(&code);
    let metadata = fs::symlink_metadata(&installed_target).map_err(|_| InstallError::Unreadable)?;
    let revision =
        removal_revision(&installed_target, &metadata).map_err(|_| InstallError::Unreadable)?;
    let verified_dir =
        open(&stage, directory_flags, Mode::empty()).map_err(|_| InstallError::Unreadable)?;
    match mkdirat(
        &profile_dir,
        "language-packs",
        Mode::RUSR | Mode::WUSR | Mode::XUSR,
    ) {
        Ok(()) | Err(Errno::EXIST) => {}
        Err(_) => return Err(InstallError::Unreadable),
    }
    let packs = openat(
        &profile_dir,
        "language-packs",
        directory_flags,
        Mode::empty(),
    )
    .map_err(|_| InstallError::Unreadable)?;
    // The staged shared install above owns a different private directory.
    // Join the live mutation protocol only at the final no-clobber rename,
    // and use the exact same open directory descriptor under that guard.
    #[cfg(target_os = "linux")]
    let catalog_guard = datazen::language_packs::CatalogWriteGuard::try_lock(fs::File::from(packs))
        .map_err(|_| InstallError::Unreadable)?;
    #[cfg(target_os = "linux")]
    let destination = catalog_guard.directory();
    #[cfg(not(target_os = "linux"))]
    let destination = &packs;
    renameat_with(
        &verified_dir,
        code.as_str(),
        destination,
        code.as_str(),
        RenameFlags::NOREPLACE,
    )
    .map_err(|error| {
        if error == Errno::EXIST || error == Errno::NOTEMPTY {
            InstallError::AlreadyInstalled
        } else {
            InstallError::Unreadable
        }
    })?;
    Ok(NativeInstalledLanguagePack {
        code,
        label: validated.manifest.label,
        version: validated.manifest.version,
        message_count,
        author: validated.manifest.author,
        removal_revision: revision,
    })
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
#[test]
fn install_uses_only_current_review_bytes_and_never_overwrites() {
    use std::io::Write;
    let source = tempfile::tempdir().unwrap();
    let zip = source.path().join("pack.zip");
    {
        let mut writer = zip::ZipWriter::new(fs::File::create(&zip).unwrap());
        let opts = zip::write::SimpleFileOptions::default();
        writer.start_file("manifest.json", opts).unwrap();
        writer
            .write_all(br#"{"packVersion":1,"code":"ja","label":"Japanese","version":"1.0.0"}"#)
            .unwrap();
        writer.start_file("core.json", opts).unwrap();
        writer.write_all(br#"{"common.ok":"OK"}"#).unwrap();
        writer.finish().unwrap();
    }
    let profile = tempfile::tempdir().unwrap();
    let mut slot = InstallReviewSlot::default();
    let retired = slot.review(&zip).unwrap();
    slot.cancel(&retired.token);
    assert_eq!(
        slot.confirm(&retired.token, profile.path()),
        Err(InstallError::StaleReview)
    );
    assert!(!profile.path().join("language-packs").exists());

    let expired = slot.review(&zip).unwrap();
    if let Some((_, _, opened)) = slot.pending.as_mut() {
        *opened -= std::time::Duration::from_secs(301);
    }
    assert_eq!(
        slot.confirm(&expired.token, profile.path()),
        Err(InstallError::StaleReview)
    );
    assert!(!profile.path().join("language-packs").exists());

    #[cfg(target_os = "linux")]
    {
        use datazen::language_packs::CatalogWriteGuard;
        let catalog = profile.path().join("language-packs");
        fs::create_dir(&catalog).unwrap();
        let sibling = catalog.join("unmanaged-sentinel");
        fs::write(&sibling, b"peer bytes").unwrap();
        let competing_guard = CatalogWriteGuard::try_lock(fs::File::open(&catalog).unwrap())
            .unwrap_or_else(|_| panic!("first live catalog guard must succeed"));
        let mut attempt = InstallReviewSlot::default();
        let blocked = attempt.review(&zip).unwrap();
        assert_eq!(
            attempt.confirm(&blocked.token, profile.path()),
            Err(InstallError::Unreadable)
        );
        assert_eq!(
            attempt.confirm(&blocked.token, profile.path()),
            Err(InstallError::StaleReview)
        );
        assert!(
            !catalog.join("ja").exists(),
            "a competing live guard prevents publication"
        );
        assert_eq!(fs::read(&sibling).unwrap(), b"peer bytes");
        assert_eq!(
            fs::read_dir(profile.path()).unwrap().count(),
            1,
            "private staging is cleaned"
        );
        drop(competing_guard);
        // The regular confirmation below takes a new review after release;
        // the straight-line success and duplicate no-clobber remain tested.
    }

    let old = slot.review(&zip).unwrap();
    let current = slot.review(&zip).unwrap();
    slot.cancel(&old.token); // a late dismissal must not clear a newer review
    assert_eq!(
        slot.confirm(&old.token, profile.path()),
        Err(InstallError::StaleReview)
    );
    let mut other_adapter = InstallReviewSlot::default();
    assert_eq!(
        other_adapter.confirm(&current.token, profile.path()),
        Err(InstallError::StaleReview)
    );
    let duplicate = other_adapter.review(&zip).unwrap();
    fs::write(&zip, b"replacement from after the review").unwrap();
    let item = slot.confirm(&current.token, profile.path()).unwrap();
    assert_eq!(item.code, "ja");
    assert_eq!(list(profile.path()).unwrap(), vec![item]);
    let snapshot = read_messages(profile.path(), "ja").unwrap();
    assert_eq!(
        snapshot.messages.get("common.ok").map(String::as_str),
        Some("OK")
    );
    assert_eq!(
        read_messages(profile.path(), "zh-cn"),
        Err(Error::InvalidInstalledPack)
    );
    assert_eq!(
        read_messages(source.path(), "ja"),
        Err(Error::UnreadableDirectory)
    );
    assert_eq!(
        slot.confirm(&current.token, profile.path()),
        Err(InstallError::StaleReview)
    );
    let core = profile.path().join("language-packs/ja/core.json");
    let before = fs::read(core.as_path()).unwrap();
    assert_eq!(
        other_adapter.confirm(&duplicate.token, profile.path()),
        Err(InstallError::AlreadyInstalled)
    );
    assert_eq!(fs::read(core).unwrap(), before);
    assert_eq!(
        fs::read(&zip).unwrap(),
        b"replacement from after the review"
    );
}
