# Native 窗口与 Web 页面

> [返回架构总览](README.md)

## Rune Native

Rune Host 启动一个主应用窗口，窗口尺寸、标题栏、焦点和关闭行为由 Rune 应用层统一设置。Onboarding 和常规工作区都由同一棵原生 UI 状态树路由。

需要独立工作区的长任务可从 Rune UI 打开原生子窗口。当前子窗口端口用于 Schema Diff、Data Sync、Data Transfer、Backup 和 Restore。子窗口会创建自己的状态和资源租约，通过宿主端口访问共享用例；不借用主窗口的 SQL session。宿主验证 owner、连接与目标后提供数据访问。

主要入口：

- `crates/datazen-ui/src/app.rs`：主窗口启动与根视图。
- `crates/datazen-ui/src/app/native_sync_window.rs`：迁移工具窗口生命周期。
- `crates/datazen-ui/src/app/native_backup_window.rs`：备份与恢复窗口生命周期。
- `crates/datazen-rune-host/src/live/ports/`：窗口功能使用的宿主适配器。

## React Web

浏览器壳由 `packages/web/` 启动，React 页面在同一浏览器 tab 中路由显示。浏览器窗口尺寸、剪贴板和文件能力通过 Web platform ports 实现；不创建桌面子窗口，也不依赖桌面 IPC。

## 生命周期

关闭原生子窗口会释放该窗口持有的会话、租约与临时文件。异步任务在宿主 Job Runtime 中管理，不能只依赖 UI 窗口存活。窗口关闭前需要完成或取消正在处理的操作；未确认提交的结果保持可核验状态。
