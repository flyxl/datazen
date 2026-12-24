import { browser, expect } from '@wdio/globals';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { createRequire } from 'node:module';
import {
  closeExtraWindows,
  disconnectBackend,
  invokeBackend,
  openSchemaDiffWindow,
  selectSchemaDiffEndpoints,
  setSchemaDiffTables,
  clickSchemaDiffCompare,
  clickSchemaDiffGeneratePlan,
  clickSchemaDiffNext,
} from '../helpers.js';

type SqliteFile = {
  exec(sql: string): void;
  prepare(sql: string): {
    all(): Array<Record<string, unknown>>;
  };
  close(): void;
};

const Sqlite = createRequire(import.meta.url)('better-sqlite3') as new (file: string) => SqliteFile;
const E2E_THEME_MODE = process.env.E2E_THEME_MODE === 'light' ? 'light' : 'dark';

describe('Schema Diff empty-plan and selection-error states', () => {
  const stamp = Date.now().toString(36);
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'datazen-schema-empty-plan-'));
  const sourceFile = path.join(directory, 'source.sqlite');
  const targetFile = path.join(directory, 'target.sqlite');
  const sourceId = `schema_empty_source_${stamp}`;
  const targetId = `schema_empty_target_${stamp}`;
  const sourceName = `Schema Empty Source ${stamp}`;
  const targetName = `Schema Empty Target ${stamp}`;
  const table = 'z_equal';
  let mainWindow: string;

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    const source = new Sqlite(sourceFile);
    const target = new Sqlite(targetFile);
    try {
      source.exec(`CREATE TABLE ${table} (id INTEGER PRIMARY KEY, label TEXT NOT NULL)`);
      source.exec(`INSERT INTO ${table} (id, label) VALUES (2, 'source row')`);
      target.exec(`CREATE TABLE ${table} (id INTEGER PRIMARY KEY, label TEXT NOT NULL)`);
      target.exec(`INSERT INTO ${table} (id, label) VALUES (3, 'target row')`);
    } finally {
      source.close();
      target.close();
    }

    for (const [id, name, file] of [
      [sourceId, sourceName, sourceFile],
      [targetId, targetName, targetFile],
    ]) {
      await invokeBackend('save_connection', {
        config: {
          id,
          name,
          databaseType: 'sqlite',
          host: '',
          port: 0,
          username: '',
          password: '',
          database: file,
          group: 'E2E',
          sslMode: 'disable',
        },
      });
    }
    for (const connectionId of [sourceId, targetId]) {
      const sessionId = await invokeBackend<string>('connect', { connectionId });
      await disconnectBackend(sessionId);
    }
  });

  after(async () => {
    await closeExtraWindows(mainWindow);
    await browser.switchToWindow(mainWindow);
    await invokeBackend('delete_connection', { id: sourceId }).catch(() => undefined);
    await invokeBackend('delete_connection', { id: targetId }).catch(() => undefined);
    fs.rmSync(directory, { recursive: true, force: true });
  });

  async function openFreshWindow() {
    await closeExtraWindows(mainWindow);
    await browser.switchToWindow(mainWindow);
    await openSchemaDiffWindow();
    await browser.setWindowSize(900, 640);
    await browser.waitUntil(
      () => browser.execute(() => innerWidth === 900 && innerHeight === 640),
      { timeoutMsg: 'Schema Diff window did not reach the Native parity viewport' },
    );
  }

  it('shows a clean zero-statement plan without changing either SQLite file', async () => {
    const settings = await invokeBackend<Record<string, unknown>>('get_host_settings');
    const theme =
      typeof settings.theme === 'object' && settings.theme !== null
        ? (settings.theme as Record<string, unknown>)
        : {};
    await invokeBackend('save_host_settings', {
      settings: { ...settings, language: 'en', theme: { ...theme, mode: E2E_THEME_MODE } },
    });
    await openFreshWindow();

    await selectSchemaDiffEndpoints(sourceName, targetName);
    await setSchemaDiffTables(table);
    await clickSchemaDiffCompare();
    await expect(await $(`[data-testid="schema-diff-table-row-${table}"]`)).toBeDisplayed();
    await browser.execute(() => {
      const style = document.createElement('style');
      style.dataset.e2eSchemaDiffStableControls = 'true';
      style.textContent = '[data-testid="schema-diff-next"] { transition: none !important; }';
      document.head.append(style);
    });
    await clickSchemaDiffGeneratePlan();

    const emptyPlan = await $('[data-testid="schema-diff-empty-plan"]');
    await expect(emptyPlan).toHaveText(
      'No executable statements: the selected schemas are already aligned for the enabled plan options.',
    );
    expect(await $('[data-testid="schema-diff-job-status"]').getText()).toContain('prepare');
    const controlStyles = await browser.execute(() => {
      const button = (testId: string) => {
        const element = document.querySelector<HTMLButtonElement>(`[data-testid="${testId}"]`);
        if (!element) return null;
        const style = getComputedStyle(element);
        return {
          disabled: element.disabled,
          backgroundColor: style.backgroundColor,
          transparent: ['transparent', 'rgba(0, 0, 0, 0)'].includes(style.backgroundColor),
          outlined: style.borderTopStyle !== 'none' && Number.parseFloat(style.borderTopWidth) > 0,
          opacity: style.opacity,
        };
      };
      const checkbox = document.querySelector<HTMLInputElement>(
        '[data-testid="schema-diff-include-indexes"]',
      );
      return {
        copySql: button('schema-diff-copy-sql'),
        profileLoad: button('schema-diff-profile-load'),
        profileSave: button('schema-diff-profile-save'),
        next: button('schema-diff-next'),
        checkboxAccent: checkbox ? getComputedStyle(checkbox).accentColor : null,
        checkboxAppearance: checkbox ? getComputedStyle(checkbox).appearance : null,
        checkboxCheckedBackground: checkbox ? getComputedStyle(checkbox).backgroundColor : null,
      };
    });
    expect(controlStyles).toMatchObject({
      copySql: { disabled: false, transparent: true, outlined: true },
      profileLoad: { disabled: true, transparent: true, outlined: true, opacity: '0.5' },
      profileSave: { disabled: false, transparent: true, outlined: true, opacity: '1' },
      next: {
        disabled: false,
        backgroundColor: 'rgb(79, 195, 247)',
        transparent: false,
        opacity: '1',
      },
    });
    expect(controlStyles.checkboxAccent).toBe('rgb(79, 195, 247)');
    if (E2E_THEME_MODE === 'dark') {
      expect(controlStyles.checkboxAppearance).toBe('none');
      expect(controlStyles.checkboxCheckedBackground).toBe('rgb(79, 195, 247)');
    }
    const actionGeometry = await browser.execute(() =>
      [
        'schema-diff-copy-sql',
        'schema-diff-profile-select',
        'schema-diff-profile-load',
        'schema-diff-profile-save',
        'schema-diff-profile-delete',
        'schema-diff-export-config',
        'schema-diff-import-config',
      ].map((testId) => {
        const element = document.querySelector<HTMLElement>(`[data-testid="${testId}"]`);
        if (!element) return { testId, missing: true };
        const box = element.getBoundingClientRect();
        return {
          testId,
          text: element.textContent?.trim() ?? '',
          rect: [box.x, box.y, box.width, box.height],
        };
      }),
    );
    console.log(`Schema Diff plan action bounds: ${JSON.stringify(actionGeometry)}`);
    const geometry = await browser.execute(() => {
      const element = document.querySelector('[data-testid="schema-diff-empty-plan"]');
      if (!element) return null;
      const box = element.getBoundingClientRect();
      return [box.x, box.y, box.width, box.height];
    });
    console.log(`Schema Diff clean empty-plan bounds: ${JSON.stringify(geometry)}`);
    expect(geometry).not.toBeNull();
    const screenshotPath = process.env.DATAZEN_E2E_SCHEMA_DIFF_SHOT;
    if (screenshotPath) {
      fs.mkdirSync(path.dirname(screenshotPath), { recursive: true });
      await browser.saveScreenshot(screenshotPath);
    }
    expect(await $('[data-testid="schema-diff-deploy-result"]').isExisting()).toBe(false);

    const sourceBytes = fs.readFileSync(sourceFile);
    const targetBytes = fs.readFileSync(targetFile);
    const source = new Sqlite(sourceFile);
    const target = new Sqlite(targetFile);
    try {
      expect(source.prepare(`SELECT * FROM ${table} ORDER BY id`).all()).toEqual([
        { id: 2, label: 'source row' },
      ]);
      expect(target.prepare(`SELECT * FROM ${table} ORDER BY id`).all()).toEqual([
        { id: 3, label: 'target row' },
      ]);
    } finally {
      source.close();
      target.close();
    }
    expect(fs.readFileSync(sourceFile).equals(sourceBytes)).toBe(true);
    expect(fs.readFileSync(targetFile).equals(targetBytes)).toBe(true);
  });

  it('shows the required-selection error without entering comparison', async () => {
    const settings = await invokeBackend<Record<string, unknown>>('get_host_settings');
    const theme =
      typeof settings.theme === 'object' && settings.theme !== null
        ? (settings.theme as Record<string, unknown>)
        : {};
    await invokeBackend('save_host_settings', {
      settings: { ...settings, language: 'en', theme: { ...theme, mode: E2E_THEME_MODE } },
    });
    const sourceBytes = fs.readFileSync(sourceFile);
    const targetBytes = fs.readFileSync(targetFile);
    await openFreshWindow();
    await selectSchemaDiffEndpoints(sourceName, targetName);
    await clickSchemaDiffNext();
    const objectsPanel = await $('[data-testid="schema-diff-objects-panel"]');
    await objectsPanel.waitForDisplayed({ timeout: 15000 });
    await browser.waitUntil(
      async () => (await $$('[data-testid="schema-diff-table-row"]').length) > 0,
      { timeout: 20000, timeoutMsg: 'Schema Diff object list did not load' },
    );
    await setSchemaDiffTables('');
    await clickSchemaDiffNext({ requireEnabled: false });

    expect(await $('body').getText()).toContain(
      'Select at least one table or schema object to migrate',
    );
    const screenshotPath = process.env.DATAZEN_E2E_SCHEMA_DIFF_ERROR_SHOT;
    if (screenshotPath) {
      fs.mkdirSync(path.dirname(screenshotPath), { recursive: true });
      await browser.saveScreenshot(screenshotPath);
    }
    const geometry = await browser.execute(() =>
      [
        '[data-testid="schema-diff-table-row"]',
        '[data-testid="schema-diff-unified-object-picker"]',
        '.error-message',
        '[data-testid="schema-diff-next"]',
      ].map((selector) => {
        const element = document.querySelector<HTMLElement>(selector);
        if (!element) return null;
        const box = element.getBoundingClientRect();
        return [box.x, box.y, box.width, box.height];
      }),
    );
    console.log(`Schema Diff selection-error bounds: ${JSON.stringify(geometry)}`);
    expect(await $('[data-testid="schema-diff-detail-panel"]').isExisting()).toBe(false);

    const source = new Sqlite(sourceFile);
    const target = new Sqlite(targetFile);
    try {
      expect(source.prepare('SELECT id, label FROM z_equal ORDER BY id').all()).toEqual([
        { id: 2, label: 'source row' },
      ]);
      expect(target.prepare('SELECT id, label FROM z_equal ORDER BY id').all()).toEqual([
        { id: 3, label: 'target row' },
      ]);
    } finally {
      source.close();
      target.close();
    }
    expect(fs.readFileSync(sourceFile).equals(sourceBytes)).toBe(true);
    expect(fs.readFileSync(targetFile).equals(targetBytes)).toBe(true);
  });
});
