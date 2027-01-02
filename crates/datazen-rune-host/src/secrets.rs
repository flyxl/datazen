
use std::path::{Path, PathBuf};

pub const KEYRING_SERVICE: &str = "datazen-native";
pub const KEYRING_ACCOUNT: &str = "app-encryption-key";
const KEY_FILE: &str = ".key";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyBackend {
    File,
    Keyring,
}

pub fn resolve_key_backend() -> KeyBackend {
    backend_from_env_value(std::env::var("DATAZEN_NATIVE_KEYRING").as_deref().ok())
}

pub fn backend_from_env_value(value: Option<&str>) -> KeyBackend {
    match value {
        Some("file") => KeyBackend::File,
        _ => KeyBackend::Keyring,
    }
}

pub fn load_or_create_master_key(data_dir: &Path, backend: KeyBackend) -> Result<[u8; 32], String> {
    load_master_key(data_dir, backend, true)
}

pub(crate) fn load_master_key(
    data_dir: &Path,
    backend: KeyBackend,
    allow_create: bool,
) -> Result<[u8; 32], String> {
    match backend {
        KeyBackend::File => load_from_file(data_dir, allow_create),
        KeyBackend::Keyring => load_or_create_via_keyring(
            data_dir,
            keyring::v1::Entry::new(KEYRING_SERVICE, KEYRING_ACCOUNT),
            allow_create,
        ),
    }
}

pub(crate) fn load_ai_profile_key(
    data_dir: &Path,
    backend: KeyBackend,
    allow_create: bool,
) -> Result<[u8; 32], String> {
    match backend {
        KeyBackend::File => load_from_file(data_dir, allow_create),
        KeyBackend::Keyring => load_or_create_via_keyring(
            data_dir,
            keyring::v1::Entry::new(KEYRING_SERVICE, "ai-profile-encryption-key"),
            allow_create,
        ),
    }
}

pub(crate) fn read_archive_key(data_dir: &Path, ai: bool) -> Result<[u8; 32], String> {
    if resolve_key_backend() == KeyBackend::File {
        return load_from_file(data_dir, false);
    }
    let account = if ai {
        "ai-profile-encryption-key"
    } else {
        KEYRING_ACCOUNT
    };
    match keyring::v1::Entry::new(KEYRING_SERVICE, account).and_then(|entry| entry.get_password()) {
        Ok(key) => decode_key_b64(&key),
        Err(_) => legacy_key_or_fail(data_dir),
    }
}

fn key_file_path(data_dir: &Path) -> PathBuf {
    data_dir.join(KEY_FILE)
}

fn read_key_file(data_dir: &Path) -> Result<Option<[u8; 32]>, String> {
    match std::fs::read_to_string(key_file_path(data_dir)) {
        Ok(key) => decode_key_b64(&key).map(Some),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err("the password key file is unreadable".into()),
    }
}

fn create_key_file(data_dir: &Path) -> Result<[u8; 32], String> {
    use std::io::Write;
    let key = generate_key();
    let write_error = |_| "could not create the password key file".to_string();
    std::fs::create_dir_all(data_dir).map_err(write_error)?;
    let mut tmp = tempfile::NamedTempFile::new_in(data_dir).map_err(write_error)?;
    tmp.write_all(encode_key_b64(&key).as_bytes())
        .map_err(write_error)?;
    tmp.as_file().sync_all().map_err(write_error)?;
    match tmp.persist_noclobber(key_file_path(data_dir)) {
        Ok(_) => Ok(key),
        Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
            read_key_file(data_dir)?.ok_or_else(|| "the password key file disappeared".into())
        }
        Err(_) => Err("could not create the password key file".into()),
    }
}

fn remove_key_file(data_dir: &Path) {
    let path = key_file_path(data_dir);
    if path.is_file() {
        let _ = std::fs::remove_file(&path);
    }
}

fn generate_key() -> [u8; 32] {
    use rand::RngCore;
    let mut key = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut key);
    key
}

fn decode_key_b64(value: &str) -> Result<[u8; 32], String> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(value.trim())
        .map_err(|_| "the stored password key is invalid")?;
    bytes
        .try_into()
        .map_err(|_| "the stored password key is invalid".into())
}

const MISSING_KEY: &str = "restore the original password encryption key";

fn load_from_file(data_dir: &Path, allow_create: bool) -> Result<[u8; 32], String> {
    match read_key_file(data_dir)? {
        Some(key) => Ok(key),
        None if allow_create => create_key_file(data_dir),
        None => Err(MISSING_KEY.into()),
    }
}

fn load_or_create_via_keyring(
    data_dir: &Path,
    entry: keyring::v1::Result<keyring::v1::Entry>,
    allow_create: bool,
) -> Result<[u8; 32], String> {
    let entry = match entry {
        Ok(entry) => entry,
        Err(_) => return legacy_key_or_fail(data_dir),
    };
    resolve_keyring_key(data_dir, entry.get_password(), allow_create, |key| {
        entry.set_password(key)
    })
}

fn resolve_keyring_key(
    data_dir: &Path,
    read: keyring::v1::Result<String>,
    allow_create: bool,
    store: impl FnOnce(&str) -> keyring::v1::Result<()>,
) -> Result<[u8; 32], String> {
    match read {
        Ok(key_b64) => {
            let key = decode_key_b64(&key_b64)?;
            if matches!(read_key_file(data_dir), Ok(Some(file_key)) if file_key == key) {
                remove_key_file(data_dir);
            }
            Ok(key)
        }
        Err(keyring::v1::Error::NoEntry) => {
            if let Some(key) = read_key_file(data_dir)? {
                if store(&encode_key_b64(&key)).is_ok() {
                    remove_key_file(data_dir);
                }
                return Ok(key);
            }
            if !allow_create {
                return Err(MISSING_KEY.into());
            }
            let key = generate_key();
            store(&encode_key_b64(&key)).map_err(|_| {
                "could not store the password encryption key in the OS keychain; configure DATAZEN_NATIVE_KEYRING=file to opt into a key file".to_string()
            })?;
            Ok(key)
        }
        Err(_) => legacy_key_or_fail(data_dir),
    }
}

fn encode_key_b64(key: &[u8; 32]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(key)
}

fn legacy_key_or_fail(data_dir: &Path) -> Result<[u8; 32], String> {
    if let Some(key) = read_key_file(data_dir)? {
        return Ok(key);
    }
    Err("the OS keychain is unavailable; restore the keychain or use the original .key with DATAZEN_NATIVE_KEYRING=file".into())
}

#[cfg(test)]
pub(crate) fn unavailable_keyring(data_dir: &Path, allow_create: bool) -> Result<[u8; 32], String> {
    load_or_create_via_keyring(
        data_dir,
        Err(keyring::v1::Error::NoDefaultStore),
        allow_create,
    )
}

#[cfg(test)]
mod tests;
