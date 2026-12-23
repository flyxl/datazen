use std::path::Path;

use super::ExportError;

const FORMAT_EXTENSION_ERROR: &str =
    "The selected file extension does not match the export format.";

/// Rejects a save destination whose suffix does not match the chosen export format.
pub fn validate_export_format_extension(
    path: &Path,
    expected_extension: &str,
) -> Result<(), ExportError> {
    if !path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case(expected_extension))
    {
        return Err(ExportError::Validation(FORMAT_EXTENSION_ERROR.into()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_matching_extensions_case_insensitively() {
        assert!(validate_export_format_extension(Path::new("export.CSV"), "csv").is_ok());
    }

    #[test]
    fn rejects_missing_and_mismatched_extensions() {
        for path in ["export", "export.json"] {
            let error = validate_export_format_extension(Path::new(path), "csv");
            assert!(
                matches!(error, Err(ExportError::Validation(message)) if message == FORMAT_EXTENSION_ERROR)
            );
        }
    }
}
