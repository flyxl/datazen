/**
 * @datazen/frontend — package entry (form-split F6, host-boundary follow-up F2).
 *
 * The package's sanctioned surface is its narrow entries:
 *
 *   `.`            platform ports, capability bits, and shared host helpers
 *   `./app`        `startSharedApp` — the browser application bootstrap
 *   `./shell`      the small shared surface used by app shell components
 *   `./styles.css` the global stylesheet
 *   `./testing/*`  deep test-only mirror of `src/` — allowed exclusively in
 *                  test files, enforced by
 *                  `scripts/check-frontend-public-entry.mjs`
 *
 * The old `./src/*` deep-import surface is gone; the guard script fails any
 * occurrence outside this package. Inside the package, modules import each
 * other relatively.
 */
export { DESKTOP_CAPABILITIES, WEB_CAPABILITIES } from './platform/capabilities';
export { IS_DESKTOP_BUILD } from './platform/env';
export * from './platform/contracts';
export { createBrowserEventChannel } from './lib/crossWindowBus';
// Wapp asset-origin services are bound by the Web assembly. Rune's native UI
// resolves its assets through the native host.
export {
  DESKTOP_WAPP_ASSET_RESOLVER,
  WAPP_ASSET_CSP,
  WAPP_ASSET_PATH_PREFIX,
  WEB_WAPP_ASSET_RESOLVER,
  buildWappAssetSrc,
  buildWappIconSrc,
  configureWappAssetResolver,
  isSafeWappAssetPath,
  isValidWappId,
  parseWappAssetTarget,
  resetWappAssetResolver,
} from './lib/wappAssetOrigin';
export { getWindowKind, type WindowKind } from './lib/windowKind';
export {
  currentVariant,
  getUpdateChannel,
  isUpdaterSupported,
  manifestBelongsToBuild,
  readManifestVariant,
  relaunchToApplyUpdate,
  type UpdateChannel,
} from './lib/updater';
export type { AppSettings, McpHttpStatus } from './types/index';
