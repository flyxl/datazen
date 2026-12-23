import { legacyInvoke as invoke } from '@datazen/backend-client';
import { requirePlatform } from '../platform/contracts';
import {
  createProgressLogPump,
  formatRestoreProgress,
  type BackupProgressPayload,
} from './backupProgress';
import type { I18nKey } from '../locales';

type TFunc = (key: I18nKey, params?: Record<string, string | number>) => string;

export interface RunSqlFileExecutionOptions {
  dbSessionId: string;
  database: string;
  t: TFunc;
  /** Restore flow: choose whether to replace existing objects, or cancel. */
  confirmRestore?: (fileName: string) => Promise<{ overwrite: boolean } | null>;
  /** Execute SQL file flow: generic warning before opening the file picker (no auto-drop). */
  confirmBeforeExecute?: () => Promise<boolean>;
  onProgress?: (payload: BackupProgressPayload | null, statusLine: string) => void;
  onError?: (message: string) => void;
  logPump?: ReturnType<typeof createProgressLogPump>;
  /** Defaults to `backup.restoreSuccess`. */
  successMessageKey?: I18nKey;
}

export function restoreErrorMessage(error: unknown): string {
  if (error instanceof Error) return error.message;
  if (
    typeof error === 'object' &&
    error !== null &&
    'code' in error &&
    error.code === 'restoreOutcome' &&
    'message' in error &&
    typeof error.message === 'string'
  ) {
    return error.message;
  }
  return String(error);
}

export function restoreStatusMessage(error: unknown): string {
  if (
    typeof error === 'object' &&
    error !== null &&
    'code' in error &&
    error.code === 'restoreOutcome' &&
    'summary' in error &&
    typeof error.summary === 'string' &&
    error.summary.trim()
  ) {
    return error.summary;
  }
  return restoreErrorMessage(error);
}

/**
 * Pick a `.sql` file via native dialog and stream-execute it on the backend
 * through the unified `restore_sql_file` IPC (decision 3+6 merged
 * path+dialog entry points). Never loads file contents into JS.
 */
export async function runSqlFileExecution({
  dbSessionId,
  database,
  t,
  confirmRestore,
  confirmBeforeExecute,
  onProgress,
  onError,
  logPump: externalLogPump,
  successMessageKey = 'backup.restoreSuccess',
}: RunSqlFileExecutionOptions): Promise<boolean> {
  const options: string[] = [];
  let pickToken: string | undefined;

  if (confirmBeforeExecute) {
    const ok = await confirmBeforeExecute();
    if (!ok) return false;
  } else if (confirmRestore) {
    const pick = await invoke<{ pickToken: string; fileName: string } | null>(
      'pick_restore_sql_file',
      { dbSessionId, database },
    );
    if (!pick) return false;
    let choice: { overwrite: boolean } | null = null;
    try {
      choice = await confirmRestore(pick.fileName);
    } finally {
      if (!choice) await invoke('discard_restore_sql_file_pick', { pickToken: pick.pickToken });
    }
    if (!choice) return false;
    pickToken = pick.pickToken;
    if (choice.overwrite) options.push('overwrite');
  }

  const logPump =
    externalLogPump ??
    createProgressLogPump(
      () => {
        /* optional external log sink */
      },
      80,
      t,
    );
  logPump.reset([t('backup.restoring')]);
  onProgress?.(null, t('backup.restoring'));

  // Form-split F6 prep (R6 burn): host broadcasts ride the EventChannel port.
  const unlisten = await requirePlatform().events.listenCrossWindow('restore-progress', (raw) => {
    const payload = raw as BackupProgressPayload;
    const line = formatRestoreProgress(payload, t);
    onProgress?.(payload, line);
    logPump.push(line);
  });

  try {
    const executed = await invoke<boolean>('restore_sql_file', {
      dbSessionId,
      database,
      options,
      ...(pickToken ? { pickToken } : {}),
    });
    if (!executed) {
      logPump.reset([]);
      onProgress?.(null, '');
      return false;
    }
    const doneLine = t(successMessageKey);
    logPump.push(doneLine);
    logPump.flush();
    onProgress?.({ current: 0, total: 0, objectName: '', phase: 'done' }, doneLine);
    return true;
  } catch (e) {
    const message = restoreErrorMessage(e);
    logPump.push(message);
    logPump.flush();
    onError?.(message);
    onProgress?.(null, confirmRestore ? restoreStatusMessage(e) : message);
    throw e;
  } finally {
    unlisten();
  }
}
