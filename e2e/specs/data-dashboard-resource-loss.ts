import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { type AddressInfo, createServer } from 'node:net';
import { expect, browser, $ } from '@wdio/globals';
import type { RunIndexEntry, WidgetRun } from '@datazen/backend-client';
import {
  assertDashboardDarkTheme,
  E2E_DASHBOARD_PREFIX,
  cleanupDashboard,
  createEmptyDashboard,
  getSeededConnectionId,
  invokeBackend,
  openDashboardFromMain,
  seedSqlWidget,
  setDashboardPaused,
} from '../helpers/data-dashboard.js';
import { closeExtraWindows, connectBackend, disconnectBackend } from '../helpers.js';

const DASHBOARD_ID = `${E2E_DASHBOARD_PREFIX}-resource-loss`;

function reservePort(): Promise<number> {
  return new Promise((resolve, reject) => {
    const server = createServer();
    server.once('error', reject);
    server.listen(0, '127.0.0.1', () => {
      const address = server.address();
      if (!address || typeof address === 'string') {
        server.close();
        reject(new Error('Could not reserve a local PostgreSQL port'));
        return;
      }
      const port = (address as AddressInfo).port;
      server.close((error) => (error ? reject(error) : resolve(port)));
    });
  });
}

function controlIsolatedPostgres(action: 'start' | 'stop', dataDir: string, port: number) {
  const args =
    action === 'start'
      ? [
          '-D',
          dataDir,
          '-l',
          join(dataDir, 'server.log'),
          '-o',
          `-h 127.0.0.1 -p ${port} -k ${dataDir}`,
          '-w',
          'start',
        ]
      : ['-D', dataDir, '-m', 'fast', '-w', 'stop'];
  execFileSync('pg_ctl', args, { stdio: 'pipe' });
}

describe('Dashboard resource loss (isolated PostgreSQL)', () => {
  it('replaces the stale result with an error run and restores data on recovery', async function () {
    const mainWindow = await browser.getWindowHandle();
    const dbSessionIds: string[] = [];
    let resourceDataDir: string | undefined;
    let resourcePort: number | undefined;
    try {
      resourceDataDir = mkdtempSync(join(tmpdir(), 'datazen-dashboard-resource-loss-'));
      resourcePort = await reservePort();
      execFileSync(
        'initdb',
        [
          '-D',
          resourceDataDir,
          '-U',
          'dashboard_test',
          '-A',
          'trust',
          '--no-locale',
          '--encoding=UTF8',
        ],
        { stdio: 'pipe' },
      );
      controlIsolatedPostgres('start', resourceDataDir, resourcePort);
      const connectionId = await getSeededConnectionId();
      const profiles =
        await invokeBackend<Array<{ id: string; [field: string]: unknown }>>('get_connections');
      const config = profiles.find((profile) => profile.id === connectionId);
      if (!config) throw new Error('the seeded PostgreSQL profile is missing');
      await invokeBackend('save_connection', {
        config: {
          ...config,
          host: '127.0.0.1',
          port: resourcePort,
          database: 'postgres',
          username: 'dashboard_test',
          password: '',
          sslMode: 'disable',
          connectionTimeout: 1,
        },
      });
      dbSessionIds.push(await connectBackend(connectionId));
      await cleanupDashboard(DASHBOARD_ID);
      await createEmptyDashboard(DASHBOARD_ID, 'E2E Resource Loss Board');
      const created = await seedSqlWidget(DASHBOARD_ID, connectionId, {
        title: 'E2E Resource Loss Widget',
        sql: "SELECT 'dashboard-resource-online' AS label, 42 AS value",
        xAxis: 'label',
        yAxes: ['value'],
      });
      const widgetId = created.widget.id;
      await setDashboardPaused(DASHBOARD_ID, false);
      await openDashboardFromMain(mainWindow, DASHBOARD_ID);
      await assertDashboardDarkTheme();

      const refreshAll = await $('[data-testid="dashboard-refresh-all"]');
      await refreshAll.waitForDisplayed({ timeout: 5000 });
      const latestRun = async (): Promise<WidgetRun | undefined> => {
        const [entry] = await invokeBackend<RunIndexEntry[]>('list_widget_runs', {
          dashboardId: DASHBOARD_ID,
          widgetId,
          limit: 10,
        });
        return entry
          ? invokeBackend<WidgetRun>('get_widget_run', {
              dashboardId: DASHBOARD_ID,
              widgetId,
              runId: entry.id,
            })
          : undefined;
      };
      const refreshAndWait = async (status: WidgetRun['status']): Promise<WidgetRun> => {
        const previous = await latestRun();
        await refreshAll.click();
        let result: WidgetRun | undefined;
        await browser.waitUntil(
          async () => {
            result = await latestRun();
            return result?.id !== previous?.id && result?.status === status;
          },
          { timeout: 30000, timeoutMsg: `waiting for Dashboard run status ${status}` },
        );
        if (!result) throw new Error(`Dashboard ${status} run was missing`);
        return result;
      };

      const success = await refreshAndWait('ok');
      expect(success.rowCount).toBe(1);
      await browser.waitUntil(
        async () => await $('[data-testid="dashboard-tile-chart"]').isDisplayed(),
        {
          timeout: 10000,
          timeoutMsg: 'the successful PostgreSQL result should render in its tile',
        },
      );

      controlIsolatedPostgres('stop', resourceDataDir, resourcePort);
      try {
        await refreshAll.click();
        const widgetTile = await $('[data-testid="dashboard-tile"]');
        await browser.waitUntil(
          async () => (await widgetTile.getText()).includes('terminal state unconfirmed'),
          {
            timeout: 10000,
            timeoutMsg:
              'the unavailable endpoint should replace the old result with a widget error',
          },
        );
        expect(await widgetTile.getText()).toContain('terminal state unconfirmed');
        expect(await $('[data-testid="dashboard-tile-chart"]').isExisting()).toBe(false);
        expect(await $('[data-testid="dashboard-page-error"]').isExisting()).toBe(false);
      } finally {
        controlIsolatedPostgres('start', resourceDataDir, resourcePort);
      }
      await Promise.all(dbSessionIds.map((sessionId) => disconnectBackend(sessionId)));
      dbSessionIds.length = 0;
      dbSessionIds.push(await connectBackend(connectionId));
      const dashboard = await invokeBackend<{
        widgets: Array<{ id: string; workflowId: string }>;
      }>('get_dashboard', { id: DASHBOARD_ID });
      const widget = dashboard.widgets.find((item) => item.id === widgetId);
      if (!widget) throw new Error('the SQL widget was not saved to the Dashboard');
      await invokeBackend('update_hidden_widget_sql', {
        params: {
          workflowId: widget.workflowId,
          connectionId,
          sql: "SELECT 'dashboard-resource-recovered' AS label, 73 AS value",
        },
      });
      await refreshAll.click();
      let recovered: WidgetRun | undefined;
      await browser.waitUntil(
        async () => {
          const [latest] = await invokeBackend<RunIndexEntry[]>('list_widget_runs', {
            dashboardId: DASHBOARD_ID,
            widgetId,
            limit: 10,
          });
          if (!latest || latest.id === success.id || latest.status !== 'ok') return false;
          recovered = await invokeBackend<WidgetRun>('get_widget_run', {
            dashboardId: DASHBOARD_ID,
            widgetId,
            runId: latest.id,
          });
          return JSON.stringify(recovered.rows).includes('dashboard-resource-recovered');
        },
        {
          timeout: 15000,
          timeoutMsg: 'the recovered PostgreSQL result should render in its tile',
        },
      );
      expect(recovered?.status).toBe('ok');
      expect(recovered?.rowCount).toBe(1);
      expect(JSON.stringify(recovered?.rows)).toContain('dashboard-resource-recovered');
      expect(JSON.stringify(recovered?.rows)).toContain('73');
      await browser.waitUntil(
        async () => await $('[data-testid="dashboard-tile-chart"]').isDisplayed(),
        { timeout: 10000, timeoutMsg: 'the recovered PostgreSQL chart should be visible' },
      );
      expect(await $('[data-testid="dashboard-page-error"]').isExisting()).toBe(false);
      const history = await invokeBackend<RunIndexEntry[]>('list_widget_runs', {
        dashboardId: DASHBOARD_ID,
        widgetId,
        limit: 10,
      });
      expect(history.slice(0, 3).map((run) => run.status)).toEqual(['ok', 'error', 'ok']);
    } finally {
      if (resourceDataDir) {
        if (resourcePort !== undefined) {
          try {
            controlIsolatedPostgres('stop', resourceDataDir, resourcePort);
          } catch {
            /* the resource may already be stopped after a failed case */
          }
        }
        rmSync(resourceDataDir, { recursive: true, force: true });
      }
      await browser.switchToWindow(mainWindow);
      await cleanupDashboard(DASHBOARD_ID);
      await Promise.all(dbSessionIds.map((sessionId) => disconnectBackend(sessionId)));
      await closeExtraWindows(mainWindow);
    }
  });
});
