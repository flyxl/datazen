import { beforeAll, describe, expect, it, vi, beforeEach } from 'vitest';

const { invokeMock, listenMock } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  listenMock: vi.fn(async (..._args: unknown[]) => () => {}),
}));

vi.mock('../../platform/contracts', () => ({
  requirePlatform: () => ({
    events: {
      listenCrossWindow: (name: string, handler: (payload: unknown) => void) =>
        listenMock(name, handler),
      emitCrossWindow: async () => {},
    },
    windows: {},
    services: {},
  }),
  getPlatformOrNull: () => null,
}));

import { setBackendClient } from '@datazen/backend-client';
import { runSqlFileExecution } from '../sqlFileExecution';
import type { I18nKey } from '../../locales';

/** Identity translator: the key is what the progress line would carry anyway. */
const t = (key: I18nKey): string => key;

function baseOptions() {
  return {
    dbSessionId: 'live-1',
    database: 'app',
    t,
  };
}

/** §7.2/§7.3：IPC 再导出只走已绑定的 BackendClient；测试绑定 mock invoke 通道。 */
beforeAll(() => {
  setBackendClient('test', { transport: { call: invokeMock } } as never);
});

beforeEach(() => {
  invokeMock.mockReset();
  invokeMock.mockResolvedValue(true);
});

describe('runSqlFileExecution (decision 3+6 unified IPC)', () => {
  it('invokes the merged restore_sql_file command with session + database + options', async () => {
    const ok = await runSqlFileExecution(baseOptions());
    expect(ok).toBe(true);
    expect(invokeMock).toHaveBeenCalledWith('restore_sql_file', {
      dbSessionId: 'live-1',
      database: 'app',
      options: [],
    });
    // The four former entry points must no longer be reachable from the wrapper.
    for (const gone of [
      'restore_database',
      'restore_database_with_dialog',
      'execute_sql_file',
      'execute_sql_file_with_dialog',
    ]) {
      expect(invokeMock).not.toHaveBeenCalledWith(gone, expect.anything());
    }
    expect(listenMock).toHaveBeenCalledWith('restore-progress', expect.any(Function));
  });

  it.each([true, false])('uses the explicit overwrite choice %s', async (overwrite) => {
    invokeMock.mockResolvedValueOnce({ pickToken: 'picked', fileName: 'restore.sql' });
    const confirmRestore = vi.fn().mockResolvedValue({ overwrite });

    await runSqlFileExecution({ ...baseOptions(), confirmRestore });

    expect(confirmRestore).toHaveBeenCalledExactlyOnceWith('restore.sql');
    expect(invokeMock).toHaveBeenCalledWith('restore_sql_file', {
      dbSessionId: 'live-1',
      database: 'app',
      options: overwrite ? ['overwrite'] : [],
      pickToken: 'picked',
    });
  });

  it('discards the picked file without submitting when restore confirmation is cancelled', async () => {
    invokeMock.mockResolvedValueOnce({ pickToken: 'picked', fileName: 'restore.sql' });
    const ok = await runSqlFileExecution({
      ...baseOptions(),
      confirmRestore: vi.fn().mockResolvedValue(null),
    });
    expect(ok).toBe(false);
    expect(invokeMock).toHaveBeenCalledWith('discard_restore_sql_file_pick', {
      pickToken: 'picked',
    });
    expect(invokeMock).not.toHaveBeenCalledWith('restore_sql_file', expect.anything());
  });

  it('does not open confirmation or submit when the file picker is cancelled', async () => {
    invokeMock.mockResolvedValueOnce(null);
    const confirmRestore = vi.fn();
    expect(await runSqlFileExecution({ ...baseOptions(), confirmRestore })).toBe(false);
    expect(confirmRestore).not.toHaveBeenCalled();
    expect(invokeMock).toHaveBeenCalledExactlyOnceWith('pick_restore_sql_file', {
      dbSessionId: 'live-1',
      database: 'app',
    });
  });

  it('aborts before any IPC when the pre-execute confirmation is declined', async () => {
    const ok = await runSqlFileExecution({
      ...baseOptions(),
      confirmBeforeExecute: vi.fn().mockResolvedValue(false),
    });
    expect(ok).toBe(false);
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it('returns false when the dialog is dismissed (backend reports not executed)', async () => {
    const ok = await runSqlFileExecution(baseOptions());
    expect(ok).toBe(true);
    invokeMock.mockResolvedValue(false);
    const cancelled = await runSqlFileExecution(baseOptions());
    expect(cancelled).toBe(false);
  });

  it('surfaces backend errors through onError and rethrows', async () => {
    invokeMock.mockRejectedValue(new Error('boom'));
    const onError = vi.fn();
    await expect(runSqlFileExecution({ ...baseOptions(), onError })).rejects.toThrow('boom');
    expect(onError).toHaveBeenCalledWith('boom');
  });
  it('does not report success or retry when the restore Job is unsupported', async () => {
    const failure = new Error('Restore Unsupported: no verified Gateway binding');
    invokeMock.mockRejectedValue(failure);
    const onError = vi.fn();
    const progress = vi.fn();
    await expect(
      runSqlFileExecution({ ...baseOptions(), onError, onProgress: progress }),
    ).rejects.toThrow('Restore Unsupported');
    expect(onError).toHaveBeenCalledWith(failure.message);
    expect(
      invokeMock.mock.calls.filter(([command]) => command === 'restore_sql_file'),
    ).toHaveLength(1);
    expect(progress.mock.calls.some(([payload]) => payload?.phase === 'done')).toBe(false);
  });

  it.each(['unknown', 'partiallyApplied', 'rolledBack', 'notStarted'])(
    'preserves structured %s outcomes without retry or success',
    async (effectOutcome) => {
      const failure = {
        code: 'restoreOutcome',
        message: `Restore failed: ${effectOutcome}; automatic retry is forbidden`,
        automaticRetryAllowed: false,
        details: { job: { state: 'failed', effectOutcome } },
      };
      invokeMock.mockRejectedValue(failure);
      const onError = vi.fn();
      const progress = vi.fn();
      await expect(
        runSqlFileExecution({ ...baseOptions(), onError, onProgress: progress }),
      ).rejects.toEqual(failure);
      expect(onError).toHaveBeenCalledWith(failure.message);
      expect(
        invokeMock.mock.calls.filter(([command]) => command === 'restore_sql_file'),
      ).toHaveLength(1);
      expect(progress.mock.calls.some(([payload]) => payload?.phase === 'done')).toBe(false);
    },
  );
});
