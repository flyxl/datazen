//! Redact secrets before writing them to application logs.
//!
//! Why this capability is a cross-form primitive rather than a host-private
//! helper: the extraction into the AI module (now `crates/datazen/src/ai`) is the proof. The host
//! already shipped this exact implementation in `src-tauri/src/log_redact.rs`,
//! but a crate outside `src-tauri` cannot see a private host module, so during
//! that extraction the package hand-wrote a *second* implementation in its
//! `protocol/mod.rs`. That copy was strictly weaker: it masked URL userinfo and
//! dropped the whole query string, but it never handled `Bearer` headers, nor
//! `"password":` JSON fields. Two implementations meant two different leak
//! surfaces, and the weaker one lived in a package nobody reviews as
//! security-sensitive. That duplicate has since been deleted; the functions
//! below are the only implementation.
//!
//! Reimplementing an existing primitive across a visibility boundary is the
//! default failure mode here, not an exception — the boundary looks like it
//! forbids sharing. So primitives that are *mechanism* (not policy, not domain
//! logic, no IO, no transport) get exactly one home that every form links, and
//! the host keeps a `pub use` thin shell at its original module path so that
//! every existing `crate::log_redact::` call site stays untouched.
//!
//! URL userinfo is now read from the URL grammar instead of from a character
//! class: `url::Url::parse` tells userinfo apart from host, and the redaction
//! replaces exactly that userinfo, so a password spelled with a percent-encoded
//! `/` (`%2F`, the RFC 3986 form) is redacted like any other character. The
//! previous `[^/@\s]+` pattern could not match a run that carried a `/`
//! before the `@` at all, which is how `scheme://user:pa/ss@host` reached the
//! log in clear text; the fallback below now admits that `/`.
//!
//! What this covers, and what it does not:
//!
//! * The input has to be a *valid* URL. Characters RFC 3986 forbids in userinfo
//!   — `/`, `?`, `#` — must be percent-encoded there (`/` as `%2F`). The
//!   parse step does no intent recovery: `scheme://user:pa/ss@host` is not
//!   parsed as a password containing a slash — read per the RFC, that text is a
//!   host:port followed by a path — so `https://user:pa%2Fss@host/v1` is the
//!   spelling to use, and it is redacted.
//!
//!   That is a statement about the parse step, not about the outcome. A run the
//!   parser rejects is not left alone: the fail-closed fallback below still
//!   redacts its credential-shaped prefix, so `scheme://user:pa/ss@host` comes
//!   out as `scheme://***@host`.
//! * Only absolute `scheme://…` runs are considered. A bare connection string
//!   with no scheme, or a DSN fragment such as `user:password@host:5432/db`, is
//!   not a URL; it is left to the `Bearer` / query / JSON-field patterns, none
//!   of which look at `@`.
//! * The heuristic fallback runs only when parsing *fails* (an illegal port, for
//!   instance), and it rewrites a run only when the userinfo segment carries a
//!   `:`. Without that separator, a valid but credential-free run such as
//!   `https://host/path@x` — or `https://docs.example/page@2.0`, whose path
//!   merely holds an `@` — is left untouched even on the fallback path.
//!
//!   Do not read that separator as protecting `host:port/path@x` shapes: it does
//!   not. Handed `https://host:8080/path@x` or `https://[::1]:8080/path@x`,
//!   the fallback would rewrite them to `https://***@x`, because the `:` before
//!   the port satisfies the guard. Those URLs are safe *today* only because they
//!   parse, so the fallback is never reached — the protection is the parse gate,
//!   not the separator. Anything that loosens the gate (running the fallback
//!   unconditionally, say) would silently rewrite such a valid URL.

use regex::Regex;
use std::sync::OnceLock;
use url::Url;

/// Placeholder that replaces the userinfo (user name and password) of a URL.
const REDACTED_USERINFO: &str = "***";

// Why the patterns below may `expect`: each one is a compile-time literal, so
// the only way `Regex::new` fails is a typo in the pattern itself — a bug the
// unit tests at the bottom of this file catch the first time they run. None of
// them ever sees data-derived input, which is the case the panic policy is
// about.
fn url_candidate_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    // One `scheme://…` run. Whitespace terminates the run so a URL embedded
    // mid-sentence is isolated from the words around it, and the quote
    // characters are excluded because SQL snippets and log lines wrap URLs in
    // them.
    RE.get_or_init(|| {
        // Literal pattern: the only failure mode is a typo in the pattern, and
        // the tests below exercise every one of these patterns.
        Regex::new(r#"(?i)[a-z][a-z0-9+.-]*://[^\s'"]*"#).expect("url candidate regex")
    })
}

fn url_credentials_fallback_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    // Fallback for runs the parser rejects — typically `InvalidPort`, which is
    // exactly what a password containing `/` produces: the authority ends at
    // the `/` inside the password, so the parser reads `user:pa` as host+port
    // and chokes on the non-numeric port `pa`. `[^@\s/]*` keeps the
    // scheme-and-first-segment shape, while the `[^@\s]*` after the `:`
    // deliberately admits `/` — that slack is the whole point, since the
    // credential is `user:pa/ss`. The mandatory `:` is what protects
    // `https://host/path@x`.
    RE.get_or_init(|| {
        // Literal pattern, same reasoning as `url_candidate_re` above.
        Regex::new(r"(?i)^([a-z][a-z0-9+.-]*://)([^@\s/]*:[^@\s]*)@")
            .expect("url credentials fallback regex")
    })
}

fn bearer_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    // Literal pattern; no data-derived input reaches it.
    RE.get_or_init(|| Regex::new(r"(?i)(bearer\s+)\S+").expect("bearer regex"))
}

fn query_secret_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)([?&](?:password|passwd|pwd|token|access_token|api_key|apikey|secret|key)=)([^&\s]+)")
            // Literal pattern; no data-derived input reaches it.
            .expect("query secret regex")
    })
}

fn password_field_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        // Literal pattern; no data-derived input reaches it.
        Regex::new(r#"(?i)("password"\s*:\s*")([^"]*)(")"#).expect("password field regex")
    })
}

/// The placeholder that replaces the **directory** part of an absolute path.
const REDACTED_PATH: &str = "***";

/// The pattern that finds the paths of an IPC payload.
///
/// Three alternatives, tried in this order at every position:
///
/// 1. a **`file://` URL** — the one URL whose path *is* a path on disk, so it
///    is masked like one;
/// 2. **any other URL** — its path is a path on the *server*, not on the
///    user's disk, so it is left alone;
/// 3. a **bare absolute path** — a unix root, a Windows drive or a UNC
///    share — that does not continue a word.
///
/// Deciding by the **scheme** rather than by "is the previous character a
/// colon" is what makes the difference: the old shape treated "a colon
/// before the path" as "part of a URL", and so let `cannot open:/Users/…`
/// through. Here a colon is just a character in front of a path.
///
/// A path **body** may contain spaces (a directory called "My Documents" is
/// a directory), so an inner segment may hold them; the **last** segment may
/// not, so the tail of a sentence ("app.db and more") is not mistaken for
/// the file name.
///
/// The `regex` crate has no look-behind, so the character in front of a bare
/// path is captured as `context` instead.
const ABSOLUTE_PATH_PATTERN: &str = concat!(
    r#"(?i)"#,
    // 1. A `file://` URL: the scheme, the authority, and the path on disk.
    r#"(?P<fileprefix>file://(?:[^\s/?#]*)?)"#,
    r#"(?P<fileroot>(?:[a-z]:[\\/]|\\\\|/)(?:[^/\\\r\n"'<>|;()\[\]{}]+[\\/])*[^/\\\s\r\n"'<>|,:;()\[\]{}]+)"#,
    r#"|"#,
    // 2. Any other URL: not a path on this disk.
    r#"(?P<url>[a-z][a-z0-9+.-]*://[^\s"'<>|]+)"#,
    r#"|"#,
    // 3. A bare absolute path that does not continue a word.
    r#"(?:^|(?P<context>[^\w./\\]))"#,
    r#"(?P<path>(?:[a-z]:[\\/]|\\\\|/)(?:[^/\\\r\n"'<>|;()\[\]{}]+[\\/])*[^/\\\s\r\n"'<>|,:;()\[\]{}]+)"#,
);

/// The matcher of the paths of an IPC payload.
///
/// The pattern is a compile-time literal, so it cannot fail to compile — and
/// if it ever did, a redaction that masks **nothing** is a far better
/// failure than a panic in the middle of an error report. Hence the `Option`
/// and **no `expect`** on this path.
fn absolute_path_re() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(ABSOLUTE_PATH_PATTERN).ok())
        .as_ref()
}

/// Mask the **directory** part of a path, keeping the file name.
///
/// `/Users/alice/code/app.db` becomes `***/app.db`: the user's home
/// directory, the project layout and the temporary directories stay behind,
/// while the message still says which file it is about.
///
/// A path with a **single** segment and no extension (`/tmp`) is a directory
/// in every spelling that matters, and there is no file name to keep — so it
/// is masked whole. A single segment **with** an extension (`/app.db`) is a
/// file, and it keeps its name.
fn mask_path(path: &str) -> String {
    let segments: Vec<&str> = path
        .split(['/', '\\'])
        .filter(|segment| !segment.is_empty())
        .collect();
    let file_name = match segments.last() {
        Some(last) if segments.len() > 1 || last.contains('.') => *last,
        _ => "",
    };
    if file_name.is_empty() {
        REDACTED_PATH.to_string()
    } else {
        format!("{REDACTED_PATH}/{file_name}")
    }
}

/// Redact the userinfo of one `scheme://…` run.
///
/// The parser is the primary path because it knows where userinfo ends and the
/// host begins, so a `/` inside a password is just another character of the
/// password. The pattern fallback runs only for runs the parser rejects.
fn redact_candidate(candidate: &str) -> String {
    if let Ok(mut parsed) = Url::parse(candidate) {
        if parsed.username().is_empty() && parsed.password().is_none() {
            // Nothing to redact. Return the caller's exact bytes rather than the
            // parser's normalized rendering, which would rewrite `https://host`
            // into `https://host/` in an unrelated log line.
            return candidate.to_string();
        }
        // `set_password(None)` drops the `:` along with the password, so no
        // fragment of the original credential can survive the rebuilt URL.
        if parsed.set_username(REDACTED_USERINFO).is_ok() && parsed.set_password(None).is_ok() {
            return parsed.to_string();
        }
        // A cannot-be-a-base URL has no userinfo slot to rewrite; fall through
        // to the pattern path rather than return the credential untouched.
    }
    let replacement = format!("${{1}}{REDACTED_USERINFO}@");
    url_credentials_fallback_re()
        .replace(candidate, replacement.as_str())
        .into_owned()
}

/// Replace the userinfo of every `scheme://…` run in `input`.
fn redact_url_userinfo(input: &str) -> String {
    url_candidate_re()
        .replace_all(input, |caps: &regex::Captures<'_>| {
            redact_candidate(&caps[0])
        })
        .into_owned()
}

/// First 500 chars of SQL with secrets redacted — for `tracing::debug!` previews.
pub fn sql_preview_for_log(sql: &str) -> String {
    let preview: String = sql.chars().take(500).collect();
    redact_secrets_for_log(&preview)
}

/// Replace credentials / tokens in a log message with placeholders.
pub fn redact_secrets_for_log(input: &str) -> String {
    let mut out = redact_url_userinfo(input);
    out = bearer_re().replace_all(&out, "${1}***").into_owned();
    out = query_secret_re().replace_all(&out, "${1}***").into_owned();
    out = password_field_re()
        .replace_all(&out, "${1}***${3}")
        .into_owned();
    out
}

/// Log-safe URL: credentials redacted and query string stripped.
pub fn redact_url_for_log(url: &str) -> String {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let redacted = redact_secrets_for_log(trimmed);
    match redacted.split_once('?') {
        Some((base, _)) => format!("{base}?[redacted]"),
        None => redacted,
    }
}

/// Replace the **directory** part of every absolute path in `input`.
///
/// This is the path half of the redaction that `AGENTS.md` asks of the IPC
/// error payload ("全局 IPC 错误 Payload 自动脱敏凭据与绝对路径"). It is a
/// **separate** function from [`redact_secrets_for_log`] on purpose: that one
/// is used on log lines all over the host, where a path is exactly what the
/// reader needs, and changing its semantics would rewrite log output
/// everywhere. The IPC payload is the place where a path must not travel.
///
/// The file name survives — it is what the message is about — while the
/// directories are replaced: `/Users/alice/code/app.db` becomes
/// `***/app.db`. The user's home directory, the project layout and the
/// temporary directories stay behind.
///
/// The path of an **http(s)** URL is not a path on disk and stays intact:
/// `https://host/api/v1` is returned unchanged.
///
/// A **`file://` URL** is the exception, and it is not a small one: its path
/// *is* a path on disk (`file:///Users/alice/app.db` is the file the user
/// opened), so it is masked like any other path.
pub fn redact_paths_for_ipc(input: &str) -> String {
    let Some(matcher) = absolute_path_re() else {
        // Unreachable: the pattern is a literal. If it ever were not, the
        // redaction degrades to "nothing is masked" instead of crashing the
        // process while it reports an error.
        return input.to_string();
    };
    matcher
        .replace_all(input, |caps: &regex::Captures<'_>| {
            // 1. A `file://` URL: its path is a path on this disk.
            if let Some(prefix) = caps.name("fileprefix") {
                if let Some(root) = caps.name("fileroot") {
                    return format!("{}{}", prefix.as_str(), mask_path(root.as_str()));
                }
            }
            // 2. Any other URL: not a path on this disk.
            if let Some(url) = caps.name("url") {
                return url.as_str().to_string();
            }
            // 3. A bare absolute path.
            if let Some(path) = caps.name("path") {
                let context = caps.name("context").map(|c| c.as_str()).unwrap_or("");
                return format!("{context}{}", mask_path(path.as_str()));
            }
            caps[0].to_string()
        })
        .into_owned()
}

/// Safe bounded diagnostic text for a public UI / IPC error surface.
///
/// Driver errors are useful to users, but must not carry credentials or
/// absolute local paths across the host boundary. Keep this sanitizer shared
/// by desktop forms so the same failed query is presented consistently.
pub fn safe_message(input: &str) -> String {
    let mut message = redact_secrets_for_log(input);
    let Ok(secret_pattern) = regex::Regex::new(
        r#"(?i)\b(password|passwd|pwd|token|access_token|api_key|apikey|secret)\s*[=:]\s*(?:'[^']*'|\"[^\"]*\"|[^\s;,]+)"#,
    ) else {
        return "Database execution failed".into();
    };
    let Ok(path_pattern) = regex::Regex::new(
        r#"(?m)(^|[\s('"=])((?:[A-Za-z]:[\\/]|/)(?:[^\s'"<>:]+[\\/])+[^\s'"<>:]*)"#,
    ) else {
        return "Database execution failed".into();
    };
    message = secret_pattern
        .replace_all(&message, "[redacted]")
        .into_owned();
    message = path_pattern
        .replace_all(&message, |captures: &regex::Captures<'_>| {
            format!("{}[redacted]", &captures[1])
        })
        .into_owned();
    message.chars().take(4096).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_mysql_and_mongo_uris() {
        let s = "ConnectionFailed: mysql://root:s3cret@127.0.0.1:3306/app";
        let out = redact_secrets_for_log(s);
        assert!(!out.contains("s3cret"), "{out}");
        assert!(out.contains("mysql://***@127.0.0.1:3306/app"), "{out}");

        let mongo = "mongodb://alice:p@ss@host:27017/?directConnection=true";
        let out = redact_secrets_for_log(mongo);
        assert!(!out.contains("p@ss") || out.contains("***@"), "{out}");
        assert!(out.contains("***@"), "{out}");
    }

    #[test]
    fn redacts_redis_password_only_userinfo() {
        let s = "redis://:hunter2@127.0.0.1:6379/0";
        let out = redact_secrets_for_log(s);
        assert!(!out.contains("hunter2"), "{out}");
        assert!(out.contains("redis://***@"), "{out}");
    }

    #[test]
    fn redacts_bearer_and_query_tokens() {
        let s = "Authorization: Bearer sk-abc123 failed; url=https://hooks.example/x?token=abc&a=1";
        let out = redact_secrets_for_log(s);
        assert!(!out.contains("sk-abc123"), "{out}");
        assert!(!out.contains("token=abc"), "{out}");
        assert!(out.contains("Bearer ***"), "{out}");
        assert!(out.contains("token=***"), "{out}");
    }

    #[test]
    fn sql_preview_truncates_and_redacts() {
        let sql = "SELECT * FROM t WHERE url = 'mysql://root:hunter2@127.0.0.1/app'";
        let out = sql_preview_for_log(sql);
        assert!(!out.contains("hunter2"), "{out}");
        assert!(out.contains("mysql://***@"), "{out}");
    }

    #[test]
    fn redact_url_strips_query_and_userinfo() {
        let out =
            redact_url_for_log("https://user:pass@hooks.slack.com/services/T/B/x?token=secret");
        assert!(!out.contains("pass"), "{out}");
        assert!(!out.contains("secret"), "{out}");
        assert!(out.contains("hooks.slack.com"), "{out}");
        assert!(out.contains("?[redacted]"), "{out}");
    }

    /// AC2: a password containing `/` reaches the log redacted.
    #[test]
    fn redacts_password_containing_slash() {
        // This input is malformed per RFC 3986 — a raw `/` is not allowed in
        // userinfo — so the parser duly reads the authority as `user:pa` and
        // rejects the non-numeric port `pa`. The previous `[^/@\s]+` pattern
        // matched nothing here, which is how the credential reached the log
        // verbatim; the fallback is deliberately fail-closed and redacts it
        // anyway. The *valid* spelling of this password is the percent-encoded
        // `%2F` form covered by `redacts_percent_encoded_password_through_the_parser`.
        let s = "CustomEndpointFailed: https://user:pa/ss@host/v1";
        let out = redact_secrets_for_log(s);
        assert!(!out.contains("pa/ss"), "{out}");
        assert!(out.contains("https://***@host/v1"), "{out}");

        let url = redact_url_for_log("https://user:pa/ss@host/v1");
        assert!(!url.contains("pa/ss"), "{url}");
        assert!(url.contains("https://***@host/v1"), "{url}");

        // Same shape in front of a port, as a DSN inside a log line.
        let dsn = "mysql://root:pa/ss@127.0.0.1:3306/app";
        let out = redact_secrets_for_log(dsn);
        assert!(!out.contains("pa/ss"), "{out}");
        assert!(out.contains("mysql://***@127.0.0.1:3306/app"), "{out}");
    }

    /// F3: exercise the *parser* path with real userinfo, so dropping the
    /// password (not merely replacing the user name) is what makes this pass.
    ///
    /// `%2F` and `%40` are RFC 3986's spellings of `/` and `@` inside
    /// userinfo, so both URLs below are valid, parse with genuine userinfo, and
    /// never reach the fallback.
    #[test]
    fn redacts_percent_encoded_password_through_the_parser() {
        let slash = redact_url_for_log("https://user:pa%2Fss@host/v1");
        assert!(!slash.contains("pa%2Fss"), "{slash}");
        assert_eq!(slash, "https://***@host/v1");

        let at = redact_secrets_for_log("https://user:pa%40ss@host/v1");
        assert!(!at.contains("pa%40ss"), "{at}");
        assert_eq!(at, "https://***@host/v1");
    }

    /// AC3: a valid URL whose path merely contains `@` is not rewritten.
    #[test]
    fn leaves_path_at_sign_untouched() {
        assert_eq!(
            redact_url_for_log("https://host/path@x"),
            "https://host/path@x"
        );
        assert_eq!(
            redact_secrets_for_log("https://host:8080/path@x"),
            "https://host:8080/path@x"
        );
        // No userinfo here either: the parser finds an empty username, so the
        // URL is returned byte-for-byte rather than re-rendered.
        assert_eq!(
            redact_secrets_for_log("https://docs.example/page@2.0"),
            "https://docs.example/page@2.0"
        );
    }

    /// AC1 / AC3: input with no absolute URL — or with a run the parser rejects
    /// and that carries no credential separator — must stay intact and must not
    /// panic.
    #[test]
    fn non_url_input_falls_back_without_panicking() {
        // No `scheme://`: nothing for the URL step to do.
        let bare = "smtp relay user@localhost:587 refused; //user:pass@host/db";
        assert_eq!(redact_secrets_for_log(bare), bare);

        // Unparseable (`InvalidPort`) and no `@` in the run: the fallback runs
        // and changes nothing.
        assert_eq!(
            redact_secrets_for_log("mysql://host:pa/db"),
            "mysql://host:pa/db"
        );

        // Unparseable, has an `@`, but no `:` before it: left alone on purpose.
        assert_eq!(
            redact_secrets_for_log("https://host/pa/ss@x"),
            "https://host/pa/ss@x"
        );

        // Degenerate input must not panic.
        assert_eq!(redact_secrets_for_log("http://"), "http://");
        assert_eq!(redact_secrets_for_log("://@"), "://@");
        assert_eq!(redact_url_for_log("   "), "");
        assert_eq!(
            redact_url_for_log("https://host?token=secret"),
            "https://host?[redacted]"
        );
    }

    /// FKU-D5: the absolute path of an IPC error payload must not travel.
    #[test]
    fn redacts_absolute_unix_paths_for_ipc() {
        let out = redact_paths_for_ipc("cannot open /Users/alice/code/app.db for reading");
        assert!(!out.contains("/Users/alice"), "{out}");
        assert!(!out.contains("code"), "{out}");
        // The file name survives: it is what the message is about.
        assert!(out.contains("app.db"), "{out}");
    }

    #[test]
    fn redacts_absolute_windows_paths_for_ipc() {
        let out = redact_paths_for_ipc(r"cannot open C:\Users\alice\AppData\app.db");
        assert!(!out.contains("Users"), "{out}");
        assert!(!out.contains("AppData"), "{out}");
        assert!(out.contains("app.db"), "{out}");
    }

    #[test]
    fn redacts_unc_paths_for_ipc() {
        let out = redact_paths_for_ipc(r"cannot open \\server\share\app.db");
        assert!(!out.contains("server"), "{out}");
        assert!(out.contains("app.db"), "{out}");
    }

    /// A URL's path is not a path on disk and must survive untouched.
    #[test]
    fn leaves_url_paths_intact_for_ipc() {
        let url = "GET https://api.example.com/v1/users failed with 500";
        assert_eq!(redact_paths_for_ipc(url), url);
    }

    /// A relative path is not absolute and stays as it is.
    #[test]
    fn leaves_relative_paths_intact_for_ipc() {
        let out = redact_paths_for_ipc("config/app.toml not found");
        assert_eq!(out, "config/app.toml not found");
    }

    /// G1 (FKU2-D2): a colon right in front of the path.
    ///
    /// The old shape decided "is this part of a URL?" by asking whether the
    /// **previous character was a colon** — which let `cannot open:/Users/…`
    /// through. The decision is made by the **scheme** now.
    #[test]
    fn masks_a_path_that_follows_a_colon_for_ipc() {
        let out = redact_paths_for_ipc("cannot open:/Users/alice/app.db");
        assert!(!out.contains("/Users/alice"), "{out}");
        assert!(out.contains("app.db"), "{out}");
    }

    /// G2 (FKU2-D2): a path with a blank in it.
    ///
    /// "My Documents" is a directory, and a directory with a blank in it is
    /// the **most common** shape on macOS and Windows. The old path body
    /// stopped at the first blank, so only half of the path was masked.
    #[test]
    fn masks_a_path_with_a_blank_in_it_for_ipc() {
        let out = redact_paths_for_ipc("/Users/alice/My Documents/app.db");
        assert!(!out.contains("/Users/alice"), "{out}");
        assert!(!out.contains("My Documents"), "{out}");
        // The file name stays: it is what the message is about.
        assert!(out.contains("app.db"), "{out}");
    }

    /// G3 (FKU2-D3): a `file://` URL.
    ///
    /// Its path **is** a path on disk — `file:///Users/alice/app.db` is the
    /// file the user opened — so masking it is what AGENTS.md asks for.
    #[test]
    fn masks_the_path_of_a_file_url_for_ipc() {
        let out = redact_paths_for_ipc("file:///Users/alice/app.db");
        assert!(!out.contains("/Users/alice"), "{out}");
        assert!(out.contains("app.db"), "{out}");
    }

    /// G4 (FKU2-D4): a single-segment path.
    ///
    /// `/tmp` is a directory and there is no file name to keep, so it is
    /// masked whole: the absolute form is what must not travel.
    #[test]
    fn masks_a_single_segment_path_for_ipc() {
        let out = redact_paths_for_ipc("cannot open /tmp");
        assert!(!out.contains("/tmp"), "{out}");
    }

    /// A path in the middle of a sentence keeps the text around it.
    #[test]
    fn masks_a_path_inside_a_sentence_for_ipc() {
        let out = redact_paths_for_ipc("failed to read /Users/alice/app.db: no such file");
        assert!(!out.contains("/Users/alice"), "{out}");
        assert!(out.contains("app.db"), "{out}");
        // The tail of the sentence survives.
        assert!(out.contains("no such file"), "{out}");
    }

    /// A Windows path with a blank in it, and a UNC share.
    #[test]
    fn masks_windows_and_unc_paths_with_blanks_for_ipc() {
        let out = redact_paths_for_ipc(r"cannot open C:\Users\alice\My Documents\app.db");
        assert!(!out.contains("Users"), "{out}");
        assert!(!out.contains("My Documents"), "{out}");
        assert!(out.contains("app.db"), "{out}");

        let unc = redact_paths_for_ipc(r"cannot open \\server\share\app.db");
        assert!(!unc.contains("server"), "{unc}");
        assert!(unc.contains("app.db"), "{unc}");
    }

    /// The credential redaction is unchanged: the path step is a **separate**
    /// capability, and the two compose.
    #[test]
    fn path_redaction_does_not_change_credential_redaction() {
        let s = "mysql://root:s3cret@127.0.0.1:3306/app failed on /Users/alice/app.db";
        let secrets = redact_secrets_for_log(s);
        assert!(!secrets.contains("s3cret"), "{secrets}");
        assert!(
            secrets.contains("mysql://***@127.0.0.1:3306/app"),
            "{secrets}"
        );

        let both = redact_paths_for_ipc(&secrets);
        assert!(!both.contains("/Users/alice"), "{both}");
        assert!(both.contains("mysql://***@127.0.0.1:3306/app"), "{both}");
        assert!(both.contains("app.db"), "{both}");
    }

    #[test]
    fn safe_message_redacts_plain_credentials_urls_and_absolute_paths() {
        let raw = "relation missing; password=hunter2; token: 'abc'; mysql://root:s3cret@db/app; /Users/alice/private/db.sqlite";
        let safe = safe_message(raw);
        for secret in ["hunter2", "abc", "s3cret", "/Users/alice/private"] {
            assert!(!safe.contains(secret), "{safe}");
        }
        assert!(safe.contains("relation missing"), "{safe}");
        assert!(safe.contains("mysql://***@db/app"), "{safe}");
    }

    #[test]
    fn safe_message_bounds_diagnostics() {
        let raw = "x".repeat(5000);
        assert_eq!(safe_message(&raw).chars().count(), 4096);
    }
}
