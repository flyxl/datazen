import { expect, browser, $ } from '@wdio/globals';
import fs from 'node:fs';
import { createRequire } from 'node:module';
import os from 'node:os';
import path from 'node:path';
import { gunzipSync } from 'node:zlib';
import { t } from '../i18n.js';
import {
  captureJourneyStep,
  closeExtraWindows,
  connectSeededPgInWorkspace,
  injectDialogCanceled,
  injectDialogPath,
  invokeBackend,
  resetDialogQueue,
  switchToNewWindow,
} from '../helpers.js';

type BackupSqliteFixture = {
  exec(sql: string): void;
  prepare(sql: string): { all(): unknown[] };
  close(): void;
};
const Sqlite = createRequire(import.meta.url)('better-sqlite3') as new (
  file: string,
) => BackupSqliteFixture;

/**
 * Backup window UI paths (BKU-001~BKU-006).
 * Opens backup via URL (same entry as cross-window routing). Full dump IPC: backup-database.ts.
 */

async function openBackupWindowUi(mainWindow: string) {
  await browser.url('tauri://localhost/window.html?window=backup');
  await browser.pause(1500);
  const handles = await browser.getWindowHandles();
  if (handles.length > 1) {
    await switchToNewWindow(mainWindow);
  }
  await $('[data-testid="backup-group-header"]').waitForDisplayed({ timeout: 10000 });
}

describe('备份窗口 UI (BKU-001~BKU-006)', () => {
  let mainWindow: string;

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    await connectSeededPgInWorkspace();
  });

  afterEach(async () => {
    await closeExtraWindows(mainWindow);
    await browser.switchToWindow(mainWindow);
    await browser.pause(300);
  });

  after(async () => {
    try {
      await resetDialogQueue();
    } catch {
      /* ok */
    }
  });

  it('BKU-001: URL 应打开备份窗口', async () => {
    await openBackupWindowUi(mainWindow);
    const body = await $('body').getText();
    await expect($('[data-testid="connection-workspace-home"]')).not.toBeExisting();
    await captureJourneyStep('backup-window-open');
  });

  it('备份窗口应显示连接搜索与文件名控件 (BKU-002)', async () => {
    await openBackupWindowUi(mainWindow);
    await expect(await $(`input[placeholder="${t('backup.searchConnection')}"]`)).toBeDisplayed();
    const body = await $('body').getText();
    expect(body).toContain(t('backup.fileName'));
  });

  it('分组文案应与主窗口一致，不显示 preset: 键 (BKU-005)', async () => {
    await openBackupWindowUi(mainWindow);
    const body = await $('body').getText();
    expect(body).not.toContain('preset:');
  });

  it('未选连接时应提示先选择连接 (BKU-003)', async () => {
    await openBackupWindowUi(mainWindow);
    const body = await $('body').getText();
    expect(body).toContain(t('backup.selectConnectionFirst'));
  });

  it('应能搜索并选中已有连接 (BKU-004)', async () => {
    await openBackupWindowUi(mainWindow);
    const search = await $(`input[placeholder="${t('backup.searchConnection')}"]`);
    await search.setValue('PostgreSQL');
    await browser.pause(500);
    await browser.execute(() => {
      const candidates = Array.from(document.querySelectorAll('button, [role="option"], li, div'));
      const hit = candidates.find((el) => {
        const text = el.textContent || '';
        return text.includes('PostgreSQL') || text.includes('Postgres') || text.includes('本地');
      });
      (hit as HTMLElement | undefined)?.click();
    });
    await browser.pause(800);
    const body = await $('body').getText();
    expect(
      body.includes(t('backup.searchDatabase')) ||
        body.includes(t('backup.startBackup')) ||
        body.includes(t('backup.compressGzip')),
    ).toBe(true);
  });

  it('BKU-006: 独立备份窗口应验证取消、压缩输出及写入失败', async () => {
    const connectionId = 'conn_e2e_pg';
    const profiles =
      await invokeBackend<Array<{ id: string; database?: string }>>('get_connections');
    const database = profiles.find(({ id }) => id === connectionId)?.database;
    if (!database || !/^e2e_w\d+_\d+_[a-z0-9]+$/.test(database)) {
      throw new Error('Backup must target the isolated worker database');
    }
    await invokeBackend('create_sub_window', {
      options: {
        label: 'backup-singleton',
        url: 'window.html?window=backup',
        title: t('common.backupDatabase'),
        width: 750,
        height: 520,
        center: true,
      },
    });
    const backupWindow = await switchToNewWindow(mainWindow);
    const click = async (selector: string) => {
      await $(selector).waitForDisplayed();
      await browser.execute(
        (target) => document.querySelector<HTMLElement>(target)?.click(),
        selector,
      );
    };
    const startSelector = '[data-testid="backup-start-backup"]';
    const start = $(startSelector);
    const status = $('[data-testid="backup-status"]');
    await expect(start).toBeDisabled();
    await click(`[data-testid="backup-connection-row"][data-connection-id="${connectionId}"]`);
    await click(`[data-testid="backup-database-row"][data-database="${database}"]`);
    await start.waitForEnabled();

    const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'datazen-backup-window-'));
    const outPath = path.join(directory, 'fixture.sql.gz');
    const blockedPath = path.join(directory, 'blocked.sql.gz');
    try {
      await browser.switchToWindow(mainWindow);
      await resetDialogQueue();
      await injectDialogCanceled();
      await browser.switchToWindow(backupWindow);
      await click(startSelector);
      await start.waitForEnabled();
      await expect(status).not.toExist();
      expect(fs.readdirSync(directory)).toEqual([]);

      await click('input[type="checkbox"]');
      await browser.switchToWindow(mainWindow);
      await injectDialogPath(outPath);
      await browser.switchToWindow(backupWindow);
      await click(startSelector);
      await expect(status).toHaveText(expect.stringContaining(t('backup.success')));
      await start.waitForEnabled();
      const dump = gunzipSync(fs.readFileSync(outPath)).toString();
      expect(dump).toMatch(/CREATE TABLE(?: IF NOT EXISTS)?\s+(?:"?public"?\.)?"?product"?/i);
      await captureJourneyStep('backup-file-saved', 0, true);

      fs.mkdirSync(blockedPath);
      await browser.switchToWindow(mainWindow);
      await injectDialogPath(blockedPath);
      await browser.switchToWindow(backupWindow);
      await click(startSelector);
      await start.waitForEnabled();
      await expect(status).toBeDisplayed();
      await expect(status).not.toHaveText(expect.stringContaining(t('backup.success')));
      expect(fs.readdirSync(blockedPath)).toEqual([]);
      expect(gunzipSync(fs.readFileSync(outPath)).toString()).toBe(dump);
    } finally {
      fs.rmSync(directory, { recursive: true, force: true });
    }
  });
});

describe('SQLite backup from the independent window', () => {
  it('prefills the database and shows progress before completing a restorable backup', async () => {
    const mainWindow = await browser.getWindowHandle();
    const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'datazen-backup-sqlite-'));
    const sourcePath = path.join(directory, 'source.sqlite');
    const outputPath = path.join(directory, 'backup.sql');
    const connectionId = 'backup-e2e-sqlite';
    const startSelector = '[data-testid="backup-start-backup"]';
    const status = () =>
      browser.execute(
        () => document.querySelector('[data-testid="backup-status"]')?.textContent ?? '',
      );

    try {
      const source = new Sqlite(sourcePath);
      try {
        source.exec(`
          PRAGMA journal_mode=WAL;
          CREATE TABLE customers (id INTEGER PRIMARY KEY, customer_name TEXT NOT NULL);
          INSERT INTO customers VALUES (1, 'fixture-ada'), (2, 'fixture-lin');
          CREATE INDEX customers_name ON customers(customer_name);
          CREATE VIEW customer_ids AS SELECT id FROM customers;
        `);
      } finally {
        source.close();
      }
      const sourceBytes = fs.readFileSync(sourcePath);
      await invokeBackend('save_connection', {
        config: {
          id: connectionId,
          name: 'Backup SQLite E2E',
          database: sourcePath,
          databaseType: 'sqlite',
          host: '',
          port: 0,
          username: '',
          password: '',
          sslMode: 'disable',
        },
      });
      const params = new URLSearchParams({ window: 'backup', connectionId, database: 'main' });
      await invokeBackend('create_sub_window', {
        options: {
          label: 'backup-singleton',
          url: `window.html?${params}`,
          title: t('common.backupDatabase'),
          width: 750,
          height: 520,
          center: true,
        },
      });
      const backupWindow = await switchToNewWindow(mainWindow);
      await $('[data-testid="backup-database-row"][data-database="main"]').waitForDisplayed();
      await $(startSelector).waitForEnabled();
      await browser.switchToWindow(mainWindow);
      await resetDialogQueue();
      await injectDialogPath(outputPath);
      await browser.switchToWindow(backupWindow);
      expect(fs.existsSync(outputPath)).toBe(false);

      const progressHeight = await browser.executeAsync(
        (selector: string, done: (height: number) => void) => {
          const observer = new MutationObserver(() => {
            const button = document.querySelector<HTMLButtonElement>(selector);
            const progress = document.querySelector('[data-testid="backup-progress-bar"]');
            const bounds = progress?.getBoundingClientRect();
            if (button?.disabled && bounds?.width) {
              clearTimeout(deadline);
              observer.disconnect();
              done(bounds.height);
            }
          });
          const deadline = setTimeout(() => {
            observer.disconnect();
            done(0);
          }, 8000);
          observer.observe(document.body, { childList: true, subtree: true, attributes: true });
          document.querySelector<HTMLButtonElement>(selector)?.click();
        },
        startSelector,
      );
      expect(progressHeight).toBe(6);
      await browser.waitUntil(async () => (await status()).includes(t('backup.success')));
      await $(startSelector).waitForEnabled();

      const recovered = new Sqlite(':memory:');
      try {
        recovered.exec(fs.readFileSync(outputPath, 'utf8'));
        expect(
          recovered.prepare('SELECT id, customer_name FROM customers ORDER BY id').all(),
        ).toEqual([
          { id: 1, customer_name: 'fixture-ada' },
          { id: 2, customer_name: 'fixture-lin' },
        ]);
        expect(
          recovered
            .prepare(
              "SELECT name FROM sqlite_schema WHERE name IN ('customers_name', 'customer_ids') ORDER BY name",
            )
            .all(),
        ).toEqual([{ name: 'customer_ids' }, { name: 'customers_name' }]);
      } finally {
        recovered.close();
      }
      expect(fs.readFileSync(sourcePath).equals(sourceBytes)).toBe(true);
    } finally {
      await closeExtraWindows(mainWindow);
      await browser.switchToWindow(mainWindow);
      await resetDialogQueue();
      await invokeBackend('delete_connection', { id: connectionId });
      fs.rmSync(directory, { recursive: true, force: true });
    }
  });
});
