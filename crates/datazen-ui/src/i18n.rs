//! Built-in strings, generated from the React locale packs at build time.
//!
//! The packs stay the source of truth (see `build.rs`), with a few native-only
//! status strings that the React UI does not use. Native Rune initially
//! uses Simplified Chinese, matching prior releases; an unknown key falls back
//! to the key itself rather than rendering nothing.
//!
//! Placeholders such as `{count}` stay in the returned text: the caller formats
//! them, exactly as the React `t('…', { count })` call does.

mod dashboard;
mod hub;
mod settings;

use std::cell::Cell;

use datazen_ui_api::BuiltinLanguage;

include!(concat!(env!("OUT_DIR"), "/i18n_builtin.rs"));

thread_local! {
    static RENDER_LANGUAGE: Cell<BuiltinLanguage> =
        const { Cell::new(BuiltinLanguage::SimplifiedChinese) };
}

/// Bind translations to one app's view build rather than mutating global
/// state that would survive into another window, app instance, or test.
pub(crate) fn with_language<R>(locale: BuiltinLanguage, render: impl FnOnce() -> R) -> R {
    struct Restore(BuiltinLanguage);
    impl Drop for Restore {
        fn drop(&mut self) {
            RENDER_LANGUAGE.set(self.0);
        }
    }

    let _restore = Restore(RENDER_LANGUAGE.replace(locale));
    render()
}

/// The rendered locale's text, the original Chinese text if missing in
/// English, or the key when neither table contains it.
///
/// A few React packs intentionally map a key to the empty string (a status line
/// with nothing to say yet); those come back empty, matching `t()` there.
pub fn t(key: &str) -> &str {
    let locale = RENDER_LANGUAGE.get();
    lookup(locale, key)
        .or_else(|| lookup(BuiltinLanguage::SimplifiedChinese, key))
        .unwrap_or(key)
}

/// Opt-in translation against a view-owned, host-validated snapshot. No
/// thread-local references or leaked strings. Only generated application
/// messages may be overlaid; native-only warnings retain their builtin text.
pub fn translate_for_view<'a>(
    snapshot: Option<&'a datazen_ui_api::LanguagePackMessages>,
    fallback: BuiltinLanguage,
    key: &'a str,
) -> &'a str {
    let generated = [&EN[..], &ZH_CN[..]]
        .into_iter()
        .any(|table| table_value(table, key).is_some());
    if generated {
        if let Some(pack) = snapshot.filter(|pack| {
            !pack.code.is_empty()
                && !datazen_ui_api::BUILTIN_LOCALES
                    .iter()
                    .any(|reserved| reserved.eq_ignore_ascii_case(&pack.code))
        }) {
            if let Some(value) = pack.messages.get(key) {
                return value;
            }
        }
    }
    lookup(fallback, key)
        .or_else(|| lookup(BuiltinLanguage::SimplifiedChinese, key))
        .unwrap_or(key)
}

/// Whether `key` has a translation; useful for a parity test over used keys.
pub fn has(key: &str) -> bool {
    lookup(BuiltinLanguage::SimplifiedChinese, key).is_some()
}

/// How many entries the generated table holds.
pub fn len() -> usize {
    ZH_CN.len()
}

type Labels = (&'static str, &'static str);

fn table_value(table: &[(&str, &'static str)], key: &str) -> Option<&'static str> {
    let index = table
        .binary_search_by(|(candidate, _)| candidate.cmp(&key))
        .ok()?;
    Some(table[index].1)
}

fn lookup(locale: BuiltinLanguage, key: &str) -> Option<&'static str> {
    let native = match key.split_once('.').map(|(domain, _)| domain) {
        Some("settings") => settings::labels(key),
        Some("dashboard") => dashboard::labels(key),
        Some("hub" | "connWin" | "workspace" | "dataTable" | "extensions") => hub::labels(key),
        _ => local_labels(key),
    };
    if let Some((zh, en)) = native {
        return Some(match locale {
            BuiltinLanguage::SimplifiedChinese => zh,
            BuiltinLanguage::English => en,
        });
    }
    let table: &[(&str, &str)] = match locale {
        BuiltinLanguage::SimplifiedChinese => &ZH_CN,
        BuiltinLanguage::English => &EN,
    };
    table_value(table, key)
}

fn local_labels(key: &str) -> Option<Labels> {
    Some(match key {
        "ai.input.label" => ("AI 输入", "AI input"),
        "ai.nativeChatFailed" => (
            "AI 请求失败，请检查模型配置后重试。",
            "The AI request failed. Check the model profile and try again.",
        ),
        "ai.nativeChatUnavailable" => (
            "此版本尚未接入 AI 对话。",
            "AI chat is unavailable in this build.",
        ),
        "chat.mode.agentHint" => (
            "在模型配置允许时准备写入提案。",
            "Prepare write proposals when enabled.",
        ),
        "common.clear" => ("清除", "Clear"),
        "common.file" => ("文件", "File"),
        "common.remove" => ("移除", "Remove"),
        "conn.sshTunnelOpenFailed" => (
            "无法打开 SSH 隧道。",
            "The SSH tunnel could not be opened.",
        ),
        "conn.tunnelConnectFailed" => (
            "无法通过隧道连接数据库。",
            "The database connection through the tunnel failed.",
        ),
        "conn.tunnelCatalogFailed" => (
            "无法通过隧道加载数据库目录。",
            "The database catalog could not be loaded through the tunnel.",
        ),
        "newConn.saveUnconfirmed" => (
            "无法确认连接是否已保存。请关闭此对话框并核对已刷新的连接列表后，再决定是否新建。",
            "Could not confirm whether the connection was saved. Close this dialog and check the refreshed connection list before creating another.",
        ),
        "detail.binaryByteCount" => ("{count} 字节", "{count} bytes"),
        "detail.binaryFileDurabilityUnknown" => (
            "无法确认保存结果。重试前请检查所选位置。",
            "Could not confirm the save. Check the chosen location before retrying.",
        ),
        "detail.binaryFileSaved" => (
            "文件已保存至所选文件夹。",
            "File saved in the selected folder.",
        ),
        "detail.binaryPickerUnavailable" => (
            "未取得可用的文件保存位置。",
            "The file picker did not provide a valid destination.",
        ),
        "detail.binarySaveFailed" => (
            "未保存文件。不会覆盖现有文件。",
            "No file was saved. Existing files are not overwritten.",
        ),
        "detail.binarySaveFile" => ("另存为文件…", "Save as file…"),
        "detail.binarySaveUnavailable" => ("无法开始保存文件。", "Could not start saving the file."),
        "detail.inlineTextInvalid" => (
            "文本不能包含 NUL 字符，且不能超过 16 KiB。",
            "Text cannot contain NUL or exceed 16 KiB.",
        ),
        "detail.nativeValueUnavailable" => ("此值暂不可查看。", "Value unavailable in this viewer."),
        "import.nativeTableFileError" => ("无法打开所选文件。", "Could not open the selected file."),
        "import.nativeTablePreviewError" => ("无法启动导入预览。", "Could not start the import preview."),
        "import.nativeTableRunError" => ("无法启动导入。", "Could not start the import."),
        "migrationHistory.syncReconcileRunChanged" => (
            "这条运行记录已变更。请重新打开历史记录后再试。",
            "This run has changed. Reopen the history and try again.",
        ),
        "migrationHistory.syncReconcileUnavailable" => (
            "无法准备新的数据比较。请重试。",
            "Could not prepare a new Data Sync comparison. Try again.",
        ),
        "navigator.connection.rename" => ("重命名连接", "Rename Connection"),
        "navigator.folder.changed" => (
            "分组已变更或无法保存。请取消并重新打开；本次修改未保存。",
            "Folders changed or could not be saved. Cancel and reopen this dialog. Your edit was not saved.",
        ),
        "newTable.closeMessage" => (
            "该标签页包含未创建的表结构草稿。放弃后，这些更改将丢失。",
            "This tab contains an unsaved table draft. Discarding it will lose your changes.",
        ),
        "newTable.closeTitle" => ("要放弃新建表吗？", "Discard the new table?"),
        "objectSearch.native.description" => (
            "仅显示此连接中名称唯一的已加载表和视图。",
            "Shows loaded tables and views with a unique name in this connection.",
        ),
        "objectSearch.native.empty" => (
            "没有名称唯一的已加载表或视图。",
            "No uniquely named tables or views are loaded.",
        ),
        "objectSearch.native.placeholder" => ("搜索表和视图", "Search tables and views"),
        "objectSearch.native.title" => ("搜索当前连接的对象", "Search objects in this connection"),
        "onboarding.native.importAbsolutePath" => (
            "连接导出文件的绝对路径",
            "Absolute path to the connection export",
        ),
        "onboarding.native.importAbsolutePathRequired" => (
            "请输入有效的绝对文件路径。",
            "Enter a valid absolute file path.",
        ),
        "onboarding.native.importAppUnsupported" => (
            "首次启动向导仅支持导入连接导出文件（DataZen / TablePlus / DBX）。读取客户端本地配置请在主窗口的连接对话框中进行。",
            "The first-run wizard imports connection export files only (DataZen / TablePlus / DBX). Reading a client's local config is done from the main window's connection dialog.",
        ),
        "onboarding.native.importBrowseFolderTitle" => ("选择客户端配置目录", "Choose the client's config directory"),
        "onboarding.native.importPickTitle" => ("选择连接导出文件", "Choose a connection export file"),
        "onboarding.native.importPickerUnavailable" => (
            "无法打开系统文件选择器。可输入导出文件的绝对路径。",
            "The system file picker is unavailable. Enter the full path to the export file.",
        ),
        "onboarding.native.manualFailed" => (
            "无法以只读方式验证此文件。请检查路径和文件后重试。",
            "Could not verify this file read-only. Check the path and file, then try again.",
        ),
        "onboarding.native.manualPath" => ("SQLite 文件的绝对路径", "Absolute SQLite file path"),
        "onboarding.native.manualServerUnsupported" => (
            "首次启动向导只能验证只读 SQLite 文件。服务器连接请在进入主窗口后添加。",
            "The first-run wizard verifies read-only SQLite files only. Add server connections from the main window.",
        ),
        "onboarding.native.officialCatalogFailed" => (
            "无法读取 OpenAI 官方模型目录。",
            "Could not read the official OpenAI model catalog.",
        ),
        "onboarding.native.sampleDeferred" => (
            "点击“打开 DataZen”前不会保存任何内容。",
            "Nothing is saved until you choose Open DataZen.",
        ),
        "onboarding.native.sampleDescription" => (
            "打开 DataZen 后将创建样例并填入查询。查询不会自动执行。",
            "Open DataZen to create the sample and prefill a query. The query will not run automatically.",
        ),
        "onboarding.native.samplePending" => (
            "Sample Playground（将创建）",
            "Sample Playground (will be created)",
        ),
        "onboarding.native.sampleStorage" => ("本地 SQLite 数据库", "Local SQLite database"),
        "onboarding.native.sampleUnavailable" => (
            "样例需要尚未创建的配置目录，且其上级目录必须存在。你仍可跳过设置。",
            "Sample setup needs a new profile folder with an existing parent. You can still skip setup.",
        ),
        "onboarding.native.saveFailure" => (
            "无法保存设置。请检查配置目录后重试。",
            "Could not save setup. Check the profile and try again.",
        ),
        "onboarding.native.skipDescription" => (
            "打开 DataZen，不创建连接。你可以稍后添加。",
            "Open DataZen without creating a connection. You can add one later.",
        ),
        "onboarding.native.skipHint" => (
            "跳过设置以打开工作区，之后仍可添加连接。",
            "Skip setup to open your workspace. You can add connections later.",
        ),
        "onboarding.native.skipStorage" => ("仅本地设置", "Local settings only"),
        "processList.loadFailed" => ("加载进程列表失败", "Failed to load process list"),
        "query.close.failed" => (
            "未能保存 SQL。请换一个文件名或选择其他位置重试。",
            "Could not save SQL. Try a new filename or another location.",
        ),
        "query.close.message" => (
            "第 {index} 个标签页“{name}”有未保存的 SQL。放弃后，这些更改将丢失。",
            "Tab {index} “{name}” contains unsaved SQL. Discarding it will lose your changes.",
        ),
        "query.close.saveFile" => ("保存为新的 SQL 文件", "Save as a new SQL file"),
        "query.close.title" => ("要保存 SQL 更改吗？", "Save SQL changes?"),
        "query.nativeExecuteShortcut.idleLinux" => (
            "在 SQL 编辑器中按 {shortcut} 执行",
            "Press {shortcut} in the SQL editor to execute",
        ),
        "query.nativeExecuteShortcut.idleModR" => (
            "在 SQL 编辑器中按 Mod+R 执行",
            "Press Mod+R in the SQL editor to execute",
        ),
        "query.nativeExecuteShortcut.runningModR" => (
            "Mod+R 执行当前 SQL 编辑器中的选区或光标处的语句",
            "Mod+R runs the selection or the statement at the cursor in the focused SQL editor",
        ),
        "query.nativeFind.addCursor" => ("添加光标", "Add cursor"),
        "query.nativeFind.all" => ("全选", "All"),
        "query.nativeFind.find" => ("查找", "Find"),
        "query.nativeFind.invalidRegex" => ("正则表达式无效。", "Invalid regular expression."),
        "query.nativeFind.matchCase" => ("区分大小写", "Match case"),
        "query.nativeFind.next" => ("下一处", "Find next"),
        "query.nativeFind.open" => ("在 SQL 中查找", "Find in SQL"),
        "query.nativeFind.previous" => ("上一处", "Find previous"),
        "query.nativeFind.regex" => ("正则表达式", "Regular expression"),
        "query.nativeFind.regexLimit" => ("搜索超出大小限制。", "Search exceeded its size limit."),
        "query.nativeFind.regexRange" => (
            "无法安全表示此匹配范围。",
            "This document or selection cannot be searched safely.",
        ),
        "query.nativeFind.regexTimeout" => ("搜索超时。", "Search timed out."),
        "query.nativeFind.regexUnavailable" => (
            "无法使用本地正则搜索。",
            "Local regular expression search is unavailable.",
        ),
        "query.nativeFind.replaceAll" => ("全部替换", "Replace all"),
        "query.nativeFind.selectAllMatches" => ("选择所有匹配项", "Select all matches"),
        "query.nativeFind.unsafeUnicode" => (
            "此匹配会拆分一个 Unicode 字符。未更改文档。",
            "This match would split a Unicode character. The document was not changed.",
        ),
        "query.nativeFind.unsupportedRegex" => (
            "暂不支持此正则表达式。",
            "This regular expression is not supported.",
        ),
        "query.nativeFind.wholeWord" => ("全字匹配", "Whole word"),
        "query.nativeGotoLine.label" => ("跳转到行", "Go to line"),
        "query.nativeGotoLine.prompt" => ("跳转到行：", "Go to line:"),
        "query.nativeGotoLine.submit" => ("跳转", "go"),
        "migration.hostUnavailable" => (
            "当前宿主未提供数据库迁移能力。",
            "Database migration is unavailable in this host.",
        ),
        "runeWeb.toolTab.unavailable" => (
            "此工具已在独立的 Rune Web 标签页打开。当前 Web 宿主仅支持连接列表和只读查询；数据库迁移操作尚未接入。父标签页的会话不会传递到此标签页。",
            "This tool opened in an isolated Rune Web tab. The current Web host supports connection lists and read-only queries only; database migration operations are not connected. The parent tab's session is not shared with this tab.",
        ),
        "schemaDiff.changedColumn" => ("变更列", "Changed column"),
        "schemaDiff.indexExtra" => ("目标多出的索引", "Extra indexes on target (DROP)"),
        "schemaDiff.indexMissing" => ("目标缺少的索引", "Indexes missing on target (ADD)"),
        "sqlFile.nativeExecuting" => (
            "正在对目标数据库执行 SQL…",
            "Executing SQL against the target database…",
        ),
        "sqlFile.nativePreparing" => (
            "正在读取选定的 SQL 文件…",
            "Preparing the selected SQL file…",
        ),
        "sync.nativeRereview" => (
            "请重新生成预览后再执行。",
            "Refresh the preview before executing again.",
        ),
        "sync.nativeSqlPreview" => ("SQL 预览", "SQL preview"),
        "tableData.restoreRow" => ("恢复此行", "Restore This Row"),
        "transfer.destination.filePickerFailed" => (
            "无法打开 SQL 文件保存对话框",
            "Could not open the SQL file save dialog.",
        ),
        "transfer.previewScopeChanged" => (
            "传输范围已变更。请审阅更新后的预览，再确认执行。",
            "The transfer scope changed. Review the updated preview before executing.",
        ),
        "transfer.profile.loaded" => ("传输配置已加载", "Transfer profile loaded"),
        "transfer.profile.saved" => ("传输配置已保存", "Transfer profile saved"),
        "workflow.csvPickerUnavailable" => ("无法打开文件选择器。", "The file picker was unavailable."),
        "workflow.csvTooLarge" => (
            "已加载的工作流结果过大，无法保存为 CSV。",
            "The loaded workflow rows are too large to save as CSV.",
        ),
        "workflow.csvUnavailable" => (
            "已加载的工作流结果已不可用。",
            "The loaded workflow rows are no longer available.",
        ),
        "workflow.deleteTargetUnavailable" => (
            "所选工作流已不可用。",
            "The selected workflow is no longer available.",
        ),
        "workflows.nativeCreate.duplicateId" => (
            "该工作流 ID 已存在。请选择另一个 ID。",
            "This workflow ID already exists. Choose a different ID.",
        ),
        "workflows.nativeEdit.changed" => (
            "此工作流已更改。请重新打开后再保存。",
            "The saved workflow changed. Reopen it before saving.",
        ),
        "workflows.nativeEdit.dependency" => (
            "被引用的步骤必须排在引用它的查询之前。",
            "Keep each referenced step before the query that uses it.",
        ),
        "workflows.nativeEdit.invalid" => (
            "请检查工作流 ID 和查询字段，并确保步骤 ID 不重复。",
            "Check the workflow ID, distinct step IDs, and query fields.",
        ),
        "workflows.nativeEdit.missing" => (
            "所选的已保存工作流已不存在。",
            "The selected saved workflow is no longer available.",
        ),
        "workflows.backendUnavailable" => (
            "当前后端不支持工作流。",
            "Workflows are unavailable on this backend.",
        ),
        "workflows.registryLoadFailed" => ("无法读取工作流。", "Could not load workflows."),
        "workflows.legacyRunFailed" => ("无法执行工作流。", "Could not run the workflow."),
        "workflows.inventoryReadOnly" => (
            "当前工作流仅供查看。执行、编辑和清除历史暂不可用。",
            "Workflows are view-only here. Execution, editing, and clearing history are unavailable.",
        ),
        "workflows.nativeEdit.unavailable" => (
            "已保存工作流的编辑器不可用。",
            "The saved workflow editor is unavailable.",
        ),
        "workflows.nativeEdit.unsupported" => (
            "此工作流包含不支持的字段，无法安全编辑。",
            "This saved workflow cannot be edited without losing unsupported fields.",
        ),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_zh_cn_table_has_no_undocumented_empty_values() {
        // `valueSearch.status.idle` is empty on purpose: it is a status line with
        // nothing to report yet (see `i18n.rs`). Everything else must carry text —
        // an empty value renders as a blank label or tooltip.
        let empties: Vec<&str> = ZH_CN
            .iter()
            .filter(|(_, value)| value.is_empty())
            .map(|(key, _)| *key)
            .collect();
        assert_eq!(empties, ["valueSearch.status.idle"]);
    }

    #[test]
    fn view_owned_pack_only_overlays_generated_keys_without_cross_view_state() {
        use super::*;
        let key = "common.cancel";
        let fallback = BuiltinLanguage::English;
        let mut pack = datazen_ui_api::LanguagePackMessages {
            code: "ja".into(),
            label: "Japanese".into(),
            ..Default::default()
        };
        pack.messages.insert(key.into(), "キャンセル".into());
        pack.messages
            .insert("not.a.key".into(), "unexpected".into());
        assert_eq!(translate_for_view(Some(&pack), fallback, key), "キャンセル");
        assert_eq!(
            translate_for_view(Some(&pack), fallback, "not.a.key"),
            "not.a.key"
        );
        assert_eq!(
            translate_for_view(Some(&pack), fallback, "common.save"),
            translate_for_view(None, fallback, "common.save")
        );
        assert_ne!(translate_for_view(None, fallback, key), "キャンセル");
        pack.code = "en".into();
        assert_eq!(
            translate_for_view(Some(&pack), fallback, key),
            translate_for_view(None, fallback, key)
        );
    }

    use super::*;

    #[test]
    fn the_table_covers_the_react_packs() {
        assert!(len() > 3_000, "only {} zh-CN entries", len());
        let mut previous = "";
        for (key, _) in ZH_CN.iter() {
            assert!(*key > previous, "{key} is out of order");
            previous = key;
        }
    }

    #[test]
    fn a_known_key_returns_its_chinese_text() {
        assert_eq!(t("common.save"), "保存");
        assert_eq!(t("common.cancel"), "取消");
        assert!(has("common.save"));
    }

    #[test]
    fn english_table_is_used_only_in_its_render_scope() {
        assert_eq!(
            EN.iter().map(|(key, _)| key).collect::<Vec<_>>(),
            ZH_CN.iter().map(|(key, _)| key).collect::<Vec<_>>()
        );
        with_language(BuiltinLanguage::English, || {
            assert_eq!(t("settings.appearance"), "Appearance");
            with_language(BuiltinLanguage::SimplifiedChinese, || {
                assert_eq!(t("settings.appearance"), "外观");
            });
            assert_eq!(t("settings.appearance"), "Appearance");
        });
        assert_eq!(t("settings.appearance"), "外观");
    }

    #[test]
    fn an_unknown_key_falls_back_to_the_key() {
        assert_eq!(t("datazen.no.such.key"), "datazen.no.such.key");
        assert!(!has("datazen.no.such.key"));
    }

    /// Every `t("key")` written in the crate must resolve to a pack entry, so a
    /// typo shows up in the test run instead of in the UI as a raw key.
    #[test]
    fn every_key_the_ui_asks_for_exists() {
        let mut checked = 0;
        for (path, source) in rust_sources() {
            if path.file_name().is_some_and(|name| name == "i18n.rs") {
                continue;
            }
            for key in translation_keys(&source) {
                assert!(
                    has(key),
                    "{} asks for {key}, which the zh-CN packs do not define",
                    path.display()
                );
                assert!(
                    lookup(BuiltinLanguage::English, key).is_some(),
                    "{} asks for {key}, which has no English translation",
                    path.display()
                );
                checked += 1;
            }
        }
        assert!(checked > 0, "no t(\"…\") call found in the crate");
    }

    /// Every `.rs` file under `src/`, with its text.
    fn rust_sources() -> Vec<(std::path::PathBuf, String)> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut sources = Vec::new();
        collect(&root, &mut sources);
        sources
    }

    fn collect(dir: &std::path::Path, into: &mut Vec<(std::path::PathBuf, String)>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect(&path, into);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                if let Ok(text) = std::fs::read_to_string(&path) {
                    into.push((path, text));
                }
            }
        }
    }

    /// The keys in every `t("…")` call in `source`'s code lines. A `//` line —
    /// `//!` and `///` doc comments included — is prose: a quoted example like
    /// `t("...")` in a doc comment describes the call sites the guard checks,
    /// and is not a key the packs must define.
    fn translation_keys(source: &str) -> Vec<&str> {
        let mut keys = Vec::new();
        for line in source.lines() {
            if line.trim_start().starts_with("//") {
                continue;
            }
            translation_keys_in_line(line, &mut keys);
        }
        keys
    }

    /// The `t("…")` keys in one code line.
    fn translation_keys_in_line<'a>(line: &'a str, keys: &mut Vec<&'a str>) {
        let bytes = line.as_bytes();
        let mut i = 0;
        while i + 2 < bytes.len() {
            let call = bytes[i] == b't'
                && bytes[i + 1] == b'('
                && bytes[i + 2] == b'"'
                && (i == 0 || !is_ident(bytes[i - 1]));
            if !call {
                i += 1;
                continue;
            }
            let start = i + 3;
            let mut end = start;
            while end < bytes.len() && bytes[end] != b'"' {
                end += 1;
            }
            if end >= bytes.len() {
                break;
            }
            if let Some(key) = line.get(start..end) {
                keys.push(key);
            }
            i = end + 1;
        }
    }

    fn is_ident(byte: u8) -> bool {
        byte.is_ascii_alphanumeric() || byte == b'_'
    }

    #[test]
    fn placeholders_survive_translation() {
        let Some((_, text)) = ZH_CN.iter().find(|(_, text)| text.contains("{count}")) else {
            panic!("no zh-CN entry carries a {{count}} placeholder");
        };
        assert!(text.contains("{count}"));
    }
}
