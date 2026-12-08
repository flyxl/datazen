use rustix::fs::{
    fstat, mkdirat, open, openat, renameat_with, statat, unlinkat, AtFlags, Dir, Mode, OFlags,
    RenameFlags,
};
use std::{
    ffi::OsStr,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
};

const DIRECTORY: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

pub(super) fn changed() -> io::Error {
    io::Error::other("First-run profile directory changed")
}

pub(super) fn open_directory(path: &Path) -> io::Result<File> {
    Ok(File::from(open(path, DIRECTORY, Mode::empty())?))
}

pub(super) fn create_directory(parent: &File, name: &OsStr) -> io::Result<File> {
    mkdirat(parent, name, Mode::RUSR | Mode::WUSR | Mode::XUSR)?;
    Ok(File::from(openat(parent, name, DIRECTORY, Mode::empty())?))
}

pub(super) fn same_entry(parent: &File, name: &OsStr, expected: &File) -> io::Result<bool> {
    let expected = fstat(expected)?;
    let actual = statat(parent, name, AtFlags::SYMLINK_NOFOLLOW)?;
    Ok((expected.st_dev, expected.st_ino) == (actual.st_dev, actual.st_ino))
}

pub(super) fn verify_directory(expected: &File, path: &Path) -> io::Result<()> {
    if !path.is_absolute() || fs::canonicalize(path)? != path {
        return Err(changed());
    }
    let actual = fstat(open_directory(path)?)?;
    let expected = fstat(expected)?;
    if (expected.st_dev, expected.st_ino) != (actual.st_dev, actual.st_ino) {
        return Err(changed());
    }
    Ok(())
}

pub(super) fn missing(parent: &File, name: &OsStr) -> io::Result<bool> {
    match statat(parent, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(_) => Ok(false),
        Err(rustix::io::Errno::NOENT) => Ok(true),
        Err(error) => Err(error.into()),
    }
}

pub(super) fn empty_except(dir: &File, allowed: Option<&OsStr>) -> io::Result<bool> {
    use std::os::unix::ffi::OsStrExt;

    for item in Dir::read_from(dir)? {
        let item = item?;
        let name = item.file_name().to_bytes();
        if name != b"." && name != b".." && !allowed.is_some_and(|value| value.as_bytes() == name) {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(super) struct StagedFile<'a> {
    parent: &'a File,
    name: String,
    pub file: File,
}

impl<'a> StagedFile<'a> {
    pub(super) fn new(parent: &'a File) -> io::Result<Self> {
        let name = format!(".onboarding-{}", uuid::Uuid::new_v4());
        let flags =
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let file = File::from(openat(
            parent,
            name.as_str(),
            flags,
            Mode::RUSR | Mode::WUSR,
        )?);
        Ok(Self { parent, name, file })
    }

    pub(super) fn name(&self) -> &OsStr {
        self.name.as_ref()
    }

    pub(super) fn verify(&self) -> io::Result<()> {
        if !same_entry(self.parent, self.name(), &self.file)? {
            return Err(changed());
        }
        Ok(())
    }

    pub(super) fn publish(&self, name: &OsStr) -> io::Result<()> {
        self.verify()?;
        renameat_with(
            self.parent,
            self.name(),
            self.parent,
            name,
            RenameFlags::NOREPLACE,
        )?;
        Ok(())
    }
}

impl Drop for StagedFile<'_> {
    fn drop(&mut self) {
        if matches!(same_entry(self.parent, self.name(), &self.file), Ok(true)) {
            let _ = unlinkat(self.parent, self.name(), AtFlags::empty());
        }
    }
}

pub(super) struct StagedDirectory {
    parent: File,
    name: String,
    pub path: PathBuf,
    pub directory: File,
}

impl StagedDirectory {
    pub(super) fn new(parent: &File, path: &Path) -> io::Result<Self> {
        verify_directory(parent, path)?;
        let name = format!(".datazen-onboarding-{}", uuid::Uuid::new_v4());
        let parent = parent.try_clone()?;
        let directory = create_directory(&parent, name.as_ref())?;
        Ok(Self {
            parent,
            path: path.join(&name),
            name,
            directory,
        })
    }

    pub(super) fn verify(&self) -> io::Result<()> {
        if !same_entry(&self.parent, self.name.as_ref(), &self.directory)? {
            return Err(changed());
        }
        verify_directory(&self.directory, &self.path)
    }

    pub(super) fn publish(&self, leaf: &OsStr) -> io::Result<()> {
        self.verify()?;
        renameat_with(
            &self.parent,
            self.name.as_str(),
            &self.parent,
            leaf,
            RenameFlags::NOREPLACE,
        )?;
        Ok(())
    }
}

impl Drop for StagedDirectory {
    fn drop(&mut self) {
        if self.verify().is_ok() {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}
