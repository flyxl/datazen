/** Actual PostgreSQL Data Transfer destructive write modes in an isolated host. */
import { execFileSync } from 'node:child_process';
import { expect, browser, $ } from '@wdio/globals';
import { t } from '../i18n.js';
import {
  advanceTransferWizardToPreview,
  clickTransferNext,
  closeExtraWindows,
  invokeBackend,
  openDataTransferWindow,
  selectDzOptionInWrap,
} from '../helpers.js';

type SqlRow = Record<string, string | number | null>;

const STAMP = Date.now().toString(36);
const SOURCE_ID = `e2e_transfer_mode_source_${STAMP}`;
const TARGET_ID = `e2e_transfer_mode_target_${STAMP}`;
const SOURCE_NAME = `Transfer Mode Source ${STAMP}`;
const TARGET_NAME = `Transfer Mode Target ${STAMP}`;
const SOURCE_DATABASE = 'datazen_sync_src';
const TARGET_DATABASE = 'datazen_sync_tgt';
const TRUNCATE_TABLE = `dt_mode_truncate_${STAMP}`;
const DROP_CREATE_TABLE = `dt_mode_drop_create_${STAMP}`;

function connectionConfig(id: string, name: string, database: string, readOnly: boolean) {
  return {
    id,
    name,
    databaseType: 'postgresql',
    host: process.env.E2E_PG_HOST || '127.0.0.1',
    port: Number(process.env.E2E_PG_PORT) || 5432,
    username: process.env.E2E_PG_USER || 'postgres',
    password: process.env.E2E_PG_PASSWORD || '',
    database,
    sslMode: 'disable',
    readOnly,
  };
}

function independentQuery(database: string, sql: string): string {
  return execFileSync(
    'psql',
    [
      '-X',
      '-qAt',
      '-v',
      'ON_ERROR_STOP=1',
      '-h',
      process.env.E2E_PG_HOST || '127.0.0.1',
      '-p',
      String(Number(process.env.E2E_PG_PORT) || 5432),
      '-U',
      process.env.E2E_PG_USER || 'postgres',
      '-d',
      database,
      '-c',
      sql,
    ],
    {
      encoding: 'utf8',
      env: { ...process.env, PGPASSWORD: process.env.E2E_PG_PASSWORD || '' },
    },
  ).trim();
}

function tableColumns(database: string, table: string): string[] {
  const output = independentQuery(
    database,
    `SELECT column_name FROM information_schema.columns
     WHERE table_schema = 'public' AND table_name = '${table}' ORDER BY ordinal_position`,
  );
  return output ? output.split('\n') : [];
}

function tableRows(database: string, table: string): SqlRow[] {
  const output = independentQuery(
    database,
    `SELECT coalesce(json_agg(to_jsonb(row_data) ORDER BY id), '[]'::json)::text
     FROM (SELECT * FROM public.${table}) AS row_data`,
  );
  return JSON.parse(output) as SqlRow[];
}

function sourceRows(): SqlRow[] {
  return [
    { id: 1, label: 'fresh-one', amount: 10 },
    { id: 2, label: 'fresh-two', amount: 20 },
  ];
}

async function seedTable(table: string): Promise<void> {
  independentQuery(SOURCE_DATABASE, `DROP TABLE IF EXISTS ${table}`);
  independentQuery(TARGET_DATABASE, `DROP TABLE IF EXISTS ${table}`);
  independentQuery(
    SOURCE_DATABASE,
    `CREATE TABLE ${table} (
      id INTEGER PRIMARY KEY,
      label TEXT NOT NULL,
      amount INTEGER NOT NULL
    )`,
  );
  independentQuery(
    TARGET_DATABASE,
    `CREATE TABLE ${table} (
      id INTEGER PRIMARY KEY,
      label TEXT NOT NULL,
      amount INTEGER NOT NULL,
      target_marker TEXT NOT NULL DEFAULT 'target-default'
    )`,
  );
  independentQuery(
    SOURCE_DATABASE,
    `INSERT INTO ${table} (id, label, amount) VALUES
      (1, 'fresh-one', 10), (2, 'fresh-two', 20)`,
  );
  independentQuery(
    TARGET_DATABASE,
    `INSERT INTO ${table} (id, label, amount, target_marker)
      VALUES (99, 'stale-row', 999, 'preserve-before')`,
  );
}

async function runDestructiveTransfer(
  table: string,
  writeModeKey: 'transfer.writeMode.truncateInsert' | 'transfer.writeMode.dropCreate',
  expectedWriteMode: 'truncateInsert' | 'dropCreateInsert',
  expectedTargetColumns: string[],
  expectedTargetRows: SqlRow[],
): Promise<void> {
  const sourceBefore = tableRows(SOURCE_DATABASE, table);
  const targetBefore = tableRows(TARGET_DATABASE, table);
  expect(sourceBefore).toEqual(sourceRows());
  expect(targetBefore).toEqual([
    { id: 99, label: 'stale-row', amount: 999, target_marker: 'preserve-before' },
  ]);

  await openDataTransferWindow();
  await selectDzOptionInWrap('data-transfer-source', SOURCE_NAME);
  await selectDzOptionInWrap('data-transfer-target', TARGET_NAME);
  await clickTransferNext();

  await $('[data-testid="data-transfer-mode-data"]').click();
  await selectDzOptionInWrap('data-transfer-write-mode', t(writeModeKey));
  const destructiveConfirmation = await $('[data-testid="data-transfer-destructive-confirm"]');
  await expect(destructiveConfirmation).toBeDisplayed();
  await destructiveConfirmation.click();
  await clickTransferNext();

  const tableRow = await $(`[data-testid="data-transfer-table-row"]*=${table}`);
  await tableRow.waitForDisplayed({ timeout: 15000 });
  const rows = await $$('[data-testid="data-transfer-table-row"]');
  let selectedCount = 0;
  for (const row of rows) {
    const sourceTable = await row.$('span.font-mono').getText();
    const checkbox = await row.$('input[type="checkbox"]');
    const shouldSelect = sourceTable === table;
    if (shouldSelect !== (await checkbox.isSelected())) await checkbox.click();
    if (shouldSelect) selectedCount += 1;
  }
  expect(selectedCount).toBe(1);
  await clickTransferNext();
  await advanceTransferWizardToPreview();

  const preview = await $('[data-testid="data-transfer-preview"]');
  const previewText = await preview.getText();
  expect(previewText).toContain(table);
  // Destructive writes are confined to this isolated cluster, and must never
  // run unless the frozen backend plan reflects the selected UI mode.
  expect(previewText).toContain(`(${expectedWriteMode})`);
  expect(tableRows(SOURCE_DATABASE, table)).toEqual(sourceBefore);
  expect(tableRows(TARGET_DATABASE, table)).toEqual(targetBefore);
  expect(tableColumns(TARGET_DATABASE, table)).toEqual(['id', 'label', 'amount', 'target_marker']);

  await $('[data-testid="data-transfer-execute"]').click();
  const confirmationDialog = await $('[data-testid="data-transfer-execute-confirm-dialog"]');
  await confirmationDialog.waitForDisplayed({ timeout: 8000 });
  expect(await $('[data-testid="data-transfer-execute-confirm"]').getText()).toContain(table);
  expect(tableRows(TARGET_DATABASE, table)).toEqual(targetBefore);
  await $('[data-testid="data-transfer-execute-confirm-proceed"]').click();

  const result = await $('[data-testid="data-transfer-result"]');
  await result.waitForDisplayed({ timeout: 30000 });
  let lastResultState = 'not read';
  try {
    await browser.waitUntil(
      async () => {
        try {
          const currentResult = await $('[data-testid="data-transfer-result"]');
          const severity = await currentResult.getAttribute('data-verdict-severity');
          lastResultState = `severity=${severity ?? 'missing'}`;
          return severity !== 'active';
        } catch {
          lastResultState = 'result node was replaced during polling';
          return false;
        }
      },
      {
        timeout: 45000,
        timeoutMsg: `${writeModeKey} did not finish with a verified result`,
      },
    );
  } catch (error) {
    throw new Error(
      `${writeModeKey} did not reach a terminal result; last UI state: ${lastResultState}; ${String(error)}`,
    );
  }
  const completedResult = await $('[data-testid="data-transfer-result"]');
  const severity = await completedResult.getAttribute('data-verdict-severity');
  const completed = await completedResult.getAttribute('data-completed');
  const cancelDisposition = await completedResult.getAttribute('data-cancel-disposition');
  const requiresReconcile = await completedResult.getAttribute('data-requires-reconcile');
  const resultText = await completedResult.getText();
  const verdictPanel = await $('[data-testid="data-transfer-job-verdict"]');
  const uncertainty = (await verdictPanel.isExisting())
    ? await verdictPanel.getAttribute('data-uncertainty')
    : null;
  const actualTargetColumns = tableColumns(TARGET_DATABASE, table);
  const actualTargetRows = tableRows(TARGET_DATABASE, table);
  if (severity !== 'ok' || completed !== 'true') {
    throw new Error(
      `${writeModeKey} ended without a verified success: ${JSON.stringify({
        severity,
        completed,
        uncertainty,
        cancelDisposition,
        requiresReconcile,
        actualTargetColumns,
        actualTargetRows,
        resultText,
      })}`,
    );
  }
  expect(resultText).not.toContain(t('transfer.error'));
  expect(uncertainty).toBe('none');

  expect(actualTargetColumns).toEqual(expectedTargetColumns);
  expect(actualTargetRows).toEqual(expectedTargetRows);
  expect(tableColumns(SOURCE_DATABASE, table)).toEqual(['id', 'label', 'amount']);
  expect(tableRows(SOURCE_DATABASE, table)).toEqual(sourceBefore);
}

describe('Data Transfer PostgreSQL destructive write modes', () => {
  let mainWindow: string;

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    await $('[data-testid="workspace-nav-databases"]').waitForDisplayed({ timeout: 15000 });
    await invokeBackend('save_connection', {
      config: connectionConfig(SOURCE_ID, SOURCE_NAME, SOURCE_DATABASE, true),
    });
    await invokeBackend('save_connection', {
      config: connectionConfig(TARGET_ID, TARGET_NAME, TARGET_DATABASE, false),
    });
    for (const table of [TRUNCATE_TABLE, DROP_CREATE_TABLE]) await seedTable(table);
  });

  after(async () => {
    for (const table of [TRUNCATE_TABLE, DROP_CREATE_TABLE]) {
      independentQuery(SOURCE_DATABASE, `DROP TABLE IF EXISTS ${table}`);
      independentQuery(TARGET_DATABASE, `DROP TABLE IF EXISTS ${table}`);
    }
    await invokeBackend('delete_connection', { id: SOURCE_ID }).catch(() => undefined);
    await invokeBackend('delete_connection', { id: TARGET_ID }).catch(() => undefined);
    await closeExtraWindows(mainWindow);
    await browser.switchToWindow(mainWindow);
  });

  it('TruncateInsert replaces target rows while preserving target-only defaults', async () => {
    await runDestructiveTransfer(
      TRUNCATE_TABLE,
      'transfer.writeMode.truncateInsert',
      'truncateInsert',
      ['id', 'label', 'amount', 'target_marker'],
      [
        { id: 1, label: 'fresh-one', amount: 10, target_marker: 'target-default' },
        { id: 2, label: 'fresh-two', amount: 20, target_marker: 'target-default' },
      ],
    );
  });

  it('DropCreateInsert replaces target structure and rows with the source schema', async () => {
    await runDestructiveTransfer(
      DROP_CREATE_TABLE,
      'transfer.writeMode.dropCreate',
      'dropCreateInsert',
      ['id', 'label', 'amount'],
      sourceRows(),
    );
  });
});
