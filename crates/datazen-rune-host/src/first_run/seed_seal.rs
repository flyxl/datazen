use super::fs::{changed, same_entry, verify_directory};
use super::sample_publish::sample::NAME;
use rustix::fs::{openat, Mode, OFlags};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    ffi::OsStr,
    fs::{self, File},
    io,
    os::unix::fs::FileExt,
    path::Path,
};

struct Seal {
    name: &'static str,
    file: File,
    digest: [u8; 32],
}

fn fingerprint(file: &File) -> io::Result<[u8; 32]> {
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > 1_048_576 {
        return Err(changed());
    }
    let mut bytes = vec![0; meta.len() as usize];
    file.read_exact_at(&mut bytes, 0)?;
    if file.metadata()?.len() != meta.len() {
        return Err(changed());
    }
    Ok(Sha256::digest(&bytes).into())
}

impl Seal {
    fn new(dir: &File, name: &'static str) -> io::Result<Self> {
        let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
        let file = File::from(openat(dir, name, flags, Mode::empty())?);
        let digest = fingerprint(&file)?;
        Ok(Self { name, file, digest })
    }

    fn verify(&self, dir: &File) -> io::Result<()> {
        if !same_entry(dir, OsStr::new(self.name), &self.file)?
            || fingerprint(&self.file)? != self.digest
        {
            return Err(changed());
        }
        Ok(())
    }
}

fn entries(path: &Path) -> io::Result<BTreeSet<String>> {
    fs::read_dir(path)?
        .map(|e| e?.file_name().into_string().map_err(|_| changed()))
        .collect()
}

pub(super) struct SeedSeal {
    sample: File,
    db: Seal,
    root_files: Vec<Seal>,
}

impl SeedSeal {
    pub(super) fn capture(root: &File, path: &Path, sample: File) -> io::Result<Self> {
        let mut root_files = vec![Seal::new(root, "connections.json")?];
        if !super::fs::missing(root, OsStr::new("connections.json.lock"))? {
            root_files.push(Seal::new(root, "connections.json.lock")?);
        }
        let db = Seal::new(&sample, NAME)?;
        let seal = Self {
            sample,
            db,
            root_files,
        };
        seal.verify(root, path, false)?;
        Ok(seal)
    }

    pub(super) fn verify(&self, root: &File, path: &Path, has_settings: bool) -> io::Result<()> {
        verify_directory(root, path)?;
        let sample_path = path.join("sample");
        verify_directory(&self.sample, &sample_path)?;
        let mut expected: BTreeSet<String> =
            self.root_files.iter().map(|f| f.name.to_owned()).collect();
        expected.insert("sample".into());
        if has_settings {
            expected.insert("settings.json".into());
        }
        if entries(path)? != expected || entries(&sample_path)? != BTreeSet::from([NAME.into()]) {
            return Err(changed());
        }
        for f in &self.root_files {
            f.verify(root)?;
        }
        self.db.verify(&self.sample)
    }
}
