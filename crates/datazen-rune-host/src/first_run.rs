//! A first run is positively empty, not merely missing the onboarding setting.
//! Keep an open directory identity across the welcome window. Never adopt an
//! existing legacy profile and never overwrite another process's settings.
use std::{fs::{self, File}, io::{self, Write}, os::unix::fs::MetadataExt, path::{Path, PathBuf}};

pub struct Fresh {
    root: PathBuf,
    ancestor: PathBuf,
    owner: File,
}

fn real_directory(path: &Path) -> io::Result<bool> {
    if fs::canonicalize(path)? != path { return Ok(false); }
    Ok(fs::symlink_metadata(path)?.is_dir())
}

fn empty(path: &Path) -> io::Result<bool> {
    Ok(real_directory(path)? && fs::read_dir(path)?.next().is_none())
}

impl Fresh {
    pub fn inspect(root: &Path) -> Option<Self> {
        if !root.is_absolute() { return None; }
        let mut ancestor = root;
        loop {
            match fs::symlink_metadata(ancestor) {
                Ok(_) => break,
                Err(e) if e.kind() == io::ErrorKind::NotFound => ancestor = ancestor.parent()?,
                Err(_) => return None,
            }
        }
        if !real_directory(ancestor).ok()? || (ancestor == root && !empty(root).ok()?) {
            return None;
        }
        Some(Self { root: root.into(), ancestor: ancestor.into(), owner: File::open(ancestor).ok()? })
    }

    /// Admit only a missing leaf with an already pinned immediate parent.
    /// Other fresh profiles can still use the unchanged Skip path.
    pub fn sample_parent(&self) -> Option<(&File, &Path)> {
        if self.root.parent()? != self.ancestor { return None; }
        let err = fs::symlink_metadata(&self.root).err()?;
        (err.kind() == io::ErrorKind::NotFound).then_some((&self.owner, self.root.as_path()))
    }

    pub fn finish(&mut self, version: i32) -> io::Result<()> {
        let refused = || io::Error::other("first-run profile changed");
        let original = self.owner.metadata()?;
        let now = fs::symlink_metadata(&self.ancestor)?;
        if !real_directory(&self.ancestor)? || (original.dev(), original.ino()) != (now.dev(), now.ino()) {
            return Err(refused());
        }
        // Walk from the pinned directory, refusing existing/symlinked path components.
        use std::os::fd::AsRawFd;
        let mut dir = self.owner.try_clone()?;
        let remaining = self.root.strip_prefix(&self.ancestor).map_err(|_| refused())?.to_owned();
        for part in remaining.components() {
            let std::path::Component::Normal(name) = part else { return Err(refused()) };
            let child = PathBuf::from(format!("/proc/self/fd/{}", dir.as_raw_fd())).join(name);
            fs::create_dir(&child)?;
            dir = File::open(child)?;
            self.ancestor.push(name);
            self.owner = dir.try_clone()?;
        }
        let pinned = PathBuf::from(format!("/proc/self/fd/{}", dir.as_raw_fd()));
        let identity = dir.metadata()?;
        let verify = || -> io::Result<()> {
            let live = fs::symlink_metadata(&self.root)?;
            if !real_directory(&self.root)? || (live.dev(),live.ino()) != (identity.dev(),identity.ino()) {
                return Err(refused());
            }
            Ok(())
        };
        verify()?;
        if fs::read_dir(&pinned)?.next().is_some() { return Err(refused()); }
        let mut tmp = tempfile::NamedTempFile::new_in(&pinned)?;
        serde_json::to_writer(&mut tmp, &serde_json::json!({"onboarding":{"completed":true,"version":version}}))?;
        tmp.flush()?;
        tmp.as_file().sync_all()?;
        verify()?;
        for item in fs::read_dir(&pinned)? {
            if item?.path() != tmp.path() { return Err(refused()); }
        }
        tmp.persist_noclobber(pinned.join("settings.json")).map_err(|e|e.error)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancelled_first_launch_changes_nothing_then_completion_is_durable() {
        let fixture=tempfile::tempdir().unwrap();
        let root=fixture.path().join("new/profile");
        drop(Fresh::inspect(&root).unwrap());
        assert!(!root.exists());
        Fresh::inspect(&root).unwrap().finish(1).unwrap();
        let saved: serde_json::Value=serde_json::from_slice(&fs::read(root.join("settings.json")).unwrap()).unwrap();
        assert_eq!(saved, serde_json::json!({"onboarding":{"completed":true,"version":1}}));
        assert!(Fresh::inspect(&root).is_none());
    }

    #[test]
    fn sample_requires_missing_leaf_and_preexisting_immediate_parent() {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path().join("profile");
        let fresh = Fresh::inspect(&root).unwrap();
        assert!(fresh.sample_parent().is_some());
        assert!(!root.exists());
        fs::create_dir(&root).unwrap();
        assert!(fresh.sample_parent().is_none());
        assert!(Fresh::inspect(&root).unwrap().sample_parent().is_none());
        assert!(Fresh::inspect(&root.join("missing").join("profile")).unwrap().sample_parent().is_none());
    }

    #[test]
    fn existing_unknown_broken_and_replaced_profiles_are_not_adopted() {
        let fixture=tempfile::tempdir().unwrap();
        let root=fixture.path().join("profile");
        fs::create_dir(&root).unwrap();
        let mut pending=Fresh::inspect(&root).unwrap();
        fs::rename(&root,fixture.path().join("old")).unwrap();
        fs::create_dir(&root).unwrap();
        assert!(pending.finish(1).is_err());
        for name in ["connections.json", "settings.json", "unrecognized"] {
            let file=root.join(name);
            fs::write(&file,b"broken").unwrap();
            assert!(Fresh::inspect(&root).is_none());
            fs::remove_file(file).unwrap();
        }
        let mut pending=Fresh::inspect(&root).unwrap();
        let settings=root.join("settings.json");
        std::os::unix::fs::symlink("missing",&settings).unwrap();
        assert!(Fresh::inspect(&root).is_none());
        assert!(pending.finish(1).is_err());
        assert!(settings.is_symlink());
    }
}
