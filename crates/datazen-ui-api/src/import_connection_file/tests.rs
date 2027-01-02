use super::*;

#[test]
fn known_connection_extensions_require_a_password() {
    for path in [
        "conn.datazenconnection",
        "conn.DATAZENCONNECTION",
        "/tmp/conn.datazenconnections",
        "C:\\exports\\conn.tableplusconnection",
        "a.datazenconnection",
    ] {
        assert_eq!(
            import_file_password_policy(path),
            ImportPasswordPolicy::Required,
            "{path}"
        );
    }
}

#[test]
fn other_extensions_are_optional() {
    for path in [
        "conn.json",
        "conn.datazenconnection.bak",
        "datazenconnection",
        "",
        "/tmp/noext",
        "C:\\dir\\conn.sql",
        "conn.datazenconnection ",
    ] {
        assert_eq!(
            import_file_password_policy(path),
            ImportPasswordPolicy::Optional,
            "{path}"
        );
    }
}

#[test]
fn display_name_uses_either_separator_and_keeps_the_whole_leaf() {
    assert_eq!(import_file_display_name("/a/b/conn.json"), "conn.json");
    assert_eq!(import_file_display_name("C:\\a\\b\\conn.json"), "conn.json");
    assert_eq!(import_file_display_name("conn.json"), "conn.json");
    assert_eq!(import_file_display_name(""), "");
    assert_eq!(import_file_display_name("/a/b/"), "");
}

#[test]
fn policy_and_display_name_never_emit_credentials_or_full_paths() {
    let path = "/secret/user:password@host/db/conn.datazenconnection";
    assert_eq!(
        import_file_password_policy(path),
        ImportPasswordPolicy::Required
    );
    assert_eq!(import_file_display_name(path), "conn.datazenconnection");
    assert!(!import_file_display_name(path).contains("password"));
    assert_eq!(import_file_password_policy(path).as_str(), "required");
}

#[test]
fn crate_root_surface_is_reexported() {
    let _ = crate::import_file_password_policy;
    let _ = crate::import_file_basename;
    let _ = crate::import_file_display_name;
    let _ = crate::ImportPasswordPolicy::from_path;
    let _: Option<crate::ImportPasswordPolicy> = None;
    let _: Option<crate::ImportedConnectionSpec> = None::<ImportedConnectionSpec>;
    let _: Option<crate::ImportPreview> = None::<ImportPreview>;
}

#[test]
fn canonical_leaf_preserves_both_legacy_path_and_password_rules() {
    fn old_ui_basename(path: &str) -> &str {
        for (i, c) in path.char_indices().rev() {
            if c == '/' || c == '\\' {
                return &path[i + 1..];
            }
        }
        path
    }

    let required = ["datazenconnection", "datazenconnections", "tableplusconnection"];
    for code in 128..=char::MAX as u32 {
        let Some(ch) = char::from_u32(code) else {
            continue;
        };
        let lowered = ch.to_lowercase();
        if lowered.clone().all(|c| c.is_ascii()) {
            let ascii: String = lowered.collect();
            assert!(!ascii.is_empty());
            assert!(required.iter().all(|ext| !ext.contains(ascii.as_str())),
                "a non-ASCII lowercase mapping could match an encrypted extension: U+{code:04X}");
        }
    }

    let paths = [
        "",
        "/",
        "\\",
        "/a/b/",
        "C:\\a\\b\\",
        "datazenconnection",
        ".datazenconnection",
        "db.",
        "db.DaTaZeNCoNnEcTiOn",
        "db.DATAZENCONNECTIONS",
        "db.TABLEPLUSCONNECTION",
        "db.datazenconnection.bak",
        "db.datazenconnection ",
        "db.datazenconnection\n",
        "前缀.含点\\目录/导出.DataZenConnections",
        "目录.datazenconnection/leaf",
        "目录.tableplusconnection\\leaf",
        "目录/导出.datazenconnectİon",
        "目录/导出.datazenconnection\u{0307}",
        "目录/导出.datazenconnectKon",
        "目录/导出.DATAZENCONNECTIONΣ",
        "目录/导出.ＤＡＴＡＺＥＮＣＯＮＮＥＣＴＩＯＮ",
        "目录／导出．datazenconnection",
        "目录/导出.datazenconnection\u{00a0}",
        "目录/导出.datazenconnections\\",
    ];
    for path in paths {
        let old_basename = old_ui_basename(path);
        let old_api_basename = path.split(|ch| ch == '/' || ch == '\\')
            .last().unwrap_or(path);
        let old_ui_extension = match old_basename.rfind('.') {
            Some(i) => old_basename[i + 1..].to_ascii_lowercase(),
            None => String::new(),
        };
        let old_api_extension = match old_api_basename.rfind('.') {
            Some(i) => old_api_basename[i + 1..].to_lowercase(),
            None => String::new(),
        };
        let policy = |ext: &str| {
            if required.contains(&ext) {
                ImportPasswordPolicy::Required
            } else {
                ImportPasswordPolicy::Optional
            }
        };
        assert_eq!(import_file_basename(path), old_basename);
        assert_eq!(import_file_basename(path), old_api_basename);
        assert_eq!(import_file_display_name(path), old_api_basename);
        assert_eq!(ImportPasswordPolicy::from_path(path), policy(&old_ui_extension));
        assert_eq!(import_file_password_policy(path), policy(&old_api_extension));
    }
}
