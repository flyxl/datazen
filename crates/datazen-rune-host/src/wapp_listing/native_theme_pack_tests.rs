use super::read_native_theme_pack;
use std::fs;

fn installed_theme(root: &std::path::Path, enabled: bool) -> std::path::PathBuf {
    let package = root.join("wapps/acme.theme-test");
    fs::create_dir_all(&package).expect("create isolated Wapp package");
    fs::write(
        package.join("manifest.json"),
        r#"{
                "id":"acme.theme-test",
                "name":"Theme Test",
                "version":"1.0.0",
                "apiVersion":2,
                "contributes":{"themes":[{
                    "id":"night",
                    "name":"Night",
                    "tokensCss":"themes/night.css",
                    "modes":["dark"]
                }]}
            }"#,
    )
    .expect("write isolated Wapp manifest");
    fs::create_dir_all(package.join("themes")).expect("create theme asset directory");
    fs::write(
        package.join("themes/night.css"),
        ".dark { --c-surface: #12101f; }",
    )
    .expect("write isolated theme tokens");
    if enabled {
        fs::write(package.join(".enabled"), b"1\n").expect("enable isolated Wapp");
    }
    package
}

#[test]
fn reads_only_manifest_declared_theme_css_from_an_enabled_package() {
    let root = tempfile::tempdir().expect("create isolated Wapp registry");
    installed_theme(root.path(), true);
    let root_path = fs::canonicalize(root.path()).expect("canonicalize isolated registry");

    let pack = read_native_theme_pack(&root_path, "wapp:acme.theme-test:night")
        .expect("read declared enabled theme contribution");
    assert_eq!(pack.pack_id, "wapp:acme.theme-test:night");
    assert_eq!(pack.modes, ["dark"]);
    assert_eq!(pack.tokens_css, ".dark { --c-surface: #12101f; }");
}

#[test]
fn disabled_and_undeclared_theme_contributions_are_refused() {
    let root = tempfile::tempdir().expect("create isolated Wapp registry");
    installed_theme(root.path(), false);
    let root_path = fs::canonicalize(root.path()).expect("canonicalize isolated registry");
    assert!(read_native_theme_pack(&root_path, "wapp:acme.theme-test:night").is_err());

    let package = root.path().join("wapps/acme.theme-test");
    fs::write(package.join(".enabled"), b"1\n").expect("enable isolated Wapp");
    assert!(read_native_theme_pack(&root_path, "wapp:acme.theme-test:unknown").is_err());
}
