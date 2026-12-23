/**
 * E2E: Execute SQL File via webdriver-only override_path (TS-SF-E01/E02).
 * Uses restore_sql_file (decision 3+6 merged IPC) with `overridePath` to drive
 * the same streaming pipeline as the native-dialog entry.
 */
import { $, expect, browser } from '@wdio/globals';
import { mkdtempSync, writeFileSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { dbSessionIdOf } from '../lib/sessionId.js';
import {
  closeExtraWindows,
  injectDialogCanceled,
  injectDialogPath,
  invokeBackend,
  openSeededPgConnectionWindow,
  resetDialogQueue,
  withSafeModeOff,
} from '../helpers.js';

async function getConnectionConfigId(): Promise<string | null> {
  const conns = await browser.executeAsync((done: (r: unknown) => void) => {
    (window as unknown as { __TAURI_INTERNALS__?: { invoke: Function } }).__TAURI_INTERNALS__
      ?.invoke('get_connections')
      .then(done)
      .catch(() => done([]));
  });
  const arr = (conns ?? []) as Array<{ id: string; name: string }>;
  return arr.find((c) => c.name === '本地 PostgreSQL')?.id ?? null;
}

async function runQuery(dbSessionId: string, sql: string): Promise<unknown> {
  return browser.executeAsync(
    (sessionId: string, s: string, done: (r: unknown) => void) => {
      (window as unknown as { __TAURI_INTERNALS__?: { invoke: Function } }).__TAURI_INTERNALS__
        ?.invoke('execute_driver_command', {
          request: { dbSessionId: sessionId, command: 'query', input: { sql: s } },
        })
        .then(done)
        .catch((e: unknown) => done({ __error: String(e) }));
    },
    dbSessionId,
    sql,
  );
}

describe('Execute SQL File (SF)', () => {
  let mainWindow: string;
  let dbSessionId = '';
  let dir = '';
  const STAMP = Date.now().toString(36);
  const T1 = 'e2e_sf_ok_' + STAMP;
  const T2 = 'e2e_sf_err_' + STAMP;
  const T3 = 'e2e_sf_workspace_' + STAMP;

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    await openSeededPgConnectionWindow(mainWindow);
    const connectionId = await getConnectionConfigId();
    if (!connectionId) throw new Error('seeded PG connection not found');
    // Persisted config id → live db session id via connect (backup-database pattern).
    const connectResult = await browser.executeAsync((cid: string, done: (r: unknown) => void) => {
      (window as unknown as { __TAURI_INTERNALS__?: { invoke: Function } }).__TAURI_INTERNALS__
        ?.invoke('connect', { connectionId: cid })
        .then(done)
        .catch((e: unknown) => done({ __error: String(e) }));
    }, connectionId);
    // `connect` 现在回答 `{ connectionId, dbSessionId }`，不再是裸 id。
    try {
      dbSessionId = dbSessionIdOf(connectResult);
    } catch {
      throw new Error(`connect(${connectionId}) failed: ${JSON.stringify(connectResult)}`);
    }
    dir = mkdtempSync(join(tmpdir(), 'datazen-sf-'));
  });

  after(async () => {
    try {
      if (dbSessionId) {
        // Safe mode blocks bare DROP statements — lift it only for cleanup.
        await withSafeModeOff(async () => {
          await runQuery(dbSessionId, 'DROP TABLE IF EXISTS ' + T1);
          await runQuery(dbSessionId, 'DROP TABLE IF EXISTS ' + T2);
          await runQuery(dbSessionId, 'DROP TABLE IF EXISTS ' + T3);
        });
        await browser.executeAsync((sid: string, done: (r: unknown) => void) => {
          (window as unknown as { __TAURI_INTERNALS__?: { invoke: Function } }).__TAURI_INTERNALS__
            ?.invoke('disconnect', { dbSessionId: sid })
            .then(done)
            .catch(() => done(null));
        }, dbSessionId);
      }
    } catch {
      /* ignore */
    }
    try {
      rmSync(dir, { recursive: true, force: true });
    } catch {
      /* ignore */
    }
    await closeExtraWindows(mainWindow);
  });

  function invokeSqlFile(p: string) {
    return browser.executeAsync(
      (sessionId: string, path: string, done: (r: unknown) => void) => {
        (window as unknown as { __TAURI_INTERNALS__?: { invoke: Function } }).__TAURI_INTERNALS__
          ?.invoke('restore_sql_file', { dbSessionId: sessionId, overridePath: path })
          .then(done)
          // Rejections carry the structured `ApiError` object, not an `Error`
          // instance: `String(e)` collapsed it to "[object Object]" and hid the
          // only information the assertion needed.
          .catch((e: unknown) =>
            done({ __error: e instanceof Error ? e.message : JSON.stringify(e) }),
          );
      },
      dbSessionId,
      p,
    );
  }

  it('SF-E01: executes a valid file end to end', async () => {
    const file = join(dir, T1 + '.sql');
    // PostgreSQL restores accept `schema.object` only: an unqualified name could
    // resolve through `search_path` to `public` while the frozen target lacks the
    // relation, so the bounded restore format rejects it before the first write.
    const stmts = [
      'CREATE TABLE public.' + T1 + ' (id INT PRIMARY KEY);',
      'INSERT INTO public.' + T1 + ' VALUES (1), (2), (3);',
    ].join('\n');
    writeFileSync(file, stmts);
    const ok = (await withSafeModeOff(() => invokeSqlFile(file))) as { __error?: string };
    expect(ok.__error).toBeUndefined();
    expect(ok).toBe(true);
    const res = (await runQuery(dbSessionId, 'SELECT COUNT(*) FROM ' + T1)) as {
      data?: { results?: Array<{ rows?: unknown[][] }> };
      __error?: string;
    };
    expect(res.__error).toBeUndefined();
    // The driver `query` Command returns positional rows (see bugfix-admin-commands).
    const rows = res.data?.results?.[0]?.rows ?? [];
    expect(rows[0]?.[0]).toBe(3);
  });

  it('SF-E02: a failing statement rejects', async () => {
    const file = join(dir, T2 + '.sql');
    const stmts = [
      'CREATE TABLE ' + T2 + ' (id INT PRIMARY KEY);',
      'INSERT INTO no_such_table_' + STAMP + ' VALUES (1);',
    ].join('\n');
    writeFileSync(file, stmts);
    const res = (await withSafeModeOff(() => invokeSqlFile(file))) as { __error?: string };
    expect(res.__error).toBeDefined();
  });
  it('opens the real database menu, cancels both prompts, and runs the selected SQL', async () => {
    const connectionId = await getConnectionConfigId();
    const saved = await invokeBackend<Array<{ id: string; database?: string }>>('get_connections');
    const database = saved.find((connection) => connection.id === connectionId)?.database;
    if (!database || !/^e2e_w\d+_\d+_[a-z0-9]+$/.test(database)) {
      throw new Error('Workspace SQL file must target the isolated worker database');
    }
    const sql = join(dir, T3 + '.sql');
    const invalid = join(dir, T3 + '-invalid.sql');
    writeFileSync(sql, `CREATE TABLE public.${T3}(id INT); INSERT INTO public.${T3} VALUES (32);`);
    writeFileSync(invalid, `INSERT INTO public.${T3}_missing VALUES (33);`);
    const execute = '[data-testid="sql-file-execute"]';
    const confirm = '[data-testid="confirm-dialog-ok"]';
    const status = '[data-testid="sql-file-status"]';
    const click = async (selector: string) => {
      await $(selector).waitForDisplayed();
      await browser.execute(
        (target) => document.querySelector<HTMLElement>(target)?.click(),
        selector,
      );
    };
    const statusContains = async (text: string) =>
      browser.waitUntil(() =>
        browser.execute(
          (selector, value) =>
            document.querySelector(selector)?.textContent?.includes(value) ?? false,
          status,
          text,
        ),
      );
    const absent = async () => {
      const answer = (await runQuery(
        dbSessionId,
        `SELECT to_regclass('public.${T3}') IS NULL;`,
      )) as {
        data?: { results?: Array<{ rows?: unknown[][] }> };
      };
      expect(answer.data?.results?.[0]?.rows?.[0]?.[0]).toBe(true);
    };
    await withSafeModeOff(async () => {
      await resetDialogQueue();
      try {
        const row = `[data-testid="schema-tree-node"][data-tree-node="db"][data-db-name="${database}"]`;
        await $(row).waitForDisplayed();
        await browser.execute((target) => {
          const node = document.querySelector(target);
          const rect = node?.getBoundingClientRect();
          node?.dispatchEvent(
            new MouseEvent('contextmenu', {
              bubbles: true,
              cancelable: true,
              button: 2,
              clientX: rect?.left,
              clientY: rect?.top,
            }),
          );
        }, row);
        await click('[data-testid="web-context-item-execute-sql-file"]');
        await click(execute);
        await $(confirm).waitForDisplayed();
        const orderly = await browser.execute(
          (runSelector, confirmSelector) => {
            const run = document.querySelector(runSelector);
            const ok = document.querySelector(confirmSelector);
            const dialog = ok?.closest('[role="dialog"]');
            const cancel = dialog?.querySelector('[data-testid="confirm-dialog-cancel"]');
            if (!dialog || !cancel || !ok || !run?.closest('[role="dialog"]')) return false;
            const box = dialog.getBoundingClientRect();
            const left = cancel.getBoundingClientRect();
            const right = ok.getBoundingClientRect();
            return (
              box.left >= 0 &&
              box.right <= innerWidth &&
              box.top >= 0 &&
              box.bottom <= innerHeight &&
              Math.abs(box.left + box.width / 2 - innerWidth / 2) < 2 &&
              left.left < right.left &&
              Math.abs(left.top - right.top) < 1
            );
          },
          execute,
          confirm,
        );
        expect(orderly).toBe(true);
        await browser.execute((selector) => {
          document
            .querySelector(selector)
            ?.dispatchEvent(
              new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }),
            );
        }, confirm);
        await $(execute).waitForEnabled();
        await absent();

        await injectDialogCanceled();
        await click(execute);
        await click(confirm);
        await $(execute).waitForEnabled();
        await absent();

        await injectDialogPath(sql);
        await click(execute);
        await click(confirm);
        await statusContains('SQL 文件执行成功');
        await $(execute).waitForEnabled();

        await injectDialogPath(invalid);
        await click(execute);
        await click(confirm);
        await $(execute).waitForEnabled();
        const answer = (await runQuery(dbSessionId, `SELECT id FROM public.${T3};`)) as {
          data?: { results?: Array<{ rows?: unknown[][] }> };
        };
        expect(answer.data?.results?.[0]?.rows).toEqual([[32]]);
      } finally {
        await resetDialogQueue();
        await browser.execute(() => {
          document
            .querySelector('[role="dialog"]')
            ?.dispatchEvent(
              new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }),
            );
        });
      }
    });
  });
});
