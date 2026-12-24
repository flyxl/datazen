import fs from 'node:fs';
import path from 'node:path';
import { expect, browser, $ } from '@wdio/globals';
import {
  clickTableInSidebar,
  closeExtraWindows,
  connectConfig,
  dblclickConnByExactName,
  executeQuery,
  expandConnectedConnectionInNavigator,
  expandSchemaTableCategory,
  findCardByName,
  invokeBackend,
  openConnectionsWorkspace,
  parseQueryRows,
  waitForConnectionToolbar,
} from '../helpers.js';

const ADMIN_ID = 'e2e_db_admin_privileges_admin';
const ADMIN_NAME = 'E2E Admin Privileges';
const LIMITED_ID = 'e2e_db_admin_privileges_limited';
const LIMITED_NAME = 'Rune privilege reader';
const THEME_MODE: 'light' | 'dark' = process.env.E2E_THEME_MODE === 'light' ? 'light' : 'dark';

type SavedConnection = Record<string, unknown> & { id?: string; database?: string };

function identifier(value: string): string {
  return `"${value.replaceAll('"', '""')}"`;
}

async function waitForPrivilegeView(): Promise<void> {
  try {
    await browser.waitUntil(
      async () =>
        browser.execute(() => {
          const panel = document.querySelector<HTMLElement>('[data-testid="privilege-view"]');
          if (!panel) return false;
          const bounds = panel.getBoundingClientRect();
          const style = getComputedStyle(panel);
          return (
            panel.getClientRects().length > 0 &&
            bounds.width > 0 &&
            bounds.height > 0 &&
            style.display !== 'none' &&
            style.visibility === 'visible'
          );
        }),
      {
        timeout: 10000,
        timeoutMsg: 'Privileges pane did not open',
      },
    );
  } catch {
    const diagnostic = await browser.execute(() => ({
      text: document.body.innerText.slice(-1200),
      panel: (() => {
        const panel = document.querySelector<HTMLElement>('[data-testid="privilege-view"]');
        if (!panel) return null;
        const rect = panel.getBoundingClientRect();
        const ancestors: Array<Record<string, unknown>> = [];
        let node: HTMLElement | null = panel;
        while (node && ancestors.length < 7) {
          const style = getComputedStyle(node);
          const bounds = node.getBoundingClientRect();
          ancestors.push({
            tag: node.tagName,
            testId: node.dataset.testid ?? null,
            className: String(node.className).slice(0, 140),
            rect: [bounds.x, bounds.y, bounds.width, bounds.height],
            ariaHidden: node.getAttribute('aria-hidden'),
            hidden: node.hidden,
            display: style.display,
            visibility: style.visibility,
            opacity: style.opacity,
          });
          node = node.parentElement;
        }
        return { rect: [rect.x, rect.y, rect.width, rect.height], ancestors };
      })(),
      testIds: Array.from(document.querySelectorAll<HTMLElement>('[data-testid]'))
        .map((element) => element.dataset.testid ?? '')
        .filter((id) => /panel|privilege|content-toolbar|sub-tab/i.test(id))
        .slice(-40),
    }));
    throw new Error(`Privileges pane did not open: ${JSON.stringify(diagnostic)}`);
  }
  await browser.waitUntil(
    async () =>
      browser
        .execute(
          () => !document.querySelector('[data-testid="privilege-view"] [class*="animate-spin"]'),
        )
        .catch(() => false),
    { timeout: 10000, timeoutMsg: 'Privilege catalog remained in loading state' },
  );
}

async function postgresRoleExists(sessionId: string, roleName: string): Promise<boolean> {
  const result = await executeQuery(
    sessionId,
    `SELECT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = '${roleName}')`,
  );
  const value = parseQueryRows(result)[0]?.[0];
  return String(value).toLowerCase() === 'true' || String(value).toLowerCase() === 't';
}

async function openPrivilegesForTable(table: string): Promise<void> {
  await clickTableInSidebar(table);
  const action = await $('[data-testid="content-toolbar-privileges"]');
  await action.waitForDisplayed({ timeout: 10000 });
  await action.click();
  await waitForPrivilegeView();
}

async function openCreateUserDialog(connectionName: string): Promise<void> {
  const opened = await browser.execute((name: string) => {
    const item = Array.from(document.querySelectorAll<HTMLElement>('[data-conn-item]')).find(
      (candidate) => candidate.getAttribute('data-conn-name') === name,
    );
    if (!item) return false;
    item.focus();
    const bounds = item.getBoundingClientRect();
    item.dispatchEvent(
      new MouseEvent('contextmenu', {
        bubbles: true,
        cancelable: true,
        clientX: bounds.left + bounds.width / 2,
        clientY: bounds.top + bounds.height / 2,
      }),
    );
    return true;
  }, connectionName);
  expect(opened).toBe(true);
  await $('[data-testid="web-context-menu"]').waitForExist({ timeout: 8000 });

  const submenuTrigger = '[data-testid="web-context-submenu-trigger-create-new-submenu"]';
  await $(submenuTrigger).waitForExist({ timeout: 5000 });
  await browser.execute((selector: string) => {
    const trigger = document.querySelector<HTMLElement>(selector);
    trigger?.dispatchEvent(new MouseEvent('mouseenter', { bubbles: true }));
    trigger?.focus();
  }, submenuTrigger);
  const item = '[data-testid="web-context-submenu"] [data-testid="web-context-item-create-user"]';
  await $(item).waitForExist({ timeout: 5000 });
  await browser.execute(
    (selector: string) => document.querySelector<HTMLElement>(selector)?.click(),
    item,
  );
  await $('input[placeholder="new_user"]').waitForDisplayed({ timeout: 8000 });
  const focused = await browser
    .waitUntil(
      async () =>
        browser.execute(() => document.activeElement?.getAttribute('placeholder') === 'new_user'),
      { timeout: 3000, timeoutMsg: 'Create User did not focus the username field after opening' },
    )
    .catch(() => false);
  if (!focused) {
    const focusState = await browser.execute(() => {
      const dialog = document.querySelector('[role="dialog"]');
      const active = document.activeElement;
      return {
        activeTag: active?.tagName ?? null,
        activePlaceholder: active?.getAttribute('placeholder') ?? null,
        controls: Array.from(dialog?.querySelectorAll('input, select, textarea, button') ?? []).map(
          (control) => ({
            tag: control.tagName,
            type: control.getAttribute('type'),
            placeholder: control.getAttribute('placeholder'),
            disabled: (control as HTMLInputElement).disabled,
          }),
        ),
      };
    });
    throw new Error(`Create User focus state: ${JSON.stringify(focusState)}`);
  }
}

async function captureCreateUserDialogLayout(): Promise<void> {
  const layout = await browser.execute(() => {
    const dialog = document.querySelector('[role="dialog"]');
    const rect = (element: Element | null) => {
      if (!element) return null;
      const bounds = element.getBoundingClientRect();
      return [bounds.x, bounds.y, bounds.width, bounds.height].map(
        (value) => Math.round(value * 10) / 10,
      );
    };
    const footer = Array.from(dialog?.children ?? []).find((child) =>
      child.classList.contains('border-t'),
    );
    const labelRect = (name: string) =>
      rect(
        Array.from(dialog?.querySelectorAll('label') ?? []).find(
          (label) => label.textContent?.trim() === name,
        ) ?? null,
      );
    const footerButtonElements = Array.from(footer?.querySelectorAll('button') ?? []);
    return {
      viewport: { width: window.innerWidth, height: window.innerHeight },
      dialog: rect(dialog),
      header: rect(dialog?.firstElementChild ?? null),
      title: rect(dialog?.querySelector('[id]') ?? null),
      usernameLabel: labelRect('Username'),
      username: rect(dialog?.querySelector('input[placeholder="new_user"]') ?? null),
      passwordLabel: labelRect('Password'),
      password: rect(dialog?.querySelector('input[type="password"]') ?? null),
      footerButtons: footerButtonElements.map(
        (button) => button.textContent?.replace(/\s+/g, ' ').trim() ?? '',
      ),
      footerButtonGeometry: footerButtonElements.map((button) => ({
        label: button.textContent?.replace(/\s+/g, ' ').trim() ?? '',
        rect: rect(button),
      })),
      activePlaceholder: document.activeElement?.getAttribute('placeholder') ?? null,
    };
  });
  const [x, y, width, height] = layout.dialog ?? [];
  if (layout.viewport.width !== 700 || layout.viewport.height !== 560 || x == null) {
    throw new Error(
      `Create User dialog did not render in the 700x560 viewport: ${JSON.stringify(layout)}`,
    );
  }
  expect(x).toBeGreaterThanOrEqual(0);
  expect(y).toBeGreaterThanOrEqual(0);
  expect(x + width).toBeLessThanOrEqual(layout.viewport.width);
  expect(y + height).toBeLessThanOrEqual(layout.viewport.height);
  expect(Math.abs(x + width / 2 - layout.viewport.width / 2)).toBeLessThan(2);
  expect(Math.abs(y + height / 2 - layout.viewport.height / 2)).toBeLessThan(2);
  expect(layout.username).not.toBeNull();
  expect(layout.password).not.toBeNull();
  expect(layout.footerButtons).toEqual(['Cancel', 'Create User']);
  expect(layout.activePlaceholder).toBe('new_user');

  const artifactDir = process.env.DATAZEN_R19_CREATE_USER_ARTIFACT_DIR;
  if (!artifactDir) return;
  fs.mkdirSync(artifactDir, { recursive: true });
  await browser.saveScreenshot(
    path.join(artifactDir, `react-create-user-${THEME_MODE}-700x560.png`),
  );
  fs.writeFileSync(
    path.join(artifactDir, `react-create-user-${THEME_MODE}-700x560.json`),
    `${JSON.stringify(layout, null, 2)}\n`,
  );
}

async function clickDialogButtonWithText(text: string): Promise<void> {
  const clicked = await browser.execute((label: string) => {
    const dialogs = Array.from(document.querySelectorAll<HTMLElement>('[role="dialog"]')).filter(
      (dialog) => dialog.getClientRects().length > 0,
    );
    const dialog = dialogs.at(-1);
    const button = Array.from(dialog?.querySelectorAll<HTMLButtonElement>('button') ?? []).find(
      (candidate) => candidate.textContent?.replace(/\s+/g, ' ').trim() === label,
    );
    if (!button || button.disabled) return { clicked: false, disabled: button?.disabled ?? null };
    button.click();
    return { clicked: true, disabled: false };
  }, text);
  if (!clicked.clicked) {
    throw new Error(`dialog button unavailable: ${text}; disabled=${String(clicked.disabled)}`);
  }
}

async function grantSelectDuringUserCreation(role: string, password: string): Promise<void> {
  await $('input[placeholder="new_user"]').setValue(role);
  await $('input[type="password"]').setValue(password);
  await browser.keys('Enter');
  await browser.waitUntil(
    () =>
      browser.execute(() =>
        Array.from(document.querySelectorAll<HTMLElement>('[role="dialog"]')).some((dialog) =>
          Array.from(dialog.querySelectorAll('button')).some(
            (button) => button.textContent?.replace(/\s+/g, ' ').trim() === 'Create & Grant',
          ),
        ),
      ),
    { timeout: 10000, timeoutMsg: 'Create User did not reach the grant step' },
  );

  const selected = await browser.execute(() => {
    const labels = Array.from(document.querySelectorAll('label'));
    const label = labels.find((candidate) =>
      /(^|\s)SELECT(\s|$)/.test(candidate.textContent?.replace(/\s+/g, ' ').trim() ?? ''),
    );
    const checkbox = label?.querySelector<HTMLInputElement>('input[type="checkbox"]');
    if (!checkbox) {
      return {
        found: false,
        labels: labels.map((candidate) => candidate.textContent?.replace(/\s+/g, ' ').trim() ?? ''),
      };
    }
    checkbox.click();
    return { found: true, labels: [] };
  });
  if (!selected.found) {
    throw new Error(`SELECT privilege checkbox is missing: ${JSON.stringify(selected.labels)}`);
  }
  await browser.waitUntil(
    async () =>
      browser.execute(() => {
        const label = Array.from(document.querySelectorAll('label')).find((candidate) =>
          /(^|\s)SELECT(\s|$)/.test(candidate.textContent?.replace(/\s+/g, ' ').trim() ?? ''),
        );
        return label?.querySelector<HTMLInputElement>('input[type="checkbox"]')?.checked === true;
      }),
    { timeout: 3000, timeoutMsg: 'SELECT privilege did not become selected' },
  );
  await clickDialogButtonWithText('Create & Grant');
  await browser.waitUntil(async () => !(await $('input[placeholder="new_user"]').isExisting()), {
    timeout: 10000,
    timeoutMsg: 'Create User dialog did not close after granting privileges',
  });
}

async function capturePrivilegeScreen(): Promise<void> {
  const artifactDir = process.env.DATAZEN_DB_ADMIN_SCREENSHOT_DIR;
  const geometry = await browser.execute(() => {
    const rect = (element: Element | null) => {
      if (!element) return null;
      const bounds = element.getBoundingClientRect();
      return [bounds.x, bounds.y, bounds.width, bounds.height].map(
        (value) => Math.round(value * 10) / 10,
      );
    };
    const view = document.querySelector('[data-testid="privilege-view"]');
    return {
      viewport: { width: window.innerWidth, height: window.innerHeight },
      darkTheme: document.documentElement.classList.contains('dark'),
      privilegeView: rect(view),
      content: rect(view?.parentElement ?? null),
    };
  });
  expect(geometry.privilegeView).not.toBeNull();
  expect(geometry.darkTheme).toBe(THEME_MODE === 'dark');
  if (!artifactDir) return;
  fs.mkdirSync(artifactDir, { recursive: true });
  await browser.saveScreenshot(path.join(artifactDir, `react-privilege-view-${THEME_MODE}.png`));
  fs.writeFileSync(
    path.join(artifactDir, `react-privilege-view-${THEME_MODE}.json`),
    `${JSON.stringify({ ...geometry, themeMode: THEME_MODE }, null, 2)}\n`,
  );
}

describe(`PostgreSQL administration and privilege ${THEME_MODE} parity`, () => {
  let mainWindow: string;
  let database = '';
  let allowedTable = '';
  let hiddenTable = '';
  let role = '';
  let cancelledRole = '';
  let duplicateRole = '';
  let rolePassword = '';
  let limitedTableCatalog: string[] = [];
  let adminSessionId: string | undefined;
  let limitedSessionId: string | undefined;

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    await closeExtraWindows(mainWindow);
    const settings = await invokeBackend<Record<string, unknown>>('get_host_settings');
    const theme =
      typeof settings.theme === 'object' && settings.theme !== null
        ? (settings.theme as Record<string, unknown>)
        : {};
    await invokeBackend('save_host_settings', {
      settings: {
        ...settings,
        language: 'en',
        safeMode: false,
        theme: { ...theme, mode: THEME_MODE, packId: null },
      },
    });
    await browser.refresh();
    await browser.waitUntil(
      async () => await $('[data-testid="workspace-nav-databases"]').isDisplayed(),
      { timeout: 10000, timeoutMsg: `${THEME_MODE} theme reload did not restore the workspace` },
    );

    const saved = await invokeBackend<SavedConnection[]>('get_connections');
    const base = saved.find((connection) => connection.id === 'conn_e2e_pg');
    if (!base?.database) throw new Error('The disposable PostgreSQL worker DB is unavailable');
    database = process.env.DATAZEN_DB_ADMIN_PARITY_DATABASE || base.database;
    const profile = {
      databaseType: 'postgresql',
      host: process.env.E2E_PG_HOST || process.env.PG_HOST || '127.0.0.1',
      port: Number(process.env.E2E_PG_PORT || process.env.PG_PORT) || 5432,
      username: process.env.E2E_PG_USER || process.env.PG_USER || 'postgres',
      password: process.env.E2E_PG_PASSWORD || process.env.PG_PASSWORD || '',
      database,
      sslMode: 'disable',
      connectionTimeout: 8,
      maxPoolSize: 4,
    };
    await invokeBackend('save_connection', {
      config: { ...profile, id: ADMIN_ID, name: ADMIN_NAME, readOnly: false },
    });
    adminSessionId = await connectConfig(ADMIN_ID);
    allowedTable = `a_visible_grant_${THEME_MODE}`;
    hiddenTable = `z_hidden_grant_${THEME_MODE}`;
    const suffix = Date.now().toString(36);
    role = `rune_reader_${THEME_MODE}`;
    cancelledRole = `rune_cancel_${suffix}`;
    duplicateRole = `rune_duplicate_${suffix}`;
    await executeQuery(
      adminSessionId,
      `DO $$ BEGIN IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = '${role}') THEN EXECUTE format('DROP OWNED BY %I', '${role}'); EXECUTE format('DROP ROLE %I', '${role}'); END IF; END $$`,
    );
    await executeQuery(
      adminSessionId,
      `DROP TABLE IF EXISTS public.${identifier(allowedTable)}, public.${identifier(hiddenTable)}`,
    );
    await executeQuery(
      adminSessionId,
      `CREATE TABLE public.${identifier(allowedTable)} (id integer)`,
    );
    await executeQuery(adminSessionId, `CREATE ROLE ${identifier(duplicateRole)} LOGIN`);

    rolePassword = `test_${Math.random().toString(36).slice(2, 14)}`;

    await browser.refresh();
    await $('[data-testid="workspace-nav-databases"]').waitForDisplayed({ timeout: 15000 });
    await openConnectionsWorkspace(mainWindow);
    expect(await findCardByName(ADMIN_NAME)).not.toBeNull();
    expect(await dblclickConnByExactName(ADMIN_NAME)).toBe(true);
    await waitForConnectionToolbar();
    await expandConnectedConnectionInNavigator(ADMIN_NAME);
    const originalWindowSize = await browser.getWindowSize();
    await browser.setWindowSize(700, 560);
    await browser.waitUntil(
      async () => browser.execute(() => window.innerWidth === 700 && window.innerHeight === 560),
      { timeout: 5000, timeoutMsg: 'React/Tauri did not reach the 700x560 viewport' },
    );
    await openCreateUserDialog(ADMIN_NAME);
    await captureCreateUserDialogLayout();

    await $('input[placeholder="new_user"]').setValue(cancelledRole);
    await browser.keys('Escape');
    await browser.waitUntil(async () => !(await $('input[placeholder="new_user"]').isExisting()), {
      timeout: 5000,
      timeoutMsg: 'Escape did not close the Create User dialog',
    });
    const cancelFocus = await browser.execute(
      () =>
        document.activeElement
          ?.closest<HTMLElement>('[data-conn-item]')
          ?.getAttribute('data-conn-name') ?? null,
    );
    expect(cancelFocus).toBe(ADMIN_NAME);
    const cancelledRoleCount = parseQueryRows(
      await executeQuery(
        adminSessionId,
        `SELECT COUNT(*) FROM pg_roles WHERE rolname = '${cancelledRole}'`,
      ),
    )[0]?.[0];
    expect(String(cancelledRoleCount)).toBe('0');

    await openCreateUserDialog(ADMIN_NAME);
    await $('input[placeholder="new_user"]').setValue(duplicateRole);
    await clickDialogButtonWithText('Create User');
    await browser.waitUntil(
      async () =>
        browser.execute(
          () =>
            document
              .querySelector('[role="dialog"]')
              ?.textContent?.toLowerCase()
              .includes('exist') ?? false,
        ),
      { timeout: 10000, timeoutMsg: 'duplicate role should be rejected visibly' },
    );
    const duplicateRoleCount = parseQueryRows(
      await executeQuery(
        adminSessionId,
        `SELECT COUNT(*) FROM pg_roles WHERE rolname = '${duplicateRole}'`,
      ),
    )[0]?.[0];
    expect(String(duplicateRoleCount)).toBe('1');
    await browser.keys('Escape');
    await browser.waitUntil(async () => !(await $('input[placeholder="new_user"]').isExisting()), {
      timeout: 5000,
      timeoutMsg: 'Escape did not dismiss the duplicate-role error',
    });
    await executeQuery(adminSessionId, `DROP ROLE ${identifier(duplicateRole)}`);

    await openCreateUserDialog(ADMIN_NAME);
    await grantSelectDuringUserCreation(role, rolePassword);
    await browser.setWindowSize(originalWindowSize.width, originalWindowSize.height);
    await browser.waitUntil(
      async () =>
        browser.execute(
          (size: { width: number; height: number }) =>
            window.innerWidth === size.width && window.innerHeight === size.height,
          originalWindowSize,
        ),
      { timeout: 5000, timeoutMsg: 'React/Tauri did not restore the original viewport' },
    );

    const hasAllowed = await executeQuery(
      adminSessionId,
      `SELECT has_table_privilege('${role}', 'public.${allowedTable}', 'SELECT')`,
    );
    expect(String(parseQueryRows(hasAllowed)[0]?.[0]).toLowerCase()).toBe('true');
    await executeQuery(adminSessionId, `GRANT USAGE ON SCHEMA public TO ${identifier(role)}`);
    await executeQuery(
      adminSessionId,
      `REVOKE ALL PRIVILEGES ON ALL TABLES IN SCHEMA public FROM ${identifier(role)}`,
    );
    await executeQuery(
      adminSessionId,
      `GRANT SELECT ON TABLE public.${identifier(allowedTable)} TO ${identifier(role)}`,
    );

    await executeQuery(
      adminSessionId,
      `CREATE TABLE public.${identifier(hiddenTable)} (id integer)`,
    );
    await executeQuery(
      adminSessionId,
      `REVOKE ALL PRIVILEGES ON TABLE public.${identifier(hiddenTable)} FROM PUBLIC`,
    );
    const limitedProfile = {
      ...profile,
      id: LIMITED_ID,
      name: LIMITED_NAME,
      username: role,
      password: rolePassword,
      readOnly: true,
    };
    await invokeBackend('save_connection', { config: limitedProfile });
    limitedSessionId = await connectConfig(LIMITED_ID);
    const limitedIdentity = parseQueryRows(
      await executeQuery(
        limitedSessionId,
        `SELECT current_user, has_table_privilege('${role}', 'public.${hiddenTable}', 'SELECT')`,
      ),
    )[0];
    expect(limitedIdentity?.[0]).toBe(role);
    expect(String(limitedIdentity?.[1]).toLowerCase()).toBe('false');
    limitedTableCatalog = parseQueryRows(
      await executeQuery(
        limitedSessionId,
        "SELECT table_name FROM information_schema.tables WHERE table_schema = 'public' AND table_type = 'BASE TABLE' ORDER BY table_name",
      ),
    ).map((row) => String(row[0]));
    expect(limitedTableCatalog).toContain(allowedTable);
    expect(limitedTableCatalog).not.toContain(hiddenTable);
    await browser.refresh();
    await $('[data-testid="workspace-nav-databases"]').waitForDisplayed({ timeout: 15000 });
    await openConnectionsWorkspace(mainWindow);
  });

  after(async () => {
    try {
      await closeExtraWindows(mainWindow);
    } catch {
      /* The E2E window may already be closed after a failed setup. */
    }
    if (limitedSessionId) {
      await invokeBackend('disconnect', { dbSessionId: limitedSessionId }).catch(() => {});
      limitedSessionId = undefined;
    }
    if (adminSessionId) {
      if (role) {
        await executeQuery(adminSessionId, `DROP OWNED BY ${identifier(role)}`).catch(() => {});
        await executeQuery(adminSessionId, `DROP ROLE IF EXISTS ${identifier(role)}`).catch(
          () => {},
        );
      }
      for (const fixtureRole of [cancelledRole, duplicateRole]) {
        if (!fixtureRole) continue;
        if (!(await postgresRoleExists(adminSessionId, fixtureRole))) continue;
        await executeQuery(adminSessionId, `DROP OWNED BY ${identifier(fixtureRole)}`).catch(
          () => {},
        );
        await executeQuery(adminSessionId, `DROP ROLE IF EXISTS ${identifier(fixtureRole)}`).catch(
          () => {},
        );
      }
      if (allowedTable) {
        await executeQuery(
          adminSessionId,
          `DROP TABLE IF EXISTS public.${identifier(allowedTable)}, public.${identifier(hiddenTable)}`,
        ).catch(() => {});
      }
      await invokeBackend('disconnect', { dbSessionId: adminSessionId }).catch(() => {});
      adminSessionId = undefined;
    }
    await invokeBackend('delete_connection', { id: LIMITED_ID }).catch(() => {});
    await invokeBackend('delete_connection', { id: ADMIN_ID }).catch(() => {});
  });

  it('creates a least-privilege user, shows effective grants, and gates edits on read-only access', async () => {
    expect(await findCardByName(LIMITED_NAME)).not.toBeNull();
    expect(await dblclickConnByExactName(LIMITED_NAME)).toBe(true);
    await waitForConnectionToolbar();
    await expandConnectedConnectionInNavigator(LIMITED_NAME);
    await expandSchemaTableCategory('public', database);
    const visibleTables = await browser.execute(() =>
      Array.from(
        document.querySelectorAll<HTMLElement>('[data-testid="schema-tree-node"][data-item-name]'),
      ).map((row) => row.dataset.itemName ?? ''),
    );
    if (!visibleTables.includes(allowedTable)) {
      throw new Error(
        `allowed table is missing from navigator: ${JSON.stringify({ database, limitedTableCatalog, visibleTables })}`,
      );
    }
    expect(visibleTables).toContain(hiddenTable);
    await clickTableInSidebar(allowedTable);

    const openPrivileges = await $('[data-testid="content-toolbar-privileges"]');
    await openPrivileges.waitForDisplayed({ timeout: 10000 });
    await openPrivileges.click();
    await waitForPrivilegeView();
    await browser.waitUntil(
      async () => (await $('[data-testid="privilege-view"]').getText()).includes(role),
      {
        timeout: 10000,
        timeoutMsg: 'the newly created PostgreSQL role did not load into the Privileges view',
      },
    );
    const roleExpanded = await browser.execute((grantee: string) => {
      const view = document.querySelector('[data-testid="privilege-view"]');
      const label = Array.from(
        view?.querySelectorAll<HTMLElement>('[role="button"] span') ?? [],
      ).find((candidate) => candidate.textContent?.trim() === grantee);
      const row = label?.closest<HTMLElement>('[role="button"]');
      if (row && !row.nextElementSibling) row.click();
      return Boolean(row);
    }, role);
    expect(roleExpanded).toBe(true);
    await browser.waitUntil(
      async () => (await $('[data-testid="privilege-view"]').getText()).includes(allowedTable),
      { timeout: 5000, timeoutMsg: 'the expanded role should show its allowed table grant' },
    );
    const privilegeText = await $('[data-testid="privilege-view"]').getText();
    expect(privilegeText).toContain(role);
    expect(privilegeText).toContain(allowedTable);
    expect(privilegeText).toContain('SELECT');
    expect(privilegeText).not.toContain(hiddenTable);

    const gates = await browser.execute(() => {
      const view = document.querySelector('[data-testid="privilege-view"]');
      const component = view?.parentElement;
      return {
        grantButtons: component?.querySelectorAll('button[title*="Grant"]').length ?? 0,
        revokeButtons: component?.querySelectorAll('button[title^="Revoke"]').length ?? 0,
        dropUserButtons: view?.querySelectorAll('button[title*="Drop User"]').length ?? 0,
        sqlEditors: component?.querySelectorAll('textarea').length ?? 0,
      };
    });
    expect(gates).toEqual({ grantButtons: 0, revokeButtons: 0, dropUserButtons: 0, sqlEditors: 0 });
    await capturePrivilegeScreen();

    let hiddenReadDenied = false;
    try {
      await executeQuery(
        limitedSessionId!,
        `SELECT * FROM public.${identifier(hiddenTable)} LIMIT 1`,
      );
    } catch {
      hiddenReadDenied = true;
    }
    expect(hiddenReadDenied).toBe(true);
  });
});
