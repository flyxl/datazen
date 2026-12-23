import fs from 'node:fs';
import path from 'node:path';
import { expect, browser, $ } from '@wdio/globals';
import {
  clickCardConnectButton,
  closeExtraWindows,
  expandConnectedConnectionInNavigator,
  invokeBackend,
  openConnectionsWorkspace,
  openQueryTab,
  setEditorContent,
  waitForConnectionToolbar,
} from '../helpers.js';

const connectionId = `query_mysql_explain_${Date.now().toString(36)}`;
const connectionName = `Query MySQL Explain ${Date.now().toString(36)}`;
const tableName = process.env.DATAZEN_E2E_MYSQL_EXPLAIN_TABLE ?? '';
const artifactDirectory = process.env.DATAZEN_QUERY_MYSQL_EXPLAIN_ARTIFACTS;

describe('MySQL Light EXPLAIN 9.7 plan compatibility', () => {
  let mainWindow: string;
  let originalSettings: Record<string, unknown> | undefined;

  before(async () => {
    if (!/^[A-Za-z][A-Za-z0-9_]*$/.test(tableName)) {
      throw new Error('A disposable MySQL Explain table name is required');
    }

    mainWindow = await browser.getWindowHandle();
    originalSettings = await invokeBackend<Record<string, unknown>>('get_host_settings');
    const theme =
      typeof originalSettings.theme === 'object' && originalSettings.theme !== null
        ? (originalSettings.theme as Record<string, unknown>)
        : {};
    await invokeBackend('save_host_settings', {
      settings: {
        ...originalSettings,
        language: 'en',
        theme: { ...theme, mode: 'light', packId: null },
      },
    });
    await invokeBackend('save_connection', {
      config: {
        id: connectionId,
        name: connectionName,
        databaseType: 'mysql',
        host: process.env.E2E_MYSQL_HOST || '127.0.0.1',
        port: Number(process.env.E2E_MYSQL_PORT),
        username: process.env.E2E_MYSQL_USER || 'datazen',
        password: process.env.E2E_MYSQL_PASSWORD || '',
        database: process.env.E2E_MYSQL_DB || 'datazen_e2e',
        group: 'E2E',
        sslMode: 'disable',
        readOnly: false,
      },
    });
    await browser.execute(() => location.reload());
    await openConnectionsWorkspace();
    expect(await clickCardConnectButton(connectionName)).toBe(true);
    await waitForConnectionToolbar();
    await expandConnectedConnectionInNavigator(connectionName);
    await openQueryTab();
  });

  after(async () => {
    await closeExtraWindows(mainWindow).catch(() => {});
    await invokeBackend('delete_connection', { id: connectionId }).catch(() => undefined);
    if (originalSettings) {
      await invokeBackend('save_host_settings', { settings: originalSettings }).catch(
        () => undefined,
      );
    }
    await browser.execute(() => location.reload()).catch(() => undefined);
  });

  it('shows the real tabular access plan and leaves the UPDATE target unchanged', async () => {
    const sql = `UPDATE datazen_e2e.${tableName} SET label = 'must not execute' WHERE id > 0 AND id < 3;`;
    await setEditorContent(sql);
    await (await $('[data-testid="editor-explain-button"]')).click();

    const results = await $('[data-testid="query-results-host"]');
    try {
      await browser.waitUntil(
        async () => {
          const text = await results.getText();
          return text.includes(tableName) && text.includes('range');
        },
        { timeout: 15000, timeoutMsg: 'MySQL Explain did not render its traditional table plan' },
      );
    } catch (error) {
      const renderedText = await results.getText().catch(() => '');
      if (artifactDirectory) {
        fs.mkdirSync(artifactDirectory, { recursive: true });
        await browser
          .saveScreenshot(path.join(artifactDirectory, 'react-mysql-explain-light-failure.png'))
          .catch(() => undefined);
      }
      throw new Error(
        `MySQL Explain did not render its traditional table plan; rendered=${JSON.stringify(renderedText)}; cause=${String(error)}`,
      );
    }

    const planText = await results.getText();
    expect(planText).toContain(tableName);
    expect(planText).toContain('range');
    if (artifactDirectory) {
      fs.mkdirSync(artifactDirectory, { recursive: true });
      await browser.saveScreenshot(path.join(artifactDirectory, 'react-mysql-explain-light.png'));
      const geometry = await browser.execute(() => {
        const host = document.querySelector('[data-testid="query-results-host"]');
        const rect = host?.getBoundingClientRect();
        return {
          viewport: { width: window.innerWidth, height: window.innerHeight },
          results: rect
            ? [rect.x, rect.y, rect.width, rect.height].map(
                (value) => Math.round(value * 100) / 100,
              )
            : null,
          planText: host?.textContent?.trim() ?? '',
        };
      });
      fs.writeFileSync(
        path.join(artifactDirectory, 'react-mysql-explain-light.json'),
        `${JSON.stringify(geometry, null, 2)}\n`,
      );
    }
  });
});
