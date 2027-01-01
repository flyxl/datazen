/**
 * @datazen/frontend/shell — the shell-facing slice (host-boundary follow-up F2).
 *
 * Native shell chrome belongs to the Rune host. This subpath exposes the small
 * shared surface used by browser shell components: i18n, platform state, the
 * UI store, and the window-surface color helper.
 *
 * It deliberately does NOT re-export the store family — anything beyond
 * shell chrome belongs behind a platform port or a real feature entry, not
 * behind "whatever the title bar needed today".
 */
export { useI18n, type I18nParams } from './hooks/useI18n';
export { usePlatform, type Platform } from './hooks/usePlatform';
export { useUiStore } from './stores/uiStore';
export { cssColorToHex } from './lib/surfaceBgCache';
