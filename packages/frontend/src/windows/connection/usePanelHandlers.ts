import { useCallback, useEffect, useMemo, useRef, type MouseEvent } from 'react';
import type { DatabaseType } from '../../types';
import { useI18n } from '../../hooks/useI18n';
import type {
  ConnectionOpenTarget,
  ConnectionViewActions,
  CreateTableOpenTarget,
} from '../../lib/connectionViews/types';
import { useSchemaStore } from '../../stores/schemaStore';
import { useTableDataStore } from '../../stores/tableDataStore';
import { useActiveConnectionStore } from '../../stores/activeConnectionStore';
import {
  usePanelStore,
  nextPanelId,
  type SubTabId,
  type TablePanel,
  type ViewPanel,
  type QueryPanel,
  type CreateTablePanel,
  type ErDiagramPanel,
  type ObjectsPanel,
  type PrivilegesPanel,
  type DatabaseObjectPanel,
  type ConnectionContext,
} from '../../stores/panelStore';
import { panelSchema } from '../../stores/panelTypes';
import { capabilitiesForDbSession, relationSchemaFor } from '../../lib/driverCapabilities';
import { showNativeContextMenu } from '../../lib/nativeContextMenu';
import { buildConnectionTabContextMenuItems } from '../../lib/connectionTabContextMenu';
import {
  buildQueryOpenContext,
  type TableContextInput,
  type TableSqlActionKind,
  type TableSqlActionSpec,
} from '../../lib/tableSqlActions';
import { DB_REGISTRY } from '../../lib/databaseTypes';
import { splitPathHierarchyDatabasePin } from '../../lib/queryContextPath';

export interface PanelHandlers {
  handleSelectTable: (
    table: string,
    schema: string | null,
    database: string,
    subTab?: 'data' | 'structure' | 'ddl',
    targetColumn?: string,
    kind?: 'view',
  ) => void;
  handleCreateTable: (target?: CreateTableOpenTarget) => void;
  handleEditTableStructure: (name: string) => void;
  handleOpenStructure: (name: string) => void;
  handleExitStructureEditing: (panelId: string) => void;
  handleOpenErDiagram: ConnectionViewActions['openErDiagram'];
  handleOpenObjects: () => void;
  handleOpenDbObject: (
    kind: 'function' | 'procedure' | 'trigger' | 'sequence' | 'type',
    name: string,
    schema?: string,
    signature?: string,
    targetSchema?: string,
    targetName?: string,
    database?: string,
  ) => void;
  handleOpenPrivileges: () => void;
  handleOpenServerStatus: (ctx?: ConnectionOpenTarget) => void;
  handleOpenProcessList: (ctx?: ConnectionOpenTarget) => void;
  handleNewQuery: (
    initialSql?: string,
    context?: Pick<TableContextInput, 'database' | 'schema'>,
    title?: string,
  ) => boolean;
  handleOpenTableAction: (
    context: TableContextInput,
    action: TableSqlActionKind | TableSqlActionSpec,
  ) => void;
  handleOpenQueryHistory: () => void;
  handleClosePanel: (panelId: string) => Promise<void>;
  handleCloseOtherPanels: (keepPanelId: string) => void;
  handleCloseAllPanels: () => void;
  handleClosePanelsToTheRight: (panelId: string) => void;
  handleClosePanelsToTheLeft: (panelId: string) => void;
  handlePanelTabContextMenu: (panelId: string, e: MouseEvent) => void;
  handleSetSubTab: (panelId: string, subTab: SubTabId) => void;
  handleRefresh: () => void;
}

/**
 * 右键菜单打开「进程列表 / 服务器仪表盘」时，调用方会显式传入被点击的连接 target，
 * 面板据此绑定（connectionId + dbSessionId），不依赖「全局活动连接」，避免 MySQL/PG 串数据。
 * 未传入时（如从已绑定视图内部调用）回退到当前侧栏上下文。
 */
function resolveOpenTarget(
  target: ConnectionOpenTarget | undefined,
  sidebar: ConnectionContext | null,
): ConnectionContext | null {
  // 有显式目标时，以其 connectionId 为准，并从活动连接表中解析当前实时 dbSessionId，
  // 绝不对齐到传入的 target 可能带有的旧 id、也不回落到其它连接的上下文。
  if (target && target.connectionId) {
    const live = useActiveConnectionStore.getState().connections[target.connectionId]?.dbSessionId;
    return {
      connectionId: target.connectionId,
      dbSessionId: live || target.dbSessionId,
      connectionName: target.connectionName,
      databaseType: target.databaseType as DatabaseType,
    };
  }
  return sidebar;
}

export function usePanelHandlers({
  connCtx: sidebarConnCtx,
  showStructureEditor,
  currentDatabase,
  initialDatabase,
  lastTableSchema,
  schemaViews,
  resolveTableSchema,
}: {
  connCtx: ConnectionContext | null;
  showStructureEditor: boolean;
  currentDatabase: string | null;
  initialDatabase: string | undefined;
  lastTableSchema: string | null;
  /** Structural minimum over `TableInfo`; `schema` follows it (`| null`), and both
   *  readers below already null-coalesce rather than testing `undefined`. */
  schemaViews: { name: string; schema?: string | null }[];
  /**
   * Resolves a relation's own schema from the loaded tree. The ER diagram is
   * opened from the tree context menu with a table name, and `schemaViews`
   * only covers views, so tables need this to inherit their namespace.
   */
  resolveTableSchema?: (table: string) => string | null;
}): PanelHandlers {
  const { t } = useI18n();

  const connCtxRef = useRef(sidebarConnCtx);
  connCtxRef.current = sidebarConnCtx;

  const addPanel = usePanelStore((s) => s.addPanel);
  const removePanel = usePanelStore((s) => s.removePanel);
  const storeUpdatePanel = usePanelStore((s) => s.updatePanel);
  const setActivePanel = usePanelStore((s) => s.setActivePanel);
  const updateSql = usePanelStore((s) => s.updateSql);

  const loadForConnection = useSchemaStore((s) => s.loadForConnection);
  const loadTables = useSchemaStore((s) => s.loadTables);

  const allPanels = usePanelStore((s) => s.panels);
  const activePanelId = usePanelStore((s) => s.activePanelId);
  const connPanels = useMemo(
    () =>
      sidebarConnCtx ? allPanels.filter((p) => p.connectionId === sidebarConnCtx.connectionId) : [],
    [allPanels, sidebarConnCtx?.connectionId],
  );

  const handleSelectTable = useCallback(
    (
      table: string,
      schema: string | null,
      database: string,
      subTab?: 'data' | 'structure' | 'ddl',
      targetColumn?: string,
      kind?: 'view',
    ) => {
      // Use connCtxRef instead of the closure-captured sidebarConnCtx to avoid
      // a stale-null race: when handleSelectConnection triggers a tab switch,
      // ContentView remounts and sidebarConnCtx may transiently be null in the
      // closure even though the ref has already been updated to the live value.
      const ctx = connCtxRef.current;
      if (!ctx) return;
      const currentPanels = usePanelStore
        .getState()
        .panels.filter((p) => p.connectionId === ctx.connectionId);
      const meta = DB_REGISTRY[ctx.databaseType];
      const normalizedSchema =
        meta?.namespaceEnsure === 'path-hierarchy'
          ? null
          : relationSchemaFor(capabilitiesForDbSession(ctx.dbSessionId), schema);
      const isView =
        kind === 'view' ||
        schemaViews.some(
          (v) => v.name === table && (normalizedSchema == null || v.schema === normalizedSchema),
        );
      if (isView) {
        const existing = currentPanels.find(
          (p) =>
            p.type === 'view' &&
            p.viewName === table &&
            p.database === database &&
            // A caller that knows the schema must not land on another
            // schema's tab (DBR-03: same-name relations across schemas); a
            // caller without schema knowledge keeps the legacy match.
            (normalizedSchema == null || p.viewSchema === normalizedSchema),
        );
        if (existing) {
          if (subTab) {
            usePanelStore.getState().updatePanel(existing.id, { subTab });
          }
          setActivePanel(existing.id);
          return;
        }
        const panel: ViewPanel = {
          ...ctx,
          type: 'view',
          id: nextPanelId('view'),
          viewName: table,
          database,
          viewSchema: normalizedSchema,
          subTab: subTab ?? 'data',
        };
        addPanel(panel);
        return;
      }
      const existing = currentPanels.find(
        (p) =>
          p.type === 'table' &&
          p.tableName === table &&
          p.database === database &&
          // Same rule as the view branch above: an explicit schema never
          // reuses another schema's tab (DBR-03 — the value search's
          // "open and locate" must not cross schemas); a null schema (the
          // caller does not know) keeps the legacy name+database match.
          (normalizedSchema == null || p.tableSchema === normalizedSchema),
      );
      if (existing) {
        if (subTab) {
          usePanelStore.getState().updatePanel(existing.id, {
            subTab,
            targetColumn,
          });
        }
        setActivePanel(existing.id);
        return;
      }
      const panel: TablePanel = {
        ...ctx,
        type: 'table',
        id: nextPanelId('tbl'),
        tableName: table,
        database,
        tableSchema: normalizedSchema,
        subTab: subTab ?? 'data',
        targetColumn,
      };
      addPanel(panel);
    },
    [sidebarConnCtx, schemaViews, addPanel, setActivePanel],
  );

  const handleCreateTable = useCallback(
    (target?: CreateTableOpenTarget) => {
      if (
        target &&
        useActiveConnectionStore.getState().connections[target.connectionId]?.dbSessionId !==
          target.dbSessionId
      ) {
        return;
      }
      const connection = resolveOpenTarget(target, sidebarConnCtx);
      if (!connection) return;
      const database = target?.database ?? currentDatabase ?? initialDatabase ?? '';
      const tableSchema = target ? target.schema : (lastTableSchema ?? null);
      const existing = usePanelStore
        .getState()
        .panels.find(
          (panel) =>
            panel.type === 'create-table' &&
            panel.dbSessionId === connection.dbSessionId &&
            panel.database === database &&
            panel.tableSchema === tableSchema,
        );
      if (existing) {
        setActivePanel(existing.id);
        return;
      }
      const panel: CreateTablePanel = {
        ...connection,
        type: 'create-table',
        id: nextPanelId('new-tbl'),
        database,
        tableSchema,
      };
      addPanel(panel);
    },
    [sidebarConnCtx, addPanel, setActivePanel, currentDatabase, initialDatabase, lastTableSchema],
  );

  const handleEditTableStructure = useCallback(
    (name: string) => {
      if (!sidebarConnCtx) return;
      const existing = connPanels.find((p) => p.type === 'table' && p.tableName === name);
      if (existing) {
        setActivePanel(existing.id);
        storeUpdatePanel(existing.id, { subTab: 'structure', structureEditing: true });
        return;
      }
      const panel: TablePanel = {
        ...sidebarConnCtx,
        type: 'table',
        id: nextPanelId('tbl'),
        tableName: name,
        database: currentDatabase ?? initialDatabase ?? '',
        tableSchema: null,
        subTab: 'structure',
        structureEditing: true,
      };
      addPanel(panel);
    },
    [sidebarConnCtx, connPanels, addPanel, setActivePanel, storeUpdatePanel],
  );

  const handleOpenStructure = useCallback(
    (name: string) => {
      if (!sidebarConnCtx) return;
      if (showStructureEditor) {
        handleEditTableStructure(name);
        return;
      }
      const existing = connPanels.find((p) => p.type === 'table' && p.tableName === name);
      if (existing) {
        setActivePanel(existing.id);
        storeUpdatePanel(existing.id, { subTab: 'structure' });
        return;
      }
      const panel: TablePanel = {
        ...sidebarConnCtx,
        type: 'table',
        id: nextPanelId('tbl'),
        tableName: name,
        database: currentDatabase ?? initialDatabase ?? '',
        tableSchema: null,
        subTab: 'structure',
      };
      addPanel(panel);
    },
    [
      sidebarConnCtx,
      showStructureEditor,
      handleEditTableStructure,
      connPanels,
      addPanel,
      setActivePanel,
      storeUpdatePanel,
    ],
  );

  const handleExitStructureEditing = useCallback(
    (panelId: string) => {
      storeUpdatePanel(panelId, { structureEditing: false });
    },
    [storeUpdatePanel],
  );

  const handleOpenErDiagram = useCallback(
    (
      focus?: string,
      targetDatabase?: string,
      target?: ConnectionOpenTarget & { schema: string },
    ) => {
      if (
        target &&
        useActiveConnectionStore.getState().connections[target.connectionId]?.dbSessionId !==
          target.dbSessionId
      ) {
        return;
      }
      const connection = resolveOpenTarget(target, sidebarConnCtx);
      if (!connection) return;
      // Target database: an explicit argument (tree context menu) wins; a bare
      // invocation (toolbar) follows the current selection.
      const erDatabase = targetDatabase ?? currentDatabase ?? initialDatabase ?? undefined;
      // "Current panel" semantics: the diagram is database-wide, so it inherits
      // the schema of the panel the user is looking at rather than the
      // connection default. Focusing a relation wins over the active panel.
      const active = connPanels.find((p) => p.id === activePanelId) ?? null;
      const focused = focus
        ? (resolveTableSchema?.(focus) ?? schemaViews.find((v) => v.name === focus)?.schema ?? null)
        : null;
      const schema = target?.schema ?? focused ?? panelSchema(active);
      const existing = target
        ? usePanelStore
            .getState()
            .panels.find((p) => p.type === 'er-diagram' && p.dbSessionId === connection.dbSessionId)
        : connPanels.find((p) => p.type === 'er-diagram');
      if (existing) {
        // Reuse rule: an explicit target or a bare (focus-less) invocation
        // re-binds the tab; a focus-only call from inside the diagram keeps
        // the diagram's own database.
        const rebind = (targetDatabase !== undefined || !focus) && erDatabase !== undefined;
        storeUpdatePanel(existing.id, {
          ...(focus || target ? { focusTable: focus } : {}),
          ...(rebind ? { database: erDatabase } : {}),
          schema,
        });
        setActivePanel(existing.id);
        return;
      }
      const panel: ErDiagramPanel = {
        ...connection,
        type: 'er-diagram',
        id: nextPanelId('er'),
        // Bind the target database for the tab's lifetime, the same way query and
        // table panels do. Reading the session-wide `currentDatabase` at render
        // time made the diagram silently follow whichever tab was last active.
        database: erDatabase,
        focusTable: focus,
        schema,
      };
      addPanel(panel);
    },
    [
      sidebarConnCtx,
      connPanels,
      activePanelId,
      schemaViews,
      resolveTableSchema,
      addPanel,
      setActivePanel,
      storeUpdatePanel,
      currentDatabase,
      initialDatabase,
    ],
  );

  const handleOpenObjects = useCallback(() => {
    if (!sidebarConnCtx) return;
    const existing = connPanels.find((p) => p.type === 'objects');
    if (existing) {
      setActivePanel(existing.id);
      return;
    }
    const panel: ObjectsPanel = { ...sidebarConnCtx, type: 'objects', id: nextPanelId('obj') };
    addPanel(panel);
  }, [sidebarConnCtx, connPanels, addPanel, setActivePanel]);

  const handleOpenDbObject = useCallback(
    (
      kind: 'function' | 'procedure' | 'trigger' | 'sequence' | 'type',
      name: string,
      schema?: string,
      signature?: string,
      targetSchema?: string,
      targetName?: string,
      database?: string,
    ) => {
      if (!sidebarConnCtx) return;
      const targetDatabase = database ?? currentDatabase ?? initialDatabase ?? '';
      const existing = connPanels.find(
        (p) =>
          p.type === 'db-object' &&
          (p as DatabaseObjectPanel).objectName === name &&
          (p as DatabaseObjectPanel).objectKind === kind &&
          (p as DatabaseObjectPanel).objectSchema === (schema ?? null) &&
          (p as DatabaseObjectPanel).objectSignature === (signature ?? null) &&
          (p as DatabaseObjectPanel).objectTargetSchema === (targetSchema ?? null) &&
          (p as DatabaseObjectPanel).objectTargetName === (targetName ?? null) &&
          (p as DatabaseObjectPanel).objectDatabase === targetDatabase,
      );
      if (existing) {
        setActivePanel(existing.id);
        return;
      }
      const panel: DatabaseObjectPanel = {
        ...sidebarConnCtx,
        type: 'db-object',
        id: nextPanelId('dbobj'),
        objectKind: kind,
        objectName: name,
        objectSchema: schema ?? null,
        objectDatabase: targetDatabase,
        objectSignature: signature ?? null,
        objectTargetSchema: targetSchema ?? null,
        objectTargetName: targetName ?? null,
      };
      addPanel(panel);
    },
    [sidebarConnCtx, connPanels, currentDatabase, initialDatabase, addPanel, setActivePanel],
  );

  const handleOpenPrivileges = useCallback(() => {
    if (!sidebarConnCtx) return;
    const existing = connPanels.find((p) => p.type === 'privileges');
    if (existing) {
      setActivePanel(existing.id);
      return;
    }
    const panel: PrivilegesPanel = {
      ...sidebarConnCtx,
      type: 'privileges',
      id: nextPanelId('priv'),
    };
    addPanel(panel);
  }, [sidebarConnCtx, connPanels, addPanel, setActivePanel]);

  const handleOpenServerStatus = useCallback(
    (target?: ConnectionOpenTarget) => {
      const ctx = resolveOpenTarget(target, sidebarConnCtx);
      if (!ctx) return;
      const all = usePanelStore.getState().panels;
      // 每个连接的服务器仪表盘面板唯一，按 connectionId 绑定，绝不复用其它连接的面板。
      const existing = all.find(
        (p) => p.type === 'server-status' && p.connectionId === ctx.connectionId,
      );
      if (existing) {
        setActivePanel(existing.id);
        return;
      }
      addPanel({ ...ctx, type: 'server-status', id: nextPanelId('status') });
    },
    [sidebarConnCtx, addPanel, setActivePanel],
  );

  const handleOpenProcessList = useCallback(
    (target?: ConnectionOpenTarget) => {
      const ctx = resolveOpenTarget(target, sidebarConnCtx);
      if (!ctx) return;
      const all = usePanelStore.getState().panels;
      const existing = all.find(
        (p) => p.type === 'processes' && p.connectionId === ctx.connectionId,
      );
      if (existing) {
        setActivePanel(existing.id);
        return;
      }
      addPanel({ ...ctx, type: 'processes', id: nextPanelId('proc') });
    },
    [sidebarConnCtx, addPanel, setActivePanel],
  );

  const handleNewQuery = useCallback(
    (
      initialSql?: string,
      target?: Pick<TableContextInput, 'database' | 'schema'>,
      title?: string,
    ): boolean => {
      if (!sidebarConnCtx) return false;
      const panelId = nextPanelId('qry');
      const meta = DB_REGISTRY[sidebarConnCtx.databaseType];
      const isPathHierarchy = meta?.namespaceEnsure === 'path-hierarchy';

      // Bind the database to this query tab *at creation time*. The tab then
      // carries its own immutable database target (what the user picks in this
      // tab's database dropdown) so re-execution and tab restoration use that
      // bound database rather than the session-wide, shared `currentDatabase`,
      // which other tabs or a Settings round-trip can change out from under it.
      // The `currentDatabase` prop mirrors the ACTIVE panel only: from the
      // workspace home there is no active panel, so it reads null even when
      // the session entry already carries the user's last picked database
      // (navigator toggleDb pins it). Fall back to the per-session entry so a
      // tab opened from the home quick action inherits the session pointer
      // instead of binding '' (which then shadows the pointer in the tab's
      // QueryPanel — `database ?? currentDatabase` keeps the empty string).
      const sessionCurrentDatabase =
        useSchemaStore
          .getState()
          .schemas.get(sidebarConnCtx.dbSessionId)
          ?.currentDatabase?.trim() || null;
      const rawDatabase =
        target?.database?.trim() || currentDatabase?.trim() || sessionCurrentDatabase || undefined;
      let boundDatabase = rawDatabase;
      let namespacePath: string[] | undefined;
      if (isPathHierarchy && rawDatabase) {
        const split = splitPathHierarchyDatabasePin(rawDatabase);
        boundDatabase = split.root || undefined;
        // Bind the *whole* path hierarchy (root + catalog/schema) to the tab.
        // The panel's `namespacePath` mirrors the selector path exactly — root
        // first — so restoration reuses the complete selection, not just the
        // first level.
        namespacePath = [split.root, ...split.namespacePath].filter(
          (segment): segment is string => !!segment,
        );
      }

      const db = rawDatabase ?? initialDatabase ?? '';
      const panel: QueryPanel = {
        ...sidebarConnCtx,
        type: 'query',
        id: panelId,
        title:
          title?.trim() ||
          (db ? `${sidebarConnCtx.connectionName}@${db}` : sidebarConnCtx.connectionName),
        database: boundDatabase ?? '',
        schema: target?.schema?.trim() || null,
        namespacePath,
      };
      addPanel(panel);
      if (initialSql) updateSql(panelId, initialSql);
      return true;
    },
    [sidebarConnCtx, currentDatabase, initialDatabase, addPanel, updateSql],
  );

  const handleOpenTableAction = useCallback(
    (input: TableContextInput, action: TableSqlActionKind | TableSqlActionSpec) => {
      if (!sidebarConnCtx || input.connectionId !== sidebarConnCtx.connectionId) return;
      // A bare kind keeps the exact `{ kind, source }` context the action always
      // built; a full spec (DB-16's "Edit in SQL" template) keeps its own
      // initialSql and focus.
      const spec: TableSqlActionSpec =
        typeof action === 'string'
          ? { kind: action, source: 'table-action' }
          : { source: 'table-action', ...action };
      const context = buildQueryOpenContext(input, spec);
      if (context.action === 'openData') {
        handleSelectTable(context.tableName, context.schema, context.database);
        return;
      }
      handleNewQuery(context.initialSql, context);
    },
    [handleNewQuery, handleSelectTable, sidebarConnCtx],
  );

  const handleOpenQueryHistory = useCallback(() => {
    if (!sidebarConnCtx) return;
    const existing = connPanels.find((p) => p.type === 'query');
    if (existing) {
      setActivePanel(existing.id);
    } else {
      handleNewQuery();
    }
    void usePanelStore.getState().openQueryHistory(sidebarConnCtx.connectionId);
  }, [sidebarConnCtx, connPanels, setActivePanel, handleNewQuery]);

  // Consume pending query-history intent set by the navigator context menu
  // when the connection was not yet open at click time.
  useEffect(() => {
    const pendingId = usePanelStore.getState().pendingQueryHistoryConnectionId;
    if (!pendingId || !sidebarConnCtx || sidebarConnCtx.connectionId !== pendingId) return;
    usePanelStore.getState().setPendingQueryHistory(null);
    handleOpenQueryHistory();
  }, [sidebarConnCtx, handleOpenQueryHistory]);

  // Consume pending history query intent set by clicking history queries or global history dialog
  // when the connection was not yet open at click time.
  useEffect(() => {
    const pending = usePanelStore.getState().pendingHistoryQuery;
    if (!pending || !sidebarConnCtx || sidebarConnCtx.connectionId !== pending.connectionId) return;
    usePanelStore.getState().setPendingHistoryQuery(null);
    handleNewQuery(pending.sql, {
      database: pending.database || '',
      schema: pending.schema ?? null,
    });
  }, [sidebarConnCtx, handleNewQuery]);

  const handleClosePanel = useCallback((panelId: string) => removePanel(panelId), [removePanel]);

  const handleCloseOtherPanels = useCallback((keepPanelId: string) => {
    usePanelStore.getState().closeOtherPanels(keepPanelId);
  }, []);

  const handleCloseAllPanels = useCallback(() => {
    usePanelStore.getState().closeAllPanels();
  }, []);

  const handleClosePanelsToTheRight = useCallback((panelId: string) => {
    usePanelStore.getState().closePanelsToTheRight(panelId);
  }, []);

  const handleClosePanelsToTheLeft = useCallback((panelId: string) => {
    usePanelStore.getState().closePanelsToTheLeft(panelId);
  }, []);

  const handlePanelTabContextMenu = useCallback(
    (panelId: string, e: MouseEvent) => {
      e.preventDefault();
      e.stopPropagation();
      const panels = usePanelStore.getState().panels;
      const idx = panels.findIndex((p) => p.id === panelId);
      void showNativeContextMenu(
        buildConnectionTabContextMenuItems({
          labels: {
            close: t('connWin.closeTab'),
            closeOthers: t('connWin.closeOtherTabs'),
            closeAll: t('connWin.closeAllTabs'),
            closeToTheRight: t('connWin.closeTabsToRight'),
            closeToTheLeft: t('connWin.closeTabsToLeft'),
          },
          handlers: {
            onClose: () => handleClosePanel(panelId),
            onCloseOthers: () => handleCloseOtherPanels(panelId),
            onCloseAll: handleCloseAllPanels,
            onCloseToTheRight: () => handleClosePanelsToTheRight(panelId),
            onCloseToTheLeft: () => handleClosePanelsToTheLeft(panelId),
          },
          onlyOneTab: panels.length <= 1,
          hasTabsToRight: idx >= 0 && idx < panels.length - 1,
          hasTabsToLeft: idx > 0,
        }),
        { x: e.clientX, y: e.clientY },
      );
    },
    [
      t,
      handleClosePanel,
      handleCloseOtherPanels,
      handleCloseAllPanels,
      handleClosePanelsToTheRight,
      handleClosePanelsToTheLeft,
    ],
  );

  const handleSetSubTab = useCallback(
    (panelId: string, subTab: SubTabId) => {
      const p = usePanelStore.getState().panels.find((panel) => panel.id === panelId);
      if (!p) return;
      if (p.type === 'table') {
        storeUpdatePanel(panelId, {
          subTab,
          structureEditing: subTab === 'structure' ? (p as TablePanel).structureEditing : false,
        });
      } else if (p.type === 'view') {
        storeUpdatePanel(panelId, { subTab });
      }
    },
    [storeUpdatePanel],
  );

  const handleRefresh = useCallback(() => {
    if (!sidebarConnCtx?.dbSessionId) return;
    useTableDataStore.getState().invalidateCachedData(sidebarConnCtx.dbSessionId);
    if (currentDatabase) {
      void loadTables(currentDatabase, sidebarConnCtx.dbSessionId);
    } else {
      void loadForConnection(sidebarConnCtx.dbSessionId, {
        databaseType: sidebarConnCtx.databaseType,
      });
    }
  }, [sidebarConnCtx, currentDatabase, loadTables, loadForConnection]);

  return {
    handleSelectTable,
    handleCreateTable,
    handleEditTableStructure,
    handleOpenStructure,
    handleExitStructureEditing,
    handleOpenErDiagram,
    handleOpenObjects,
    handleOpenDbObject,
    handleOpenPrivileges,
    handleOpenServerStatus,
    handleOpenProcessList,
    handleNewQuery,
    handleOpenTableAction,
    handleOpenQueryHistory,
    handleClosePanel,
    handleCloseOtherPanels,
    handleCloseAllPanels,
    handleClosePanelsToTheRight,
    handleClosePanelsToTheLeft,
    handlePanelTabContextMenu,
    handleSetSubTab,
    handleRefresh,
  };
}
