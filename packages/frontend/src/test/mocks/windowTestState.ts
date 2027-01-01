import { vi } from 'vitest';

/** Shared mutable state for tests using the native window port. */
export const windowTestState = {
  closeMock: vi.fn().mockResolvedValue(undefined),
  minimizeMock: vi.fn().mockResolvedValue(undefined),
  closeRequestedHandler: {
    // The contract's callback slot is `=> void` (contracts.ts WindowChromePort):
    // an async handler is assignable to it, a sync one too, so the stored
    // handler may return either.
    current: null as null | ((event: { preventDefault: () => void }) => void | Promise<void>),
  },
  closeHandlerRegistrationCount: { current: 0 },
};

export function getCurrentWindow() {
  return {
    close: (...args: unknown[]) => windowTestState.closeMock(...args),
    minimize: (...args: unknown[]) => windowTestState.minimizeMock(...args),
    onCloseRequested: (
      handler: (event: { preventDefault: () => void }) => void | Promise<void>,
    ) => {
      windowTestState.closeHandlerRegistrationCount.current += 1;
      windowTestState.closeRequestedHandler.current = handler;
      return Promise.resolve(() => {});
    },
  };
}
