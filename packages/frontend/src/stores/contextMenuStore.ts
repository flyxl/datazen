import { create } from 'zustand';
import { bindContextMenuBridge, normalizeNativeMenuItems } from '@datazen/driver-sdk';
import type { NativeMenuItemDef } from '@datazen/driver-sdk';

interface ContextMenuStore {
  open: boolean;
  x: number;
  y: number;
  items: NativeMenuItemDef[];
  returnFocusTarget: HTMLElement | null;
  focusTransferItemIds: string[];
  show: (
    items: NativeMenuItemDef[],
    pos: { x: number; y: number },
    returnFocusTarget?: HTMLElement,
    options?: { focusTransferItemIds?: readonly string[] },
  ) => void;
  hide: (options?: { restoreFocus?: boolean }) => void;
}

export const useContextMenuStore = create<ContextMenuStore>((set, get) => ({
  open: false,
  x: 0,
  y: 0,
  items: [],
  returnFocusTarget: null,
  focusTransferItemIds: [],
  show: (items, pos, returnFocusTarget, options) => {
    const normalized = normalizeNativeMenuItems(items);
    if (normalized.length === 0) {
      set({ open: false, items: [], returnFocusTarget: null, focusTransferItemIds: [] });
      return;
    }
    set({
      open: true,
      x: pos.x,
      y: pos.y,
      items: normalized,
      returnFocusTarget: returnFocusTarget ?? null,
      focusTransferItemIds: [...(options?.focusTransferItemIds ?? [])],
    });
  },
  hide: (options) => {
    const target = get().returnFocusTarget;
    set({ open: false, items: [], returnFocusTarget: null, focusTransferItemIds: [] });
    if (options?.restoreFocus && target?.isConnected) {
      // The menu owns the current focus while it is open. Restoring before the
      // store update lets WebKit move focus back to body as the portal unmounts.
      // Defer until React has removed the menu so the trigger remains focused.
      window.setTimeout(() => {
        if (target.isConnected) target.focus({ preventScroll: true });
      }, 0);
    }
  },
}));

export function showWebContextMenu(
  items: NativeMenuItemDef[],
  pos: { x: number; y: number },
  returnFocusTarget?: HTMLElement,
  options?: { focusTransferItemIds?: readonly string[] },
): void {
  useContextMenuStore.getState().show(items, pos, returnFocusTarget, options);
}

// Inject the web-menu mount point into @datazen/driver-sdk so host and
// driver code share one `showNativeContextMenu` implementation
// (schemaStoreBridge pattern).
bindContextMenuBridge({
  show: showWebContextMenu,
  hide: () => useContextMenuStore.getState().hide(),
});
