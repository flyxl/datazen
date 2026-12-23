import type { MouseEvent } from 'react';

export function prepareContextMenuOrigin(event: MouseEvent): {
  menuPosition: { x: number; y: number };
  returnFocusTarget: HTMLElement;
} {
  const returnFocusTarget = event.currentTarget as HTMLElement;
  returnFocusTarget.focus({ preventScroll: true });
  return {
    menuPosition: { x: event.clientX, y: event.clientY },
    returnFocusTarget,
  };
}
