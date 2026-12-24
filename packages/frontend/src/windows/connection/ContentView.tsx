import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type MutableRefObject,
} from 'react';
import { useI18n } from '../../hooks/useI18n';
import { useValuePresentationSnapshot } from '../../hooks/useValuePresentationSnapshot';
import { useKeyboardShortcuts } from '../../hooks/useKeyboardShortcuts';
import { useSchemaStore, useConnectionSchemaField } from '../../stores/schemaStore';
import { useTableDataStore } from '../../stores/tableDataStore';
import { useSettingsStore } from '../../stores/settingsStore';
import { useConnectionStore } from '../../stores/connectionStore';
import {
  paneKey,
  resolveFocusedPaneId,
  usePanelStore,
  type ViewPanel,
} from '../../stores/panelStore';
import { DB_REGISTRY } from '../../lib/databaseTypes';
import { ContentToolbar } from './ContentToolbar';
import { PanelTabBar } from './PanelTabBar';
import { ContentStatusBar } from './ContentStatusBar';
import { PanelContentRenderer } from './PanelContentRenderer';
import { useQueryBuilderContribution } from './query/useQueryBuilderContribution';
import { usePanelHandlers } from './usePanelHandlers';
import { useConnectionContextMenu } from './useConnectionContextMenu';
import { useAdminDialogState } from './useAdminDialogState';
import { useConnectionWorkspaceMeta } from './useConnectionWorkspaceMeta';
import { useKvWorkspaceSlots } from './useKvWorkspaceSlots';
import { useKvSlotActions } from './useKvSlotActions';
import { pruneKvSlotStates } from '../../lib/kvSlotState';
import { ContentViewDialogs } from './ContentViewDialogs';
import { ContentViewDrawers } from './ContentViewDrawers';
import { requestQueryRun } from '../../stores/queryRunRequestStore';
import { isSqlCodeBlock } from '../../lib/aiMessageBlocks';
import { ConnectionWorkspaceHome } from './ConnectionWorkspaceHome';
import { openHistoryQuery } from './openHistoryQuery';
import { openNewConnectionDialog } from '../../lib/windowManager';
import { openConnectionShareDialog } from '../../lib/connectionShare';
import { getActionShortcut, toShortcutHookFormat } from '../../lib/keymap';
import type {
  ConnectionViewActions,
  NodeContextMenuPayload,
} from '../../lib/connectionViews/types';
import type { ColumnSchema, DatabaseType } from '../../types';
import type { SchemaTreeNodeContextMenuPayload } from '../../lib/schemaTreeContextMenu';
import type { AiChatDraftRequest, ContentViewCallbacks } from './query/aiDraftBridge';

const NO_COLUMNS: ColumnSchema[] = [];
const NO_ROWS: Record<string, unknown>[] = [];
const NO_SELECTION: Set<number> = new Set();

export interface ContentViewProps {
  selectTableRef?: MutableRefObject<
    ((table: string, schema: string | null, database: string, kind?: 'view') => void) | undefined
  >;
  nodeContextMenuRef?: MutableRefObject<((payload: NodeContextMenuPayload) => void) | undefined>;
  actionsRef?: MutableRefObject<ConnectionViewActions | undefined>;
  onSelectConnection?: (connectionId: string) => void;
  /**
   * Bind the workspace to a KV driver's logical database.
   *
   * This is `ConnectionPage`'s `handleSelectKvDb` — the very callback the
   * navigation tree already calls — threaded down (not re-implemented) so the
   * driver context bar's db selector reaches the same single
   * activate-or-open implementation. It is handed to {@link useKvSlotActions} as
   * `onSelectDatabase`, with the connection supplied here because only this
   * layer knows which one the active panel belongs to.
   */
  onSelectKvDb?: (
    connectionId: string,
    dbName: string,
    pendingAction?: import('../../stores/panelStore').RedisPendingAction,
  ) => void;
}

export function ContentView({
  selectTableRef,
  nodeContextMenuRef,
  actionsRef,
  onSelectConnection,
  onSelectKvDb,
}: ContentViewProps) {
  const { t } = useI18n();
  const { contribution: queryBuilder } = useQueryBuilderContribution();
  const safeMode = useSettingsStore((s) => s.settings.safeMode);
  // Value presentation (issue-32 T06): the stored snapshot threads through
  // to the drawers' DetailPanel; the grid next to it gets the same snapshot
  // from PanelContentRenderer, so cell and aside stay consistent.
  const presentationSnapshot = useValuePresentationSnapshot();

  const allPanels = usePanelStore((s) => s.panels);
  const activePanelId = usePanelStore((s) => s.activePanelId);
  const setActivePanel = usePanelStore((s) => s.setActivePanel);
  const storeUpdatePanel = usePanelStore((s) => s.updatePanel);
  // Pane that editor actions of the tab on screen route to; `null` = that tab
  // has not been split. This mirror is derived per tab by the store
  // (`focusedPaneIdByPanel[activePanelId]`, written only by `syncPaneFocus`),
  // so the pane handed to a panel is always one of *its* panes and never a
  // sibling tab's — see `paneFocusScope.tester.test.ts`.
  const focusedPaneId = usePanelStore((s) => s.focusedPaneId);

  const activePanel = allPanels.find((p) => p.id === activePanelId) ?? null;

  // The editor session an AI chat run may claim: the active query pane's
  // stable owner id. `undefined` for non-query tabs (nothing to share).
  const editorSessionId = useMemo(
    () =>
      activePanel?.type === 'query'
        ? paneKey(activePanel.id, resolveFocusedPaneId(focusedPaneId))
        : undefined,
    [activePanel, focusedPaneId],
  );

  const savedConnections = useConnectionStore((s) => s.connections);
  const currentDatabase = useConnectionSchemaField(
    activePanel?.dbSessionId ?? '',
    'currentDatabase',
  );
  const schemaTables = useConnectionSchemaField(activePanel?.dbSessionId ?? '', 'tables');
  const schemaViews = useConnectionSchemaField(activePanel?.dbSessionId ?? '', 'views');
  const loadForConnection = useSchemaStore((s) => s.loadForConnection);

  const isTablePanel = activePanel?.type === 'table' || activePanel?.type === 'view';
  const tableSlice = useTableDataStore((s) =>
    isTablePanel && activePanelId ? s.byPanel.get(activePanelId) : undefined,
  );
  const tableColumns = tableSlice?.columns ?? NO_COLUMNS;
  const tableRows = tableSlice?.rows ?? NO_ROWS;
  const totalRows = tableSlice?.totalRows ?? 0;
  /** How much the row count may be trusted: exact, estimated or unavailable. */
  const totalRowsKind = tableSlice?.totalRowsKind ?? 'exact';
  const selectedRows = tableSlice?.selectedRows ?? NO_SELECTION;
  const tableName =
    activePanel?.type === 'table'
      ? activePanel.tableName
      : activePanel?.type === 'view'
        ? (activePanel as ViewPanel).viewName
        : undefined;

  const {
    sidebarConnCtx,
    initialDatabase,
    databaseType,
    dbSessionId,
    connectionName,
    hasSavedConnections,
    showStructureEditor,
    exportScope,
    batchExportSupported,
    showNewQuery,
    showNewTable,
    showErDiagramToolbar,
    showObjectsToolbar,
    connectingEntry,
    connectingName,
    connectingDbType,
    recentPanels,
    statusDatabase,
    isKvPanel,
    connectionId,
  } = useConnectionWorkspaceMeta(activePanel);

  const canShowConnectedHome =
    !isKvPanel &&
    !!sidebarConnCtx &&
    recentPanels.length > 0 &&
    (!activePanel || activePanel.connectionId === sidebarConnCtx.connectionId);

  const [aiChatOpen, setAiChatOpen] = useState(false);
  // ── S3-B2: AI draft bridge ──────────────────────────────────────────────
  const pendingDraftRef = useRef<AiChatDraftRequest | null>(null);
  const [pendingDraftRequest, setPendingDraftRequest] = useState<AiChatDraftRequest | null>(null);

  const openAiChatDraft = useCallback((request: AiChatDraftRequest) => {
    pendingDraftRef.current = request;
    setPendingDraftRequest(request);
    setAiChatOpen(true);
  }, []);

  const handleDraftConsumed = useCallback((requestId: string) => {
    if (pendingDraftRef.current?.requestId === requestId) {
      pendingDraftRef.current = null;
      setPendingDraftRequest(null);
    }
  }, []);

  const navigatorConnectionId = sidebarConnCtx?.connectionId ?? connectionId;
  const {
    createDbOpen,
    setCreateDbOpen,
    closeCreateDb,
    createSchemaOpen,
    openCreateSchema,
    closeCreateSchema,
    createUserOpen,
    setCreateUserOpen,
    closeCreateUser,
  } = useAdminDialogState(navigatorConnectionId);
  const [exportOpen, setExportOpen] = useState(false);
  const [importOpen, setImportOpen] = useState(false);
  const [exportTableName, setExportTableName] = useState<string | null>(null);
  const [importTableName, setImportTableName] = useState<string | null>(null);
  const [importSchema, setImportSchema] = useState<string | null>(null);
  const [importDatabase, setImportDatabase] = useState<string | null>(null);
  const [batchExportOpen, setBatchExportOpen] = useState(false);
  const [batchExportInitialSelected, setBatchExportInitialSelected] = useState<string[]>([]);
  const [lastTableSchema, setLastTableSchema] = useState<string | null>(null);
  const [sqlFileDialogOpen, setSqlFileDialogOpen] = useState(false);
  const [detailOpen, setDetailOpen] = useState(false);

  const detailPanelApplicable =
    activePanel != null &&
    (activePanel.type !== 'table' || activePanel.subTab === 'data') &&
    (activePanel.type !== 'view' || (activePanel as ViewPanel).subTab === 'data');

  const closeDetail = useCallback(() => setDetailOpen(false), []);

  // The schema of a relation, for per-table metadata reads. Never falls back to
  // `currentDatabase`: that is a *database*, and a schema-aware driver would
  // resolve the table in the wrong namespace while a schema-less driver would
  // reject the argument outright. `null` means "let the host/driver decide".
  const resolveTableSchema = useCallback(
    (table: string): string | null => {
      const hit = [...schemaTables, ...schemaViews].find((tbl) => tbl.name === table);
      return hit?.schema ?? null;
    },
    [schemaTables, schemaViews],
  );

  const schemaTreeDbSessionId = sidebarConnCtx?.dbSessionId ?? dbSessionId;
  const schemaTreeDatabaseType = sidebarConnCtx?.databaseType ?? databaseType;

  useEffect(() => {
    if (!schemaTreeDbSessionId || !schemaTreeDatabaseType) return;
    const meta = DB_REGISTRY[schemaTreeDatabaseType];
    void loadForConnection(schemaTreeDbSessionId, {
      preferredDatabase: initialDatabase,
      skipLoadTables: Boolean(meta?.hasMultiDatabase) && !initialDatabase?.trim(),
      databaseType: schemaTreeDatabaseType,
    });
  }, [schemaTreeDbSessionId, schemaTreeDatabaseType, initialDatabase, loadForConnection]);

  // The visual builder belongs to the query panel that opened it, so it is torn
  // down when that panel is closed — not when the component unmounts, because
  // switching tabs unmounts the inactive panel and its canvas must survive that.
  const knownPanelIdsRef = useRef<Set<string>>(new Set());
  useEffect(() => {
    const liveIds = new Set(allPanels.map((p) => p.id));
    for (const id of knownPanelIdsRef.current) {
      if (!liveIds.has(id)) queryBuilder?.destroyFor(id);
    }
    knownPanelIdsRef.current = liveIds;
  }, [allPanels, queryBuilder]);

  // Table-data slices live and die with their panel; prune the ones left behind
  // when a tab (or a whole connection) closes.
  useEffect(() => {
    const store = useTableDataStore.getState();
    const liveIds = new Set(allPanels.map((p) => p.id));
    for (const panelId of store.byPanel.keys()) {
      if (!liveIds.has(panelId)) store.removePanel(panelId);
    }
    pruneKvSlotStates(liveIds);
  }, [allPanels]);

  // Keep the session-level `currentDatabase` aligned with the ACTIVE panel's
  // bound database. Without this, loadForConnection/schema-tree defaults can
  // re-pin it to the first database on a reload (e.g. Settings round-trip)
  // while the active query tab is still targeting another database — the store
  // drifts even though the panel itself is correct. Driving it from the panel
  // also makes switching tabs instantly reflect the selected tab's database.
  const activePanelBoundDatabase = (activePanel as { database?: string } | null)?.database;
  useEffect(() => {
    if (!activePanel?.dbSessionId || !activePanelBoundDatabase?.trim()) return;
    useSchemaStore.getState().setCurrentDatabase(activePanelBoundDatabase, activePanel.dbSessionId);
  }, [activePanel?.id, activePanel?.dbSessionId, activePanelBoundDatabase]);

  const handlers = usePanelHandlers({
    connCtx: sidebarConnCtx,
    showStructureEditor,
    currentDatabase,
    initialDatabase,
    lastTableSchema,
    schemaViews,
    resolveTableSchema,
  });

  // Chat code actions create/run SQL in the active query tab. The database and
  // schema come from the active panel (falls back to the session selection), so
  // a query opened from a table keeps that table's namespace.
  const chatQueryTarget = useMemo(() => {
    const panel = activePanel as {
      database?: string | null;
      schema?: string | null;
      tableSchema?: string | null;
      viewSchema?: string | null;
    } | null;
    const schema =
      activePanel?.type === 'query'
        ? activePanel.schema
        : activePanel?.type === 'table'
          ? activePanel.tableSchema
          : activePanel?.type === 'view'
            ? activePanel.viewSchema
            : lastTableSchema;
    return {
      database: panel?.database ?? currentDatabase ?? '',
      schema: schema ?? null,
    };
  }, [activePanel, currentDatabase, lastTableSchema]);

  const handleNewQueryFromChat = useCallback(
    (code: string) => {
      handlers.handleNewQuery(code, chatQueryTarget);
    },
    [handlers, chatQueryTarget],
  );

  const handleRunCodeFromChat = useCallback(
    (code: string, language: string) => {
      if (!isSqlCodeBlock(language, code)) return;
      const state = usePanelStore.getState();
      const current = state.panels.find((panel) => panel.id === state.activePanelId);
      if (current?.type === 'query') {
        state.updateSql(current.id, code);
        requestQueryRun(current.id, code);
        return;
      }

      // No query tab on screen: create one with the code and queue the run.
      const before = new Set(state.panels.map((panel) => panel.id));
      if (!handlers.handleNewQuery(code, chatQueryTarget)) return;
      const created = usePanelStore
        .getState()
        .panels.find((panel) => panel.type === 'query' && !before.has(panel.id));
      if (created) requestQueryRun(created.id, code);
    },
    [handlers, chatQueryTarget],
  );

  // The single KV action dispatcher sits on this side of the boundary: a context
  // bar asks, the host decides (and ignores what it cannot do). See useKvSlotActions.
  //
  // `selectDatabase` resolves against the connection the ACTIVE panel belongs to
  // (`connectionId`, already resolved by useConnectionWorkspaceMeta). Bound here
  // rather than inside the dispatcher because the panel is the only thing that
  // knows the connection, and the callback itself stays ConnectionPage's.
  //
  // `undefined` when the host never handed `onSelectKvDb` down — that is what
  // keeps the dispatcher's documented no-op + warning path reachable (a host
  // without the callback must degrade, not silently call a hollow wrapper).
  const selectKvDatabase = useMemo(
    () =>
      onSelectKvDb
        ? (
            database: string,
            pendingAction?: import('../../stores/panelStore').RedisPendingAction,
          ) => {
            // sidebarConnCtx carries the active connection identity derived from the
            // running db session (even when no panel is open — the overview home).
            // `connectionId` falls back to '' when activePanel is null, which would
            // cause handleSelectKvDb to bail out silently.  Use sidebarConnCtx first.
            onSelectKvDb(sidebarConnCtx?.connectionId ?? connectionId, database, pendingAction);
          }
        : undefined,
    [onSelectKvDb, connectionId, sidebarConnCtx?.connectionId],
  );
  const kvActions = useKvSlotActions({
    onRefresh: handlers.handleRefresh,
    onSelectDatabase: selectKvDatabase,
  });

  // Driver-contributable KV surfaces (context bar / status bar / key-props sidebar /
  // connection home). Every binding stays `undefined` unless the driver both declares
  // the capability and contributed a component, so non-KV drivers render exactly
  // as before.
  const kvSlots = useKvWorkspaceSlots({
    activePanel,
    isKvPanel,
    databaseType,
    database: statusDatabase,
    dbSessionId,
    connectionId,
    connectionName,
    connectionContext: sidebarConnCtx,
    initialDatabase,
    onSlotAction: kvActions.request,
    onSelectKvDb: selectKvDatabase,
  });

  const handleOpenSqlFile = useCallback(() => {
    if (!sidebarConnCtx) return;
    const saved = savedConnections.find((c) => c.id === sidebarConnCtx.connectionId);
    const driverReadOnly = sidebarConnCtx.databaseType
      ? DB_REGISTRY[sidebarConnCtx.databaseType as DatabaseType]?.readOnly === true
      : false;
    if (saved?.readOnly || driverReadOnly || safeMode) {
      return;
    }
    setSqlFileDialogOpen(true);
  }, [safeMode, savedConnections, sidebarConnCtx]);

  const handleSelectTableWithSchema = useCallback(
    (
      table: string,
      schema: string | null,
      database: string,
      subTab?: 'data' | 'structure' | 'ddl',
      targetColumn?: string,
      kind?: 'view',
    ) => {
      if (schema) setLastTableSchema(schema);
      handlers.handleSelectTable(table, schema, database, subTab, targetColumn, kind);
    },
    [handlers.handleSelectTable],
  );

  useLayoutEffect(() => {
    if (selectTableRef) {
      selectTableRef.current = (table, schema, database, kind) =>
        handleSelectTableWithSchema(table, schema, database, undefined, undefined, kind);
    }
    return () => {
      if (selectTableRef) selectTableRef.current = undefined;
    };
  }, [selectTableRef, handleSelectTableWithSchema]);

  // ── S3-B2: compile callbacks after handleSelectTableWithSchema is defined ──
  const callbacks: ContentViewCallbacks = useMemo(
    () => ({
      openRelation: handleSelectTableWithSchema,
      openAiChatDraft,
      // The generic "open a query tab for this table action" entry
      // (aiDraftBridge contract). DB-16's "Edit in SQL" is its first consumer;
      // it delegates to the same handler the schema-tree actions use, so the
      // query tab gets identical context binding and initialSql handling.
      openSqlEditorForTable: handlers.handleOpenTableAction,
    }),
    [handleSelectTableWithSchema, openAiChatDraft, handlers.handleOpenTableAction],
  );

  const exportableTableNames = useMemo(() => schemaTables.map((tbl) => tbl.name), [schemaTables]);

  const openBatchExport = useCallback((initialSelected: string[] = []) => {
    setBatchExportInitialSelected(initialSelected);
    setBatchExportOpen(true);
  }, []);

  const handleOpenBatchExportFromToolbar = useCallback(() => {
    const preselected = activePanel?.type === 'table' ? [activePanel.tableName] : [];
    openBatchExport(preselected);
  }, [activePanel, openBatchExport]);

  // Dialog-trigger callbacks reused by the node context menu (export/import).
  const requestExport = useCallback(
    (name: string, schema: string | null, database: string) => {
      setExportTableName(name);
      handleSelectTableWithSchema(name, schema, database);
      setExportOpen(true);
    },
    [setExportTableName, handleSelectTableWithSchema, setExportOpen],
  );

  const requestImport = useCallback(
    (isTable: boolean, name: string, schema: string | null, database: string) => {
      setImportTableName(isTable ? name : null);
      setImportSchema(isTable ? schema : null);
      setImportDatabase(database || null);
      setImportOpen(true);
    },
    [setImportTableName, setImportOpen],
  );

  useEffect(() => {
    if (!import.meta.env.DEV && import.meta.env.VITE_E2E !== '1') return;
    const w = window as unknown as {
      __datazenOpenImport?: typeof requestImport;
    };
    w.__datazenOpenImport = requestImport;
    return () => {
      if (w.__datazenOpenImport === requestImport) {
        delete w.__datazenOpenImport;
      }
    };
  }, [requestImport]);

  /**
   * After an import finishes (DBR-01): refresh the schema tree AND reload the
   * data of any open table panel showing the target table, so the new rows are
   * visible without a manual reload. The dialog awaits this and reports
   * "import finished, refresh failed" when it rejects.
   */
  const handleImportCompleted = useCallback(
    async (target: { table: string; schema?: string | null; database?: string | null }) => {
      await handlers.handleRefresh();
      const panels = usePanelStore
        .getState()
        .panels.filter(
          (panel) =>
            panel.type === 'table' &&
            panel.tableName === target.table &&
            (target.database == null || panel.database === target.database) &&
            (target.schema == null || panel.tableSchema === target.schema),
        );
      for (const panel of panels) {
        useTableDataStore.getState().reloadPanel(panel.id);
      }
    },
    [handlers],
  );

  const { handleNodeContextMenu, confirmActionDialog } = useConnectionContextMenu({
    sidebarConnCtx,
    currentDatabase,
    initialDatabase,
    handleSelectTableWithSchema,
    handlers,
    openBatchExport,
    safeMode,
    requestExport,
    requestImport,
  });

  useLayoutEffect(() => {
    if (nodeContextMenuRef) {
      nodeContextMenuRef.current = (payload) =>
        handleNodeContextMenu(payload as SchemaTreeNodeContextMenuPayload);
    }
    return () => {
      if (nodeContextMenuRef) nodeContextMenuRef.current = undefined;
    };
  }, [nodeContextMenuRef, handleNodeContextMenu]);

  useLayoutEffect(() => {
    if (actionsRef) {
      actionsRef.current = {
        newQuery: handlers.handleNewQuery,
        openSqlFile: handleOpenSqlFile,
        createTable: handlers.handleCreateTable,
        openCreateDatabase: () => setCreateDbOpen(true),
        openCreateSchema: (database) => openCreateSchema(database),
        openCreateUser: () => setCreateUserOpen(true),
        openErDiagram: handlers.handleOpenErDiagram,
        openTableStructure: handlers.handleOpenStructure,
        refresh: handlers.handleRefresh,
        openObject: handlers.handleOpenDbObject,
        openTableAction: handlers.handleOpenTableAction,
        openQueryHistory: handlers.handleOpenQueryHistory,
        openServerStatus: handlers.handleOpenServerStatus,
        openProcessList: handlers.handleOpenProcessList,
      };
    }
    return () => {
      if (actionsRef) actionsRef.current = undefined;
    };
  }, [actionsRef, handlers, handleOpenSqlFile, openCreateSchema]);

  const keymapPreset = useSettingsStore((s) => s.settings.keymapPreset);
  const customKeymap = useSettingsStore((s) => s.settings.customKeymap);
  const newQueryKey = toShortcutHookFormat(
    getActionShortcut('newQuery', keymapPreset, customKeymap),
  );
  const closeTabKey = toShortcutHookFormat(
    getActionShortcut('closeTab', keymapPreset, customKeymap),
  );

  useKeyboardShortcuts([
    {
      key: newQueryKey,
      scope: 'global',
      description: t('common.newQuery'),
      action: () => handlers.handleNewQuery(),
    },
    {
      key: closeTabKey,
      scope: 'global',
      description: t('common.close'),
      action: () => {
        if (activePanelId) handlers.handleClosePanel(activePanelId);
      },
    },
  ]);

  useEffect(() => {
    function onKeyDown(e: KeyboardEvent) {
      if (e.key !== ' ' || e.repeat) return;
      const target = e.target as HTMLElement | null;
      const tag = target?.tagName?.toLowerCase();
      if (
        tag === 'input' ||
        tag === 'textarea' ||
        tag === 'select' ||
        tag === 'button' ||
        target?.isContentEditable === true
      ) {
        return;
      }
      if (!detailPanelApplicable) return;
      e.preventDefault();
      setDetailOpen((v) => !v);
    }
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [detailPanelApplicable]);

  const closeExport = useCallback(() => {
    setExportOpen(false);
    setExportTableName(null);
  }, []);
  const closeBatchExport = useCallback(() => {
    setBatchExportOpen(false);
    setBatchExportInitialSelected([]);
  }, []);
  const closeImport = useCallback(() => {
    setImportOpen(false);
    setImportTableName(null);
  }, []);
  const closeSqlFile = useCallback(() => setSqlFileDialogOpen(false), []);
  const workspaceRef = useRef<HTMLDivElement>(null);
  const focusEmptyWorkspace = useCallback(() => {
    const workspace = workspaceRef.current;
    const target = workspace?.querySelector<HTMLButtonElement>(
      '[data-testid="home-quick-new-query"]',
    );
    (target ?? workspace)?.focus();
  }, []);

  return (
    <div
      ref={workspaceRef}
      tabIndex={-1}
      className="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden"
    >
      {/*
        The 48px toolbar band is skipped entirely for KV panels.

        Every SQL affordance it carries is already false there (a key-value
        driver supports no query/table/ER/objects), and the one slot that used
        to fill it — the driver's `contextBar` — was removed rather than
        re-styled: the db selector and key/memory counters restated facts the
        key browser and status bar already show, and its action buttons belong
        to the panel, not to a host row shared with every other driver. The
        panel's own controls live in its tab bar, so a KV panel now starts at
        the panel tab bar with no empty band above it.

        Side effect, deliberate: the band's AI-chat button and detail-panel
        toggle (the latter opens a KV driver's key-props sidebar) lose their
        entry point along with the band. Both features are untouched in code.
      */}
      {activePanel && !isKvPanel && (
        <ContentToolbar
          showNewQuery={showNewQuery}
          showNewTable={showNewTable}
          showErDiagram={showErDiagramToolbar}
          showObjects={showObjectsToolbar}
          showBatchExport={batchExportSupported}
          aiChatOpen={aiChatOpen}
          detailPanelApplicable={detailPanelApplicable}
          detailOpen={detailOpen}
          contextBarSlot={kvSlots.contextBar}
          kvPanelState={kvSlots.panelState}
          onNewQuery={() => handlers.handleNewQuery()}
          onCreateTable={handlers.handleCreateTable}
          onOpenErDiagram={() => handlers.handleOpenErDiagram()}
          onOpenObjects={handlers.handleOpenObjects}
          onOpenPrivileges={handlers.handleOpenPrivileges}
          onBatchExport={handleOpenBatchExportFromToolbar}
          onToggleAiChat={() => setAiChatOpen((v) => !v)}
          onToggleDetail={() => setDetailOpen((p) => !p)}
        />
      )}

      <PanelTabBar
        panels={allPanels}
        activePanelId={activePanelId}
        onSelectPanel={setActivePanel}
        onClosePanel={handlers.handleClosePanel}
        onShowHome={canShowConnectedHome ? () => setActivePanel(null) : undefined}
        onFocusEmptyWorkspace={focusEmptyWorkspace}
        onContextMenu={handlers.handlePanelTabContextMenu}
      />

      <div className="flex min-h-0 flex-1">
        <div className="flex min-h-0 min-w-0 flex-1 flex-col">
          {!activePanel ? (
            <ConnectionWorkspaceHome
              hasConnections={hasSavedConnections}
              connectionContext={sidebarConnCtx}
              recentPanels={recentPanels}
              showNewQuery={showNewQuery}
              showNewTable={showNewTable}
              showErDiagram={showErDiagramToolbar}
              showObjects={showObjectsToolbar}
              isConnecting={!!connectingEntry}
              connectingName={connectingName}
              connectingDbType={connectingDbType}
              onNewConnection={() => openNewConnectionDialog()}
              onImportConnections={() => openConnectionShareDialog('import')}
              onNewQuery={() => handlers.handleNewQuery()}
              onCreateTable={handlers.handleCreateTable}
              onOpenErDiagram={() => handlers.handleOpenErDiagram()}
              onOpenObjects={handlers.handleOpenObjects}
              onOpenPanel={setActivePanel}
              onSelectConnection={onSelectConnection}
              onOpenQueryHistory={handlers.handleOpenQueryHistory}
              onSelectHistoryQuery={(entry) => {
                openHistoryQuery(entry, {
                  onSelectConnection,
                  currentConnectionId: sidebarConnCtx?.connectionId,
                });
              }}
              connectionHomeSlot={kvSlots.connectionHome}
            />
          ) : (
            <PanelContentRenderer
              activePanel={activePanel}
              focusedPaneId={focusedPaneId}
              currentDatabase={currentDatabase}
              onSetSubTab={handlers.handleSetSubTab}
              onExitStructureEditing={handlers.handleExitStructureEditing}
              onEditTableStructure={handlers.handleEditTableStructure}
              onSelectTable={handleSelectTableWithSchema}
              onOpenErDiagram={handlers.handleOpenErDiagram}
              onClosePanel={handlers.handleClosePanel}
              onRefresh={handlers.handleRefresh}
              onUpdatePanelData={(id, data) =>
                storeUpdatePanel(id, data as Parameters<typeof storeUpdatePanel>[1])
              }
              kvSlotState={kvSlots.panelState}
              callbacks={callbacks}
            />
          )}
        </div>

        <ContentViewDrawers
          activePanel={activePanel}
          detailOpen={detailOpen}
          aiChatOpen={aiChatOpen}
          detailPanelApplicable={detailPanelApplicable}
          dbSessionId={dbSessionId}
          connectionId={connectionId}
          editorSessionId={editorSessionId}
          connectionName={connectionName}
          currentDatabase={currentDatabase}
          databaseType={databaseType}
          kvPanelState={kvSlots.panelState}
          onCloseDetail={closeDetail}
          keyPropsSidebarSlot={kvSlots.keyPropsSidebar}
          pendingDraftRequest={pendingDraftRequest}
          onDraftConsumed={handleDraftConsumed}
          onRunCode={handleRunCodeFromChat}
          onNewQuery={handleNewQueryFromChat}
          presentationSnapshot={presentationSnapshot}
        />
      </div>

      {activePanel && (
        <ContentStatusBar
          databaseType={databaseType}
          connectionName={connectionName}
          currentDatabase={statusDatabase}
          tableName={tableName ?? ''}
          columnCount={tableColumns.length}
          totalRows={totalRows}
          totalRowsKind={totalRowsKind}
          statusBarSlot={kvSlots.statusBar}
        />
      )}

      <ContentViewDialogs
        connCtx={sidebarConnCtx}
        currentDatabase={currentDatabase}
        initialDatabase={initialDatabase}
        exportCapability={exportScope}
        exportOpen={exportOpen}
        exportTableName={exportTableName}
        onCloseExport={closeExport}
        tableColumns={tableColumns}
        tableRows={tableRows}
        selectedRows={selectedRows}
        totalRows={totalRows}
        batchExportOpen={batchExportOpen}
        batchExportInitialSelected={batchExportInitialSelected}
        onCloseBatchExport={closeBatchExport}
        exportableTableNames={exportableTableNames}
        importOpen={importOpen}
        importTableName={importTableName}
        importSchema={importSchema}
        importDatabase={importDatabase}
        onCloseImport={closeImport}
        onImported={handleImportCompleted}
        sqlFileDialogOpen={sqlFileDialogOpen}
        onCloseSqlFile={closeSqlFile}
        onExecuted={handlers.handleRefresh}
        createDbOpen={createDbOpen}
        onCloseCreateDb={closeCreateDb}
        createSchemaOpen={createSchemaOpen}
        onCloseCreateSchema={closeCreateSchema}
        createUserOpen={createUserOpen}
        onCloseCreateUser={closeCreateUser}
      />

      {confirmActionDialog}
      {kvActions.dialog}
    </div>
  );
}
