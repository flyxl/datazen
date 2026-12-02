//! Bounded ZIP extraction for desktop application backups.

use crate::path_safety::{validate_zip_entry_path, MAX_COMPRESSION_RATIO};
use std::fs::{self, File, OpenOptions};
use std::io::{copy, Read};
use std::path::{Path, PathBuf};
use zip::ZipArchive;

/// Maximum total uncompressed bytes allowed when extracting app-data ZIP archives.
pub const MAX_UNCOMPRESSED_BYTES: u64 = 512 * 1024 * 1024;

/// Maximum number of entries in an app-data ZIP archive.
pub const MAX_ZIP_ENTRIES: usize = 100_000;

#[derive(Clone, Copy, Debug)]
pub struct ZipExtractLimits {
    pub max_uncompressed_bytes: u64,
    pub max_compression_ratio: u64,
    pub max_entries: usize,
}

impl Default for ZipExtractLimits {
    fn default() -> Self {
        Self {
            max_uncompressed_bytes: MAX_UNCOMPRESSED_BYTES,
            max_compression_ratio: MAX_COMPRESSION_RATIO,
            max_entries: MAX_ZIP_ENTRIES,
        }
    }
}

fn zip_bomb_err(message: impl Into<String>) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, message.into())
}

fn ratio_exceeds_limit(uncompressed: u64, compressed: u64, max_ratio: u64) -> bool {
    if compressed == 0 {
        return uncompressed > 0;
    }
    (uncompressed as u128) > (compressed as u128) * max_ratio as u128
}

fn check_compression_ratio(
    uncompressed: u64,
    compressed: u64,
    max_ratio: u64,
    context: &str,
) -> std::io::Result<()> {
    if ratio_exceeds_limit(uncompressed, compressed, max_ratio) {
        return Err(zip_bomb_err(format!(
            "zip bomb: compression ratio exceeded ({context})"
        )));
    }
    Ok(())
}

fn check_uncompressed_total(total: u64, max_bytes: u64) -> std::io::Result<()> {
    if total > max_bytes {
        return Err(zip_bomb_err(format!(
            "zip bomb: uncompressed size limit exceeded ({total} > {max_bytes})"
        )));
    }
    Ok(())
}

struct LimitedZipReader<'a, R: Read> {
    inner: R,
    entry_remaining: u64,
    total_written: &'a mut u64,
    max_uncompressed_bytes: u64,
}

impl<R: Read> Read for LimitedZipReader<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        if n == 0 {
            return Ok(0);
        }

        let n = n as u64;
        *self.total_written = self
            .total_written
            .checked_add(n)
            .ok_or_else(|| zip_bomb_err("zip bomb: uncompressed size limit exceeded (overflow)"))?;
        check_uncompressed_total(*self.total_written, self.max_uncompressed_bytes)?;

        if n > self.entry_remaining {
            return Err(zip_bomb_err(format!(
                "zip bomb: entry exceeded declared uncompressed size ({n} bytes over limit)"
            )));
        }
        self.entry_remaining -= n;
        Ok(n as usize)
    }
}

pub fn extract_zip_to_dir(zip_path: &Path, dest: &Path) -> std::io::Result<()> {
    extract_zip_to_dir_with_limits(zip_path, dest, ZipExtractLimits::default())
}

pub fn extract_zip_to_dir_with_limits(
    zip_path: &Path,
    dest: &Path,
    limits: ZipExtractLimits,
) -> std::io::Result<()> {
    let file = File::open(zip_path)?;
    extract_zip(file, dest, limits)
}

fn archive_entry_path(name: &str) -> std::io::Result<PathBuf> {
    let relative = validate_zip_entry_path(name)?;
    let mut normalized = PathBuf::new();
    for component in relative.components() {
        let std::path::Component::Normal(part) = component else {
            continue;
        };
        let text = part.to_string_lossy();
        // Windows normalizes trailing dots/spaces, supports alternate data
        // streams through a colon, and reserves DOS device names at any depth.
        let basename = text
            .split('.')
            .next()
            .unwrap_or_default()
            .to_ascii_uppercase();
        let device = matches!(basename.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || basename
                .strip_prefix("COM")
                .or_else(|| basename.strip_prefix("LPT"))
                .is_some_and(|number| {
                    matches!(
                        number,
                        "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                    )
                });
        if text.contains([':', '\0']) || text.ends_with(['.', ' ']) || device {
            return Err(zip_bomb_err("Invalid archive entry name"));
        }
        normalized.push(part);
    }
    if normalized.components().count() > 256 {
        return Err(zip_bomb_err("Archive entry path is too deep"));
    }
    Ok(normalized)
}

/// Extract a ZIP from an already opened file into private scratch storage.
pub fn extract_zip(file: File, dest: &Path, limits: ZipExtractLimits) -> std::io::Result<()> {
    fs::create_dir_all(dest)?;
    let mut archive = ZipArchive::new(file)?;

    let entry_count = archive.len();
    if entry_count > limits.max_entries {
        return Err(zip_bomb_err(format!(
            "zip bomb: too many entries ({entry_count} > {})",
            limits.max_entries
        )));
    }

    let mut names = std::collections::HashSet::new();
    let mut total_uncompressed: u64 = 0;
    let mut total_compressed: u64 = 0;

    for i in 0..entry_count {
        let entry = archive.by_index(i)?;
        let entry_name = entry.name().to_string();
        let rel = archive_entry_path(&entry_name)?;
        if rel.as_os_str().is_empty() || !names.insert(rel) || entry.is_symlink() {
            return Err(zip_bomb_err("Invalid or duplicate archive entry"));
        }
        let is_dir = entry_name.ends_with('/') || entry.is_dir();

        if !is_dir {
            let uncompressed = entry.size();
            let compressed = entry.compressed_size();

            check_compression_ratio(
                uncompressed,
                compressed,
                limits.max_compression_ratio,
                "file entry",
            )?;

            total_uncompressed = total_uncompressed
                .checked_add(uncompressed)
                .ok_or_else(|| {
                    zip_bomb_err("zip bomb: uncompressed size limit exceeded (overflow)")
                })?;
            total_compressed = total_compressed
                .checked_add(compressed)
                .ok_or_else(|| zip_bomb_err("zip bomb: compressed size overflow"))?;
            check_uncompressed_total(total_uncompressed, limits.max_uncompressed_bytes)?;
        }
    }

    if total_compressed > 0 {
        check_compression_ratio(
            total_uncompressed,
            total_compressed,
            limits.max_compression_ratio,
            "archive total",
        )?;
    }

    let mut bytes_written: u64 = 0;

    for i in 0..entry_count {
        let mut entry = archive.by_index(i)?;
        let entry_name = entry.name().to_string();
        let rel = archive_entry_path(&entry_name)?;
        let out_path = dest.join(&rel);

        if entry_name.ends_with('/') || entry.is_dir() {
            fs::create_dir_all(&out_path)?;
        } else {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out_file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&out_path)?;
            let entry_size = entry.size();
            let mut limited = LimitedZipReader {
                inner: &mut entry,
                entry_remaining: entry_size,
                total_written: &mut bytes_written,
                max_uncompressed_bytes: limits.max_uncompressed_bytes,
            };
            copy(&mut limited, &mut out_file)?;
            if limited.entry_remaining != 0 {
                return Err(zip_bomb_err(
                    "Archive entry is shorter than its declared size",
                ));
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zip_names_have_a_single_portable_destination() {
        assert_eq!(
            archive_entry_path("./data//settings.json").unwrap(),
            PathBuf::from("data/settings.json")
        );
        for name in [
            "data/../settings.json",
            "data/CON.sql",
            "data/COM¹",
            "data/NUL",
            "data/settings.json:alternate",
            "data/settings.json.",
            "data/settings.json ",
        ] {
            assert!(archive_entry_path(name).is_err(), "{name}");
        }
    }
}
