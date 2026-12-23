import { expect, browser } from '@wdio/globals';

export async function assertColumnPresentationDialogFitsViewport(): Promise<void> {
  const bounds = await browser.execute(() => {
    const rect = (selector: string) => {
      const element = document.querySelector(selector);
      if (!element) throw new Error(`Missing dialog geometry element: ${selector}`);
      return element.getBoundingClientRect();
    };
    const dialog = rect('[data-testid="column-presentation-dialog"]');
    const raw = rect('[data-testid="column-presentation-mode-raw"]');
    const save = rect('[data-testid="column-presentation-save"]');
    const cancel = rect('[data-testid="column-presentation-cancel"]');
    return {
      dialog: {
        left: dialog.left,
        top: dialog.top,
        right: dialog.right,
        bottom: dialog.bottom,
        centerX: dialog.left + dialog.width / 2,
        centerY: dialog.top + dialog.height / 2,
      },
      rawTop: raw.top,
      save: { left: save.left, top: save.top },
      cancel: { left: cancel.left, top: cancel.top },
      viewport: {
        width: document.documentElement.clientWidth,
        height: document.documentElement.clientHeight,
      },
    };
  });
  expect(bounds.dialog.left).toBeGreaterThanOrEqual(0);
  expect(bounds.dialog.top).toBeGreaterThanOrEqual(0);
  expect(bounds.dialog.right).toBeLessThanOrEqual(bounds.viewport.width);
  expect(bounds.dialog.bottom).toBeLessThanOrEqual(bounds.viewport.height);
  expect(bounds.dialog.centerX).toBeCloseTo(bounds.viewport.width / 2, 0);
  expect(bounds.dialog.centerY).toBeCloseTo(bounds.viewport.height / 2, 0);
  expect(bounds.rawTop).toBeLessThan(bounds.save.top);
  expect(bounds.save.top).toBeCloseTo(bounds.cancel.top, 0);
  expect(bounds.save.left).toBeLessThan(bounds.cancel.left);
}
