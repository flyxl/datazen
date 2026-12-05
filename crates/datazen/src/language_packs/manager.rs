//! 已装语言包注册表：列表、读译文、卸载、启动扫描计数。
//!
//! **无状态设计**（`app_state_shape_tests` 的 AppState 字段上限守卫裁决）：
//! 磁盘目录 `{packs_dir}/{code}/` 是唯一事实源，每个方法现读现扫——
//! 没有 `AppState` 字段、没有进程级缓存，也就没有跨窗口状态漂移。宿主命令
//! 每次从 `state.store.data_dir()` 现构实例（构造只是持一个路径，零成本）。
//!
//! 代价是 `list()` 每次全量解析（每包约 1MB JSON、毫秒级，设置页打开频率
//! 完全可承受）；换来的是 `register`/`unregister` 类缓存维护的整类缺失。

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use super::install::{validate_pack_dir, validate_pack_dir_with};
use super::manifest::{validate_locale_code, MANIFEST_FILE};
use super::summary::{LanguagePackMessages, LanguagePackSummary};

/// 语言包注册表（目录由宿主注入；桌面：`{appData}/language-packs`）。
///
/// 实例可以按命令调用现构现弃（无内部可变状态）。
#[derive(Debug)]
pub struct LanguagePackManager {
    packs_dir: PathBuf,
}

#[derive(Debug)]
pub enum CheckedRemovalError<E> {
    Catalog(String),
    Check(E),
}

impl LanguagePackManager {
    pub fn new(packs_dir: PathBuf) -> Self {
        Self { packs_dir }
    }

    /// 存储根目录（一个已装包一个子目录）。
    pub fn packs_dir(&self) -> &std::path::Path {
        &self.packs_dir
    }

    /// 扫描 `{packs_dir}`，返回合法包数（供启动日志）。坏包跳过并 warn
    /// （一个坏包不能炸 boot，与 wapp 扫描同语义）；staging/备份（点前缀）
    /// 忽略。同 `list()` 的校验规则。
    pub fn load_from_disk(&self) -> usize {
        self.list().len()
    }

    /// 已装包列表：扫描目录并全量校验，坏包跳过 + warn；按 code 排序的
    /// 稳定投影。
    pub fn list(&self) -> Vec<LanguagePackSummary> {
        let Ok(entries) = fs::read_dir(&self.packs_dir) else {
            return Vec::new();
        };
        let mut summaries: Vec<LanguagePackSummary> = Vec::new();
        for entry in entries.filter_map(|e| e.ok()) {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            match validate_pack_dir(&path) {
                Ok(inspection) => {
                    // 目录名必须与 manifest.code 一致（安装时的不变式；
                    // 手工搬动目录属完整性破坏，跳过并告警）。
                    if inspection.manifest.code != name {
                        tracing::warn!(
                            dir = %name,
                            code = %inspection.manifest.code,
                            "language pack dir name does not match manifest code; skipping"
                        );
                        continue;
                    }
                    let message_count: usize =
                        inspection.domains.iter().map(|d| d.message_count).sum();
                    summaries.push(LanguagePackSummary {
                        code: inspection.manifest.code,
                        label: inspection.manifest.label,
                        version: inspection.manifest.version,
                        author: inspection.manifest.author,
                        description: inspection.manifest.description,
                        message_count,
                        file_name: name,
                    });
                }
                Err(error) => {
                    tracing::warn!(dir = %name, error = %error, "invalid language pack; skipping");
                }
            }
        }
        summaries.sort_by(|a, b| a.code.cmp(&b.code));
        summaries
    }

    /// Validate one installed pack and return metadata from that same read.
    /// Unlike the gallery list, invalid input is returned to the caller.
    pub fn summary(&self, code: &str) -> Result<LanguagePackSummary, String> {
        validate_locale_code(code)?;
        let inspection = validate_pack_dir(&self.packs_dir.join(code))?;
        if inspection.manifest.code != code {
            return Err("invalid language pack: directory code does not match manifest".into());
        }
        let message_count = inspection.domains.iter()
            .try_fold(0usize, |total, domain| total.checked_add(domain.message_count))
            .ok_or("invalid language pack: message count overflow")?;
        Ok(LanguagePackSummary {
            code: inspection.manifest.code,
            label: inspection.manifest.label,
            version: inspection.manifest.version,
            author: inspection.manifest.author,
            description: inspection.manifest.description,
            message_count,
            file_name: code.into(),
        })
    }

    /// 读取一个已装包的全部译文（manifest 现读取 label；域文件按字母序
    /// 合并、后者胜——与内置全量合并同语义，跨域重复键合法）。
    ///
    /// 应答带 `label`：前端注册进共享翻译引擎需要「code + label + messages」
    /// 三件，一次 IPC 拿全。未知/格式非法的 code 返回 NotFound 文案。
    pub fn read_messages(&self, code: &str) -> Result<LanguagePackMessages, String> {
        validate_locale_code(code).map_err(|_| format!("language pack not found: {code}"))?;
        let dir = self.packs_dir.join(code);
        if !dir.is_dir() || !dir.join(MANIFEST_FILE).is_file() {
            return Err(format!("language pack not found: {code}"));
        }

        // Validation and collection consume the same parsed bytes. Domain paths
        // are visited in alphabetical order, so later domains win as before.
        let mut messages = BTreeMap::new();
        let inspection = validate_pack_dir_with(&dir, |domain| messages.extend(domain))?;
        if inspection.manifest.code != code {
            return Err(format!(
                "invalid language pack: directory code `{code}` does not match manifest code `{}`",
                inspection.manifest.code
            ));
        }
        Ok(LanguagePackMessages {
            code: code.to_string(),
            label: inspection.manifest.label,
            messages,
        })
    }

    /// 卸载：删除 `{code}/` 目录（连同遗留备份）。未知 code 返回 NotFound
    /// 文案；前端负责先切换活动语言（回退 en）。
    pub fn remove(&self, code: &str) -> Result<(), String> {
        self.remove_checked(code, |_| Ok::<_, String>(()))
            .map_err(|error| match error {
                CheckedRemovalError::Catalog(error) | CheckedRemovalError::Check(error) => error,
            })
    }

    /// Run an operation through the same checked directory and cooperative
    /// Linux guard as installation/removal. The anchored manager is valid only
    /// during this call. Do not call catalog mutations from this closure:
    /// they acquire the same non-entrant guard.
    #[cfg(target_os = "linux")]
    pub fn with_checked_catalog<R>(
        &self,
        run: impl FnOnce(&CheckedLanguagePackCatalog<'_>) -> R,
    ) -> Result<R, super::CatalogWriteError> {
        use super::catalog_guard::{anchored_path, open_catalog, recheck_configured};
        let guard = super::CatalogWriteGuard::try_lock(open_catalog(&self.packs_dir)?)?;
        recheck_configured(&self.packs_dir, guard.directory())?;
        let catalog = CheckedLanguagePackCatalog {
            manager: Self::new(anchored_path(guard.directory())?),
            _guard: &guard,
        };
        Ok(run(&catalog))
    }

    /// Check the reviewed target and commit dependent preferences before
    /// removing it. On Linux both happen under the existing catalog write lock.
    pub fn remove_checked<E>(
        &self,
        code: &str,
        check: impl FnOnce(&Self) -> Result<(), E>,
    ) -> Result<(), CheckedRemovalError<E>> {
        use CheckedRemovalError::Catalog;
        let not_found = || Catalog(format!("language pack not found: {code}"));
        validate_locale_code(code).map_err(|_| not_found())?;
        #[cfg(target_os = "linux")]
        if fs::symlink_metadata(&self.packs_dir).is_err_and(|error|
            error.kind() == std::io::ErrorKind::NotFound)
        {
            return Err(not_found());
        }
        #[cfg(target_os = "linux")]
        return self.with_checked_catalog(|catalog| catalog.manager.remove_checked_in_place(code, check))
            .map_err(|e| Catalog(e.to_string()))?;
        #[cfg(not(target_os = "linux"))]
        self.remove_checked_in_place(code, check)
    }

    fn remove_checked_in_place<E>(
        &self,
        code: &str,
        check: impl FnOnce(&Self) -> Result<(), E>,
    ) -> Result<(), CheckedRemovalError<E>> {
        use CheckedRemovalError::Catalog;
        let not_found = || Catalog(format!("language pack not found: {code}"));
        let packs_dir = self.packs_dir.as_path();
        let dir = packs_dir.join(code);
        let backup = packs_dir.join(format!("{code}.old.bak"));
        #[cfg(target_os = "linux")]
        {
            super::catalog_guard::require_managed_dir(&dir).map_err(|e| Catalog(e.to_string()))?;
            super::catalog_guard::require_managed_dir(&backup).map_err(|e| Catalog(e.to_string()))?;
        }
        if !dir.exists() {
            return Err(not_found());
        }
        check(self).map_err(CheckedRemovalError::Check)?;
        fs::remove_dir_all(&dir).map_err(|e| Catalog(format!("remove language pack: {e}")))?;
        if backup.exists() {
            let _ = fs::remove_dir_all(&backup);
        }
        Ok(())
    }
}

/// Borrowed, read-only entry point for a mutation coordinated by an
/// externally held catalog guard. No unlocked manager escapes the scope.
#[cfg(target_os = "linux")]
pub struct CheckedLanguagePackCatalog<'a> {
    manager: LanguagePackManager,
    _guard: &'a super::CatalogWriteGuard,
}

#[cfg(target_os = "linux")]
impl CheckedLanguagePackCatalog<'_> {
    pub fn read_messages(&self, code: &str) -> Result<LanguagePackMessages, String> {
        validate_locale_code(code).map_err(|_| format!("language pack not found: {code}"))?;
        super::catalog_guard::require_managed_dir(&self.manager.packs_dir.join(code))
            .map_err(|error| error.to_string())?;
        self.manager.read_messages(code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::language_packs::install::install_from_zip;
    use crate::language_packs::manifest::{MANIFEST_FILE, PACK_VERSION};
    use std::collections::BTreeMap;
    use std::fs::{self, File};
    use std::io::Write;
    use std::path::Path;

    use tempfile::TempDir;
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    fn add_file(zip: &mut ZipWriter<File>, name: &str, content: &str) {
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        zip.start_file(name, options).unwrap();
        zip.write_all(content.as_bytes()).unwrap();
    }

    fn write_pack_zip(zip_path: &Path, code: &str, label: &str) {
        let file = File::create(zip_path).unwrap();
        let mut zip = ZipWriter::new(file);
        add_file(
            &mut zip,
            MANIFEST_FILE,
            &format!(
                r#"{{"packVersion":{PACK_VERSION},"code":"{code}","label":"{label}","version":"1.0.0"}}"#
            ),
        );
        add_file(
            &mut zip,
            "settings.json",
            "{\"settings.language\": \"言語\", \"settings.general\": \"全般\"}",
        );
        add_file(&mut zip, "core.json", "{\"common.ok\": \"了解\"}");
        zip.finish().unwrap();
    }

    fn installed_manager(tmp: &TempDir, code: &str, label: &str) -> LanguagePackManager {
        let zip_path = tmp.path().join("pack.zip");
        let packs_dir = tmp.path().join("language-packs");
        write_pack_zip(&zip_path, code, label);
        install_from_zip(&zip_path, &packs_dir).unwrap();
        LanguagePackManager::new(packs_dir)
    }

    #[test]
    fn list_scans_disk_sorted_by_code() {
        let tmp = TempDir::new().unwrap();
        let manager = installed_manager(&tmp, "ja", "日本語");
        let list = manager.list();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].code, "ja");
        assert_eq!(list[0].label, "日本語");
        assert_eq!(list[0].message_count, 3);
        assert_eq!(list[0].file_name, "ja");
        // 序列化形状钉子：camelCase 线契约。
        let json = serde_json::to_value(&list[0]).unwrap();
        assert!(json.get("messageCount").is_some());
        assert!(json.get("pack_version").is_none());
    }

    #[test]
    fn read_messages_merges_domains_with_label() {
        let tmp = TempDir::new().unwrap();
        let manager = installed_manager(&tmp, "ja", "日本語");
        let pack = manager.read_messages("ja").unwrap();
        assert_eq!(pack.code, "ja");
        assert_eq!(pack.label, "日本語");
        assert_eq!(pack.messages.len(), 3);
        assert_eq!(
            pack.messages.get("settings.language"),
            Some(&"言語".to_string())
        );
        assert_eq!(pack.messages.get("common.ok"), Some(&"了解".to_string()));

        // 序列化形状钉子。
        let json = serde_json::to_value(&pack).unwrap();
        assert!(json.get("messages").is_some());
        assert_eq!(json["label"], "日本語");
    }

    #[test]
    fn read_rejects_a_valid_manifest_under_another_code() {
        let tmp = TempDir::new().unwrap();
        let manager = installed_manager(&tmp, "ja", "日本語");
        fs::rename(manager.packs_dir().join("ja"), manager.packs_dir().join("ko")).unwrap();

        assert!(manager.list().is_empty());
        let err = manager.read_messages("ko").unwrap_err();
        assert!(err.contains("does not match manifest code"), "{err}");
    }

    #[test]
    fn read_rejects_malformed_dictionaries_after_install() {
        let tmp = TempDir::new().unwrap();
        let manager = installed_manager(&tmp, "ja", "日本語");
        let path = manager.packs_dir().join("ja/settings.json");

        for invalid in ["{", r#"{"settings.language":42}"#] {
            fs::write(&path, invalid).unwrap();
            assert!(manager.list().is_empty());
            let err = manager.read_messages("ja").unwrap_err();
            assert!(err.contains("invalid domain file `settings.json`"), "{err}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn read_rejects_a_symlinked_dictionary() {
        let tmp = TempDir::new().unwrap();
        let manager = installed_manager(&tmp, "ja", "日本語");
        let path = manager.packs_dir().join("ja/settings.json");
        let external = tmp.path().join("external.json");
        fs::rename(&path, &external).unwrap();
        std::os::unix::fs::symlink(external, path).unwrap();

        assert!(manager.list().is_empty());
        assert!(manager.read_messages("ja").is_err());
    }

    #[test]
    fn read_unknown_or_builtin_code_is_not_found() {
        let tmp = TempDir::new().unwrap();
        let manager = installed_manager(&tmp, "ja", "日本語");
        for code in ["de", "en", "zh-CN", "", "no/such", ".."] {
            let err = manager.read_messages(code).unwrap_err();
            assert!(err.contains("language pack not found"), "{code}: {err}");
        }
    }

    #[test]
    fn remove_deletes_directory() {
        let tmp = TempDir::new().unwrap();
        let manager = installed_manager(&tmp, "ja", "日本語");
        let dir = manager.packs_dir().join("ja");
        assert!(dir.is_dir());

        manager.remove("ja").unwrap();
        assert!(!dir.exists());
        assert!(manager.list().is_empty());
        assert!(manager.read_messages("ja").is_err());

        let err = manager.remove("ja").unwrap_err();
        assert!(err.contains("language pack not found"));
    }

    #[test]
    fn list_skips_bad_packs_and_mismatched_dir_names() {
        let tmp = TempDir::new().unwrap();
        let packs_dir = tmp.path().join("language-packs");

        // 合法包 ja。
        let zip_path = tmp.path().join("pack.zip");
        write_pack_zip(&zip_path, "ja", "日本語");
        install_from_zip(&zip_path, &packs_dir).unwrap();

        // 坏包 ko：manifest 非法（code 冲突内置）。
        let bad_dir = packs_dir.join("ko");
        fs::create_dir_all(&bad_dir).unwrap();
        fs::write(
            bad_dir.join(MANIFEST_FILE),
            r#"{"packVersion":1,"code":"en","label":"X","version":"1.0.0"}"#,
        )
        .unwrap();

        // 目录名与 manifest.code 不一致的包。
        let mismatch_dir = packs_dir.join("zz");
        fs::create_dir_all(&mismatch_dir).unwrap();
        fs::write(
            mismatch_dir.join(MANIFEST_FILE),
            r#"{"packVersion":1,"code":"ja","label":"Y","version":"2.0.0"}"#,
        )
        .unwrap();

        // staging 残留（点前缀，忽略）。
        fs::create_dir_all(packs_dir.join(".staging-xyz")).unwrap();

        let manager = LanguagePackManager::new(packs_dir);
        assert_eq!(manager.load_from_disk(), 1);
        let list = manager.list();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].code, "ja");
        assert!(manager.read_messages("ja").is_ok());
    }

    #[test]
    fn list_with_missing_dir_is_empty() {
        let manager = LanguagePackManager::new(PathBuf::from("/nonexistent/language-packs"));
        assert_eq!(manager.load_from_disk(), 0);
        assert!(manager.list().is_empty());
    }

    #[test]
    fn summary_shape_is_camel_case_wire() {
        let summary = LanguagePackSummary {
            code: "ja".into(),
            label: "日本語".into(),
            version: "1.2.3".into(),
            author: Some("DataZen".into()),
            description: None,
            message_count: 3,
            file_name: "ja".into(),
        };
        let json = serde_json::to_value(&summary).unwrap();
        let keys: Vec<&str> = json
            .as_object()
            .unwrap()
            .keys()
            .map(|k| k.as_str())
            .collect();
        for expected in [
            "code",
            "label",
            "version",
            "author",
            "messageCount",
            "fileName",
        ] {
            assert!(keys.contains(&expected), "missing {expected} in {keys:?}");
        }
        assert!(!keys.contains(&"pack_version"));
    }

    #[test]
    fn messages_map_serializes_as_plain_object() {
        let mut messages = BTreeMap::new();
        messages.insert("common.ok".to_string(), "了解".to_string());
        let wire = LanguagePackMessages {
            code: "ja".into(),
            label: "日本語".into(),
            messages,
        };
        let json = serde_json::to_value(&wire).unwrap();
        assert_eq!(json["messages"]["common.ok"], "了解");
    }

    #[test]
    fn cross_domain_duplicate_key_last_alphabetical_domain_wins() {
        // manager 读取侧的同款裁决（install 侧另有安装用例）：ai 与 core
        // 两域同键，字母序靠后的 core 胜。
        let tmp = TempDir::new().unwrap();
        let packs_dir = tmp.path().join("language-packs");
        let dir = packs_dir.join("ja");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join(MANIFEST_FILE),
            r#"{"packVersion":1,"code":"ja","label":"X","version":"1.0.0"}"#,
        )
        .unwrap();
        fs::write(
            dir.join("ai.json"),
            r#"{"common.aiNotConfigured": "from-ai"}"#,
        )
        .unwrap();
        fs::write(
            dir.join("core.json"),
            r#"{"common.aiNotConfigured": "from-core"}"#,
        )
        .unwrap();
        let manager = LanguagePackManager::new(packs_dir);
        let pack = manager.read_messages("ja").unwrap();
        assert_eq!(
            pack.messages.get("common.aiNotConfigured"),
            Some(&"from-core".to_string())
        );
    }
}
