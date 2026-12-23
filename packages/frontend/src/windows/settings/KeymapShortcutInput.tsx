import { useEffect, useState } from 'react';
import { formatShortcutForDisplay, normalizeShortcutInput } from '../../lib/keymap';

export interface KeymapShortcutInputProps {
  ariaLabel: string;
  shortcut: string;
  onSave: (shortcut: string | undefined) => void;
}

/** Keep editable text stable while the user types; persist the normalized binding on blur. */
export function KeymapShortcutInput({
  ariaLabel,
  shortcut,
  onSave,
}: Readonly<KeymapShortcutInputProps>) {
  const formattedShortcut = formatShortcutForDisplay(shortcut);
  const [draft, setDraft] = useState(formattedShortcut);

  useEffect(() => {
    setDraft(formattedShortcut);
  }, [formattedShortcut]);

  return (
    <input
      type="text"
      value={draft}
      aria-label={ariaLabel}
      placeholder="e.g. Mod-Enter"
      onChange={(event) => setDraft(event.target.value)}
      onBlur={() => {
        const normalized = normalizeShortcutInput(draft);
        const normalizedCurrent = normalizeShortcutInput(formattedShortcut);
        if (normalized !== normalizedCurrent) onSave(normalized || undefined);
        setDraft(normalized ? formatShortcutForDisplay(normalized) : formattedShortcut);
      }}
      className="h-7 w-32 rounded border border-edge bg-surface px-2 font-mono text-[11px] text-fg outline-none focus:border-accent"
    />
  );
}
