import { useCallback, useEffect, useRef, useState } from 'react';

export interface UseResizableOptions {
  direction: 'horizontal' | 'vertical';
  initialSize: number;
  minSize: number;
  maxSize: number;
  storageKey?: string;
  /** When true, dragging towards positive axis shrinks the panel (for right-side panels). */
  reverse?: boolean;
  /**
   * Called on pointerdown, before the drag produces its first size. Lets a
   * caller leave an automatic sizing mode the moment the user takes over.
   */
  onResizeStart?: () => void;
  /**
   * Overrides the size a drag starts from, in pixels. Needed when the panel is
   * currently sized by CSS (e.g. `flex-1`) rather than by `size`, so taking
   * over does not jump to a stale value.
   */
  getStartSize?: () => number | null | undefined;
}

export function useResizable({
  direction,
  initialSize,
  minSize,
  maxSize,
  storageKey,
  reverse = false,
  onResizeStart,
  getStartSize,
}: UseResizableOptions) {
  const [size, setSize] = useState(() => {
    if (storageKey) {
      const saved = localStorage.getItem(`resize:${storageKey}`);
      if (saved) {
        const n = Number(saved);
        if (!Number.isNaN(n)) return Math.max(minSize, Math.min(maxSize, n));
      }
    }
    return initialSize;
  });

  const sizeRef = useRef(size);
  sizeRef.current = size;

  // Kept in refs: inline callbacks must not re-run the listener effect, which
  // would drop the listeners (and `active`) in the middle of a drag.
  const onResizeStartRef = useRef(onResizeStart);
  onResizeStartRef.current = onResizeStart;
  const getStartSizeRef = useRef(getStartSize);
  getStartSizeRef.current = getStartSize;

  const [handleEl, setHandleEl] = useState<HTMLDivElement | null>(null);
  const handleRef = useCallback((el: HTMLDivElement | null) => {
    setHandleEl(el);
  }, []);

  const clamp = useCallback(
    (n: number) => Math.max(minSize, Math.min(maxSize, n)),
    [minSize, maxSize],
  );

  useEffect(() => {
    if (!handleEl) return;

    let startPos = 0;
    let startSize = 0;
    let previewSize = 0;
    let activePointer: number | null = null;
    let priorCursor = '';
    let priorUserSelect = '';

    function finishResize(pointerId: number) {
      activePointer = null;
      if (handleEl!.hasPointerCapture(pointerId)) handleEl!.releasePointerCapture(pointerId);
      document.body.style.cursor = priorCursor;
      document.body.style.userSelect = priorUserSelect;
    }

    function onPointerDown(e: PointerEvent) {
      if (activePointer !== null || e.button !== 0) return;
      const measured = getStartSizeRef.current?.();
      // `0` means the panel is not laid out (e.g. hidden): not a usable start.
      const start =
        typeof measured === 'number' && Number.isFinite(measured) && measured > 0
          ? measured
          : sizeRef.current;
      // Adopt the measured size before the first move so switching the panel
      // from CSS sizing to an explicit size cannot jump.
      if (start !== sizeRef.current) setSize(start);
      onResizeStartRef.current?.();
      activePointer = e.pointerId;
      startPos = direction === 'horizontal' ? e.clientX : e.clientY;
      startSize = start;
      previewSize = start;
      priorCursor = document.body.style.cursor;
      priorUserSelect = document.body.style.userSelect;
      handleEl!.setPointerCapture(e.pointerId);
      document.body.style.cursor = direction === 'horizontal' ? 'col-resize' : 'row-resize';
      document.body.style.userSelect = 'none';
    }

    function onPointerMove(e: PointerEvent) {
      if (activePointer !== e.pointerId || !handleEl!.hasPointerCapture(e.pointerId)) return;
      const pos = direction === 'horizontal' ? e.clientX : e.clientY;
      const delta = pos - startPos;
      previewSize = clamp(startSize + (reverse ? -delta : delta));
      setSize(previewSize);
    }

    function onPointerUp(e: PointerEvent) {
      if (activePointer !== e.pointerId) return;
      finishResize(e.pointerId);
      if (storageKey) {
        localStorage.setItem(`resize:${storageKey}`, String(previewSize));
      }
    }

    function onPointerCancel(e: PointerEvent) {
      if (activePointer !== e.pointerId) return;
      finishResize(e.pointerId);
      setSize(startSize);
    }

    handleEl.addEventListener('pointerdown', onPointerDown);
    handleEl.addEventListener('pointermove', onPointerMove);
    handleEl.addEventListener('pointerup', onPointerUp);
    handleEl.addEventListener('pointercancel', onPointerCancel);
    handleEl.addEventListener('lostpointercapture', onPointerCancel);

    return () => {
      handleEl.removeEventListener('pointerdown', onPointerDown);
      handleEl.removeEventListener('pointermove', onPointerMove);
      handleEl.removeEventListener('pointerup', onPointerUp);
      handleEl.removeEventListener('pointercancel', onPointerCancel);
      handleEl.removeEventListener('lostpointercapture', onPointerCancel);
      if (activePointer !== null) finishResize(activePointer);
    };
  }, [handleEl, clamp, direction, reverse, storageKey]);

  return { size, setSize, handleRef };
}
