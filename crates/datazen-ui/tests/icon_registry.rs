//! T0-04: chrome icons come from one lucide registry.
//!
//! The kit's 16-view `rune_kit::glyphs` belong to kit components; chrome draws lucide (24 view,
//! stroke outline) to match the React UI. That only holds while every chrome icon's SVG body
//! lives in `src/icons.rs`: an inline `Icon { … }` at a call site is a second definition, and two
//! registry constants with the same body are the same icon named twice. The guard checks compiled icons
//! and scans the source for definitions outside the registry.
//!
//! Coverage: the scan walks `crates/datazen-ui/src/**/*.rs` and skips `src/icons.rs` and
//! `src/tests/`. It sees `Icon` as a whole token only, so `MyIcon`, `TrayIcon` and `ResolvedIcon`
//! are not candidates; a definition is `Icon {` (rustfmt's shape) or `Icon{` in expression
//! position, including one inside a single-line function body, while a return type and an
//! `impl Icon` head are not. Limitations of this text-level contract: an `Icon { … }` inside a
//! string literal or an inline comment is reported too (only `//` lines are skipped and string
//! contents are not lexed); raw SVG strings held outside an `Icon` literal, `include_str!` /
//! `include_bytes!` payloads, a type alias such as `type MyAlias = rune::Icon;` followed by
//! `MyAlias { … }`, and icons synthesized by a macro are not seen. Those residuals are accepted;
//! this guard is a tripwire, not a Rust parser. `crates/datazen-rune-host/src/tray.rs` is a
//! different crate and its `TrayIcon` is an OS tray pixel buffer, not a chrome SVG — a deliberate
//! exception (the whole-token rule keeps it out anyway).

use std::fs;
use std::path::{Path, PathBuf};

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = fs::read_dir(dir).expect("read source directory");
    for entry in entries {
        let entry = entry.expect("read directory entry");
        let path = entry.path();
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Offsets in `line` where the whole token `Icon` starts a definition (`Icon {`/`Icon{`), not a
/// return type and not the tail of a longer identifier such as `MyIcon`.
fn inline_icon_offsets(line: &str) -> Vec<usize> {
    let mut offsets = Vec::new();
    let mut from = 0;
    while let Some(rel) = line[from..].find("Icon") {
        let at = from + rel;
        let end = at + "Icon".len();
        let standalone = line[..at]
            .chars()
            .next_back()
            .map_or(true, |c| !is_ident_char(c))
            && line[end..]
                .chars()
                .next()
                .map_or(true, |c| !is_ident_char(c));
        if standalone {
            let rest = &line[end..];
            if rest.trim_start().starts_with('{') && !is_type_position(line, at) {
                offsets.push(at);
            }
        }
        from = end;
    }
    offsets
}

/// True when the `Icon` at `at` is a return type (`-> Icon`, `-> &'static rune::Icon`, …) or the
/// head of an `impl Icon` block, i.e. a mention of the type rather than a definition.
fn is_type_position(line: &str, at: usize) -> bool {
    let prefix = line[..at].trim_end();
    if prefix.ends_with("impl") {
        return true;
    }
    let Some(arrow) = prefix.rfind("->") else {
        return false;
    };
    let ret = line[arrow + 2..at + "Icon".len()].trim();
    let ret = ret.strip_prefix('&').map(str::trim).unwrap_or(ret);
    let ret = match ret.strip_prefix('\'') {
        Some(after) => match after.split_once(char::is_whitespace) {
            Some((_, type_name)) => type_name.trim(),
            None => ret,
        },
        None => ret,
    };
    let ret = ret.strip_prefix("rune::").map(str::trim).unwrap_or(ret);
    ret == "Icon"
}

/// Lines under `dir` that define an icon inline, formatted `path:line: source`. `skip` paths are
/// left out (the registry itself and the test tree in production use).
fn inline_icon_violations(dir: &Path, skip: &[&Path]) -> Vec<String> {
    let mut files = Vec::new();
    collect_rs_files(dir, &mut files);
    let mut violations = Vec::new();
    for path in files {
        if skip.iter().any(|skipped| path.starts_with(skipped)) {
            continue;
        }
        let content = fs::read_to_string(&path).expect("read rust source");
        for (idx, line) in content.lines().enumerate() {
            if line.trim_start().starts_with("//") {
                continue;
            }
            if inline_icon_offsets(line).is_empty() {
                continue;
            }
            violations.push(format!("{}:{}: {}", path.display(), idx + 1, line.trim()));
        }
    }
    violations
}

/// One `ICON_*` static: its name, its declared view size and its SVG body.
struct RegistryIcon {
    name: String,
    view: f32,
    body: String,
    line: usize,
}

fn registry_icons(source: &str) -> Vec<RegistryIcon> {
    const PREFIX: &str = "pub static ICON_";
    let mut icons = Vec::new();
    let mut from = 0;
    while let Some(offset) = source[from..].find(PREFIX) {
        let start = from + offset;
        let line = source[..start].matches('\n').count() + 1;
        let name_start = start + "pub static ".len();
        let name_end = name_start
            + source[name_start..]
                .find(':')
                .expect("an ICON_* static names a type");
        let name = source[name_start..name_end].trim().to_owned();

        let next = source[start + PREFIX.len()..]
            .find(PREFIX)
            .map(|i| start + PREFIX.len() + i)
            .unwrap_or(source.len());
        let segment = &source[name_end..next];

        let view = segment
            .find("view: ")
            .and_then(|i| segment[i + "view: ".len()..].split(',').next())
            .and_then(|value| value.trim().parse::<f32>().ok())
            .unwrap_or(f32::NAN);

        let body = segment
            .split_once("body:")
            .and_then(|(_, literal)| read_body(literal.trim_start()))
            .unwrap_or_default();

        icons.push(RegistryIcon {
            name,
            view,
            body,
            line,
        });
        from = next;
    }
    icons
}

/// Decode the registry's quoted and raw SVG literals before comparing bodies.
fn read_body(literal: &str) -> Option<String> {
    if let Some(raw) = literal.strip_prefix('r') {
        let (hashes, rest) = raw.split_once('"')?;
        if !hashes.bytes().all(|b| b == b'#') {
            return None;
        }
        let end = format!("\"{hashes}");
        return rest
            .split_once(end.as_str())
            .map(|(body, _)| body.to_owned());
    }
    let mut out = String::new();
    let mut escaped = false;
    for c in literal.strip_prefix('"')?.chars() {
        if escaped {
            out.push(c);
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == '"' {
            return Some(out);
        } else {
            out.push(c);
        }
    }
    None
}

#[test]
fn raw_and_escaped_bodies_compare_as_the_same_svg() {
    let icons = registry_icons(
        r###"
pub static ICON_A: rune::Icon = rune::Icon { view: 24.0, body: "<path fill=\"#fff\"/>" };
pub static ICON_B: rune::Icon = rune::Icon { view: 24.0, body: r##"<path fill="#fff"/>"## };
"###,
    );
    assert_eq!(icons.len(), 2);
    assert_eq!(icons[0].body, r##"<path fill="#fff"/>"##);
    assert_eq!(icons[0].body, icons[1].body);
    assert_eq!(read_body("r#\"\"#").as_deref(), Some(""));
    assert_eq!(read_body("r##\"truncated\"#"), None);
}

#[test]
fn no_inline_icon_definitions_outside_the_registry() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let registry = src.join("icons.rs");
    let tests_dir = src.join("tests");
    let violations = inline_icon_violations(&src, &[&registry, &tests_dir]);

    assert!(
        violations.is_empty(),
        "a chrome icon body may only live in src/icons.rs; move these inline definitions into \
         the registry and reference the constant:\n{}",
        violations.join("\n")
    );
}

/// A probe directory with a unique name that removes itself, even when an assertion panics.
struct ProbeDir {
    path: PathBuf,
}

impl ProbeDir {
    fn new() -> Self {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or_default();
        let path =
            std::env::temp_dir().join(format!("datazen-icon-guard-{}-{nonce}", std::process::id()));
        fs::create_dir_all(&path).expect("create the probe directory");
        Self { path }
    }
}

impl Drop for ProbeDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[test]
fn a_single_line_function_body_is_still_scanned() {
    let (violations, path) = {
        let dir = ProbeDir::new();
        let probe = dir.path.join("probe.rs");
        fs::write(
            &probe,
            "fn probe() -> Icon { Icon { name: \"probe\", view: 24.0, body: \"<path d=\\\"M0 0\\\"/>\" } }\n",
        )
        .expect("write the probe source");
        let violations = inline_icon_violations(&dir.path, &[]);
        (violations, dir.path.clone())
    };

    assert_eq!(
        violations.len(),
        1,
        "an inline icon inside a single-line function body must be reported:\n{violations:#?}"
    );
    assert!(
        violations[0].contains("probe.rs:1:"),
        "the report names the probe file and line: {violations:#?}"
    );
    assert!(
        !path.exists(),
        "the probe directory outlives its test: {}",
        path.display()
    );
}

#[test]
fn a_longer_identifier_is_not_a_definition() {
    for line in [
        "fn alias() -> &'static MyIcon { &datazen_ui::icons::ICON_CONNECTIONS }",
        "type MyIcon = rune::Icon;",
        "struct MyIcon { value: u8 }",
        "enum MyIcon { A }",
        "let icon: MyIcon = MyIcon { value: 0 };",
        "fn wrapped() -> Vec<Icon> { Vec::new() }",
    ] {
        assert!(
            inline_icon_offsets(line).is_empty(),
            "a longer identifier or a non-literal mention is not a definition: {line}"
        );
    }
}

#[test]
fn a_typed_icon_reference_is_not_a_definition() {
    for line in [
        "fn audit_ref() -> &'static rune::Icon { &datazen_ui::icons::ICON_X }",
        "fn plain() -> Icon { datazen_ui::icons::ICON_X }",
        "fn borrowed() -> &Icon { &datazen_ui::icons::ICON_X }",
        "fn section(section: Section) -> &'static rune::Icon {",
        "impl Icon {",
    ] {
        assert!(
            inline_icon_offsets(line).is_empty(),
            "a return type or impl head is not an inline definition: {line}"
        );
    }
    let definition = "static PROBE: Icon = Icon{ name: \"probe\", view: 24.0, body: \"\" };";
    assert_eq!(
        inline_icon_offsets(definition),
        vec![21],
        "an unspaced `Icon{{` is a definition"
    );
}

// Inspect the compiled view and SVG rather than reimplementing Rust string escaping.
// A standalone declaration would bypass the catalog and its duplicate guard.
fn compiled_registry() -> Vec<RegistryIcon> {
    let source = include_str!("../src/icons.rs");
    assert!(
        registry_icons(source).is_empty(),
        "declare icons in chrome_icons!"
    );
    let icons = datazen_ui::icons::CHROME_ICONS;
    let mut names = std::collections::HashSet::new();
    let declarations = source
        .lines()
        .filter(|line| line.trim_start().starts_with("ICON_") && line.contains("=>"))
        .count();
    assert_eq!(declarations, icons.len());
    assert!(icons.len() >= 126);
    icons
        .iter()
        .map(|icon| {
            assert!(names.insert(icon.name), "duplicate name {}", icon.name);
            let key = format!(r#": "{}" =>"#, icon.name);
            let line = source
                .lines()
                .position(|line| line.contains(&key))
                .expect("registered in icons.rs")
                + 1;
            RegistryIcon {
                name: icon.name.to_string(),
                view: icon.view,
                body: icon.body.to_string(),
                line,
            }
        })
        .collect()
}

#[test]
fn every_registry_icon_is_a_24_view_with_a_body() {
    let icons = compiled_registry();
    assert!(
        icons.len() >= 25,
        "the registry lost icons: parsed {}",
        icons.len()
    );

    let mut broken = Vec::new();
    for icon in &icons {
        if icon.view != 24.0 {
            broken.push(format!(
                "src/icons.rs:{}: {} view {} (chrome icons are 24 view)",
                icon.line, icon.name, icon.view
            ));
        }
        if icon.body.is_empty() {
            broken.push(format!(
                "src/icons.rs:{}: {} has an empty body",
                icon.line, icon.name
            ));
        }
    }
    assert!(
        broken.is_empty(),
        "chrome icons must be 24-view and non-empty:\n{}",
        broken.join("\n")
    );
}

#[test]
fn no_two_registry_icons_share_a_body() {
    let icons = compiled_registry();

    let mut by_body: Vec<(String, Vec<(usize, String)>)> = Vec::new();
    for icon in &icons {
        if icon.body.is_empty() {
            continue;
        }
        match by_body.iter_mut().find(|(body, _)| *body == icon.body) {
            Some((_, names)) => names.push((icon.line, icon.name.clone())),
            None => by_body.push((icon.body.clone(), vec![(icon.line, icon.name.clone())])),
        }
    }
    let copies: Vec<String> = by_body
        .into_iter()
        .filter(|(_, names)| names.len() > 1)
        .map(|(_, names)| {
            let listed: Vec<String> = names
                .into_iter()
                .map(|(line, name)| format!("src/icons.rs:{line}: {name}"))
                .collect();
            listed.join(" and ")
        })
        .collect();

    assert!(
        copies.is_empty(),
        "the same icon body is defined twice; keep one constant and point both call sites at \
         it:\n{}",
        copies.join("\n")
    );
}
