# Original Rune migration contract mapping

| React factory / method | Rune counterpart, or honest absence |
| --- | --- |
| `createWebBackendTransportStub` — every `call` throws `ApiError('CapabilityUnsupported', …)`, no web backend exists | No second (web) assembly in Rune. One cross-platform `run()` / `app_with_adapter()` binds one `DesktopAdapter`; the unwired adapter's ports answer `Err(DESKTOP_NOT_IMPLEMENTED)` — an explicit gap, never a silent empty answer. The real browser transport lives in `packages/web/src/platform/web/backendTransport.ts` (HTTP/SSE), **not** in the UI crate. |
| `createWebPlatformServices.saveTextWithDialog` → `false` (inert dialog port) | No browser download UI in the cross-platform crate; native save goes through rune's `Tx::file_dialog`. Web production half: `packages/web/src/platform/web/platformServices.ts`. |
| `saveBinaryWithDialog` → `false` | Same as above; no Rune web half. |
| `openTextWithDialog` → `null` | Same as above; no Rune web half (native opens through `Tx::file_dialog`). |
| `openDirectoryWithDialog` → `null` (no browser directory-path semantics) | No directory-path port in Rune; web shell binds the cancel answer. |
| `writeClipboard(text)` → `navigator.clipboard.writeText` | Rune's native copy is `Tx::copy` (a11y clipboard bridge); there is no browser `navigator.clipboard` port in `datazen-ui`. |
| `writeClipboardHtml({html, altText})` → `ClipboardItem` with plain-text fallback | **No equivalent**: Rune has no HTML-clipboard port at all — not even a native one. Web shell owns the browser half. |
| `readClipboard()` → `navigator.clipboard.readText` | **No equivalent**: Rune has no read-clipboard port. Web shell owns the browser half. |
| `openExternal({url, path})` → `window.open(url, '_blank', 'noopener')`; local path is desktop-only | Rune has no `window.open` port; native link handling is a host concern. Web shell binds the browser half (`platformServices.ts:188`). |
| `toggleFullscreen()` → `document.documentElement.requestFullscreen()` / `exitFullscreen()` | No fullscreen port in Rune; web shell binds it (`platformServices.ts:195`, `windowRouter.ts:35`). |
| `showNotification({title, body})` → `Notification` API, permission-aware | No notification port in Rune; web shell binds it (`platformServices.ts:201+`). |
| `pickPath()` → `null` (no native path picker in a tab) | Rune native path picking is `Tx::file_dialog`; there is no web form in this crate, so no cancel-answer port to bind. |
| `getOsPlatform()` → user-agent sniff (`macos`/`windows`/`linux`/`unknown`) | Rune gets the OS at compile time (`std::env::consts::OS`); no browser user-agent port. Web shell owns the UA half. |
| `createWebWindowRouter` — no child windows; `window.focus()`, `document.fullscreenElement`, `window.close()` | Rune is a single-window app with a self-drawn titlebar (`app.rs:TITLEBAR_HEIGHT`), no child-window topology and no OS chrome port. Web shell binds the browser router (`windowRouter.ts`). |
| `createWebEventChannel` → `createBrowserEventChannel()` (BroadcastChannel across tabs) | Rune's event loop is in-process `Tx`/wake; there is no cross-window BroadcastChannel port. Web shell binds the browser rail (`assembly.ts:159`). |
| `assembleWebPlatformStub` — `setPlatformServices` + `configurePlatform` (services/windows/events/hostSettings/tablesExporter/capabilities) | No second assembly. `run()` / `run_with_adapter()` / `app_with_adapter()` construct the one cross-platform app; `AppState` starts on the unwired adapter and fails closed. Blob export is a web-only half owned by the web shell. |
| `WEB_CAPABILITIES` (`PlatformCapabilities`: 5 settings sections, `updater: false`, `versionSource: 'build-constant'`) | **No Rust equivalent exists** — see the GAP note below. |

Note: the task brief calls `createWebPlatformServices` "11 methods"; the
source has **12** (`saveTextWithDialog`, `saveBinaryWithDialog`,
`openTextWithDialog`, `openDirectoryWithDialog`, `writeClipboard`,
`writeClipboardHtml`, `readClipboard`, `openExternal`, `toggleFullscreen`,
`showNotification`, `pickPath`, `getOsPlatform`). All 12 are mapped above.
