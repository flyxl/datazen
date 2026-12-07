# 窗口管理

> [返回架构总览](README.md)

## 1. 主工作区 Page + 少量子窗口

**连接 / Workflow / Dashboard / Settings** 均在 `main` OS 窗口内以 `*Page` 组件呈现，不再各自开独立 OS 窗口。仍保留用途单一的原生子窗口（`*Window`）：

| 类型 | 组件 / 窗口 | 说明 |
|------|-------------|------|
| **main** | `MainPage` | 路由壳：首次启动 → 独立 `onboarding` OS 窗口（`OnboardingWizard`）；完成后主窗直进 `ConnectionPage`（零连接时由 `ConnectionWorkspaceHome` 空状态承接） |
| Page | `OnboardingWizard` | 首次启动旅程（S0 入口 → S1 第一步 → S2 AI → S3 Done），独立 Tauri 窗口（`?window=onboarding`），见 §1.1 |
| Page | `ConnectionPage` | 统一工作区：`ConnectionNavigatorTree`、连接 Tab、Workflow / Dashboard 内嵌导航 |
| Page | `SettingsPage` | 设置（含返回主界面）；sidebar 底部入口或 `openSettingsWindow(section?)` |
| Page | `WorkflowPage` / `DashboardPanel` | 由 `ConnectionPage` 内嵌渲染，非独立 OS 窗口 |
| 对话框 | `NewConnectionDialog` | 新建/编辑连接（主窗内 modal，非 OS 子窗口） |
| 子窗口 | `BackupWindow` | 备份/恢复（单例） |
| 子窗口 | `DataSyncWindow` | 同族 Data Sync Diff Workspace（单例） |
| 子窗口 | `SchemaDiffWindow` | 结构对比（单例；Sync 式双栏 + EndpointsBar） |
| 子窗口 | `DataTransferWindow` | 异构 Data Transfer 6 步向导（单例） |

| 窗口 | Label / `?window=` |
|------|-------------------|
| main | `main`；legacy `connection` / `workflow` / `dashboard` / `settings` / `docs` / `new-connection` 别名 → `main` |
| backup | `backup-singleton` / `backup` |
| data-sync | `data-sync-singleton` / `data-sync` |
| schema-diff | `schema-diff-singleton` / `schema-diff` |
| data-transfer | `data-transfer-singleton` / `data-transfer` |

**Settings** 与 **Docs** 均不是子窗口：

- **Settings**：`openSettingsWindow(section?)` 聚焦 `main` 并 emit `menu:open-settings`，渲染 `SettingsPage`。
- **Docs / Help**：`openDocsWindow(section?)` 在系统浏览器打开 GitHub Pages 使用手册（`src/lib/docsUrls.ts` → `https://flyxl.github.io/datazen/manual.html` 或 `/zh/manual.html`；旧 section id 如 `context` 会 remap 到 manual anchor）。Rust `open_docs_window` 同样打开该 URL。

`openConnectionWindow()` 聚焦主工作区并通过 `localStorage` + `datazen:open-connection` 投递连接 payload，**不再**创建 `connection-*` 子窗口。

### 1.1 首次启动旅程（OnboardingWizard）

`src/windows/onboarding/`，只在首次安装时由 Rust 创建独立 `onboarding` OS 窗口
（`?window=onboarding`，见 `bootstrap/run.rs` + `commands/window.rs`）；此时主窗口尚未创建，
两者永不共存。完成后端 `onboarding_complete` 关闭向导窗并创建主窗口。

```
MainPage（主窗口，Rust 在向导完成后或升级/正常启动时创建）:
  connectionsLoaded ?
    connections.length === 0 + loadError → 加载失败页（重试）
    : ConnectionPage                         // 零连接空状态由 ConnectionWorkspaceHome state 1 承接
```

**全新安装 vs 升级（`store/mod.rs::load_all`）**：数据目录从未落盘 `settings.json` = 全新安装 →
materialize `onboarding = { completed: false, version: 1 }`（显示旅程）；`settings.json` 已存在但没有
`onboarding` 字段（老版本升级）→ 标记 `{ completed: true }`（**升级用户永不显示旅程**），并在启动时写回。
前端只渲染后端明确给出未完成态（`shouldShowOnboarding`，见 `onboardingGate.ts`）——缺字段一律视为升级。

**步骤契约**：S0 三入口（导入 / 手动 / 示例）→ S1 = 第一步（按入口渲染内联导入表单 / 连接表单 / 示例库就绪面板）
→ S2 = **始终** AI Provider 配置 → S3 Done（摘要 + 写明 `onboarding.completed`）。

- S1 导入表单在向导内**内联渲染**（复用 `useConnectionImport` + `ConnectionImportFields`），不再打开
  `ConnectionShareDialog` 弹窗；`ConnectionShareDialog` 自身也复用同一套 hook/字段，无第二份实现。
- S2 复用设置页表单：`useModelProfileDraft`（状态/校验/保存/高风险门）+ `ModelProfileForm`（basic + safety 两个
  Tab），与 `ModelProfileDialog` 同源。向导只在最外层加标题/安全说明，主操作由向导 footer 的 Finish 触发
  `requestSave()`；未填 key（且非 Ollama）时 Finish 视为跳过 AI，不写 profile。
- 底部对齐由 `onboardingLayout.ts` 的共享高度常量保证（左侧版本号行与右侧步骤指示器同一 `h-[56px]` 行）。

E2E：`e2e/specs/journeys/onboarding-journey.ts`（`pnpm e2e:onboarding`）；其余 suite 由 `e2e/wdio.conf.ts`
的 bootstrap 显式置 `onboarding.completed = true` 以绕过旅程。

### 1.2 Rune 主窗口

Rune 标题栏保留系统窗口按钮和应用两侧控件的位置。标题在整个窗口的中心线上，两侧按占用空间较大的一侧等宽留白，过长时省略。Settings 返回进入时所在的工作区。

连接工作区在工具栏和内容区之间显示一条横向滚动的标签栏，最后一个标签关闭时收起。方向键、Home 和 End 通过同一选择入口激活标签并将其滚入视口。拖动 Navigator 分隔条调整左栏宽度，查询有结果时可以调整编辑器和结果区的高度。React 基线的连接标签栏无拖动重排入口，主内容区只挂载一个活动面板。切换数据表标签时先释放旧表数据，再等待新标签自己的读取结果。

关闭正在执行查询的标签、按 `Mod+Shift+W` 或触发系统关窗时，主窗显示绑定到当前执行的确认框。Windows、X11 和 Wayland 的系统关窗事件会在 Rune 隐藏窗口前被转交给主窗，macOS 由 AppKit 的关窗委托接入。取消会保留执行并恢复焦点。确认后等待同一执行的终态，再关闭标签或窗口。驱动拒绝停止时保留编辑器并显示反馈。

Windows 的实体关窗按钮、系统菜单和 Alt+F4 都送达系统关窗事件。UI Automation 直接调用 Rune 自绘关窗按钮时走独立的程序化关闭路径，尚未接入查询确认。

Rune 的「文件」菜单提供应用数据 ZIP 导出和导入。导出经系统保存面板选择目标，以原子替换保存；导入经打开面板选择 ZIP 后，需要用户明确确认。宿主只归档它管理的连接、设置、常用配置和历史文件，并保留本地数据库、日志、运行中任务产物与加密密钥。含加密凭据的归档使用当前密钥校验。导入先验证并暂存，重启时在打开文件存储前应用，安装阶段中断则恢复到原状态。主窗使用与连接共享和查询共用的结果弹窗。Rune ZIP 使用带版本的 Native 配置格式，与 Tauri 的整目录 ZIP 格式分别维护。

## 2. Rust 端窗口创建

子窗口通过 Rust 命令 `create_sub_window`（`crates/datazen-desktop/src/commands/window.rs`）创建：

```rust
#[tauri::command]
pub fn create_sub_window(app: AppHandle, options: CreateWindowOptions) -> Result<(), CommandError> {
    let is_mac = cfg!(target_os = "macos");
    let decorations = options.decorations.unwrap_or(false);
    let transparent = options.transparent.unwrap_or(is_mac);

    let mut builder = WebviewWindowBuilder::new(
        &app,
        &options.label,
        WebviewUrl::App(options.url.into()),
    )
    .title(&options.title)
    .inner_size(options.width, options.height)
    .decorations(decorations)
    .transparent(transparent)
    .visible(false)
    .accept_first_mouse(options.accept_first_mouse);
    // ...
}
```

### 2.1 macOS acceptFirstMouse

macOS 默认第一次点击非活跃窗口只会聚焦。Rust 层 `accept_first_mouse(true)` 使首次点击即可操作控件。

## 3. 前端窗口管理器

`src/lib/windowManager.ts` 提供统一 API：

```typescript
function openWindow(label: string, options: OpenWindowOptions) {
  if (isTauri()) {
    void openTauriWindow(label, options); // 调用 Rust create_sub_window
  } else {
    openBrowserWindow(options);           // 浏览器降级: window.open()
  }
}
```

导出函数（摘要）：

- `openNewConnectionDialog(editId?)` — 主窗内新建/编辑连接对话框
- `openConnectionWindow(...)` — 聚焦主工作区并打开/追加连接 Tab
- `openSettingsWindow(section?)` — 主工作区内 `SettingsPage`（emit `menu:open-settings`）
- `openDocsWindow(section?)` — 系统浏览器打开官网（`open_path` IPC / `window.open` 降级）
- `openDashboardWindow()` / `openWorkflowWindow()` — 主工作区内导航（emit `menu:dashboard` / `menu:workflow`）
- `openDataSyncWindow()` / `openBackupWindow()` — 对应单例子窗口

## 4. 窗口路由

`src/lib/windowKind.ts` 用 URL 参数 `window` 区分：

```typescript
export type WindowKind =
  | 'main'
  | 'onboarding'
  | 'data-sync'
  | 'data-transfer'
  | 'schema-diff'
  | 'backup';

/** Legacy sub-window kinds that now route to the unified main shell. */
const LEGACY_MAIN_ALIASES = new Set([
  'connection', 'workflow', 'dashboard', 'settings', 'docs', 'new-connection',
]);
```

`App.tsx` 按 `getWindowKind()` 懒加载对应页面；legacy 别名一律落到 `main`。

## 5. ErrorBoundary

全局 `ErrorBoundary` 包裹应用，防止未处理 React 错误导致白屏（Dismiss / Reload）。

## 6. 窗口边界与 Store 职责

主工作区（`main`）与子窗口（`*Window`）**各自独立 React 树**，但共享同一 Tauri 后端与持久化 Store。理解边界可避免「在子窗口改状态却期望主窗自动同步」类问题。

### 6.1 窗口 ↔ UI 归属

| 窗口 | 典型 Store / 状态 | 说明 |
|------|-------------------|------|
| **main** | `connectionStore`、`activeConnectionStore`、`panelStore`、`schemaStore`、`tableDataStore`、`settingsStore`、`aiStore`、`dashboardStore`、`workspaceTabsStore` | 连接配置、运行时会话、SQL 面板、表数据、设置、AI、Dashboard 均在此窗口 |
| **backup** | 局部 UI state + IPC | 读写备份任务；通过 `crossWindowBus` 通知主窗刷新 |
| **data-sync** | 局部 endpoint state + IPC | 双端点比较/执行；监听 `datazen:connections-changed` / `datazen:connection-closed` 更新可选连接列表 |
| **schema-diff** | `useSchemaDiffEndpoints` 局部 state | 结构对比双栏；同样监听 `connections-changed` / `connection-closed` |
| **data-transfer** | 向导步骤局部 state + IPC | 异构 Transfer 六步；不持有主工作区 panel 状态 |

**Settings / Workflow / Dashboard / Docs** 不是子窗口：Settings 与 Workflow/Dashboard 仅在 `main` 内路由切换；Docs 打开系统浏览器。

### 6.2 Store 边界规则

1. **持久化配置 vs 运行时会话**（详见 [naming.md](naming.md)）  
   - `connectionStore`：持久化 `connectionId` 与连接配置列表（Rust `DesktopRepository` 落盘）。  
   - `activeConnectionStore`：内存态 `dbSessionId` 与连接状态；**永不落盘**。

2. **按连接分区的前端状态**  
   - `schemaStore`：以 `dbSessionId` 为 key 分区（`schemas: Map<dbSessionId, …>`）；切换连接 Tab 时切换分区，不跨会话泄漏。  
   - `tableDataStore`：以 `panelId` 为 key 分区（`byPanel: Map<panelId, TableState>`）；分页/筛选/暂存编辑归属具体 Tab，面板关闭时由 `ContentView` 回收对应切片。  
   - `panelStore`：面板元数据 + 查询执行（`queryExec`）；面板绑定 `{ connectionId, dbSessionId }`；执行 IPC 用 `dbSessionId`，历史/收藏过滤用 `connectionId`。

3. **全局 UI**  
   - `settingsStore`：主题、语言、编辑器偏好；变更经 `emitCrossWindow` 同步到其他窗口。  
   - `uiStore`：侧栏宽度、对话框等纯 UI 壳状态；通常仅 main 使用。

4. **子窗口不拥有主工作区 Panel**  
   Sync / Diff / Transfer / Backup 窗口**不**读写 `panelStore.panels`；需要连接列表时从 `connectionStore` + `activeConnectionStore` 读取，或监听 `datazen:connections-changed` / `datazen:connection-closed`。

### 6.3 跨窗口通信

`src/lib/crossWindowBus.ts`：Tauri 下 `emit`/`listen` 广播到所有 Webview；浏览器 dev 降级为 `BroadcastChannel`。

常用事件（非完整列表）：

| 事件 | 方向 | 用途 |
|------|------|------|
| `datazen:connection-ready` | main → 全体 | `{ connectionId, dbSessionId }`；主工作区 Tab 绑定会话（子窗口不监听此事件） |
| `datazen:connections-changed` | 任意 → 全体 | 连接配置 CRUD 后刷新列表；Sync / Diff / Transfer 子窗口监听 |
| `datazen:connection-closed` | main → 全体 | `{ dbSessionId }`；子窗口从端点列表移除已断开会话 |
| `datazen:settings-changed` | settings → 全体 | 主题/语言等即时生效 |
| `menu:open-settings` / `menu:workflow` 等 | Rust 菜单 → main | 主窗内导航，非新 OS 窗口 |

新增跨窗口状态时：优先 **事件 + 最小 payload**，避免在子窗口复制整份 `panelStore`；持久化数据一律经 Rust `DesktopRepository` IPC，不在窗口间手动 sync 大对象。

### 6.4 相关文档

- [前端状态管理](frontend/state.md) — Store 拆分与 selector 约定  
- [ID 术语规范](naming.md) — `connectionId` vs `dbSessionId`  
- [持久化存储](backend/store.md) — 后端落盘边界
