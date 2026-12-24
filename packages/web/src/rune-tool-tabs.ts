/** Supported, non-sensitive selectors for an isolated Rune Web tool page. */
export const RUNE_WEB_TOOL_OPERATIONS = ['schemaDiff', 'dataSync', 'dataTransfer'] as const;

export type RuneWebToolOperation = (typeof RUNE_WEB_TOOL_OPERATIONS)[number];

export function parseRuneWebToolOperation(value: string | null): RuneWebToolOperation | null {
  if (value === null) return null;
  return RUNE_WEB_TOOL_OPERATIONS.find((operation) => operation === value) ?? null;
}

/**
 * Build a same-origin target from the current page location. Deliberately drop
 * unrelated query and hash values so credentials, connection ids, and editor
 * state never cross into the new tab.
 */
export function runeWebToolTabUrl(currentUrl: string, operation: RuneWebToolOperation): string {
  const target = new URL(currentUrl);
  target.search = '';
  target.searchParams.set('ui', 'rune');
  target.searchParams.set('tool', operation);
  target.hash = '';
  return target.toString();
}

/** Synchronous by design: callers invoke this directly from a Rune menu press. */
export function openRuneWebToolTab(operation: RuneWebToolOperation): boolean {
  try {
    const tab = window.open(runeWebToolTabUrl(window.location.href, operation), '_blank');
    if (!tab) return false;
    tab.opener = null;
    return true;
  } catch {
    return false;
  }
}
