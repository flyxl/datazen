import { useEffect, useId, useRef, type KeyboardEvent, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { X } from 'lucide-react';
import { cn } from './cn';
import { useI18n } from './i18n';
import { tid } from './tid';

/** Registry key the header close button falls back to. */
const CLOSE_LABEL_KEY = 'common.close';

/**
 * Last-resort accessible name, used whenever `t('common.close')` yields
 * something that cannot serve as an accessible name:
 *
 *   - the raw registry key, when *nothing* registered `common.close` and `t()`
 *     degrades to it (see `i18n.ts`) — a dotted i18n key is never a usable
 *     accessible name;
 *   - a blank string, when a dictionary registered the key with an empty or
 *     whitespace-only value. `t()` returns that verbatim, so without this the
 *     registry lookup would hand `aria-label=""` to the header button, a state
 *     the pre-i18n literal made unreachable. Defending it at the consumer is the
 *     established convention here — see the `.filter(Boolean)` applied to the
 *     blank `pagination.pageOf` in
 *     `src/components/DataTable/Pagination.tsx`. This is *not* a fix for the
 *     repo-wide `t()` behaviour: blank values still pass straight through to
 *     every other call site.
 *
 * Kept byte-identical to the pre-i18n literal, so the fallback rendering is
 * unchanged; all ten shipped locales register a populated `common.close`, so
 * this only ever applies to a blank or unregistered entry.
 */
const FALLBACK_CLOSE_LABEL = 'Close';

export interface DialogProps {
  open: boolean;
  title: string;
  description?: string;
  children: ReactNode;
  onClose: () => void;
  footer?: ReactNode;
  className?: string;
  bodyClassName?: string;
  /** E2E-only stable locator (see `tid()`); omitted in production builds. */
  testId?: string;
  /** Accessible label for the header close button. */
  closeLabel?: string;
}

export function Dialog({
  open,
  title,
  description,
  children,
  onClose,
  footer,
  className,
  bodyClassName,
  testId,
  closeLabel: closeLabelProp,
}: DialogProps) {
  // `||` rather than a `= 'Close'` default parameter, which does not trigger on
  // an empty string: an empty accessible name is never what a caller wants.
  // The same rule is applied to the registry value below, so the invariant
  // holds through both channels the label can arrive on.
  //
  // With no `closeLabel` prop the label comes from the ONE shared registry
  // (`t('common.close')`) instead of a baked-in literal, so every caller that
  // renders a bare `<Dialog>` — the redis driver ships eight — gets the active
  // language for free. `useI18n()` (not the bare `t`) so an already-open dialog
  // re-renders its accessible name when the user switches language.
  const { t } = useI18n();
  const localizedCloseLabel = t(CLOSE_LABEL_KEY);
  const closeLabel =
    closeLabelProp ||
    (localizedCloseLabel === CLOSE_LABEL_KEY || localizedCloseLabel.trim() === ''
      ? FALLBACK_CLOSE_LABEL
      : localizedCloseLabel);
  const dialogRef = useRef<HTMLDivElement>(null);
  const previousFocusRef = useRef<HTMLElement | null>(null);
  const openRef = useRef(open);
  openRef.current = open;
  const titleId = useId();
  const descriptionId = useId();

  useEffect(() => {
    const rememberExternalFocus = (event: FocusEvent) => {
      if (openRef.current) return;
      if (event.target instanceof HTMLElement) previousFocusRef.current = event.target;
    };
    document.addEventListener('focusin', rememberExternalFocus);
    return () => document.removeEventListener('focusin', rememberExternalFocus);
  }, []);

  useEffect(() => {
    if (!open) return;

    const dialog = dialogRef.current;
    if (!previousFocusRef.current && document.activeElement instanceof HTMLElement) {
      const activeElement = document.activeElement;
      if (!dialog?.contains(activeElement)) previousFocusRef.current = activeElement;
    }
    let focusObserver: MutationObserver | undefined;
    if (dialog) {
      const firstFocusable = dialog.querySelector<HTMLElement>(
        'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
      );
      const firstFormControl = dialog.querySelector<HTMLElement>(
        'input:not([disabled]), select:not([disabled]), textarea:not([disabled])',
      );
      const currentFocus = document.activeElement;
      const initialFocus =
        firstFormControl ??
        (currentFocus instanceof HTMLElement && dialog.contains(currentFocus)
          ? currentFocus
          : (firstFocusable ?? dialog));
      initialFocus.focus();
      if (!firstFormControl) {
        focusObserver = new MutationObserver(() => {
          const formControl = dialog.querySelector<HTMLElement>(
            'input:not([disabled]), select:not([disabled]), textarea:not([disabled])',
          );
          if (formControl && document.activeElement === initialFocus) {
            formControl.focus();
            focusObserver?.disconnect();
          }
        });
        focusObserver.observe(dialog, { childList: true, subtree: true });
      }
    }

    return () => {
      focusObserver?.disconnect();
      const previousFocus = previousFocusRef.current;
      if (previousFocus && previousFocus.isConnected) previousFocus.focus();
      previousFocusRef.current = null;
    };
  }, [open]);

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === 'Escape') {
      event.stopPropagation();
      event.preventDefault();
      onClose();
      return;
    }

    if (event.key !== 'Tab') return;
    event.stopPropagation();

    const dialog = dialogRef.current;
    if (!dialog) return;

    const focusable = Array.from(
      dialog.querySelectorAll<HTMLElement>(
        'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
      ),
    ).filter((element) => element.getAttribute('aria-hidden') !== 'true');

    if (focusable.length === 0) {
      event.preventDefault();
      dialog.focus();
      return;
    }

    const first = focusable[0];
    const last = focusable[focusable.length - 1];
    if (
      event.shiftKey &&
      (document.activeElement === first || !dialog.contains(document.activeElement))
    ) {
      event.preventDefault();
      last.focus();
    } else if (
      !event.shiftKey &&
      (document.activeElement === last || !dialog.contains(document.activeElement))
    ) {
      event.preventDefault();
      first.focus();
    }
  };

  if (!open) return null;

  return createPortal(
    <div className="fixed inset-0 z-50 flex items-center justify-center p-4">
      <div aria-hidden="true" className="absolute inset-0 bg-black/50" />
      <div
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-label={title}
        aria-labelledby={titleId}
        {...(description ? { 'aria-describedby': descriptionId } : {})}
        tabIndex={-1}
        onKeyDown={handleKeyDown}
        {...(testId ? tid(testId) : {})}
        className={cn(
          'relative z-10 w-full max-w-xl overflow-hidden rounded-[12px] border border-edge bg-surface-alt shadow-xl',
          className,
        )}
      >
        <div className="flex items-start justify-between gap-3 border-b border-edge px-5 py-4">
          <div className="min-w-0">
            <div id={titleId} className="truncate text-sm font-semibold text-fg">
              {title}
            </div>
            {description ? (
              <div id={descriptionId} className="mt-1 text-xs text-fg-muted">
                {description}
              </div>
            ) : null}
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label={closeLabel}
            className="rounded-md p-1 text-fg-muted hover:bg-surface-raised hover:text-fg"
          >
            <X className="h-4 w-4" />
          </button>
        </div>
        <div className={cn('max-h-[70vh] overflow-auto px-5 py-4', bodyClassName)}>{children}</div>
        {footer ? (
          <div className="flex items-center justify-end gap-2 border-t border-edge px-5 py-3">
            {footer}
          </div>
        ) : null}
      </div>
    </div>,
    document.body,
  );
}
