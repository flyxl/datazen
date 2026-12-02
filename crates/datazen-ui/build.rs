//! Generates the native translation tables from the React locale packs.
//!
//! The React frontend is the single source of truth for translated strings:
//! `packages/frontend/src/locales/{zh-CN,en}/*.ts`. Copying those strings by hand
//! would drift, and committing the generated table would hide the drift, so the
//! table is rebuilt into `OUT_DIR` whenever a locale pack changes.
//!
//! Only the value side of each `'key': 'value'` pair is read; the packs are
//! plain object literals with no interpolation of their own (placeholders such
//! as `{count}` stay in the string and are substituted by the caller).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("manifest dir"));
    configure_native_soft_wrap(&manifest);
    let locales = manifest.join("../../packages/frontend/src/locales");
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("out dir"));

    println!("cargo:rerun-if-changed=build.rs");
    let mut generated = String::from("// Generated from the React locale packs by build.rs.\n");
    for (directory, name) in [("zh-CN", "ZH_CN"), ("en", "EN")] {
        write_locale(&locales.join(directory), name, &mut generated);
    }
    let target = out.join("i18n_builtin.rs");
    std::fs::write(&target, generated)
        .unwrap_or_else(|error| panic!("cannot write {}: {error}", target.display()));
}

fn write_locale(locales: &Path, name: &str, generated: &mut String) {
    println!("cargo:rerun-if-changed={}", locales.display());

    let mut table = BTreeMap::new();
    let mut packs = match std::fs::read_dir(locales) {
        Ok(entries) => entries
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.extension().is_some_and(|ext| ext == "ts"))
            .filter(|path| path.file_name().is_some_and(|name| name != "index.ts"))
            .collect::<Vec<_>>(),
        Err(error) => {
            panic!("cannot read {}: {error}", locales.display());
        }
    };
    packs.sort();

    for pack in &packs {
        println!("cargo:rerun-if-changed={}", pack.display());
        let source = std::fs::read_to_string(pack)
            .unwrap_or_else(|error| panic!("cannot read {}: {error}", pack.display()));
        for (key, value) in parse_pairs(&strip_comments(&source)) {
            table.insert(key, value);
        }
    }

    assert!(
        !table.is_empty(),
        "no entries found under {}",
        locales.display()
    );

    let _ = writeln!(
        generated,
        "static {name}: [(&str, &str); {}] = [",
        table.len()
    );
    for (key, value) in &table {
        let _ = writeln!(
            generated,
            "    ({}, {}),",
            rust_string(key),
            rust_string(value)
        );
    }
    generated.push_str("];\n");
}

/// Drops `//` and `/* */` comments while leaving string literals untouched.
///
/// The packs are annotated with prose comments (`// DBR-04: the panel's mode
/// row`), and an apostrophe in one of those would otherwise start a bogus
/// literal and swallow the entries after it.
fn strip_comments(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut chars = source.chars().peekable();
    let mut quote: Option<char> = None;
    while let Some(ch) = chars.next() {
        match quote {
            Some(open) => {
                out.push(ch);
                if ch == '\\' {
                    if let Some(next) = chars.next() {
                        out.push(next);
                    }
                } else if ch == open {
                    quote = None;
                }
            }
            None => {
                if ch == '/' && chars.peek() == Some(&'/') {
                    for next in chars.by_ref() {
                        if next == '\n' {
                            out.push('\n');
                            break;
                        }
                    }
                    continue;
                }
                if ch == '/' && chars.peek() == Some(&'*') {
                    chars.next();
                    let mut previous = '\0';
                    for next in chars.by_ref() {
                        if previous == '*' && next == '/' {
                            break;
                        }
                        previous = next;
                    }
                    continue;
                }
                if ch == '\'' || ch == '"' {
                    quote = Some(ch);
                }
                out.push(ch);
            }
        }
    }
    out
}

/// Every `'key': 'value'` pair in `source`, unescaped.
///
/// Keys and values may be single- or double-quoted, and a value may start on the
/// line after its key. Comments and any other text are skipped.
fn parse_pairs(source: &str) -> Vec<(String, String)> {
    let bytes = source.as_bytes();
    let mut pairs = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'\'' && bytes[i] != b'"' {
            i += 1;
            continue;
        }
        let quote = bytes[i];
        let Some((key, after_key)) = read_quoted(bytes, i) else {
            i += 1;
            continue;
        };
        let mut j = after_key;
        while j < bytes.len() && bytes[j].is_ascii_whitespace() {
            j += 1;
        }
        if j >= bytes.len() || bytes[j] != b':' {
            i = after_key;
            continue;
        }
        j += 1;
        while j < bytes.len() && bytes[j].is_ascii_whitespace() {
            j += 1;
        }
        let Some((value, after_value)) = read_quoted(bytes, j) else {
            i = after_key;
            continue;
        };
        if is_translation_key(&key) {
            pairs.push((key, value));
        }
        i = after_value.max(after_key).max(i + 1);
        let _ = quote;
    }
    pairs
}

/// Reads the quoted run starting at `start`, returning the unescaped text and
/// the index just past the closing quote.
fn read_quoted(bytes: &[u8], start: usize) -> Option<(String, usize)> {
    let quote = *bytes.get(start)?;
    if quote != b'\'' && quote != b'"' {
        return None;
    }
    let mut text = String::new();
    let mut i = start + 1;
    while i < bytes.len() {
        let ch = bytes[i];
        if ch == b'\\' {
            let escaped = *bytes.get(i + 1)?;
            match escaped {
                b'n' => text.push('\n'),
                b't' => text.push('\t'),
                b'r' => text.push('\r'),
                other => text.push(other as char),
            }
            i += 2;
            continue;
        }
        if ch == quote {
            return Some((text, i + 1));
        }
        // Copy UTF-8 runs verbatim: the packs are mostly Chinese text.
        let rest = std::str::from_utf8(&bytes[i..]).ok()?;
        let scalar = rest.chars().next()?;
        text.push(scalar);
        i += scalar.len_utf8();
    }
    None
}

/// A dotted key such as `common.save`; anything else (`index.ts` imports, prose)
/// is not a dictionary entry.
fn is_translation_key(key: &str) -> bool {
    !key.is_empty()
        && key.contains('.')
        && !key.starts_with('.')
        && key
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
}

fn rust_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}


fn configure_native_soft_wrap(manifest: &Path) {
    println!("cargo:rustc-check-cfg=cfg(datazen_native_query_soft_wrap)");
    println!("cargo:rustc-check-cfg=cfg(datazen_native_query_soft_wrap_test_witness)");
    if std::env::var_os("CARGO_FEATURE_NATIVE_QUERY_SOFT_WRAP").is_none() {
        return;
    }
    // No other platform's existing build is changed ahead of its acceptance.
    assert_eq!(std::env::var("CARGO_CFG_TARGET_OS").as_deref(), Ok("linux"),
        "Native query soft wrap is currently verified for Linux packages only");
    let workspace = manifest.join("../..");
    let verifier = workspace.join("packaging/native/prepare-rune-soft-wrap.sh");
    for dependency in [
        verifier.clone(),
        workspace.join("packaging/native/provider/rune-soft-wrap.patch"),
        workspace.join("vendor/rune"),
    ] {
        println!("cargo:rerun-if-changed={}", dependency.display());
    }
    let status = std::process::Command::new("bash").arg(&verifier).arg("--verify")
        .status().expect("cannot verify staged Native Rune provider");
    assert!(status.success(), "stage the exact reviewed Rune provider before building Linux Native soft wrap");
    println!("cargo:rustc-cfg=datazen_native_query_soft_wrap");
    if std::env::var_os("CARGO_FEATURE_NATIVE_QUERY_SOFT_WRAP_TEST_WITNESS").is_some() {
        println!("cargo:rustc-cfg=datazen_native_query_soft_wrap_test_witness");
    }
}
