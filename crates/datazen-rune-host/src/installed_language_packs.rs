use datazen::language_packs::LanguagePackManager;
use datazen_ui_api::{NativeInstalledLanguagePack, NativeInstalledLanguagePacksError as Error};
use std::{fs, io, path::Path};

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
        let name = entry.file_name().into_string().map_err(|_| Error::InvalidInstalledPack)?;
        if name.starts_with('.') { continue; }
        let kind = entry.file_type().map_err(|_| Error::UnreadableDirectory)?;
        if kind.is_symlink() { return Err(Error::InvalidInstalledPack); }
        if !kind.is_dir() { continue; }
        if rows.len() >= 128 { return Err(Error::InvalidInstalledPack); }
        let verified = manager.read_messages(&name).map_err(|_| Error::InvalidInstalledPack)?;
        rows.push(NativeInstalledLanguagePack { code: verified.code, label: verified.label });
    }
    rows.sort_by(|a, b| a.code.cmp(&b.code));
    Ok(rows)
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
        let manifest = br#"{"packVersion":1,"code":"ja","label":"Japanese","version":"1.0.0"}"#;
        let core = br#"{"common.ok":"OK"}"#;
        fs::write(ja.join("manifest.json"), manifest).unwrap();
        fs::write(ja.join("core.json"), core).unwrap();
        assert_eq!(list(tmp.path()).unwrap(), vec![NativeInstalledLanguagePack {
            code: "ja".into(), label: "Japanese".into(),
        }]);
        assert_eq!(fs::read(ja.join("manifest.json")).unwrap(), manifest.to_vec());
        assert_eq!(fs::read(ja.join("core.json")).unwrap(), core.to_vec());
        fs::write(ja.join("core.json"), br#"{"common.ok":[]}"#).unwrap();
        assert_eq!(list(tmp.path()), Err(Error::InvalidInstalledPack));
    }
}

#[cfg(unix)]
pub(crate) fn preview(
    picked: &Path,
) -> Result<datazen_ui_api::NativeLanguagePackPreview, datazen_ui_api::NativeLanguagePackPreviewError> {
    use datazen_ui_api::{NativeLanguagePackPreview, NativeLanguagePackPreviewError as E};
    use rustix::fs::{Mode, OFlags};
    use sha2::{Digest, Sha256};
    use std::io::Read;

    const ARCHIVE_LIMIT: usize = 4 * 1024 * 1024;
    const EXPANDED_LIMIT: u64 = 32 * 1024 * 1024;
    if !picked.is_absolute()
        || !picked.extension().and_then(|value| value.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("zip"))
        || !fs::symlink_metadata(picked).is_ok_and(|m| m.is_file())
    {
        return Err(E::Unreadable);
    }
    // Open one user-selected descriptor. Reject a final-component symlink
    // racing the precheck and never reopen the selected path for inspection.
    let fd = rustix::fs::open(picked,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty()).map_err(|_| E::Unreadable)?;
    let file = fs::File::from(fd);
    if !file.metadata().is_ok_and(|m| m.is_file() && m.len() <= ARCHIVE_LIMIT as u64) {
        return Err(E::Unreadable);
    }
    let mut bytes = Vec::new();
    file.take(ARCHIVE_LIMIT as u64 + 1).read_to_end(&mut bytes).map_err(|_| E::Unreadable)?;
    if bytes.len() > ARCHIVE_LIMIT { return Err(E::Invalid); }
    let scratch = tempfile::tempdir().map_err(|_| E::Unreadable)?;
    let hash = format!("{:x}", Sha256::digest(&bytes));
    let review = datazen::language_packs::inspect_language_pack_bytes(
        &bytes, scratch.path(), ARCHIVE_LIMIT, EXPANDED_LIMIT,
    ).map_err(|_| E::Invalid)?;
    Ok(NativeLanguagePackPreview {
        code: review.manifest.code,
        label: review.manifest.label,
        version: review.manifest.version,
        messages: review.domains.iter().map(|domain| domain.message_count).sum(),
        sha256: hash,
    })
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
