use crate::Translate;

const FORMAT_LABELS: [&str; 3] = ["DataZen", "TablePlus", "Encrypted connection"];

const KEY_PASSWORD_REQUIRED: &str = "connShare.error.passwordRequired";
const KEY_ENCRYPTED_IMPORT_PASSWORD_REQUIRED: &str =
    "connShare.error.encryptedImportPasswordRequired";
const KEY_DBX_ENCRYPTED_PASSWORD_REQUIRED: &str = "connShare.error.dbxEncryptedPasswordRequired";
const KEY_DATAZEN_ENCRYPTED_PASSWORD_REQUIRED: &str =
    "connShare.error.datazenEncryptedPasswordRequired";
const KEY_DATAZEN_PASSWORD_REQUIRED: &str = "connShare.error.datazenPasswordRequired";
const KEY_INVALID_UTF8: &str = "connShare.error.invalidUtf8";
const KEY_UNRECOGNIZED_FORMAT: &str = "connShare.error.unrecognizedFormat";
const KEY_NO_FILES: &str = "connShare.error.noFiles";
const KEY_DECRYPTION_WRONG_PASSWORD: &str = "connShare.error.decryptionWrongPassword";
const KEY_MISSING_CONNECTIONS_FIELD: &str = "connShare.error.missingConnectionsField";
const KEY_MISSING_CONNECTIONS: &str = "connShare.error.missingConnections";
const KEY_DBX_WRONG_PASSPHRASE: &str = "connShare.error.dbxWrongPassphrase";
const KEY_DBX_MISSING_CONNECTIONS: &str = "connShare.error.dbxMissingConnections";
const KEY_FORMAT_PASSWORD_REQUIRED: &str = "connShare.error.formatPasswordRequired";
const KEY_INVALID_FILE_TOO_SHORT: &str = "connShare.error.invalidFileTooShort";
const KEY_INVALID_FILE_ENCRYPTION_TYPE: &str = "connShare.error.invalidFileEncryptionType";
const KEY_INVALID_FILE_RNCRYPTOR_VERSION: &str = "connShare.error.invalidFileRncryptorVersion";
const KEY_DECRYPTION_FAILED_LEGACY_HINT: &str = "connShare.error.decryptionFailedLegacyHint";
const KEY_DECRYPTION_FAILED: &str = "connShare.error.decryptionFailed";
const KEY_INVALID_JSON_AFTER_DECRYPT: &str = "connShare.error.invalidJsonAfterDecrypt";
const KEY_PAYLOAD_NOT_UTF8: &str = "connShare.error.payloadNotUtf8";
const KEY_READ_FAILED: &str = "connShare.error.readFailed";
const KEY_UNKNOWN_IMPORT_SOURCE: &str = "connShare.error.unknownImportSource";
const KEY_IMPORT_SUCCESS_WITH_SKIPPED: &str = "connShare.importSuccessWithSkipped";
const KEY_IMPORT_SUCCESS: &str = "connShare.importSuccess";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectionImportResult {
    pub imported: u64,
    pub overwritten: u64,
    pub groups_added: u64,
    pub skipped: Option<Vec<String>>,
}

pub enum ShareErrorSource<'a> {
    String(&'a str),
    Error { message: &'a str },
    Other,
}

fn extract_format_label(message: &str) -> Option<&'static str> {
    FORMAT_LABELS
        .iter()
        .copied()
        .find(|label| message.contains(label))
}

fn exact_key(message: &str) -> Option<&'static str> {
    match message {
        "Password is required" => Some(KEY_PASSWORD_REQUIRED),
        "Password is required for encrypted connection import" => {
            Some(KEY_ENCRYPTED_IMPORT_PASSWORD_REQUIRED)
        }
        "Password is required for DBX encrypted import" => {
            Some(KEY_DBX_ENCRYPTED_PASSWORD_REQUIRED)
        }
        "Password is required for DataZen encrypted import" => {
            Some(KEY_DATAZEN_ENCRYPTED_PASSWORD_REQUIRED)
        }
        "Password is required for DataZen import" => Some(KEY_DATAZEN_PASSWORD_REQUIRED),
        "Import file is not valid UTF-8 text (for DataZen use .datazenconnection)" => {
            Some(KEY_INVALID_UTF8)
        }
        "Unrecognized connection import format" => Some(KEY_UNRECOGNIZED_FORMAT),
        "No connection files to import" => Some(KEY_NO_FILES),
        "Decryption failed: wrong password" => Some(KEY_DECRYPTION_WRONG_PASSWORD),
        "Invalid import file: missing 'connections' field" => Some(KEY_MISSING_CONNECTIONS_FIELD),
        "missing connections" => Some(KEY_MISSING_CONNECTIONS),
        "DBX decryption failed: wrong passphrase" => Some(KEY_DBX_WRONG_PASSPHRASE),
        "DBX import: missing connections array" => Some(KEY_DBX_MISSING_CONNECTIONS),
        _ => None,
    }
}

pub fn translate_connection_share_error(
    message: &str,
    t: &dyn Translate,
    fallback: &str,
) -> String {
    let trimmed = message.trim();
    if trimmed.is_empty() {
        return fallback.to_owned();
    }
    if let Some(key) = exact_key(trimmed) {
        return t.translate(key, &[]);
    }
    if let Some(format) = extract_format_label(trimmed) {
        if trimmed == format!("Password is required for {format} import") {
            return t.translate(
                KEY_FORMAT_PASSWORD_REQUIRED,
                &[("format", format.to_owned())],
            );
        }
        if trimmed == format!("Invalid {format} file: too short") {
            return t.translate(KEY_INVALID_FILE_TOO_SHORT, &[("format", format.to_owned())]);
        }
        if trimmed == format!("Invalid {format} file: expected password-based encryption") {
            return t.translate(
                KEY_INVALID_FILE_ENCRYPTION_TYPE,
                &[("format", format.to_owned())],
            );
        }
        if trimmed.starts_with(&format!(
            "Invalid {format} file: unsupported RNCryptor version"
        )) {
            return t.translate(
                KEY_INVALID_FILE_RNCRYPTOR_VERSION,
                &[("format", format.to_owned())],
            );
        }
        if trimmed.starts_with(&format!(
            "{format} decryption failed: wrong password or corrupt file"
        )) && trimmed.contains("Legacy DataZen")
        {
            return t.translate(
                KEY_DECRYPTION_FAILED_LEGACY_HINT,
                &[("format", format.to_owned())],
            );
        }
        if trimmed == format!("{format} decryption failed: wrong password or corrupt file") {
            return t.translate(KEY_DECRYPTION_FAILED, &[("format", format.to_owned())]);
        }
        if trimmed.starts_with(&format!("Invalid {format} JSON after decrypt:")) {
            return t.translate(
                KEY_INVALID_JSON_AFTER_DECRYPT,
                &[("format", format.to_owned())],
            );
        }
        if trimmed.starts_with(&format!("{format} payload is not UTF-8:")) {
            return t.translate(KEY_PAYLOAD_NOT_UTF8, &[("format", format.to_owned())]);
        }
    }
    if trimmed.starts_with("Failed to read ") {
        return t.translate(KEY_READ_FAILED, &[]);
    }
    if trimmed.starts_with("Unknown import source: ") {
        return t.translate(KEY_UNKNOWN_IMPORT_SOURCE, &[]);
    }
    trimmed.to_owned()
}

pub fn ipc_connection_share_error(
    source: ShareErrorSource<'_>,
    t: &dyn Translate,
    fallback: &str,
) -> String {
    let raw = match source {
        ShareErrorSource::String(message) if !message.trim().is_empty() => message,
        ShareErrorSource::Error { message } if !message.trim().is_empty() => message,
        _ => return fallback.to_owned(),
    };
    translate_connection_share_error(raw, t, fallback)
}

pub fn format_connection_import_success(
    result: &ConnectionImportResult,
    t: &dyn Translate,
) -> String {
    let skipped = result.skipped.as_ref().map_or(0, Vec::len);
    if skipped > 0 {
        let skipped_text = result
            .skipped
            .as_ref()
            .map(|items| items.join(","))
            .unwrap_or_default();
        return t.translate(
            KEY_IMPORT_SUCCESS_WITH_SKIPPED,
            &[
                ("imported", result.imported.to_string()),
                ("overwritten", result.overwritten.to_string()),
                ("groupsAdded", result.groups_added.to_string()),
                ("skipped", skipped_text),
            ],
        );
    }
    t.translate(
        KEY_IMPORT_SUCCESS,
        &[
            ("imported", result.imported.to_string()),
            ("overwritten", result.overwritten.to_string()),
            ("groupsAdded", result.groups_added.to_string()),
        ],
    )
}

#[cfg(test)]
mod tests;
