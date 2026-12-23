/**
 * E2E: 连接右键菜单分组子菜单结构 & 未打开连接时历史查询 pending 机制
 *
 * CM-SUB-001~005: 右键连接 → 子菜单分组（Connection / Server / Organize）正确展示与交互
 * CM-SUB-006: 已连接 PostgreSQL 服务器子菜单含进程列表/服务器状态/备份/恢复
 * CM-SUB-010: 未打开连接时点击历史查询 → 打开连接 + 自动弹出历史查询侧边栏
 *
 * 依赖 wdio.conf.ts 种下的 `本地 PostgreSQL`（conn_e2e_pg）。
 */
import { randomUUID } from 'node:crypto';
import { CONNECT_COMMANDS, dbSessionIdOf } from '../lib/sessionId.js';
import { expect, browser, $ } from '@wdio/globals';
import { t } from '../i18n.js';
import {
  captureJourneyStep,
  closeExtraWindows,
  clickCardConnectButton,
  clickNavigatorRefresh,
  connectSeededPgInWorkspace,
  dblclickConnByExactName,
  expandAllGroups,
  openConnectionsWorkspace,
  stubClipboardCapture,
  readStubbedClipboard,
  restoreClipboardStub,
  selectNewConnectionDriver,
} from '../helpers.js';

const CM_SUB_008_CONN = 'E2E-MultiDb-CreateMenu';
const CM_SUB_008_CONN_ID = 'conn_e2e_multi_db_create_menu';

async function invokeBackend<T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
  const result = await browser.executeAsync(
    (c: string, a: string, done: (r: unknown) => void) => {
      (
        window as unknown as {
          __TAURI_INTERNALS__?: { invoke: (cmd: string, args: unknown) => Promise<unknown> };
        }
      ).__TAURI_INTERNALS__
        ?.invoke(c, JSON.parse(a))
        .then((r) => done(r))
        .catch((e: unknown) => done({ __error: String(e) }));
    },
    cmd,
    JSON.stringify(args),
  );
  if (result && typeof result === 'object' && '__error' in (result as object)) {
    throw new Error(String((result as { __error: string }).__error));
  }
  return (CONNECT_COMMANDS.has(cmd) ? dbSessionIdOf(result) : result) as T;
}

/** Open a Navigator connection menu through its rendered row. */
async function rightClickFirstConn(selector = '[data-conn-item]') {
  await browser.execute((rowSelector) => {
    const el = document.querySelector<HTMLElement>(rowSelector);
    if (!el) throw new Error('Navigator connection row is missing');
    const rect = el.getBoundingClientRect();
    el.dispatchEvent(
      new MouseEvent('contextmenu', {
        bubbles: true,
        cancelable: true,
        clientX: rect.left + rect.width / 2,
        clientY: rect.top + rect.height / 2,
      }),
    );
  }, selector);
  await browser.pause(500);
}

/** Dismiss any open web context menu. */
async function dismissMenu() {
  await browser.execute(() => document.dispatchEvent(new MouseEvent('mousedown')));
  await browser.pause(300);
}

/** Check if a submenu trigger button exists by its data-testid. */
async function hasSubmenuTrigger(triggerTestId: string): Promise<boolean> {
  const el = await $(`[data-testid="${triggerTestId}"]`);
  return el.isExisting();
}

/** Hover a submenu trigger to open its submenu. */
async function hoverSubmenuTrigger(triggerTestId: string) {
  await browser.execute((testId: string) => {
    const trigger = document.querySelector(`[data-testid="${testId}"]`) as HTMLElement | null;
    if (!trigger) throw new Error(`Submenu trigger not found: ${testId}`);
    trigger.dispatchEvent(new MouseEvent('mouseenter', { bubbles: true }));
    trigger.focus();
  }, triggerTestId);
  await browser.pause(500);
  await browser.waitUntil(async () => await $('[data-testid="web-context-submenu"]').isExisting(), {
    timeout: 5000,
    timeoutMsg: `子菜单未打开: ${triggerTestId}`,
  });
}

/** Check if a submenu item exists by its item id. */
async function hasSubmenuItem(itemId: string): Promise<boolean> {
  const el = await $(
    `[data-testid="web-context-submenu"] [data-testid="web-context-item-${itemId}"]`,
  );
  return el.isExisting();
}

/** Click a submenu item by its item id. */
async function clickSubmenuItem(itemId: string) {
  const el = await $(
    `[data-testid="web-context-submenu"] [data-testid="web-context-item-${itemId}"]`,
  );
  await el.waitForExist({ timeout: 5000 });
  await el.click();
  await browser.pause(500);
}

/** Check if a top-level context menu item exists by its data-testid. */
async function hasTopLevelItem(itemId: string): Promise<boolean> {
  const el = await $(`[data-testid="web-context-item-${itemId}"]`);
  return el.isExisting();
}

describe('连接右键菜单子菜单结构 (CM-SUB)', () => {
  before(async () => {
    await expandAllGroups();
    await stubClipboardCapture();
    await browser.pause(500);
  });

  after(async () => {
    await restoreClipboardStub();
  });

  it('CM-SUB-001: 连接右键菜单复制类操作均在 Connection 子菜单', async () => {
    await rightClickFirstConn();
    expect(await hasTopLevelItem('copy-name')).toBe(false);
    expect(await hasTopLevelItem('copy-connection-url')).toBe(false);
    expect(await hasSubmenuTrigger('web-context-submenu-trigger-connection-submenu')).toBe(true);

    await hoverSubmenuTrigger('web-context-submenu-trigger-connection-submenu');
    expect(await hasSubmenuItem('copy-connection-url')).toBe(true);
    expect(await hasSubmenuItem('copy-name')).toBe(true);
    await dismissMenu();
  });

  it('CM-SUB-003: Connection 子菜单「复制名称」点击后应复制到剪贴板', async () => {
    await rightClickFirstConn();
    await hoverSubmenuTrigger('web-context-submenu-trigger-connection-submenu');
    await clickSubmenuItem('copy-name');
    await browser.pause(300);

    const clip = await readStubbedClipboard();
    expect(clip.length).toBeGreaterThan(0);
  });

  it('CM-SUB-002: 连接右键菜单应包含 Connection 子菜单并含编辑、复制连接', async () => {
    await rightClickFirstConn();
    expect(await hasSubmenuTrigger('web-context-submenu-trigger-connection-submenu')).toBe(true);

    await hoverSubmenuTrigger('web-context-submenu-trigger-connection-submenu');
    expect(await hasSubmenuItem('edit-connection')).toBe(true);
    expect(await hasSubmenuItem('duplicate-connection')).toBe(true);
    await dismissMenu();
  });

  it('CM-SUB-007: Connection 子菜单「复制连接 URL」应写入剪贴板', async () => {
    await rightClickFirstConn();
    await hoverSubmenuTrigger('web-context-submenu-trigger-connection-submenu');
    await clickSubmenuItem('copy-connection-url');
    await browser.pause(300);

    const clip = await readStubbedClipboard();
    expect(clip.length).toBeGreaterThan(0);
    expect(clip.startsWith('postgresql://') || clip.includes('postgres')).toBe(true);
  });

  it('CM-SUB-005: Connection 子菜单中的「编辑连接」应能正常打开编辑对话框', async () => {
    const openEditor = async () => {
      await rightClickFirstConn();
      await hoverSubmenuTrigger('web-context-submenu-trigger-connection-submenu');
      await clickSubmenuItem('edit-connection');
      const editor = await $('[data-testid="new-connection-dialog"]');
      await editor.waitForDisplayed();
      return editor;
    };

    const dialog = await openEditor();
    await expect(dialog).toHaveAttribute('aria-label', t('common.editConnection'));
    const geometry = await browser.execute(() => {
      const box = document
        .querySelector('[data-testid="new-connection-dialog"]')
        ?.getBoundingClientRect();
      if (!box) return null;
      return {
        centered:
          Math.abs(box.x + box.width / 2 - innerWidth / 2) < 2 &&
          Math.abs(box.y + box.height / 2 - innerHeight / 2) < 2,
        heightMatchesViewport: Math.abs(box.height - Math.min(680, innerHeight * 0.85)) < 2,
      };
    });
    expect(geometry).toEqual({ centered: true, heightMatchesViewport: true });
    const name = await $('[data-testid="new-conn-name"]');
    const savedName = await name.getValue();
    expect(savedName).not.toBe('');
    const ssl = '[data-testid="new-conn-ssl-mode"]';
    const group = '[data-testid="new-conn-group"]';
    await expect(dialog.$(ssl)).toBeDisplayed();
    await expect(dialog.$(group)).toBeDisplayed();
    const readOnly = (editor: typeof dialog) =>
      editor.$(`label*=${t('newConn.readOnly')}`).$('input[type="checkbox"]');
    const savedReadOnly = await readOnly(dialog).isSelected();
    await captureJourneyStep('saved-profile-editor', 0, true);
    await name.setValue('Unsaved edit fixture');
    await readOnly(dialog).click();
    expect(await readOnly(dialog).isSelected()).toBe(!savedReadOnly);
    await $('[data-testid="new-conn-cancel"]').click();
    await $('[data-testid="new-connection-dialog"]').waitForExist({ reverse: true });

    const reopened = await openEditor();
    await expect($('[data-testid="new-conn-name"]')).toHaveValue(savedName);
    expect(await readOnly(reopened).isSelected()).toBe(savedReadOnly);
    const password = await reopened.$('input[type="password"]');
    await expect(password).toHaveValue('');
    const testConnection = await $('[data-testid="new-conn-test-connection"]');
    const fixturePassword = process.env.E2E_PG_PASSWORD || process.env.PG_PASSWORD || '';
    if (fixturePassword) await password.setValue(fixturePassword);
    await testConnection.click();
    await expect(reopened).toHaveText(expect.stringContaining(t('newConn.testSuccess')));

    await password.setValue('deliberately-wrong-fixture-password');
    await testConnection.click();
    await expect(reopened.$('[data-testid="copyable-error-message"]')).toBeDisplayed();
    await $('[data-testid="new-conn-cancel"]').click();
    await $('[data-testid="new-connection-dialog"]').waitForExist({ reverse: true });
  });

  it('CM-SUB-011: the saved advanced editor shows persisted PostgreSQL options', async () => {
    const id = `advanced-pg-${randomUUID()}`;
    const name = 'Advanced PostgreSQL fixture';
    await invokeBackend('save_connection', {
      config: {
        id,
        name,
        databaseType: 'postgresql',
        host: '127.0.0.1',
        port: 5432,
        database: 'postgres',
        username: 'fixture',
        sslMode: 'require',
        readOnly: true,
        colorTag: '#ef4444',
        group: 'Sandbox',
        options: { opaqueFixtureValue: 'preserve' },
      },
    });
    try {
      await clickNavigatorRefresh();
      await expandAllGroups();
      const row = `[data-conn-item][data-conn-name="${name}"]`;
      await $(row).waitForDisplayed();
      await rightClickFirstConn(row);
      await hoverSubmenuTrigger('web-context-submenu-trigger-connection-submenu');
      await clickSubmenuItem('edit-connection');

      const editor = await $('[data-testid="new-connection-dialog"]');
      await expect(editor).toHaveAttribute('aria-label', t('common.editConnection'));
      await expect(editor.$('[data-testid="new-conn-name"]')).toHaveValue(name);
      await expect(editor.$('[data-testid="new-conn-ssl-mode"]')).toHaveText(
        expect.stringContaining(t('newConn.sslRequire')),
      );
      const readOnly = await editor
        .$(`label*=${t('newConn.readOnly')}`)
        .$('input[type="checkbox"]');
      expect(await readOnly.isSelected()).toBe(true);
      await expect(editor.$('[data-testid="new-conn-group"]')).toHaveText(
        expect.stringContaining('Sandbox'),
      );
      await captureJourneyStep('saved-advanced-postgres', 0, true);
      await editor.$('[data-testid="new-conn-cancel"]').click();
      await editor.waitForExist({ reverse: true });
    } finally {
      const cancel = await $('[data-testid="new-conn-cancel"]');
      if (await cancel.isDisplayed()) await cancel.click();
      await invokeBackend('delete_connection', { id });
      await clickNavigatorRefresh();
    }
  });

  it('CM-SUB-012: clearing the saved database password takes effect only on save', async () => {
    const id = `clear-r05-${randomUUID()}`;
    const name = 'Clear password fixture';
    const fixturePassword = process.env.E2E_PG_PASSWORD || process.env.PG_PASSWORD;
    if (!fixturePassword) throw new Error('An isolated PostgreSQL password fixture is required');
    const profiles = await invokeBackend<Array<Record<string, unknown>>>('get_connections');
    const seed = profiles.find((profile) => profile.id === 'conn_e2e_pg');
    if (!seed) throw new Error('The PostgreSQL fixture is missing');
    const config = { ...seed, id, name, password: fixturePassword };
    const redactedProfile = async () => {
      const rows = await invokeBackend<Array<Record<string, unknown>>>('get_connections');
      const saved = rows.find((profile) => profile.id === id);
      if (!saved) throw new Error('The isolated connection fixture is missing');
      return saved;
    };
    const openEditor = async () => {
      const row = `[data-conn-item][data-conn-name="${name}"]`;
      await $(row).waitForDisplayed();
      await rightClickFirstConn(row);
      await hoverSubmenuTrigger('web-context-submenu-trigger-connection-submenu');
      await clickSubmenuItem('edit-connection');
      const editor = await $('[data-testid="new-connection-dialog"]');
      await editor.waitForDisplayed();
      return editor;
    };

    await invokeBackend('save_connection', { config });
    try {
      await clickNavigatorRefresh();
      await expandAllGroups();
      const control = `label*=${t('newConn.clearStoredCredentials')}`;
      let editor = await openEditor();
      await editor.$(control).$('input[type="checkbox"]').click();
      await editor.$('[data-testid="new-conn-cancel"]').click();
      await editor.waitForExist({ reverse: true });
      await invokeBackend('test_connection', { config: await redactedProfile() });

      editor = await openEditor();
      const clear = await editor.$(control).$('input[type="checkbox"]');
      expect(await clear.isSelected()).toBe(false);
      await clear.click();
      await editor.$('[data-testid="new-conn-save"]').click();
      await editor.waitForExist({ reverse: true });

      const saved = await redactedProfile();
      let rejected = false;
      try {
        await invokeBackend('test_connection', { config: saved });
      } catch (error) {
        rejected = /password|authentication/i.test(String(error));
      }
      expect(rejected).toBe(true);
    } finally {
      const cancel = await $('[data-testid="new-conn-cancel"]');
      if (await cancel.isDisplayed()) await cancel.click();
      await invokeBackend('delete_connection', { id });
      await clickNavigatorRefresh();
    }
  });

  it('CM-SUB-013: switching a saved profile resets target fields and cancels cleanly', async () => {
    const id = `switch-driver-${randomUUID()}`;
    const name = 'Switch driver fixture';
    const config = {
      id,
      name,
      databaseType: 'postgresql',
      host: '127.0.0.2',
      port: 5544,
      database: 'old_database',
      username: 'old_user',
      schema: 'old_schema',
      password: 'isolated-synthetic-driver-switch-password',
      sslMode: 'disable',
      options: { fixtureDriverSetting: true },
    };
    await invokeBackend('save_connection', { config });
    try {
      await clickNavigatorRefresh();
      await expandAllGroups();
      const row = `[data-conn-item][data-conn-name="${name}"]`;
      await $(row).waitForDisplayed();
      await rightClickFirstConn(row);
      await hoverSubmenuTrigger('web-context-submenu-trigger-connection-submenu');
      await clickSubmenuItem('edit-connection');

      const editor = await $('[data-testid="new-connection-dialog"]');
      await selectNewConnectionDriver('mysql');
      await expect(editor.$('[data-testid="new-conn-name"]')).toHaveValue(name);
      const mysqlReset = await browser.execute(() => {
        const values = Array.from(
          document.querySelectorAll<HTMLInputElement>(
            '[data-testid="new-connection-dialog"] input',
          ),
        )
          .filter((input) => input.type === 'text')
          .map((input) => input.value);
        return (
          ['127.0.0.1', '3306', 'root'].every((value) => values.includes(value)) &&
          !values.includes('old_user') &&
          !values.includes('old_database')
        );
      });
      expect(mysqlReset).toBe(true);

      await selectNewConnectionDriver('sqlite');
      await expect(editor.$('input[placeholder="/path/to/db.sqlite"]')).toHaveValue('');
      await expect(editor.$(`label*=${t('newConn.clearStoredCredentials')}`)).toBeDisplayed();
      await editor.$('[data-testid="new-conn-cancel"]').click();
      await editor.waitForExist({ reverse: true });
      const profiles = await invokeBackend<Array<Record<string, unknown>>>('get_connections');
      expect(profiles.find((profile) => profile.id === id)).toEqual(
        expect.objectContaining({
          databaseType: 'postgresql',
          host: '127.0.0.2',
          port: 5544,
          username: 'old_user',
        }),
      );
    } finally {
      const cancel = await $('[data-testid="new-conn-cancel"]');
      if (await cancel.isDisplayed()) await cancel.click();
      await invokeBackend('delete_connection', { id });
      await clickNavigatorRefresh();
    }
  });

  it('CM-SUB-014: deletion confirms the exact saved profile among identical names', async () => {
    const name = 'Same saved PostgreSQL profile for focused deletion review and exact identity';
    const target = `delete-target-${randomUUID()}`;
    const decoy = `delete-decoy-${randomUUID()}`;
    const base = { name, databaseType: 'postgresql', host: '127.0.0.1' };
    const group = 'Delete Target Group';
    await invokeBackend('save_connection', { config: { ...base, id: target, port: 5432, group } });
    try {
      await invokeBackend('save_connection', {
        config: { ...base, id: decoy, port: 5544, group: 'Delete Decoy Group' },
      });
      await clickNavigatorRefresh();
      await expandAllGroups();

      const readFixture = async () => {
        const profiles = await invokeBackend<Array<Record<string, unknown>>>('get_connections');
        return profiles.filter((profile) => profile.id === target || profile.id === decoy);
      };
      const before = await readFixture();
      expect(before).toHaveLength(2);
      const confirm = '[data-testid="confirm-dialog-ok"]';
      const cancel = '[data-testid="confirm-dialog-cancel"]';
      const openDelete = async () => {
        const row = `[data-conn-item][data-conn-name="${name}"][data-conn-group="${group}"]`;
        await $(row).waitForDisplayed();
        await rightClickFirstConn(row);
        await $('[data-testid="web-context-item-delete-connection"]').click();
        await $(confirm).waitForDisplayed();
      };

      await openDelete();
      await expect($('[role="dialog"]')).toHaveText(
        expect.stringContaining(t('common.deleteConnection')),
      );
      await expect($(confirm)).toHaveText(t('common.confirm'));
      await expect($(cancel)).toHaveText(t('common.cancel'));
      await captureJourneyStep('same-name-delete-review', 0, true);
      await browser.keys('Escape');
      await $(confirm).waitForExist({ reverse: true });
      expect(await readFixture()).toEqual(before);

      await openDelete();
      await $(confirm).click();
      await browser.waitUntil(async () => {
        const current = await readFixture();
        return current.length === 1 && current[0]?.id === decoy;
      });
      expect(await readFixture()).toEqual(before.filter((profile) => profile.id === decoy));
    } finally {
      const cancel = await $('[data-testid="confirm-dialog-cancel"]');
      if (await cancel.isDisplayed()) await cancel.click();
      await invokeBackend('delete_connection', { id: target });
      await invokeBackend('delete_connection', { id: decoy });
      await clickNavigatorRefresh();
    }
  });

  it('CM-SUB-017: MySQL and MariaDB deletion preserves exact identity and returns focus', async () => {
    for (const [databaseType, port] of [
      ['mysql', 3306],
      ['mariadb', 3307],
    ] as const) {
      const name = `Same saved ${databaseType} profile for exact deletion`;
      const target = `delete-${databaseType}-target-${randomUUID()}`;
      const decoy = `delete-${databaseType}-decoy-${randomUUID()}`;
      const group = `Delete ${databaseType} Target`;
      const base = {
        name,
        databaseType,
        host: '127.0.0.1',
        database: 'fixture',
        username: 'fixture',
        password: '',
      };
      await invokeBackend('save_connection', { config: { ...base, id: target, port, group } });
      try {
        await invokeBackend('save_connection', {
          config: { ...base, id: decoy, port: port + 1, group: `Delete ${databaseType} Decoy` },
        });
        await clickNavigatorRefresh();
        await expandAllGroups();

        const row = `[data-conn-item][data-conn-name="${name}"][data-conn-group="${group}"]`;
        const readFixture = async () => {
          const profiles = await invokeBackend<Array<Record<string, unknown>>>('get_connections');
          return profiles.filter((profile) => profile.id === target || profile.id === decoy);
        };
        const before = await readFixture();
        expect(before).toHaveLength(2);
        const confirm = '[data-testid="confirm-dialog-ok"]';
        const cancel = '[data-testid="confirm-dialog-cancel"]';
        const openDelete = async () => {
          await $(row).waitForDisplayed();
          await rightClickFirstConn(row);
          await $('[data-testid="web-context-item-delete-connection"]').click();
          await $(confirm).waitForDisplayed();
        };

        await openDelete();
        await browser.keys('Escape');
        await $(confirm).waitForExist({ reverse: true });
        expect(await readFixture()).toEqual(before);
        const focusAfterCancel = async () =>
          browser.execute(
            () =>
              document.activeElement
                ?.closest<HTMLElement>('[data-conn-item]')
                ?.getAttribute('data-conn-name') ?? null,
          );
        await browser.waitUntil(async () => (await focusAfterCancel()) === name, {
          timeout: 1000,
          interval: 25,
          timeoutMsg: `Delete cancel did not restore focus to the connection row; active element: ${await browser.execute(
            () => {
              const active = document.activeElement;
              if (!(active instanceof HTMLElement)) return String(active);
              return `${active.tagName.toLowerCase()}${active.id ? `#${active.id}` : ''}${active.className ? `.${String(active.className).trim().replace(/\s+/g, '.')}` : ''}`;
            },
          )}`,
        });
        const restoredFocusName = await focusAfterCancel();
        expect(restoredFocusName).toBe(name);

        await openDelete();
        await $(confirm).click();
        await browser.waitUntil(async () => {
          const current = await readFixture();
          return current.length === 1 && current[0]?.id === decoy;
        });
        expect(await readFixture()).toEqual(before.filter((profile) => profile.id === decoy));
      } finally {
        const cancel = await $('[data-testid="confirm-dialog-cancel"]');
        if (await cancel.isDisplayed()) await cancel.click();
        await invokeBackend('delete_connection', { id: target });
        await invokeBackend('delete_connection', { id: decoy });
        await clickNavigatorRefresh();
      }
    }
  });

  async function verifyConnectedDelete(reference: Record<string, unknown>, password: string) {
    const id = `connected-delete-${randomUUID()}`;
    const name = 'Connected deletion fixture';
    const otherId = `other-delete-${randomUUID()}`;
    const otherName = 'Other saved deletion fixture';
    const row = `[data-conn-item][data-conn-name="${name}"]`;
    const confirm = '[data-testid="confirm-dialog-ok"]';
    const cancel = '[data-testid="confirm-dialog-cancel"]';
    const openMenu = async () => {
      const current = await $(row);
      await current.$(`[title="${t('conn.connected')}"]`).waitForDisplayed();
      await current.scrollIntoView();
      await rightClickFirstConn(row);
      await $('[data-testid="web-context-item-disconnect"]').waitForDisplayed();
    };
    const openDelete = async () => {
      await openMenu();
      await $('[data-testid="web-context-item-delete-connection"]').click();
      await $(confirm).waitForDisplayed();
    };

    await invokeBackend('save_connection', { config: { ...reference, id, name, password } });
    try {
      await invokeBackend('save_connection', {
        config: { ...reference, id: otherId, name: otherName, password: undefined },
      });
      await clickNavigatorRefresh();
      await expandAllGroups();
      await $(row).waitForDisplayed();
      await dblclickConnByExactName(name);

      await openDelete();
      await $(cancel).click();
      await $(confirm).waitForExist({ reverse: true });

      const otherRow = `[data-conn-item][data-conn-name="${otherName}"]`;
      await $(otherRow).waitForDisplayed();
      await $(otherRow).scrollIntoView();
      await rightClickFirstConn(otherRow);
      await $('[data-testid="web-context-item-delete-connection"]').click();
      await $(confirm).waitForDisplayed();
      await $(confirm).click();
      await $(confirm).waitForExist({ reverse: true });
      await browser.waitUntil(async () => {
        const saved = await invokeBackend<Array<Record<string, unknown>>>('get_connections');
        return saved.every((profile) => profile.id !== otherId);
      });

      await openDelete();
      await $(confirm).click();
      await $(confirm).waitForExist({ reverse: true });
      await browser.waitUntil(async () => {
        const saved = await invokeBackend<Array<Record<string, unknown>>>('get_connections');
        return saved.every((profile) => profile.id !== id);
      });
    } finally {
      if (await $(cancel).isDisplayed()) await $(cancel).click();
      await invokeBackend('delete_connection', { id: otherId });
      await invokeBackend('delete_connection', { id });
      await clickNavigatorRefresh();
    }
  }

  it('CM-SUB-015: connected PostgreSQL stays open on cancel and is removed on confirmation', async () => {
    const profiles = await invokeBackend<Array<Record<string, unknown>>>('get_connections');
    const reference = profiles.find((profile) => profile.id === 'conn_e2e_pg');
    if (!reference) throw new Error('The PostgreSQL fixture is missing');
    await verifyConnectedDelete(
      reference,
      process.env.E2E_PG_PASSWORD || process.env.PG_PASSWORD || '',
    );
  });

  if (process.env.E2E_REDIS_DELETE_PORT) {
    it('CM-SUB-016: connected Redis stays open on cancel and is removed on confirmation', async () => {
      await verifyConnectedDelete(
        {
          databaseType: 'redis',
          host: '127.0.0.1',
          port: Number(process.env.E2E_REDIS_DELETE_PORT),
          database: '0',
        },
        '',
      );
    });
  }

  it('CM-SUB-004: 顶级菜单项应简洁：打开/断开、新建查询、历史查询、复制、刷新、删除', async () => {
    await rightClickFirstConn();
    const hasOpenOrDisconnect =
      (await hasTopLevelItem('open-connection')) || (await hasTopLevelItem('disconnect'));
    expect(hasOpenOrDisconnect).toBe(true);
    expect(await hasTopLevelItem('new-query')).toBe(true);
    expect(await hasTopLevelItem('query-history')).toBe(true);
    expect(await hasTopLevelItem('copy-name')).toBe(false);
    expect(await hasTopLevelItem('refresh')).toBe(true);
    expect(await hasTopLevelItem('delete-connection')).toBe(true);
    await dismissMenu();
  });
});

describe('连接右键菜单 Server 子菜单含服务器操作 (CM-SUB-MAN)', () => {
  let mainWindow: string;

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    await connectSeededPgInWorkspace();
  });

  after(async () => {
    await closeExtraWindows(mainWindow);
  });

  it('CM-SUB-006: 已连接的 PostgreSQL 右键 Server 子菜单应含进程列表、备份等', async () => {
    await rightClickFirstConn();
    expect(await hasSubmenuTrigger('web-context-submenu-trigger-server-submenu')).toBe(true);
    expect(await hasSubmenuTrigger('web-context-submenu-trigger-manage-submenu')).toBe(false);

    await hoverSubmenuTrigger('web-context-submenu-trigger-server-submenu');
    expect(await hasSubmenuItem('process-list')).toBe(true);
    expect(await hasSubmenuItem('server-status')).toBe(true);
    await dismissMenu();
  });

  it('CM-SUB-008: 新建子菜单应显示短标签「数据库」「用户」', async () => {
    // create-database only appears for multi-db sessions (blank database field).
    await openConnectionsWorkspace(mainWindow);
    await invokeBackend('save_connection', {
      config: {
        id: CM_SUB_008_CONN_ID,
        name: CM_SUB_008_CONN,
        databaseType: 'postgresql',
        host: process.env.E2E_PG_HOST || '127.0.0.1',
        port: Number(process.env.E2E_PG_PORT) || 5432,
        username: process.env.E2E_PG_USER || 'postgres',
        password: process.env.E2E_PG_PASSWORD || '',
        database: '',
        group: 'E2E 测试',
        colorTag: 'blue',
        sslMode: 'disable',
        options: {},
      },
    });
    await browser.refresh();
    await browser.pause(1500);
    await openConnectionsWorkspace(mainWindow);
    await clickCardConnectButton(CM_SUB_008_CONN);
    await browser.pause(1000);

    await browser.execute((name: string) => {
      const items = document.querySelectorAll('[data-conn-item]');
      for (const el of items) {
        if (!(el.textContent ?? '').includes(name)) continue;
        const rect = el.getBoundingClientRect();
        el.dispatchEvent(
          new MouseEvent('contextmenu', {
            bubbles: true,
            cancelable: true,
            clientX: rect.left + rect.width / 2,
            clientY: rect.top + rect.height / 2,
          }),
        );
        return;
      }
      throw new Error(`Connection card not found: ${name}`);
    }, CM_SUB_008_CONN);
    await browser.pause(500);

    expect(await hasSubmenuTrigger('web-context-submenu-trigger-create-new-submenu')).toBe(true);

    await hoverSubmenuTrigger('web-context-submenu-trigger-create-new-submenu');
    await browser.waitUntil(async () => hasSubmenuItem('create-database'), {
      timeout: 8000,
      timeoutMsg: '等待新建子菜单项出现超时',
    });
    await browser.waitUntil(async () => hasSubmenuItem('create-user'), {
      timeout: 8000,
      timeoutMsg: '等待新建用户菜单项出现超时',
    });

    const dbLabel = await $(
      '[data-testid="web-context-submenu"] [data-testid="web-context-item-create-database"]',
    ).getText();
    const userLabel = await $(
      '[data-testid="web-context-submenu"] [data-testid="web-context-item-create-user"]',
    ).getText();

    expect(dbLabel).toBe(t('common.database'));
    expect(dbLabel).not.toBe(t('common.createDatabase'));
    expect(userLabel).toBe(t('common.user'));
    expect(userLabel).not.toBe(t('common.createUser'));
    await dismissMenu();
    await invokeBackend('delete_connection', { id: CM_SUB_008_CONN_ID }).catch(() => undefined);
  });
});

describe('未打开连接历史查询 pending 机制 (CM-SUB-QH)', () => {
  let mainWindow: string;

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    await openConnectionsWorkspace(mainWindow);
    const toolbar = await $('[data-testid="conn-toolbar-new-query"]');
    if (await toolbar.isDisplayed().catch(() => false)) {
      await rightClickFirstConn();
      const disconnect = await $('[data-testid="web-context-item-disconnect"]');
      if (await disconnect.isExisting()) {
        await disconnect.click();
        await browser.pause(1500);
      }
      await dismissMenu();
    }
  });

  after(async () => {
    await closeExtraWindows(mainWindow);
  });

  it('CM-SUB-010: 未打开连接时右键「历史查询」应打开连接并弹出历史查询侧栏', async () => {
    await browser.switchToWindow(mainWindow);
    await openConnectionsWorkspace(mainWindow);
    await browser.pause(500);

    await rightClickFirstConn();

    const historyBtn = await $('[data-testid="web-context-item-query-history"]');
    expect(await historyBtn.isExisting()).toBe(true);
    await historyBtn.click();

    const toolbar = await $('[data-testid="conn-toolbar-new-query"]');
    await toolbar.waitForDisplayed({ timeout: 20000 });

    await browser.waitUntil(
      async () => {
        const body = await $('body').getText();
        return (
          body.includes(t('query.historyTitle')) &&
          (body.includes(t('query.noHistory')) ||
            body.includes(t('query.historyScopeCurrent')) ||
            body.includes(t('query.historyScopeAll')))
        );
      },
      { timeout: 20000, timeoutMsg: '等待历史查询侧栏出现超时' },
    );
  });
});
