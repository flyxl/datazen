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
#[path = "first_run/tests.rs"]
mod tests;
