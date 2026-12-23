import { useCallback, useRef, useState } from 'react';
import { bindConfirmDialog } from '@datazen/driver-sdk';
import { ConfirmDialog } from '../components/ui/ConfirmDialog';

interface ConfirmOptions {
  title: string;
  message: string;
  confirmLabel?: string;
  cancelLabel?: string;
  kind?: 'warning' | 'info';
  /** Optional badge/tag displayed next to the title. */
  badge?: string;
  /** Optional SQL code preview section. */
  codePreview?: string;
  /** Optional longer description displayed below the message. */
  description?: string;
}

type ConfirmFn = (options: ConfirmOptions) => Promise<boolean>;

/**
 * Imperative web-based confirm dialog.
 * Returns [confirmFn, DialogElement]. Render `DialogElement` once in your tree.
 */
export function useConfirmDialog(): [ConfirmFn, React.ReactNode] {
  const returnFocusRef = useRef<HTMLElement | null>(null);
  const [state, setState] = useState<{
    options: ConfirmOptions;
    resolve: (value: boolean) => void;
  } | null>(null);

  const confirm: ConfirmFn = useCallback(
    (options) =>
      new Promise<boolean>((resolve) => {
        const activeElement = document.activeElement;
        returnFocusRef.current =
          activeElement instanceof HTMLElement && activeElement !== document.body
            ? activeElement
            : null;
        setState({ options, resolve });
      }),
    [],
  );

  const handleClose = useCallback(
    (result: boolean) => {
      state?.resolve(result);
      setState(null);
      const returnFocusTarget = returnFocusRef.current;
      returnFocusRef.current = null;
      if (returnFocusTarget?.isConnected) {
        window.setTimeout(() => {
          if (returnFocusTarget.isConnected) returnFocusTarget.focus({ preventScroll: true });
        }, 0);
      }
    },
    [state],
  );

  const dialog = state ? (
    <ConfirmDialog
      open
      title={state.options.title}
      message={state.options.message}
      confirmLabel={state.options.confirmLabel}
      cancelLabel={state.options.cancelLabel}
      kind={state.options.kind}
      badge={state.options.badge}
      codePreview={state.options.codePreview}
      description={state.options.description}
      onConfirm={() => handleClose(true)}
      onCancel={() => handleClose(false)}
    />
  ) : null;

  return [confirm, dialog];
}

// Inject the confirm dialog hook into @datazen/driver-sdk so driver UI can
// gate destructive actions without importing host code
// (schemaStoreBridge pattern).
bindConfirmDialog(useConfirmDialog);
