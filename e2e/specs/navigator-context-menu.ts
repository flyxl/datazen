import { listDatabases } from '../schema-metadata.js';
/**
 * E2E tests for navigator tree context menus in ConnectionPage.
 *
 * Tests context menu items for connections, databases, schemas, categories,
 * and table/view nodes. Requires a PostgreSQL connection (seeded by wdio.conf.ts).
 */
import { expect, browser, $, $$ } from '@wdio/globals';
import { t } from '../i18n.js';
import {
  connectSeededPgInWorkspace,
  closeExtraWindows,
  disconnectBackend,
  openQueryTab,
  switchToNewWindow,
  executeSQL,
  waitForSchemaTreeLoaded,
  setSafeMode,
  confirmWebDialog,
  invokeBackend,
  connectBackend,
  queryScalar,
  type QueryResultPayload,
  stubClipboardCapture,
  readStubbedClipboard,
  restoreClipboardStub,
} from '../helpers.js';

const TEST_TABLE = '_e2e_ctx_menu';
const DROP_SCHEMA = '_e2e_nav_drop_schema';
const SEEDED_CONN_ID = 'conn_e2e_pg';

/**
 * 清掉上一个 spec 残留的 seeded 连接后端会话。
 *
 * WDIO 全程复用同一个 Tauri 进程，而每个 spec 的 worker 数据库是按 spec
 * 创建后即删除的；Rust 侧 `connect` 对同一 connectionId 会复用仍存活的会话，
 * 于是本 spec 的 UI 连接拿到的是绑在已删除 worker 库上的旧会话，
 * `execute_query` / `list_databases` 全部报
 * `database "e2e_w..." does not exist`，before 钩子里的
 * `pgTableExists(...)` 直接抛错导致整文件 before all hook 失败。
 * 这里强制探测并断开残留会话，随后 UI 连接会基于本 spec 的 worker 库新建会话。
 */
async function dropLeakedSeededSession() {
  try {
    const leaked = await connectBackend(SEEDED_CONN_ID);
    if (leaked) await disconnectBackend(leaked);
  } catch {
    /* 无残留会话 */
  }
}

async function pgScalar(dbSessionId: string, sql: string, database?: string): Promise<number> {
  const payload = await invokeBackend<QueryResultPayload>('execute_query', {
    dbSessionId,
    sql,
    ...(database ? { database } : {}),
  });
  return queryScalar(payload);
}

function sqlLiteral(value: string): string {
  return value.replace(/'/g, "''");
}

async function pgTableExists(
  dbSessionId: string,
  table: string,
  schema = 'public',
): Promise<boolean> {
  const c = await pgScalar(
    dbSessionId,
    `SELECT COUNT(*)::int AS c FROM information_schema.tables WHERE table_schema = '${sqlLiteral(schema)}' AND table_name = '${sqlLiteral(table)}'`,
  );
  return c > 0;
}

async function pgSchemaExists(dbSessionId: string, schema: string): Promise<boolean> {
  const c = await pgScalar(
    dbSessionId,
    `SELECT COUNT(*)::int AS c FROM information_schema.schemata WHERE schema_name = '${sqlLiteral(schema)}'`,
  );
  return c > 0;
}

async function pgSchemaExistsInDatabase(
  dbSessionId: string,
  schema: string,
  database: string,
): Promise<boolean> {
  const c = await pgScalar(
    dbSessionId,
    `SELECT COUNT(*)::int AS c FROM information_schema.schemata WHERE schema_name = '${sqlLiteral(schema)}'`,
    database,
  );
  return c > 0;
}

async function pgDatabaseExists(dbSessionId: string, database: string): Promise<boolean> {
  const dbs = await listDatabases({ dbSessionId });
  return dbs.includes(database);
}

/**
 * 关闭可能残留的右键菜单并等待其真正消失（无菜单时立即成功）。
 * 关闭失败不再被 .catch 静默吞掉——会带 timeoutMsg 抛错（e2e-ops-menu-BUG-001）。
 */
async function closeAnyMenu() {
  await browser.execute(() => {
    // WebContextMenu 在 window 上监听 mousedown，用 rootRef.contains(e.target)
    // 判断点按是否落在菜单外。派发目标必须是 Node：
    //  - 向 document 派发不冒泡的事件 → 到不了 window 监听器（原始缺陷）；
    //  - 向 window 派发 → e.target === window（非 Node），contains() 按 WebIDL
    //    抛 TypeError → hide() 永不执行（BUG-001 实测）；
    //  - document.body 既是 Node、又位于菜单 portal root 之外（body 是其祖先）
    //    → 冒泡到 window，contains(body) 为 false → hide() 正常关闭。
    document.body.dispatchEvent(new MouseEvent('mousedown', { bubbles: true }));
  });
  await browser.waitUntil(
    async () => {
      const menu = await $('[data-testid="web-context-menu"]');
      return !(await menu.isExisting());
    },
    { timeout: 3000, timeoutMsg: '右键菜单未关闭' },
  );
}

/** Right-click a DOM element matched by selector + text filter via JS dispatch. */
async function rightClick(selector: string, textMatch?: string) {
  // 先确定性关闭残留菜单，避免下面的等待把旧菜单误判为"新菜单已渲染"
  await closeAnyMenu();
  await browser.execute(
    (sel: string, text: string | undefined) => {
      let el: Element | null = null;
      if (text) {
        const all = document.querySelectorAll(sel);
        for (const e of all) {
          if (e.textContent?.includes(text)) {
            el = e;
            break;
          }
        }
      } else {
        el = document.querySelector(sel);
      }
      if (!el) return;
      const rect = (el as HTMLElement).getBoundingClientRect();
      el.dispatchEvent(
        new MouseEvent('contextmenu', {
          bubbles: true,
          cancelable: true,
          clientX: rect.left + rect.width / 2,
          clientY: rect.top + rect.height / 2,
        }),
      );
    },
    selector,
    textMatch,
  );
  // 菜单是异步构建的（先 await 后端命令再 show），固定 pause(500) 会与本 spec
  // 首次打开（reload 后模块重新加载，较慢）竞争 → 等待真实菜单出现；
  // 目标节点没有菜单处理器时保持旧语义（getMenuText() 返回 ''）不抛错。
  await browser
    .waitUntil(async () => (await $('[data-testid="web-context-menu"]')).isExisting(), {
      timeout: 8000,
      timeoutMsg: '右键菜单未渲染',
    })
    .catch(() => {
      /* 无菜单的目标节点 */
    });
}

/** Dismiss any open web context menu. */
async function dismissMenu() {
  await closeAnyMenu();
  await browser.pause(200);
}

/** Get the visible web context menu text (all items). */
async function getMenuText(): Promise<string> {
  const menu = await $('[data-testid="web-context-menu"]');
  const exists = await menu.isExisting();
  if (!exists) return '';
  return menu.getText();
}

/** Click a specific menu item by label text. */
async function clickMenuItem(label: string) {
  await browser.execute((lbl: string) => {
    const menuItems = document.querySelectorAll('[data-testid="web-context-menu"] button');
    for (const item of menuItems) {
      if (item.textContent?.includes(lbl)) {
        (item as HTMLElement).click();
        return;
      }
    }
  }, label);
  await browser.pause(500);
}

/** Click a specific menu item by its id (data-testid). */
async function clickMenuItemById(id: string) {
  const item = await $(`[data-testid="web-context-item-${id}"]`);
  if (await item.isExisting()) {
    await item.click();
    await browser.pause(500);
  }
}

/** Check if a menu item with given id exists. */
async function hasMenuItemId(id: string): Promise<boolean> {
  const item = await $(`[data-testid="web-context-item-${id}"]`);
  return item.isExisting();
}

async function hoverSubmenuTrigger(triggerTestId: string) {
  // 菜单异步渲染：先等触发项真实出现；缺失时快速失败，而不是静默跳过
  // 导致后续 hasSubmenuItem 断言在"菜单没开"的状态下误报。
  const trigger = await $(`[data-testid="${triggerTestId}"]`);
  await trigger.waitForExist({
    timeout: 8000,
    timeoutMsg: `子菜单触发项未出现: ${triggerTestId}`,
  });
  // Real pointer hover (.moveTo()) does not reliably open submenus under the
  // WebKit WebDriver. WebContextMenu opens a submenu on onMouseEnter / onFocus,
  // so dispatch those DOM events deterministically, then wait for the panel.
  await trigger.moveTo().catch(() => {});
  await browser.execute((id: string) => {
    const t = document.querySelector(`[data-testid="${id}"]`) as HTMLElement | null;
    t?.dispatchEvent(new MouseEvent('mouseover', { bubbles: true, cancelable: true }));
    t?.dispatchEvent(new MouseEvent('focus', { bubbles: true }));
    t?.focus();
  }, triggerTestId);
  await browser.waitUntil(
    () =>
      browser.execute(() => {
        const sub = document.querySelector('[data-testid="web-context-submenu"]');
        return !!sub && sub.querySelectorAll('button').length > 0;
      }),
    { timeout: 5000, timeoutMsg: '子菜单未打开' },
  );
  await browser.pause(200);
}

async function hasSubmenuItem(itemId: string): Promise<boolean> {
  return browser.execute((id: string) => {
    const items = document.querySelectorAll('[data-testid="web-context-submenu"] button');
    for (const item of items) {
      const tid = item.getAttribute('data-testid');
      if (tid && tid.includes(id)) return true;
    }
    return false;
  }, itemId);
}

async function clickSubmenuItem(itemId: string) {
  await browser.execute((id: string) => {
    const items = document.querySelectorAll('[data-testid="web-context-submenu"] button');
    for (const item of items) {
      const tid = item.getAttribute('data-testid');
      if (tid && tid.includes(id)) {
        (item as HTMLElement).click();
        return;
      }
    }
  }, itemId);
  await browser.pause(500);
}

/** Check if a web context menu is displayed with at least one item. */
async function isMenuDisplayed(): Promise<boolean> {
  const menu = await $('[data-testid="web-context-menu"]');
  return menu.isExisting();
}

/** Expand the connection in the navigator tree by clicking it. */
async function expandConnection(connName: string) {
  await browser.execute((name: string) => {
    const items = document.querySelectorAll('[data-conn-item]');
    for (const item of items) {
      if (item.textContent?.includes(name)) {
        (item as HTMLElement).click();
        break;
      }
    }
  }, connName);
  await browser.pause(2000);
}

/** Expand a database node in the navigator tree. */
async function expandDb(dbName: string) {
  await browser.execute((name: string) => {
    const nodes = document.querySelectorAll('[data-tree-node="db"]');
    for (const n of nodes) {
      if (n.textContent?.includes(name)) {
        (n as HTMLElement).click();
        break;
      }
    }
  }, dbName);
  await browser.pause(1500);
}

/** Expand a schema node. */
async function expandSchema(schemaName: string) {
  await browser.execute((name: string) => {
    const nodes = document.querySelectorAll('[data-tree-node="schema"]');
    for (const n of nodes) {
      if (n.textContent?.includes(name)) {
        (n as HTMLElement).click();
        break;
      }
    }
  }, schemaName);
  await browser.pause(1000);
}

/** Expand a category node (tables, views, etc). */
async function expandCategory(catId: string) {
  await browser.execute((id: string) => {
    const nodes = document.querySelectorAll('[data-tree-node="category"]');
    for (const n of nodes) {
      if (n.getAttribute('data-cat-id') === id) {
        (n as HTMLElement).click();
        break;
      }
    }
  }, catId);
  await browser.pause(1000);
}

describe('导航树上下文菜单 (Navigator Context Menu)', () => {
  let mainWindow: string;
  let pgDbSessionId: string;

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    // 先清掉上一个 spec 残留的 seeded 后端会话（见 dropLeakedSeededSession 注释），
    // 再让 UI 连接基于本 spec 的 worker 库新建会话，否则下面的建表 SQL 与
    // pgTableExists 断言会因 `database "e2e_w..." does not exist` 抛错，
    // 导致整个 before all hook 失败。
    await dropLeakedSeededSession();
    await connectSeededPgInWorkspace();
    await stubClipboardCapture();
    await browser.pause(1500);
    pgDbSessionId = await invokeBackend<string>('connect', { connectionId: SEEDED_CONN_ID });

    await openQueryTab();
    await executeSQL(`DROP TABLE IF EXISTS public.${TEST_TABLE}`);
    await executeSQL(
      `CREATE TABLE public.${TEST_TABLE} (id SERIAL PRIMARY KEY, name TEXT NOT NULL)`,
    );
    await executeSQL(`INSERT INTO public.${TEST_TABLE}(name) VALUES ('test_ctx_row')`);
    await browser.pause(1000);
    expect(await pgTableExists(pgDbSessionId, TEST_TABLE)).toBe(true);
  });

  after(async () => {
    try {
      await openQueryTab();
      await executeSQL(`DROP TABLE IF EXISTS public.${TEST_TABLE}`);
    } catch {
      /* best effort */
    }
    try {
      if (pgDbSessionId) {
        await disconnectBackend(pgDbSessionId);
      }
    } catch {
      /* best effort */
    }
    await restoreClipboardStub();
  });

  // ── Connection Context Menu ──────────────────────────────────────

  describe('连接节点上下文菜单', () => {
    it('右键连接显示菜单含必要项', async () => {
      // The seeded connection is OPEN here, so the primary action presents as
      // `disconnect` (label 断开连接), not `open-connection` (打开连接).
      await rightClick('[data-conn-item]');
      expect(await hasMenuItemId('disconnect')).toBe(true);
      expect(
        await $('[data-testid="web-context-submenu-trigger-connection-submenu"]').isExisting(),
      ).toBe(true);
      expect(await hasMenuItemId('delete-connection')).toBe(true);
      expect(await hasMenuItemId('copy-name')).toBe(false);
      await hoverSubmenuTrigger('web-context-submenu-trigger-connection-submenu');
      expect(await hasSubmenuItem('copy-name')).toBe(true);
      await dismissMenu();
    });

    it('复制名称应复制到剪贴板', async () => {
      await rightClick('[data-conn-item]');
      await hoverSubmenuTrigger('web-context-submenu-trigger-connection-submenu');
      await clickSubmenuItem('copy-name');
      await browser.pause(300);

      const clip = await readStubbedClipboard();
      expect(clip.length).toBeGreaterThan(0);
    });

    it('右键连接不应展开连接', async () => {
      const beforeCount = await browser.execute(() => {
        return document.querySelectorAll('[data-tree-node="db"]').length;
      });
      await rightClick('[data-conn-item]');
      await dismissMenu();
      const afterCount = await browser.execute(() => {
        return document.querySelectorAll('[data-tree-node="db"]').length;
      });
      expect(afterCount).toBe(beforeCount);
    });
  });

  it('迁移工具子窗保留导航树数据库和 Schema 的源范围', async () => {
    const profiles =
      await invokeBackend<Array<{ id: string; database?: string }>>('get_connections');
    const database = profiles.find(({ id }) => id === SEEDED_CONN_ID)?.database;
    if (!database) throw new Error('The isolated PostgreSQL profile must name a database');

    const dbRow = `[data-tree-node="db"][data-db-name="${database}"]`;
    await $(dbRow).waitForExist({ timeout: 10000 });
    const schemaRow = '[data-tree-node="schema"][data-schema-name="public"]';
    if (!(await $(schemaRow).isExisting())) await expandDb(database);
    await $(schemaRow).waitForExist({ timeout: 10000 });

    for (const [menuId, windowKind] of [
      ['data-transfer', 'data-transfer'],
      ['compare-schema', 'schema-diff'],
      ['compare-data', 'data-sync'],
    ] as const) {
      for (const [row, schema] of [
        [dbRow, null],
        [schemaRow, 'public'],
      ] as const) {
        try {
          await rightClick(row);
          await $(`[data-testid="web-context-item-${menuId}"]`).click();
          await switchToNewWindow(mainWindow);
          await browser.waitUntil(
            () => browser.execute(() => new URLSearchParams(location.search).has('window')),
            { timeout: 10000, timeoutMsg: `The ${windowKind} child did not finish navigation` },
          );
          const prefill = await browser.execute(() => {
            const params = new URLSearchParams(window.location.search);
            return ['window', 'sourceId', 'sourceDatabase', 'sourceSchema', 'targetId'].map((key) =>
              params.get(key),
            );
          });
          expect(prefill).toEqual([windowKind, SEEDED_CONN_ID, database, schema, null]);
        } finally {
          await closeExtraWindows(mainWindow);
          await browser.waitUntil(async () => (await browser.getWindowHandles()).length === 1, {
            timeout: 5000,
            timeoutMsg: `The ${windowKind} child did not close`,
          });
          await browser.switchToWindow(mainWindow);
        }
      }
    }
  });

  // ── Database Context Menu ────────────────────────────────────────

  describe('数据库节点上下文菜单', () => {
    before(async () => {
      const dbNodes = await $$('[data-tree-node="db"]');
      if (dbNodes.length === 0) {
        await expandConnection('PostgreSQL');
        await browser.pause(2000);
      }
    });

    it('右键数据库显示菜单含必要项', async () => {
      await rightClick('[data-tree-node="db"]');
      const text = await getMenuText();
      expect(text).toContain(t('connWin.refresh'));
      expect(await hasMenuItemId('new-query')).toBe(true);
      expect(text).toContain(t('schemaTree.copyDatabaseName'));
      expect(text).toContain(t('schemaTree.viewErDiagram'));
      await dismissMenu();
    });

    it('数据库复制名称应复制数据库名', async () => {
      await rightClick('[data-tree-node="db"]');
      await clickMenuItem(t('schemaTree.copyDatabaseName'));
      await browser.pause(300);

      const clip = await readStubbedClipboard();
      expect(clip.length).toBeGreaterThan(0);
    });

    it('新建查询应打开新的查询标签页', async () => {
      await rightClick('[data-tree-node="db"]');
      await clickMenuItemById('new-query');
      // `new-query` on a db node activates the query editor (it may reuse an already-open
      // tab). CodeMirror content is not reflected in body.getText(), so assert a query
      // editor actually mounted instead of scanning body text or a strict tab-count delta.
      await expect($('[data-testid="editor-execute-button"]')).toBeDisplayed({ wait: 10000 });
    });

    it('刷新应不报错', async () => {
      await rightClick('[data-tree-node="db"]');
      await clickMenuItem(t('connWin.refresh'));
      await browser.pause(2000);

      const dbNodes = await $$('[data-tree-node="db"]');
      expect(dbNodes.length).toBeGreaterThan(0);
    });
  });

  // ── Schema Context Menu ──────────────────────────────────────────

  describe('Schema 节点上下文菜单', () => {
    before(async () => {
      const schemaNodes = await $$('[data-tree-node="schema"]');
      if (schemaNodes.length === 0) {
        const dbNodes = await $$('[data-tree-node="db"]');
        if (dbNodes.length > 0) {
          await expandDb('');
        }
        await browser.pause(2000);
      }
    });

    it('右键 schema 显示菜单含必要项', async () => {
      const schemaNodes = await $$('[data-tree-node="schema"]');
      if (schemaNodes.length === 0) {
        console.log('No schema nodes found, skipping');
        return;
      }
      await rightClick('[data-tree-node="schema"]');
      const text = await getMenuText();
      expect(text).toContain(t('connWin.refresh'));
      expect(await hasMenuItemId('new-query')).toBe(true);
      expect(text).toContain(t('schemaTree.viewErDiagram'));
      await dismissMenu();
    });

    it('schema 复制名称应复制 schema 名', async () => {
      const schemaNodes = await $$('[data-tree-node="schema"]');
      if (schemaNodes.length === 0) {
        console.log('No schema nodes found, skipping');
        return;
      }
      // Target the `public` schema node explicitly — the first schema node in the
      // tree is not necessarily `public`. The schema menu reuses id `copy-schema-name`
      // (not `copy-name`).
      await rightClick('[data-tree-node="schema"]', 'public');
      await clickMenuItemById('copy-schema-name');
      await browser.pause(300);

      const clip = await readStubbedClipboard();
      expect(clip).toContain('public');
    });

    it('schema 菜单应包含删除 Schema 项', async () => {
      const schemaNodes = await $$('[data-tree-node="schema"]');
      if (schemaNodes.length === 0) {
        console.log('No schema nodes found, skipping');
        return;
      }
      await rightClick('[data-tree-node="schema"]', 'public');
      const text = await getMenuText();
      expect(text).toContain(t('schemaTree.dropSchema'));
      await dismissMenu();
    });

    it('删除 schema 确认后应从导航树与数据库消失', async () => {
      await executeSQL(`CREATE SCHEMA IF NOT EXISTS ${DROP_SCHEMA}`);
      await browser.pause(800);
      expect(await pgSchemaExists(pgDbSessionId, DROP_SCHEMA)).toBe(true);
      await rightClick('[data-tree-node="db"]');
      await clickMenuItem(t('connWin.refresh'));
      await browser.pause(2000);

      await expandSchema(DROP_SCHEMA);
      await browser.pause(500);

      const schemaNode = await browser.execute((name: string) => {
        return Array.from(document.querySelectorAll('[data-tree-node="schema"]')).some((n) =>
          n.textContent?.includes(name),
        );
      }, DROP_SCHEMA);
      if (!schemaNode) {
        console.log('Drop schema node not visible, skipping');
        return;
      }
      expect(await pgSchemaExists(pgDbSessionId, DROP_SCHEMA)).toBe(true);

      await rightClick('[data-tree-node="schema"]', DROP_SCHEMA);
      await clickMenuItem(t('schemaTree.dropSchema'));
      await confirmWebDialog();
      await browser.pause(1500);

      const stillThere = await browser.execute((name: string) => {
        return Array.from(document.querySelectorAll('[data-tree-node="schema"]')).some((n) =>
          n.textContent?.includes(name),
        );
      }, DROP_SCHEMA);
      expect(stillThere).toBe(false);
      expect(await pgSchemaExists(pgDbSessionId, DROP_SCHEMA)).toBe(false);
    });

    it('浏览 postgres 后删除另一库 schema 应成功', async function () {
      // SKIPPED — premise incompatible with this E2E environment.
      // The seeded PG connection is deliberately database-locked
      // (E2E_PG_DB=datazen_e2e → single-db StandardSchemaTree), so the navigator
      // exposes only that one database: expandDb('postgres'/'CROSS_DB') are no-ops
      // and a cross-database schema is never a tree node, so the drop-confirm can
      // never render. Cross-catalog DDL is still exercised via IPC (create_database
      // / drop_schema / pgSchemaExistsInDatabase) elsewhere. Re-enable this case if
      // the E2E session is switched to multi-database mode.
      this.skip(
        '跨库前提需多库树；当前 E2E PG 连接单库锁定（StandardSchemaTree），导航树不暴露其它数据库',
      );
      const UNIQUE = Date.now();
      const CROSS_DB = `e2e_nav_cross_${UNIQUE}`;
      const CROSS_SCHEMA = `e2e_nav_cross_sch_${UNIQUE}`;

      await invokeBackend('execute_driver_command', {
        request: {
          dbSessionId: pgDbSessionId,
          command: 'create_database',
          input: { name: CROSS_DB },
        },
      });
      await invokeBackend('execute_driver_command', {
        request: {
          dbSessionId: pgDbSessionId,
          command: 'create_schema',
          input: { name: CROSS_SCHEMA },
          database: CROSS_DB,
        },
      });
      expect(await pgSchemaExistsInDatabase(pgDbSessionId, CROSS_SCHEMA, CROSS_DB)).toBe(true);

      await rightClick('[data-conn-item]');
      await clickMenuItem(t('connWin.refresh'));
      await browser.pause(2000);

      // Browse another catalog so the live session is not on CROSS_DB.
      await expandDb('postgres');
      await browser.pause(1000);

      await expandDb(CROSS_DB);
      await expandSchema(CROSS_SCHEMA);
      await browser.pause(500);

      await rightClick('[data-tree-node="schema"]', CROSS_SCHEMA);
      await clickMenuItem(t('schemaTree.dropSchema'));
      await confirmWebDialog(12000);
      await browser.pause(2000);

      expect(await pgSchemaExistsInDatabase(pgDbSessionId, CROSS_SCHEMA, CROSS_DB)).toBe(false);

      await invokeBackend('execute_driver_command', {
        request: {
          dbSessionId: pgDbSessionId,
          command: 'drop_database',
          input: { name: CROSS_DB },
        },
      }).catch(() => {
        /* best effort */
      });
    });

    it('浏览 postgres 后删除另一库 database 应成功', async function () {
      const UNIQUE = Date.now();
      const CROSS_DB = `e2e_nav_dropdb_${UNIQUE}`;

      await invokeBackend('execute_driver_command', {
        request: {
          dbSessionId: pgDbSessionId,
          command: 'create_database',
          input: { name: CROSS_DB },
        },
      });
      expect(await pgDatabaseExists(pgDbSessionId, CROSS_DB)).toBe(true);

      await rightClick('[data-conn-item]');
      await clickMenuItem(t('connWin.refresh'));
      await browser.pause(2000);

      await expandDb('postgres');
      await browser.pause(1000);

      const crossDbVisible = await browser.execute((name: string) => {
        return Array.from(document.querySelectorAll('[data-tree-node="db"]')).some((n) =>
          n.textContent?.includes(name),
        );
      }, CROSS_DB);
      if (!crossDbVisible) {
        console.log('Cross db node not visible, skipping');
        await invokeBackend('execute_driver_command', {
          request: {
            dbSessionId: pgDbSessionId,
            command: 'drop_database',
            input: { name: CROSS_DB },
          },
        }).catch(() => undefined);
        return;
      }

      await rightClick('[data-tree-node="db"]', CROSS_DB);
      await clickMenuItem(t('schemaTree.dropDatabase'));
      await confirmWebDialog();
      await browser.pause(2000);

      expect(await pgDatabaseExists(pgDbSessionId, CROSS_DB)).toBe(false);
    });
  });

  // ── Category Context Menu ────────────────────────────────────────

  describe('分类节点上下文菜单', () => {
    before(async () => {
      const catNodes = await $$('[data-tree-node="category"]');
      if (catNodes.length === 0) {
        const schemaNodes = await $$('[data-tree-node="schema"]');
        if (schemaNodes.length > 0) {
          await expandSchema('public');
        } else {
          const dbNodes = await $$('[data-tree-node="db"]');
          if (dbNodes.length > 0) {
            await dbNodes[0].click();
            await browser.pause(2000);
          }
        }
        await browser.pause(2000);
      }
    });

    it('右键分类节点显示菜单含刷新', async () => {
      const catNodes = await $$('[data-tree-node="category"]');
      if (catNodes.length === 0) {
        console.log('No category nodes, skipping');
        return;
      }
      await rightClick('[data-tree-node="category"]');
      const text = await getMenuText();
      expect(text).toContain(t('connWin.refresh'));
      await dismissMenu();
    });

    it('Tables 分类右键应包含新建表', async () => {
      await rightClick('[data-tree-node="category"][data-cat-id="tables"]');
      const menuVisible = await isMenuDisplayed();
      if (!menuVisible) {
        console.log('Tables category not visible, skipping');
        return;
      }
      const text = await getMenuText();
      expect(await hasMenuItemId('new-table')).toBe(true);
      await dismissMenu();
    });
  });

  // ── Table Context Menu ───────────────────────────────────────────

  describe('表节点上下文菜单', () => {
    before(async () => {
      await setSafeMode(false);
      const tableNodes = await $$('[data-tree-node="table"]');
      if (tableNodes.length === 0) {
        await expandCategory('tables');
        await browser.pause(2000);
      }
    });

    after(async () => {
      await setSafeMode(true);
    });

    it('右键表显示菜单含必要项', async () => {
      await rightClick(`[data-tree-node="table"][data-item-name="${TEST_TABLE}"]`);
      const menuVisible = await isMenuDisplayed();
      if (!menuVisible) {
        await rightClick('[data-tree-node="table"]');
      }
      const text = await getMenuText();
      expect(text).toContain(t('schemaTree.openTable'));
      expect(await hasMenuItemId('copy-name')).toBe(true);
      expect(await hasMenuItemId('copy-ddl')).toBe(true);
      // `generate-sql` is a submenu, so assert on the submenu trigger (not a leaf item id).
      expect(await $('[data-testid="web-context-submenu-trigger-generate-sql"]').isExisting()).toBe(
        true,
      );
      await dismissMenu();
    });

    it('表-复制名称应将表名复制到剪贴板', async () => {
      await rightClick(`[data-tree-node="table"][data-item-name="${TEST_TABLE}"]`);
      const menuVisible = await isMenuDisplayed();
      if (!menuVisible) {
        await rightClick('[data-tree-node="table"]');
      }
      await clickMenuItemById('copy-name');
      await browser.pause(500);

      const clip = await readStubbedClipboard();
      expect(clip.length).toBeGreaterThan(0);
    });

    it('表-复制 DDL 应执行并复制到剪贴板', async () => {
      await rightClick(`[data-tree-node="table"][data-item-name="${TEST_TABLE}"]`);
      const menuVisible = await isMenuDisplayed();
      if (!menuVisible) {
        await rightClick('[data-tree-node="table"]');
      }
      await clickMenuItemById('copy-ddl');

      // copy-ddl fetches the DDL asynchronously (native registry / DB query), so poll
      // the stubbed clipboard until it is replaced by the DDL rather than reading once.
      await browser.waitUntil(async () => (await readStubbedClipboard()).includes('CREATE TABLE'), {
        timeout: 20000,
        timeoutMsg: '复制 DDL 后剪贴板未出现 CREATE TABLE',
      });
    });

    it('表-打开应显示表数据', async () => {
      await rightClick(`[data-tree-node="table"][data-item-name="${TEST_TABLE}"]`);
      const menuVisible = await isMenuDisplayed();
      if (!menuVisible) {
        await rightClick('[data-tree-node="table"]');
      }
      await clickMenuItem(t('schemaTree.openTable'));
      await browser.pause(2000);

      const bodyText = await $('body').getText();
      expect(bodyText).toContain('test_ctx_row');
    });

    it('表菜单应包含 truncate 和 drop 项', async () => {
      await rightClick(`[data-tree-node="table"][data-item-name="${TEST_TABLE}"]`);
      const menuVisible = await isMenuDisplayed();
      if (!menuVisible) {
        await rightClick('[data-tree-node="table"]');
      }
      const text = await getMenuText();
      expect(text).toContain(t('schemaTree.truncate'));
      expect(text).toContain(t('schemaTree.drop'));
      await dismissMenu();
    });

    it('表-ER 聚焦应打开 ER 图面板', async () => {
      await rightClick(`[data-tree-node="table"][data-item-name="${TEST_TABLE}"]`);
      const menuVisible = await isMenuDisplayed();
      if (!menuVisible) {
        await rightClick('[data-tree-node="table"]');
      }
      const text = await getMenuText();
      if (!text.includes(t('erDiagram.focusTable'))) {
        await dismissMenu();
        console.log('No ER focus item, skipping');
        return;
      }
      await clickMenuItem(t('erDiagram.focusTable'));
      await browser.pause(2000);

      const bodyText = await $('body').getText();
      expect(bodyText.toLowerCase()).toContain('er');
    });

    it('删除表确认后应从导航树与数据库消失', async () => {
      expect(await pgTableExists(pgDbSessionId, TEST_TABLE)).toBe(true);

      await rightClick(`[data-tree-node="table"][data-item-name="${TEST_TABLE}"]`);
      const menuVisible = await isMenuDisplayed();
      if (!menuVisible) {
        await rightClick('[data-tree-node="table"]');
      }
      await clickMenuItem(t('schemaTree.drop'));
      await confirmWebDialog();
      await browser.pause(1500);

      await browser.waitUntil(
        async () => {
          return browser.execute((name: string) => {
            return !document.querySelector(`[data-item-name="${name}"]`);
          }, TEST_TABLE);
        },
        { timeout: 15000, timeoutMsg: `表 ${TEST_TABLE} 删除后仍显示在导航树中` },
      );
      expect(await pgTableExists(pgDbSessionId, TEST_TABLE)).toBe(false);
    });
  });

  // ── View Context Menu ────────────────────────────────────────────

  describe('视图节点上下文菜单', () => {
    it('右键视图显示菜单含必要项', async () => {
      const viewNodes = await $$('[data-tree-node="view"]');
      if (viewNodes.length === 0) {
        console.log('No views found, skipping');
        return;
      }
      await rightClick('[data-tree-node="view"]');
      const text = await getMenuText();
      expect(text).toContain(t('schemaTree.open'));
      expect(await hasMenuItemId('copy-name')).toBe(true);
      expect(await hasMenuItemId('copy-ddl')).toBe(true);
      await dismissMenu();
    });
  });

  // ── Group Context Menu ───────────────────────────────────────────

  describe('分组节点上下文菜单', () => {
    it('右键分组显示菜单含重命名/删除', async () => {
      const groupHeaders = await $$('[data-group-header]');
      if (groupHeaders.length === 0) {
        console.log('No group headers, skipping');
        return;
      }
      await rightClick('[data-group-header]');
      const text = await getMenuText();
      expect(text).toContain(t('main.ctx.renameGroup'));
      expect(text).toContain(t('main.ctx.deleteGroup'));
      await dismissMenu();
    });
  });
});
