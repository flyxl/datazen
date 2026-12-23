//! Read only the registry belonging to this adapter. The picker is not a
//! registry, and nothing here can execute, serve, install or activate a package.
use datazen::workspace_apps::manager::LoadedWapp;
use datazen_ui_api::{
    parse_wapp_theme_pack_id, types::wapp::WappSummary, NativeThemePack, WappListDelivery,
    WappListError,
};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
};

pub(crate) type Snapshot = Result<Vec<WappSummary>, WappListError>;

#[derive(Default)]
pub(crate) struct WappListing(Option<(u32, Receiver<Snapshot>)>);

pub(crate) fn registry_is_safe(data_dir: &Path) -> bool {
    read_list(data_dir).is_ok()
}

impl WappListing {
    pub(crate) fn begin(&mut self, generation: u32, data_dir: PathBuf) -> bool {
        if self.0.is_some() {
            return false;
        }
        let (sender, receiver) = mpsc::sync_channel(1);
        if std::thread::Builder::new()
            .name("workspace-app-list".into())
            .spawn(move || {
                let _ = sender.send(read_list(&data_dir));
            })
            .is_err()
        {
            return false;
        }
        self.0 = Some((generation, receiver));
        true
    }

    pub(crate) fn poll(&mut self) -> Option<WappListDelivery> {
        let (generation, receiver) = self.0.as_ref()?;
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err(WappListError::Unreadable),
        };
        let generation = *generation;
        self.0 = None;
        Some(WappListDelivery { generation, result })
    }
}

#[cfg(not(unix))]
pub(crate) fn read_list(_data_dir: &Path) -> Snapshot {
    // Do not silently fall back to a path-based scan on other platforms.
    Err(WappListError::Unavailable)
}

#[cfg(unix)]
pub(crate) fn read_list(data_dir: &Path) -> Snapshot {
    unix::read_list(data_dir).map_err(|()| WappListError::Unreadable)
}

pub(crate) fn read_ai_manifests(data_dir: &Path) -> Result<Vec<LoadedWapp>, WappListError> {
    #[cfg(unix)]
    {
        unix::read_loaded(data_dir).map_err(|()| WappListError::Unreadable)
    }
    #[cfg(not(unix))]
    {
        let _ = data_dir;
        Err(WappListError::Unavailable)
    }
}

pub(crate) fn read_native_theme_pack(
    data_dir: &Path,
    pack_id: &str,
) -> Result<NativeThemePack, String> {
    let Some((wapp_id, theme_id)) = parse_wapp_theme_pack_id(Some(pack_id)) else {
        return Err("unsupported theme pack id".into());
    };
    #[cfg(unix)]
    {
        unix::read_native_theme_pack(data_dir, pack_id, &wapp_id, &theme_id)
    }
    #[cfg(not(unix))]
    {
        let _ = (data_dir, wapp_id, theme_id);
        Err("Native Wapp themes are unavailable on this host.".into())
    }
}

#[cfg(unix)]
mod unix {
    use super::WappSummary;
    use datazen::workspace_apps::{
        is_valid_wapp_id,
        manager::{LoadedWapp, ENABLED_MARKER_FILE},
        summary::WappSummary as OriginalSummary,
        validate_wapp_dir, MAX_WAPP_FILES, MAX_WAPP_UNCOMPRESSED,
    };
    use datazen_ui_api::NativeThemePack;
    use rustix::fs::{self, AtFlags, Dir, FileType, Mode, OFlags, Stat};
    use std::{
        ffi::OsStr,
        fs::{self as std_fs, File},
        io::{Read, Write},
        os::fd::OwnedFd,
        path::{Component, Path},
    };

    const MAX_REGISTRY_ENTRIES: usize = 512;
    const MAX_PACKAGES: usize = 64;
    const MAX_TOTAL_NODES: usize = 12_000;
    const MAX_DEPTH: usize = 20;
    const MAX_MANIFEST_OR_SVG: u64 = 256 * 1024;
    const MAX_THEME_TOKENS_BYTES: u64 = 1024 * 1024;
    const MAX_COPIED_CONTENT: u64 = 8 * 1024 * 1024;
    const DIR: OFlags = OFlags::RDONLY
        .union(OFlags::DIRECTORY)
        .union(OFlags::NOFOLLOW)
        .union(OFlags::CLOEXEC);

    // Resolve each configured root component beneath its parent handle. Never
    // follow a symlink (including in the native profile's absolute prefix) or
    // consult a sibling, a Tauri profile, or a picker path.
    fn open_registry(data_dir: &Path) -> Result<Option<OwnedFd>, ()> {
        if data_dir
            .components()
            .any(|part| matches!(part, Component::ParentDir | Component::Prefix(_)))
        {
            return Err(());
        }
        let start = if data_dir.is_absolute() { "/" } else { "." };
        let mut at = fs::open(start, DIR, Mode::empty()).map_err(|_| ())?;
        for part in data_dir
            .components()
            .chain([Component::Normal(OsStr::new("wapps"))])
        {
            let name = match part {
                Component::RootDir | Component::CurDir => continue,
                Component::Normal(name) => name,
                _ => return Err(()),
            };
            at = match fs::openat(&at, name, DIR, Mode::empty()) {
                Ok(child) => child,
                Err(rustix::io::Errno::NOENT) => return Ok(None),
                Err(_) => return Err(()),
            };
        }
        Ok(Some(at))
    }

    pub(super) fn read_list(data_dir: &Path) -> Result<Vec<WappSummary>, ()> {
        read_loaded(data_dir)?
            .into_iter()
            .map(|wapp| {
                let projection = OriginalSummary::from(&wapp);
                let json = serde_json::to_value(projection).map_err(|_| ())?;
                serde_json::from_value::<WappSummary>(json).map_err(|_| ())
            })
            .collect()
    }

    pub(super) fn read_loaded(data_dir: &Path) -> Result<Vec<LoadedWapp>, ()> {
        let Some(root) = open_registry(data_dir)? else {
            return Ok(Vec::new()); // No creation, including no scratch.
        };
        let mut result = Vec::new();
        let mut remaining_nodes = MAX_TOTAL_NODES;
        let mut remaining_copied_bytes = MAX_COPIED_CONTENT;
        for (index, entry) in Dir::read_from(&root).map_err(|_| ())?.enumerate() {
            if index >= MAX_REGISTRY_ENTRIES {
                return Err(());
            }
            let entry = entry.map_err(|_| ())?;
            let name = entry.file_name().to_str().map_err(|_| ())?;
            // Original staging/backup entries, or names that cannot belong to
            // this registry, aren't installed packages. Package-shaped names
            // must validate; they must not be discarded as if nothing existed.
            if name.starts_with('.') {
                continue;
            }
            if !is_valid_wapp_id(name) {
                inspect_foreign_entry(&root, name)?;
                continue;
            }
            if result.len() >= MAX_PACKAGES {
                return Err(());
            }
            let package = fs::openat(&root, name, DIR, Mode::empty()).map_err(|_| ())?;
            let enabled = match fs::statat(&package, ENABLED_MARKER_FILE, AtFlags::SYMLINK_NOFOLLOW)
            {
                Ok(stat) if single_regular(&stat) => true,
                Err(rustix::io::Errno::NOENT) => false,
                _ => return Err(()),
            };

            // The shared validator works over paths and reads the manifest and
            // SVG files. Give it a private, link-free snapshot. Other assets
            // are sparse size placeholders: validation only inspects their
            // type/size/extension/presence, never their contents. Nothing from
            // this temporary directory is published or made executable.
            let scratch = tempfile::tempdir().map_err(|_| ())?;
            let mirror = scratch.path().join(name);
            std_fs::create_dir(&mirror).map_err(|_| ())?;
            let mut budget = Budget {
                nodes: &mut remaining_nodes,
                copied_bytes: &mut remaining_copied_bytes,
                files: MAX_WAPP_FILES,
                package_bytes: MAX_WAPP_UNCOMPRESSED,
            };
            mirror_contents(&package, &mirror, 0, &mut budget)?;
            let manifest = validate_wapp_dir(&mirror).map_err(|_| ())?;
            result.push(LoadedWapp { manifest, enabled });
        }
        result.sort_by(|a, b| {
            a.manifest
                .name
                .cmp(&b.manifest.name)
                .then_with(|| a.manifest.id.cmp(&b.manifest.id))
        });
        Ok(result)
    }

    pub(super) fn read_native_theme_pack(
        data_dir: &Path,
        pack_id: &str,
        wapp_id: &str,
        theme_id: &str,
    ) -> Result<NativeThemePack, String> {
        let loaded = read_loaded(data_dir)
            .map_err(|_| "The installed Wapp registry is unreadable.".to_owned())?
            .into_iter()
            .find(|wapp| wapp.manifest.id == wapp_id && wapp.enabled)
            .ok_or_else(|| "The selected Wapp is missing or disabled.".to_owned())?;
        let theme = loaded
            .manifest
            .contributes
            .themes
            .iter()
            .find(|theme| theme.id == theme_id)
            .ok_or_else(|| "The selected theme is not declared by its Wapp.".to_owned())?;
        let bytes = read_package_file(data_dir, wapp_id, &theme.tokens_css)
            .map_err(|_| "The Wapp theme tokens are unavailable.".to_owned())?;
        let tokens_css = String::from_utf8(bytes)
            .map_err(|_| "The Wapp theme tokens are not valid UTF-8.".to_owned())?;
        Ok(NativeThemePack {
            pack_id: pack_id.to_owned(),
            modes: theme.modes.clone(),
            tokens_css,
        })
    }

    fn read_package_file(
        data_dir: &Path,
        wapp_id: &str,
        relative_path: &str,
    ) -> Result<Vec<u8>, ()> {
        let relative_path =
            datazen::workspace_apps::protocol::safe_relative_path(relative_path).map_err(|_| ())?;
        let root = open_registry(data_dir)?.ok_or(())?;
        let mut directory = fs::openat(&root, wapp_id, DIR, Mode::empty()).map_err(|_| ())?;
        let mut components = relative_path.components().peekable();
        loop {
            let component = components.next().ok_or(())?;
            let std::path::Component::Normal(name) = component else {
                return Err(());
            };
            if components.peek().is_some() {
                directory = fs::openat(&directory, name, DIR, Mode::empty()).map_err(|_| ())?;
                continue;
            }
            let file = fs::openat(
                &directory,
                name,
                OFlags::RDONLY
                    .union(OFlags::NOFOLLOW)
                    .union(OFlags::CLOEXEC),
                Mode::empty(),
            )
            .map_err(|_| ())?;
            let stat = fs::fstat(&file).map_err(|_| ())?;
            if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile
                || u64::try_from(stat.st_size).map_err(|_| ())? > MAX_THEME_TOKENS_BYTES
            {
                return Err(());
            }
            let mut reader = File::from(file).take(MAX_THEME_TOKENS_BYTES + 1);
            let mut bytes = Vec::new();
            reader.read_to_end(&mut bytes).map_err(|_| ())?;
            if bytes.len() as u64 > MAX_THEME_TOKENS_BYTES {
                return Err(());
            }
            return Ok(bytes);
        }
    }

    fn inspect_foreign_entry(root: &OwnedFd, name: &str) -> Result<(), ()> {
        let stat = fs::statat(root, name, AtFlags::SYMLINK_NOFOLLOW).map_err(|_| ())?;
        match FileType::from_raw_mode(stat.st_mode) {
            FileType::RegularFile => Ok(()),
            FileType::Directory => {
                let child = fs::openat(root, name, DIR, Mode::empty()).map_err(|_| ())?;
                match fs::statat(&child, "manifest.json", AtFlags::SYMLINK_NOFOLLOW) {
                    // A package claiming an invalid directory ID is a corrupt
                    // registry entry, not a successful empty snapshot.
                    Err(rustix::io::Errno::NOENT) => Ok(()),
                    _ => Err(()),
                }
            }
            _ => Err(()),
        }
    }

    struct Budget<'a> {
        nodes: &'a mut usize,
        copied_bytes: &'a mut u64,
        files: usize,
        package_bytes: u64,
    }

    fn mirror_contents(
        directory: &OwnedFd,
        mirror: &Path,
        depth: usize,
        budget: &mut Budget<'_>,
    ) -> Result<(), ()> {
        if depth > MAX_DEPTH {
            return Err(());
        }
        for entry in Dir::read_from(directory).map_err(|_| ())? {
            *budget.nodes = budget.nodes.checked_sub(1).ok_or(())?;
            let entry = entry.map_err(|_| ())?;
            let name = entry.file_name().to_str().map_err(|_| ())?;
            // Same package scanner convention: hidden state is never read.
            if name.starts_with('.') {
                continue;
            }
            let info = fs::statat(directory, name, AtFlags::SYMLINK_NOFOLLOW).map_err(|_| ())?;
            let destination = mirror.join(name);
            match FileType::from_raw_mode(info.st_mode) {
                FileType::Directory => {
                    let child = fs::openat(directory, name, DIR, Mode::empty()).map_err(|_| ())?;
                    std_fs::create_dir(&destination).map_err(|_| ())?;
                    mirror_contents(&child, &destination, depth + 1, budget)?;
                }
                FileType::RegularFile if single_regular(&info) => {
                    let bytes: u64 = info.st_size.try_into().map_err(|_| ())?;
                    budget.files = budget.files.checked_sub(1).ok_or(())?;
                    budget.package_bytes = budget.package_bytes.checked_sub(bytes).ok_or(())?;
                    let read_content = (depth == 0 && name == "manifest.json")
                        || destination
                            .extension()
                            .and_then(|ext| ext.to_str())
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"));
                    let mut output = File::create_new(destination).map_err(|_| ())?;
                    if read_content {
                        if bytes > MAX_MANIFEST_OR_SVG {
                            return Err(());
                        }
                        let flags = OFlags::RDONLY
                            | OFlags::NOFOLLOW
                            | OFlags::CLOEXEC
                            | OFlags::NONBLOCK
                            | OFlags::NOCTTY;
                        let input =
                            fs::openat(directory, name, flags, Mode::empty()).map_err(|_| ())?;
                        let observed = fs::fstat(&input).map_err(|_| ())?;
                        if !single_regular(&observed)
                            || observed.st_dev != info.st_dev
                            || observed.st_ino != info.st_ino
                            || observed.st_size != info.st_size
                        {
                            return Err(());
                        }
                        *budget.copied_bytes = budget.copied_bytes.checked_sub(bytes).ok_or(())?;
                        let mut content = Vec::new();
                        File::from(input)
                            .take(bytes + 1)
                            .read_to_end(&mut content)
                            .map_err(|_| ())?;
                        if content.len() as u64 != bytes {
                            return Err(());
                        }
                        output.write_all(&content).map_err(|_| ())?;
                    } else {
                        output.set_len(bytes).map_err(|_| ())?;
                    }
                }
                // Do not follow symlinks, hard links or special files, even
                // if a package contains other valid files.
                _ => return Err(()),
            }
        }
        Ok(())
    }

    fn single_regular(stat: &Stat) -> bool {
        FileType::from_raw_mode(stat.st_mode) == FileType::RegularFile && stat.st_nlink == 1
    }
}

#[cfg(all(test, unix))]
mod native_theme_pack_tests {
    use super::read_native_theme_pack;
    use std::fs;

    fn installed_theme(root: &std::path::Path, enabled: bool) -> std::path::PathBuf {
        let package = root.join("wapps/acme.theme-test");
        fs::create_dir_all(&package).expect("create isolated Wapp package");
        fs::write(
            package.join("manifest.json"),
            r#"{
                "id":"acme.theme-test",
                "name":"Theme Test",
                "version":"1.0.0",
                "apiVersion":2,
                "contributes":{"themes":[{
                    "id":"night",
                    "name":"Night",
                    "tokensCss":"themes/night.css",
                    "modes":["dark"]
                }]}
            }"#,
        )
        .expect("write isolated Wapp manifest");
        fs::create_dir_all(package.join("themes")).expect("create theme asset directory");
        fs::write(
            package.join("themes/night.css"),
            ".dark { --c-surface: #12101f; }",
        )
        .expect("write isolated theme tokens");
        if enabled {
            fs::write(package.join(".enabled"), b"1\n").expect("enable isolated Wapp");
        }
        package
    }

    #[test]
    fn reads_only_manifest_declared_theme_css_from_an_enabled_package() {
        let root = tempfile::tempdir().expect("create isolated Wapp registry");
        installed_theme(root.path(), true);
        let root_path = fs::canonicalize(root.path()).expect("canonicalize isolated registry");

        let pack = read_native_theme_pack(&root_path, "wapp:acme.theme-test:night")
            .expect("read declared enabled theme contribution");
        assert_eq!(pack.pack_id, "wapp:acme.theme-test:night");
        assert_eq!(pack.modes, ["dark"]);
        assert_eq!(pack.tokens_css, ".dark { --c-surface: #12101f; }");
    }

    #[test]
    fn disabled_and_undeclared_theme_contributions_are_refused() {
        let root = tempfile::tempdir().expect("create isolated Wapp registry");
        installed_theme(root.path(), false);
        let root_path = fs::canonicalize(root.path()).expect("canonicalize isolated registry");
        assert!(read_native_theme_pack(&root_path, "wapp:acme.theme-test:night").is_err());

        let package = root.path().join("wapps/acme.theme-test");
        fs::write(package.join(".enabled"), b"1\n").expect("enable isolated Wapp");
        assert!(read_native_theme_pack(&root_path, "wapp:acme.theme-test:unknown").is_err());
    }
}
