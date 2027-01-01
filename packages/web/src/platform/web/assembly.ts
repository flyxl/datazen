/**
 * Web assembly root. Bind the HTTP backend, platform services, browser event
 * channel, and Wapp asset resolver before mounting the shared React app.
 */

import { bindHostEventListener } from '@datazen/driver-sdk';
import {
  createBackendClient,
  setBackendClient,
  setPlatformServices,
  type BackendClient,
  type CursorValue,
} from '@datazen/backend-client';
import {
  configurePlatform,
  configureWappAssetResolver,
  createBlobTablesExporter,
  createBrowserEventChannel,
  inertHostSettingsPort,
  requirePlatform,
  WEB_CAPABILITIES,
  WEB_WAPP_ASSET_RESOLVER,
  type TablePageReader,
} from '@datazen/frontend';
import { createWebBackendTransport, WEB_BACKEND_ID } from './backendTransport';
import { createWebPlatformServices } from './platformServices';
import { createWebWindowRouter } from './windowRouter';
import { createWebAiBindings, type WebAiBindings } from './ai/webAiAssembly';
import { createWebBackupTransfer, type WebBackupTransfer } from './backupTransfer';

export { WEB_CAPABILITY_BINDINGS } from './capabilityBindings';

/** WR-F1 装配产物：AI 三端口（装配期创建一次；测试直接走 `createWebAiBindings`）。 */
export let WEB_AI_BINDINGS: WebAiBindings;

/** WR-F6 装配产物：备份/恢复端口（装配期创建一次；测试直接走 `createWebBackupTransfer`）。 */
export let WEB_BACKUP_TRANSFER: WebBackupTransfer;

/**
 * Rows per `getTableData` page while assembling an export. A short page ends
 * the read (the backend's own paging contract: the caller never derives a
 * boundary, it only stops when the page comes back under the asked size).
 */
export const WEB_EXPORT_PAGE_SIZE = 1000;

/**
 * The export reader over the web facade's `getTableData` (WR-E3). The cursor
 * is the reader's own `{ page, afterKey }` state: page 1 first, then the next
 * page — forwarding the backend's `nextAfterKey` when keyset paging reported
 * one, verbatim (the caller never derives a boundary).
 */
function createWebTablePageReader(client: BackendClient): TablePageReader {
  return async (tableName, cursor, context) => {
    const state = (cursor ?? null) as { page: number; afterKey?: CursorValue[] } | null;
    const page = state?.page ?? 1;
    const result = await client.getTableData({
      context: {
        connectionId: null,
        dbSessionId: context.dbSessionId,
        driverType: context.driverType,
        database: context.database,
        schema: context.schema,
        table: tableName,
      },
      page,
      pageSize: WEB_EXPORT_PAGE_SIZE,
      skipCount: true,
      ...(state?.afterKey ? { afterKey: state.afterKey } : {}),
    });
    const afterKey = result.paging?.nextAfterKey;
    return {
      columns: result.columns.map((column) => column.name),
      rows: result.rows,
      // Short page ⇒ exhausted; a full page continues (with the backend's
      // keyset boundary when it reported one).
      nextCursor:
        result.rows.length < WEB_EXPORT_PAGE_SIZE
          ? null
          : { page: page + 1, ...(afterKey ? { afterKey } : {}) },
    };
  };
}

/** Bind backend + inject ports + bind the host-event rail. Idempotent per boot. */
export function assembleWebPlatform(): void {
  // Kernel binding: the facade over the WebClient transport. Every domain
  // call outside the HTTP route map surfaces as an explicit
  // `CapabilityUnsupported` ApiError (contract §4 ledger / §8 exclusions).
  const transport = createWebBackendTransport();
  const client = createBackendClient(WEB_BACKEND_ID, transport);
  setBackendClient(WEB_BACKEND_ID, client);

  // WR-F1: the AI trio rides the same transport — provider HTTP clients run
  // server-side; the browser holds ports and secret *references* only.
  WEB_AI_BINDINGS = createWebAiBindings(client, transport);

  // WR-F6: backup/restore over the same facade's artifact half — the §6.5
  // uploads envelope lands backup payloads in the server artifact library,
  // the three read modes bring them back, and the Blob halves stay local.
  WEB_BACKUP_TRANSFER = createWebBackupTransfer(client);

  const services = createWebPlatformServices();
  setPlatformServices(services);

  configurePlatform({
    services,
    windows: createWebWindowRouter(),
    // Cross-window events = cross-TAB events in a browser: the shared
    // BroadcastChannel rail (the same one the desktop bundle binds in
    // browser-dev mode).
    events: createBrowserEventChannel(),
    // Form-split F4: the inert host-settings half — extras `{}`, writes are
    // a no-op, the kernel save is the whole write.
    hostSettings: inertHostSettingsPort(),
    // Form-split F5 + WR-E4: the static capability table — sections, updater
    // and version source branch on this, never on a form probe. The table's
    // `false` rows have already acted at assembly time (see
    // `WEB_CAPABILITY_BINDINGS`): updater binds nothing, the version is the
    // build constant, and desktop-only items are structurally absent.
    capabilities: WEB_CAPABILITIES,
    // WR-E3: the export half — the same `exportTables(request)` signature the
    // desktop answers with the Rust-streaming dialog writer, assembled here
    // through paged `getTableData` reads and delivered as a Blob download.
    tablesExporter: createBlobTablesExporter(createWebTablePageReader(client)),
  });

  // Form-split F4 (R8 retirement): driver UI listens to host broadcasts
  // through the EventChannel port via the driver-sdk bridge — the same
  // wiring the desktop assembly performs; the driver layer never imports
  // the host runtime.
  bindHostEventListener((event, handler) =>
    requirePlatform().events.listenCrossWindow(event, handler),
  );

  // WR-F4: the wapp asset service rides the real origin — bind the
  // `/wapps/{id}/…` origin-relative resolver before the first workspace
  // paint. The desktop assembly performs no such binding: its default IS
  // the `datazen://` custom scheme (desktop path unchanged).
  configureWappAssetResolver(WEB_WAPP_ASSET_RESOLVER);
}
