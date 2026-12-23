import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

/**
 * Desktop `WindowRouter` tests (form-split F6 prep, moved from
 * `src/lib/__tests__/windowManager.test.ts`'s window-machinery assertions).
 *
 * The zone owns the low-level half: create_sub_window on the Tauri rail, the
 * browser-tab fallback for browser-dev runs, singleton dedup, focus-existing
 * and the error dialog. The high-level helper contract is covered by the
 * lib-side test through the port.
 */

const mockInvoke = vi.fn().mockResolvedValue(undefined);
const mockMessage = vi.fn().mockResolvedValue(undefined);
const mockShow = vi.fn().mockResolvedValue(undefined);
const mockUnminimize = vi.fn().mockResolvedValue(undefined);
const mockSetFocus = vi.fn().mockResolvedValue(undefined);

const envState = vi.hoisted(() => ({ desktop: false }));
vi.mock('@datazen/frontend/testing/platform/env.ts', () => ({
  get IS_DESKTOP_BUILD() {
    return envState.desktop;
  },
}));

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...args: unknown[]) => mockInvoke(...args),
}));

vi.mock('@tauri-apps/plugin-dialog', () => ({
  message: (...args: unknown[]) => mockMessage(...args),
}));

const mockGetByLabel = vi.fn().mockResolvedValue(null);

vi.mock('@tauri-apps/api/webviewWindow', () => ({
  WebviewWindow: {
    getByLabel: (...args: unknown[]) => mockGetByLabel(...args),
    getAll: vi.fn().mockResolvedValue([]),
  },
}));

import {
  hasOpenChildWindows,
  openMultiInstanceWindow,
  openSingletonWindow,
} from '../desktop/windowRouter';

describe('desktop windowRouter — browser fallback', () => {
  beforeEach(() => {
    envState.desktop = false;
    vi.clearAllMocks();
    vi.spyOn(window, 'open').mockReturnValue(null);
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('openSingletonWindow opens a browser tab with the serialized params', () => {
    openSingletonWindow('data-sync-singleton', {
      params: {
        window: 'data-sync',
        sourceId: 'pg-src',
        targetId: 'pg-tgt',
        sourceDatabase: 'src',
      },
    });
    expect(window.open).toHaveBeenLastCalledWith(
      '/window.html?window=data-sync&sourceId=pg-src&targetId=pg-tgt&sourceDatabase=src',
      '_blank',
      expect.any(String),
    );
    expect(mockInvoke).not.toHaveBeenCalled();
  });

  it('openSingletonWindow without params opens the bare entry', () => {
    openSingletonWindow('backup-singleton', {});
    expect(window.open).toHaveBeenLastCalledWith('/window.html', '_blank', expect.any(String));
  });

  it('openMultiInstanceWindow always opens a browser tab', () => {
    openMultiInstanceWindow('conn-1', { params: { window: 'connection' } });
    expect(window.open).toHaveBeenLastCalledWith(
      '/window.html?window=connection',
      '_blank',
      expect.any(String),
    );
  });

  it('hasOpenChildWindows answers false without touching the runtime', async () => {
    await expect(hasOpenChildWindows()).resolves.toBe(false);
  });
});

describe('desktop windowRouter — Tauri rail', () => {
  beforeEach(() => {
    envState.desktop = true;
    vi.clearAllMocks();
    mockInvoke.mockResolvedValue(undefined);
    mockGetByLabel.mockResolvedValue(null);
  });

  afterEach(() => {
    envState.desktop = false;
  });

  it('openSingletonWindow creates the sub-window through the host command', async () => {
    openSingletonWindow('data-sync-singleton', {
      params: { window: 'data-sync' },
      width: 1000,
      height: 700,
      title: 'Data Sync',
    });
    await vi.waitFor(() => expect(mockInvoke).toHaveBeenCalled());
    expect(mockInvoke).toHaveBeenCalledWith(
      'create_sub_window',
      expect.objectContaining({
        options: expect.objectContaining({
          label: 'data-sync-singleton',
          url: 'window.html?window=data-sync',
          title: 'Data Sync',
          width: 1000,
          height: 700,
          center: true,
        }),
      }),
    );
  });

  it('keeps the Data Sync source on duplicate open and uses new prefill after close', async () => {
    const open = (sourceId: string) =>
      openSingletonWindow('data-sync-singleton', {
        params: { window: 'data-sync', sourceId, sourceDatabase: 'main' },
      });
    const expectCreated = (call: number, sourceId: string) =>
      expect(mockInvoke).toHaveBeenNthCalledWith(
        call,
        'create_sub_window',
        expect.objectContaining({
          options: expect.objectContaining({
            label: 'data-sync-singleton',
            url: `window.html?window=data-sync&sourceId=${sourceId}&sourceDatabase=main`,
          }),
        }),
      );

    open('source-a');
    await vi.waitFor(() => expectCreated(1, 'source-a'));
    mockGetByLabel.mockResolvedValue({
      show: mockShow,
      unminimize: mockUnminimize,
      setFocus: mockSetFocus,
    });
    open('source-b');
    await vi.waitFor(() => expect(mockSetFocus).toHaveBeenCalledTimes(1));
    expect(mockShow).toHaveBeenCalledTimes(1);
    expect(mockInvoke).toHaveBeenCalledTimes(1);

    mockGetByLabel.mockResolvedValue(null);
    open('source-b');
    await vi.waitFor(() => expectCreated(2, 'source-b'));
  });

  it('[tester] focuses existing singleton when duplicate open is requested while inflight', async () => {
    let resolveInvoke!: () => void;
    mockInvoke.mockImplementation(
      () =>
        new Promise<void>((resolve) => {
          resolveInvoke = resolve;
        }),
    );
    mockGetByLabel.mockResolvedValueOnce(null).mockResolvedValue({
      show: mockShow,
      unminimize: mockUnminimize,
      setFocus: mockSetFocus,
    });
    openSingletonWindow('data-sync-singleton', { params: { window: 'data-sync' } });
    openSingletonWindow('data-sync-singleton', { params: { window: 'data-sync' } });
    await vi.waitFor(() => expect(mockSetFocus).toHaveBeenCalled());
    expect(mockShow).toHaveBeenCalled();
    expect(mockUnminimize).toHaveBeenCalled();
    resolveInvoke();
  });

  it('shows the error dialog and propagates the invoke failure to the caller', async () => {
    const failure = new Error('permission denied');
    mockInvoke.mockRejectedValue(failure);
    const errSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    await expect(
      openSingletonWindow('data-sync-singleton', { params: { window: 'data-sync' } }),
    ).rejects.toBe(failure);
    expect(mockMessage).toHaveBeenCalledWith(
      expect.stringContaining('permission denied'),
      expect.objectContaining({ kind: 'error' }),
    );
    errSpy.mockRestore();
  });

  it('opens distinct singletons without blocking each other', async () => {
    openSingletonWindow('data-sync-singleton', { params: { window: 'data-sync' } });
    openSingletonWindow('data-transfer-singleton', { params: { window: 'data-transfer' } });
    openSingletonWindow('schema-diff-singleton', { params: { window: 'schema-diff' } });
    await vi.waitFor(() => expect(mockInvoke).toHaveBeenCalledTimes(3));
    const labels = mockInvoke.mock.calls.map(
      (call) => (call[1] as { options: { label: string } }).options.label,
    );
    expect(labels).toEqual(
      expect.arrayContaining([
        'data-sync-singleton',
        'data-transfer-singleton',
        'schema-diff-singleton',
      ]),
    );
  });

  it('hasOpenChildWindows asks the runtime for non-main windows', async () => {
    const { WebviewWindow } = await import('@tauri-apps/api/webviewWindow');
    vi.mocked(WebviewWindow.getAll).mockResolvedValue([
      { label: 'main' },
      { label: 'backup-singleton' },
    ] as never[]);
    await expect(hasOpenChildWindows()).resolves.toBe(true);
    vi.mocked(WebviewWindow.getAll).mockResolvedValue([{ label: 'main' }] as never[]);
    await expect(hasOpenChildWindows()).resolves.toBe(false);
  });
});
