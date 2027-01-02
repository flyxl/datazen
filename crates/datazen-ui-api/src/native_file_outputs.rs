//! Native local output choices, exact destination spelling, and bounded ER export.

/// Validate the actual POSIX picker spelling before Path components can
/// normalize a trailing slash or '/.'. The chosen leaf must not be rewritten.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn is_owned_binary_picker_destination(path: &std::path::Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Some(rest) = path.as_os_str().as_bytes().strip_prefix(b"/") else {
        return false;
    };
    rest.split(|byte| *byte == b'/')
        .all(|part| !part.is_empty() && part != b"." && part != b".." && !part.contains(&0))
}

/// Outcome of one explicitly chosen bounded binary export.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeBinaryFileSaveOutcome {
    Saved,
    NotPublished,
    PublishedDurabilityUnknown,
}

/// The file suffix is part of the confirmed local ER export intent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeErExportFormat {
    Svg,
    Png,
}
impl NativeErExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Svg => "svg",
            Self::Png => "png",
        }
    }

    pub fn allows_destination(self, path: &std::path::Path) -> bool {
        path.is_absolute()
            && path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case(self.extension()))
    }

    pub fn allows_bytes(self, body: &[u8]) -> bool {
        match self {
            Self::Svg => {
                body.len() <= 2 * 1024 * 1024
                    && body.starts_with(b"<svg xmlns=\"http://www.w3.org/2000/svg\"")
                    && body.ends_with(b"</svg>")
            }
            Self::Png => body.len() <= 36 * 1024 * 1024 && body.starts_with(b"\x89PNG\r\n\x1a\n"),
        }
    }
}
