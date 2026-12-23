/**
 * E2E: 对象过滤器 ObjectFilterDialog 完整闭环
 *
 * 全流程：建测试表 → 连接 → 右键连接「对象过滤…」→ 填 include/exclude + 隐藏系统库 →
 * 保存 → 刷新树断言仅显示命中表（同时验证 ObjectFilterDialog 的可打开性——即 import 修复回归）→
 * 重新打开断言持久化回填 → 清空保存断言恢复。
 *
 * 数据构造：seeded PG 的某个库重建 e2e_ft_1 / e2e_ft_2（命中）与 plain_table（排除）。
 */
import { expect, browser, $ } from '@wdio/globals';
import { t } from '../i18n.js';
import {
  closeExtraWindows,
  connectSeededPgInWorkspace,
  E2E_PG_CONNECTION_ID,
  E2E_PG_CONN_NAME,
  executeSQL,
  executeSQLChecked,
  invokeBackend,
  openQueryTab,
  waitForTableInSidebar,
  withSafeModeOff,
  clickNavigatorRefresh,
} from '../helpers.js';

const STAMP = Date.now().toString(36);
const FT1 = `e2e_ft_1_${STAMP}`;
const FT2 = `e2e_ft_2_${STAMP}`;
const PLAIN = `plain_table_${STAMP}`;

/** Click a context menu item by its id (data-testid). */
async function clickMenuItemById(id: string) {
  const item = await $(`[data-testid="web-context-item-${id}"]`);
  if (await item.isExisting()) {
    await item.click();
    await browser.pause(500);
  }
}

async function hoverConnectionSubmenu() {
  const trigger = await $('[data-testid="web-context-submenu-trigger-connection-submenu"]');
  if (await trigger.isExisting()) {
    // Real pointer hover (.moveTo()) does not reliably open submenus under the
    // WebKit WebDriver. The WebContextMenu component opens a submenu on
    // onMouseEnter / onFocus, so dispatch those DOM events deterministically.
    await trigger.moveTo().catch(() => {});
    await browser.execute(() => {
      const t = document.querySelector(
        '[data-testid="web-context-submenu-trigger-connection-submenu"]',
      ) as HTMLElement | null;
      t?.dispatchEvent(new MouseEvent('mouseover', { bubbles: true, cancelable: true }));
      t?.focus();
    });
    await browser
      .waitUntil(
        () =>
          browser.execute(() => {
            const sub = document.querySelector('[data-testid="web-context-submenu"]');
            return !!sub && sub.querySelectorAll('[data-testid^="web-context-item-"]').length > 0;
          }),
        { timeout: 3000, timeoutMsg: '连接子菜单未打开' },
      )
      .catch(() => {});
  }
}

async function hasMenuItemId(id: string): Promise<boolean> {
  const item = await $(`[data-testid="web-context-item-${id}"]`);
  return item.isExisting();
}

async function rightClickConn(connName: string | undefined) {
  const ok = await browser.execute((name: string | undefined) => {
    const items = Array.from(document.querySelectorAll('[data-conn-item]'));
    let item: Element | null = null;
    if (name) {
      item =
        items.find((el) => {
          const attr = el.getAttribute('data-conn-name');
          if (attr) return attr === name;
          return el.querySelector('span.truncate')?.textContent?.trim() === name;
        }) ?? null;
    } else {
      item = items[0] ?? null;
    }
    if (!item) return false;
    const rect = (item as HTMLElement).getBoundingClientRect();
    item.dispatchEvent(
      new MouseEvent('contextmenu', {
        bubbles: true,
        cancelable: true,
        clientX: rect.left + rect.width / 2,
        clientY: rect.top + rect.height / 2,
      }),
    );
    return true;
  }, connName);
  await browser.pause(400);
  return ok;
}

/** 当前 web context menu 内所有按钮文本。 */
async function menuText(): Promise<string> {
  const menu = await $('[data-testid="web-context-menu"]');
  if (!(await menu.isExisting())) return '';
  return menu.getText();
}

/** 点击菜单项（文本包含匹配）。 */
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

/** 关闭 web context menu。 */
async function dismissMenu() {
  await browser.execute(() => document.dispatchEvent(new MouseEvent('mousedown')));
  await browser.pause(300);
}

/** 读取当前可见的 database 树（表 / 视图）节点文本名称集合。 */
async function visibleTableNames(): Promise<string[]> {
  await browser.pause(600);
  return browser.execute(() => {
    const names: string[] = [];
    document.querySelectorAll('[data-tree-node="table"]').forEach((n) => {
      const it = n.getAttribute('data-item-name');
      if (it) names.push(it);
    });
    document.querySelectorAll('[data-tree-node="view"]').forEach((n) => {
      const it = n.getAttribute('data-item-name');
      if (it) names.push(it);
    });
    return names;
  });
}

/**
 * 反复展开 schema 树并读取可见表/视图名，直到谓词满足。
 *
 * 树是虚拟化 + 异步加载的：在固定 pause 后做一次性读取必然偶发空数组
 * （OPS-FILTER-003/005 曾以 `received []` 失败）。改为条件化轮询；超时
 * 抛出带最后一次读取内容的错误，便于定位是过滤配置问题还是加载时序问题。
 */
async function waitVisibleTableNames(
  predicate: (names: string[]) => boolean,
  timeoutMsg: string,
  timeout = 20000,
): Promise<string[]> {
  let last: string[] = [];
  try {
    await browser.waitUntil(
      async () => {
        try {
          await expandSchemaTables();
          last = await visibleTableNames();
          return predicate(last);
        } catch {
          return false;
        }
      },
      { timeout, interval: 1000, timeoutMsg },
    );
  } catch {
    throw new Error(`${timeoutMsg}；最后一次可见节点=${JSON.stringify(last)}`);
  }
  return last;
}

/** 展开连接 → 其下某 schema（默认 public）以加载表节点。 */
async function expandSchemaTables(schemaFilter = 'public', connName = E2E_PG_CONN_NAME) {
  await browser.execute((name: string) => {
    const expand = (el: Element | null | undefined) => {
      if (!el) return;
      const svg = el.querySelector('svg');
      if (svg?.getAttribute('class')?.includes('chevron-right')) (el as HTMLElement).click();
    };
    const conn = Array.from(document.querySelectorAll('[data-conn-item]')).find((el) => {
      const attr = el.getAttribute('data-conn-name');
      if (attr) return attr === name;
      return el.querySelector('span.truncate')?.textContent?.trim() === name;
    });
    expand(conn);
  }, connName);
  await browser.pause(800);

  await browser.execute(() => {
    const db = document.querySelector('[data-tree-node="db"]');
    const svg = db?.querySelector('svg');
    if (svg?.getAttribute('class')?.includes('chevron-right')) (db as HTMLElement).click();
  });
  await browser.pause(800);

  await browser.execute((s: string) => {
    const expand = (el: Element | null | undefined) => {
      if (!el) return;
      const svg = el.querySelector('svg');
      if (svg?.getAttribute('class')?.includes('chevron-right')) (el as HTMLElement).click();
    };
    const schemas = Array.from(document.querySelectorAll('[data-tree-node="schema"]'));
    const target =
      schemas.find((el) => el.textContent?.toLowerCase().includes(s.toLowerCase())) ?? schemas[0];
    expand(target);
  }, schemaFilter);
  await browser.pause(800);

  await browser.execute(() => {
    const tables = Array.from(document.querySelectorAll('[data-tree-node="category"]')).find(
      (c) => c.getAttribute('data-cat-id') === 'tables',
    );
    if (!tables) return;
    const svg = tables.querySelector('svg');
    if (svg?.getAttribute('class')?.includes('chevron-right')) (tables as HTMLElement).click();
  });
  await browser.pause(1200);
}

/** 读取 ObjectFilter 对话框中某输入框（按 placeholder）当前值，供回填断言。 */
async function dialogInputValue(placeholder: string): Promise<string> {
  const el = await $(`input[placeholder="${placeholder}"]`);
  const v = await el.getValue();
  return v;
}

/** 点击对话框内 Save 按钮。 */
async function clickDialogSave() {
  await browser.execute((saveLabel: string) => {
    const dialog = document.querySelector('[role="dialog"]');
    if (!dialog) return;
    const btn = Array.from(dialog.querySelectorAll('button')).find((b) =>
      b.textContent?.includes(saveLabel),
    );
    btn?.click();
  }, t('common.save'));
  await browser.pause(600);
}

/** 打开对象过滤对话框。 */
async function openObjectFilterDialog(connName = E2E_PG_CONN_NAME) {
  const ok = await rightClickConn(connName);
  expect(ok).toBe(true);
  await hoverConnectionSubmenu();
  await clickMenuItemById('object-filter');
  await browser.pause(500);
  await expect(await $(`[role="dialog"]`)).toBeDisplayed();
}

/** 清空一个输入框并 setValue。 */
async function setInputByPlaceholder(placeholder: string, value: string) {
  const el = await $(`input[placeholder="${placeholder}"]`);
  await el.clearValue();
  if (value) await el.setValue(value);
  await browser.pause(200);
}

describe('运维: 对象过滤器 (OPS-FILTER)', () => {
  let mainWindow: string;

  before(async () => {
    mainWindow = await browser.getWindowHandle();
    await closeExtraWindows(mainWindow);
    // 用 seeded PG 建测试表
    await connectSeededPgInWorkspace();
    await openQueryTab();
    // Checked DDL: `executeSQL` swallows backend errors, so a stale session
    // bound to a replaced worker DB used to make every CREATE silently fail
    // and OPS-FILTER-003 then read `[]` from the tree.
    await withSafeModeOff(async () => {
      await executeSQLChecked(`DROP TABLE IF EXISTS public.${FT1}`);
      await executeSQLChecked(`DROP TABLE IF EXISTS public.${FT2}`);
      await executeSQLChecked(`DROP TABLE IF EXISTS public.${PLAIN}`);
      await executeSQLChecked(`CREATE TABLE public.${FT1} (id int PRIMARY KEY)`);
      await executeSQLChecked(`CREATE TABLE public.${FT2} (id int PRIMARY KEY)`);
      await executeSQLChecked(`CREATE TABLE public.${PLAIN} (id int PRIMARY KEY)`);
    });
    // Closed-loop gate: the tables must exist and the navigator must know
    // about them before the filter assertions below.
    await clickNavigatorRefresh();
    await waitForTableInSidebar(FT1);
    await waitForTableInSidebar(FT2);
    await waitForTableInSidebar(PLAIN);
    await closeExtraWindows(mainWindow);
  });

  after(async () => {
    // 先无条件清空 include 过滤：app-settings 级过滤器跨用例文件持久化
    // （cleanupAppDataViaIpc 不重置 settings），残留的 `e2e_*` 会把后续
    // 兄弟用例的 `_e2e_*` 表全部从树里隐藏，污染整个 E2E 运行。
    try {
      await connectSeededPgInWorkspace();
      await openObjectFilterDialog();
      await setInputByPlaceholder(t('objectFilter.includePlaceholder'), '');
      await clickDialogSave();
      await browser.pause(500);
    } catch {
      /* best effort */
    }
    // 独立 try：即使过滤对话框打开失败也要执行 DROP 清理。
    try {
      await openQueryTab();
      await withSafeModeOff(async () => {
        await executeSQL(`DROP TABLE IF EXISTS public.${FT1}`);
        await executeSQL(`DROP TABLE IF EXISTS public.${FT2}`);
        await executeSQL(`DROP TABLE IF EXISTS public.${PLAIN}`);
      });
    } catch {
      /* best effort */
    }
    await closeExtraWindows(mainWindow);
  });

  it('OPS-FILTER-001: 右键连接菜单含「对象过滤」并打开对话框', async () => {
    const ok = await rightClickConn(E2E_PG_CONN_NAME);
    expect(ok).toBe(true);
    await hoverConnectionSubmenu();
    expect(await hasMenuItemId('object-filter')).toBe(true);
    await clickMenuItemById('object-filter');
    // 对话框打开（含标题文案）
    await expect($("[data-testid='object-filter-dialog']")).toExist();
    await browser.execute((cancelLabel: string) => {
      const dialog = document.querySelector('[role="dialog"]');
      const btn = Array.from(dialog?.querySelectorAll('button') ?? []).find((b) =>
        b.textContent?.includes(cancelLabel),
      );
      btn?.click();
    }, t('common.cancel'));
    await browser.pause(400);
  });

  it('OPS-FILTER-001b: Escape 关闭对话框并恢复焦点，且不写入', async () => {
    type ConnectionFilterProfile = {
      id: string;
      options?: { objectFilter?: unknown };
    };
    const readSavedFilter = async () => {
      const profiles = await invokeBackend<ConnectionFilterProfile[]>('get_connections');
      return JSON.stringify(
        profiles.find((profile) => profile.id === E2E_PG_CONNECTION_ID)?.options?.objectFilter ??
          null,
      );
    };
    const before = await readSavedFilter();

    await openObjectFilterDialog();
    const geometry = await browser.execute(() => {
      const dialog = document.querySelector<HTMLElement>('[data-testid="object-filter-dialog"]');
      if (!dialog) return null;
      const rect = dialog.getBoundingClientRect();
      return {
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
        viewport: { width: innerWidth, height: innerHeight },
      };
    });
    expect(geometry).not.toBeNull();
    if (!geometry) throw new Error('Object Filter dialog has no rendered bounds');
    const rect = geometry;
    const viewport = geometry.viewport;
    console.info(`[R14] object filter geometry: ${JSON.stringify({ viewport, rect })}`);
    expect(rect.width).toBeCloseTo(576, 0);
    expect(rect.x + rect.width / 2).toBeCloseTo(viewport.width / 2, 0);
    expect(rect.y).toBeGreaterThanOrEqual(0);
    expect(rect.y + rect.height).toBeLessThanOrEqual(viewport.height);

    const focusBeforeEscape = await browser.execute(() => {
      const active = document.activeElement as HTMLElement | null;
      const dialog = document.querySelector<HTMLElement>('[data-testid="object-filter-dialog"]');
      document.documentElement.dataset.r14LastKey = 'none';
      window.addEventListener(
        'keydown',
        (event) => {
          document.documentElement.dataset.r14LastKey = event.key;
        },
        { capture: true, once: true },
      );
      return {
        activeTag: active?.tagName ?? null,
        activeId: active?.id ?? null,
        activeTestId: active?.dataset.testid ?? null,
        dialogHasFocus: active != null && dialog?.contains(active) === true,
        documentHasFocus: document.hasFocus(),
      };
    });
    console.info(`[R14] focus before Escape: ${JSON.stringify(focusBeforeEscape)}`);

    await browser.keys('Escape');
    await browser.pause(100);
    const focusAfterKey = await browser.execute(() => ({
      activeTag: document.activeElement?.tagName ?? null,
      activeId: (document.activeElement as HTMLElement | null)?.id ?? null,
      activeTestId: (document.activeElement as HTMLElement | null)?.dataset.testid ?? null,
      lastKey: document.documentElement.dataset.r14LastKey ?? null,
      dialogOpen: document.querySelector('[data-testid="object-filter-dialog"]') != null,
    }));
    console.info(`[R14] focus after Escape: ${JSON.stringify(focusAfterKey)}`);
    await browser.waitUntil(
      async () => !(await $('[data-testid="object-filter-dialog"]').isDisplayed()),
    );
    const focusAfterEscape = async () =>
      browser.execute(
        () =>
          document.activeElement
            ?.closest<HTMLElement>('[data-conn-item]')
            ?.getAttribute('data-conn-name') ?? null,
      );
    await browser.waitUntil(async () => (await focusAfterEscape()) === E2E_PG_CONN_NAME, {
      timeout: 1000,
      interval: 25,
      timeoutMsg: 'Escape did not restore focus to the saved connection row',
    });
    expect(await readSavedFilter()).toBe(before);
  });

  it('OPS-FILTER-002: 设置 include=e2e_* 与隐藏系统库并保存', async () => {
    await openObjectFilterDialog();
    // 检查框勾选隐藏系统库
    await browser.execute((label: string) => {
      const labels = Array.from(document.querySelectorAll('[role="dialog"] label'));
      const target = labels.find((l) => l.textContent?.includes(label));
      if (target) (target.querySelector('input[type="checkbox"]') as HTMLElement)?.click();
    }, t('objectFilter.hideSystemSchemas'));
    await setInputByPlaceholder(t('objectFilter.includePlaceholder'), 'e2e_*');
    await clickDialogSave();
    // 对话框应关闭
    await browser.waitUntil(
      async () =>
        !(await $(`[role="dialog"]`)
          .isDisplayed()
          .catch(() => false)),
      {
        timeout: 8000,
        timeoutMsg: '保存后对象过滤对话框未关闭',
      },
    );
  });

  it('OPS-FILTER-003: 保存后树只显示命中 include 的表', async () => {
    // 重新连接以应用过滤（或刷新树）
    await closeExtraWindows(mainWindow);
    await connectSeededPgInWorkspace();
    await browser.pause(1500);
    await clickNavigatorRefresh();
    await browser.pause(1500);
    // 条件化轮询（虚拟化树异步加载，固定 pause 后一次性读取会偶发 []）
    const names = await waitVisibleTableNames(
      (n) => n.includes(FT1) && n.includes(FT2) && !n.includes(PLAIN),
      '等待过滤后的 schema 树显示 e2e_ft_* 且排除 plain_table',
    );
    expect(names).toContain(FT1);
    expect(names).toContain(FT2);
    expect(names).not.toContain(PLAIN);
  });

  it('OPS-FILTER-004: 重新打开对话框断言设置持久化回填', async () => {
    await openObjectFilterDialog();
    const includeVal = await dialogInputValue(t('objectFilter.includePlaceholder'));
    expect(includeVal).toBe('e2e_*');
    await browser.execute((cancelLabel: string) => {
      const dialog = document.querySelector('[role="dialog"]');
      const btn = Array.from(dialog?.querySelectorAll('button') ?? []).find((b) =>
        b.textContent?.includes(cancelLabel),
      );
      btn?.click();
    }, t('common.cancel'));
    await browser.pause(400);
  });

  it('OPS-FILTER-005: 清空 include 保存后树恢复', async () => {
    await openObjectFilterDialog();
    await setInputByPlaceholder(t('objectFilter.includePlaceholder'), '');
    await clickDialogSave();
    await browser.waitUntil(
      async () =>
        !(await $(`[role="dialog"]`)
          .isDisplayed()
          .catch(() => false)),
      { timeout: 8000, timeoutMsg: '保存后对象过滤对话框未关闭' },
    );
    await closeExtraWindows(mainWindow);
    await connectSeededPgInWorkspace();
    await browser.pause(1500);
    await clickNavigatorRefresh();
    await browser.pause(1500);
    // 条件化轮询（同 003：一次性读取会偶发 []）
    const names = await waitVisibleTableNames(
      (n) => n.includes(PLAIN),
      '等待清空 include 后 plain_table 恢复显示',
    );
    expect(names).toContain(PLAIN);
  });
});
