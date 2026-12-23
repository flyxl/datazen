//! Admit only positively empty profiles and keep a directory handle across the welcome window.
use super::fs::{
    changed, create_directory, empty_except, missing, open_directory, verify_directory, StagedFile,
};
use std::{
    ffi::OsStr,
    fs::{self, File},
    io::{self, Write},
    path::{Component, Path, PathBuf},
};

pub struct Fresh {
    root: PathBuf,
    ancestor: PathBuf,
    owner: File,
}

impl Fresh {
    pub fn inspect(root: &Path) -> Option<Self> {
        if !root.is_absolute() {
            return None;
        }
        let mut ancestor = root;
        loop {
            match fs::symlink_metadata(ancestor) {
                Ok(_) => break,
                Err(e) if e.kind() == io::ErrorKind::NotFound => ancestor = ancestor.parent()?,
                Err(_) => return None,
            }
        }
        let owner = open_directory(ancestor).ok()?;
        verify_directory(&owner, ancestor).ok()?;
        if ancestor == root && !empty_except(&owner, None).ok()? {
            return None;
        }
        Some(Self {
            root: root.into(),
            ancestor: ancestor.into(),
            owner,
        })
    }

    pub fn can_publish_connection(&self) -> bool {
        self.ancestor != self.root
            && matches!(fs::symlink_metadata(&self.root), Err(e) if e.kind() == io::ErrorKind::NotFound)
    }

    fn ensure_directory(&mut self, destination: &Path) -> io::Result<()> {
        verify_directory(&self.owner, &self.ancestor)?;
        let remaining = destination
            .strip_prefix(&self.ancestor)
            .map_err(|_| changed())?;
        for part in remaining.components() {
            let Component::Normal(name) = part else {
                return Err(changed());
            };
            let child = create_directory(&self.owner, name)?;
            self.ancestor.push(name);
            self.owner = child;
        }
        verify_directory(&self.owner, destination)
    }

    /// Prepare missing ancestors only after the user has explicitly chosen to open.
    /// Keep the profile itself absent so publication cannot replace an existing directory.
    pub fn prepare_connection_parent(&mut self) -> io::Result<(&File, &Path)> {
        if !self.can_publish_connection() {
            return Err(changed());
        }
        let parent = self.root.parent().ok_or_else(changed)?.to_owned();
        self.ensure_directory(&parent)?;
        let leaf = self.root.file_name().ok_or_else(changed)?;
        if !missing(&self.owner, leaf)? {
            return Err(changed());
        }
        Ok((&self.owner, &self.root))
    }

    pub fn finish(&mut self, version: i32) -> io::Result<()> {
        let root = self.root.clone();
        self.ensure_directory(&root)?;
        if !empty_except(&self.owner, None)? {
            return Err(changed());
        }
        let mut stage = StagedFile::new(&self.owner)?;
        serde_json::to_writer(
            &mut stage.file,
            &serde_json::json!({"onboarding":{"completed":true,"version":version}}),
        )?;
        stage.file.flush()?;
        stage.file.sync_all()?;
        verify_directory(&self.owner, &self.root)?;
        if !empty_except(&self.owner, Some(stage.name()))? {
            return Err(changed());
        }
        stage.publish(OsStr::new("settings.json"))?;
        // Publication is authoritative even if some filesystems cannot sync directories.
        let _ = self.owner.sync_all();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancelled_first_launch_changes_nothing_then_completion_is_durable() {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path().canonicalize().unwrap().join("new/profile");
        drop(Fresh::inspect(&root).unwrap());
        assert!(!root.exists());
        Fresh::inspect(&root).unwrap().finish(1).unwrap();
        let saved: serde_json::Value =
            serde_json::from_slice(&fs::read(root.join("settings.json")).unwrap()).unwrap();
        assert_eq!(
            saved,
            serde_json::json!({"onboarding":{"completed":true,"version":1}})
        );
        assert!(Fresh::inspect(&root).is_none());
    }

    #[test]
    fn sample_can_prepare_missing_ancestors_without_taking_over_an_empty_profile() {
        let fixture = tempfile::tempdir().unwrap();
        let parent = fixture.path().canonicalize().unwrap().join("missing");
        let root = parent.join("profile");
        let mut fresh = Fresh::inspect(&root).unwrap();
        assert!(fresh.can_publish_connection());
        assert!(!parent.exists());
        let (_, destination) = fresh.prepare_connection_parent().unwrap();
        assert_eq!(destination, root);
        assert!(parent.is_dir());
        assert!(!root.exists());
        fs::create_dir(&root).unwrap();
        assert!(!fresh.can_publish_connection());
        assert!(fresh.prepare_connection_parent().is_err());
        assert!(!Fresh::inspect(&root).unwrap().can_publish_connection());
    }

    #[test]
    fn existing_unknown_broken_and_replaced_profiles_are_not_adopted() {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path().canonicalize().unwrap().join("profile");
        fs::create_dir(&root).unwrap();
        let mut pending = Fresh::inspect(&root).unwrap();
        fs::rename(&root, fixture.path().canonicalize().unwrap().join("old")).unwrap();
        fs::create_dir(&root).unwrap();
        assert!(pending.finish(1).is_err());
        for name in ["connections.json", "settings.json", "unrecognized"] {
            let file = root.join(name);
            fs::write(&file, b"broken").unwrap();
            assert!(Fresh::inspect(&root).is_none());
            fs::remove_file(file).unwrap();
        }
        let mut pending = Fresh::inspect(&root).unwrap();
        let settings = root.join("settings.json");
        std::os::unix::fs::symlink("missing", &settings).unwrap();
        assert!(Fresh::inspect(&root).is_none());
        assert!(pending.finish(1).is_err());
        assert!(settings.is_symlink());
    }
}
