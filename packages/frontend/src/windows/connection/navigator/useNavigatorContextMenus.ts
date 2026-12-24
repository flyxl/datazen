import { useCallback, useMemo } from 'react';
import { formatGroupLabel } from '../../../lib/connectionGroups';
import { resolveExportScope, supportsFullTableExport } from '../../../lib/exportCapability';
import { DB_REGISTRY } from '../../../lib/databaseTypes';
import { getSqlDialect } from '../../../lib/sqlDialects';
import { invalidateSchemaCache, getCachedDDL } from '../../../lib/schemaCache';
import { fetchRelationDdl, copyToClipboard } from '../../../lib/fetchRelationDdl';
import {
  buildMainConnectionContextMenuItems,
  buildMainGroupContextMenuItems,
} from '../../../lib/mainWindowContextMenu';
import { buildSchemaTreeContextMenuItems } from '../../../lib/schemaTreeContextMenu';
import { isProductFeatureEnabled } from '../../../lib/productFeatures';
import { buildConnectionUrl } from '../../../lib/buildConnectionUrl';
import { hasCommand } from '../../../lib/commandSchema';
import {
  SERVER_STATUS_SNAPSHOT_COMMAND,
  LIST_PROCESSES_COMMAND,
} from '../../../lib/driverCommandIds';
import {
  openDataSyncWindow,
  openDataTransferWindow,
  openSchemaDiffWindow,
  openBackupWindow,
} from '../../../lib/windowManager';
import { showWebContextMenu } from '../../../stores/contextMenuStore';
import { usePanelStore } from '../../../stores/panelStore';
import { useSchemaStore } from '../../../stores/schemaStore';
import { buildQueryOpenContext } from '../../../lib/tableSqlActions';
import {
  fetchTableSchemaForSqlGeneration,
  generateTableSqlWithFallbacks,
} from '../../../lib/tableSchemaForSql';
import { type GeneratedSqlType } from '../../../lib/sqlGenerator';
import type { ConnectionOpenTarget } from '../../../lib/connectionViews/types';
import { connectionCommands } from '../../../commands/connection';
import { databaseCommands } from '../../../commands/database';
import { driverCommands } from '../../../commands/driver';
import { queryCommands } from '../../../commands/query';
import { shouldUseMultiDatabaseTree } from './utils';
import type { I18nKey } from '../../../locales';
import type { ConnectionConfig, TableInfo } from '../../../types';
import type { ConnectionEntry } from '../../../stores/activeConnectionStore';
import { extractErrorMessage, quoteRelationName, resolveDropDatabaseFallback } from './utils';
import type { ConnectionNavigatorTreeProps } from './types';
import { prepareContextMenuOrigin } from './contextMenuFocus';
import { refreshAfterDatabaseDrop } from './dropDatabaseRecovery';
import type { LoadForConnectionOptions } from '../../../stores/schemaStoreHelpers';

type ConfirmFn = (opts: {
  title: string;
  message: string;
  confirmLabel: string;
  kind: 'warning';
}) => Promise<boolean>;

export interface NavigatorExportTarget {
  tableName: string;
  schema: string | null;
  database: string;
  connectionId: string;
  dbSessionId: string;
  databaseType: string;
}

export interface NavigatorContextMenuDeps {
  t: (key: I18nKey, params?: Record<string, string | number>) => string;
  safeMode: boolean;
  groups: string[];
  connections: ConnectionConfig[];
  activeConnections: Record<string, ConnectionEntry | undefined>;
  onSelectConnection: ConnectionNavigatorTreeProps['onSelectConnection'];
  onSelectTable: ConnectionNavigatorTreeProps['onSelectTable'];
  onDisconnect: ConnectionNavigatorTreeProps['onDisconnect'];
  onEditConnection: ConnectionNavigatorTreeProps['onEditConnection'];
  onDeleteConnection: ConnectionNavigatorTreeProps['onDeleteConnection'];
  onShowMessage?: ConnectionNavigatorTreeProps['onShowMessage'];
  onExportTable: (target: NavigatorExportTarget) => void;
  viewActions?: ConnectionNavigatorTreeProps['viewActions'];
  connect: (conn: ConnectionConfig) => Promise<void>;
  duplicateConnection: (id: string) => Promise<void>;
  deleteGroup: (name: string) => Promise<void>;
  moveConnectionToGroup: (id: string, group?: string) => Promise<void>;
  toggleConnectionPinned: (id: string) => Promise<void>;
  toggleConnection: (connectionId: string, sectionGroup: string) => void;
  refreshConnection: (connectionId: string) => Promise<void>;
  refreshDatabase: (connectionId: string, dbName: string) => Promise<void>;
  refreshSchema: (connectionId: string, dbName: string, schemaName: string) => Promise<void>;
  reloadDbTables: (dbSessionId: string, dbName: string) => Promise<void>;
  reloadDbObjectCategory: (
    dbSessionId: string,
    catKey: string,
    catId: string,
    dbName: string,
  ) => Promise<void>;
  loadForConnection: (
    dbSessionId: string,
    opts: LoadForConnectionOptions & { databaseType: ConnectionConfig['databaseType'] },
  ) => Promise<void>;
  activateDatabase: (dbSessionId: string, dbName: string) => Promise<void>;
  clearDbLocalCache: (connectionId: string, dbSessionId: string, dbName: string) => void;
  removeRelation: (name: string, dbSessionId: string) => void;
  setDbTablesMap: React.Dispatch<React.SetStateAction<Record<string, TableInfo[]>>>;
  buildOpenTarget: (conn: {
    id: string;
    name: string;
    databaseType: string;
  }) => ConnectionOpenTarget | null;
  confirmDeleteGroup: ConfirmFn;
  confirmDropDatabase: ConfirmFn;
  confirmDropSchema: ConfirmFn;
  confirmDropRelation: ConfirmFn;
  confirmTruncateTable: ConfirmFn;
  setNewGroupDialogOpen: (open: boolean) => void;
  setNewGroupName: (name: string) => void;
  setRenamingGroup: (name: string | null) => void;
  setRenameValue: (value: string) => void;
  setObjectFilterConn: (
    conn: ConnectionConfig | null,
    returnFocusTarget?: HTMLElement | null,
  ) => void;
  onNewConnection: (defaultGroup?: string) => void;
}

export function useNavigatorContextMenus(deps: NavigatorContextMenuDeps) {
  const {
    t,
    safeMode,
    groups,
    connections,
    activeConnections,
    onSelectConnection,
    onSelectTable,
    onDisconnect,
    onEditConnection,
    onDeleteConnection,
    onShowMessage,
    onExportTable,
    viewActions,
    connect,
    duplicateConnection,
    deleteGroup,
    moveConnectionToGroup,
    toggleConnectionPinned,
    toggleConnection,
    refreshConnection,
    refreshDatabase,
    refreshSchema,
    reloadDbTables,
    reloadDbObjectCategory,
    loadForConnection,
    activateDatabase,
    clearDbLocalCache,
    removeRelation,
    setDbTablesMap,
    buildOpenTarget,
    confirmDeleteGroup,
    confirmDropDatabase,
    confirmDropSchema,
    confirmDropRelation,
    confirmTruncateTable,
    setNewGroupDialogOpen,
    setNewGroupName,
    setRenamingGroup,
    setRenameValue,
    setObjectFilterConn,
    onNewConnection,
  } = deps;

  const contextLabels = useMemo(
    () => ({
      newGroup: t('common.newGroup'),
      newConnection: t('common.newConnection'),
      renameGroup: t('main.ctx.renameGroup'),
      deleteGroup: t('main.ctx.deleteGroup'),
      openConnection: t('main.ctx.openConnection'),
      disconnect: t('main.ctx.disconnect'),
      editConnection: t('common.editConnection'),
      duplicateConnection: t('main.ctx.duplicateConnection'),
      moveToGroup: t('main.ctx.moveToGroup'),
      removeFromGroup: t('main.ctx.removeFromGroup'),
      deleteConnection: t('common.deleteConnection'),
      copyName: t('common.copyName'),
      copyConnectionUrl: t('main.ctx.copyConnectionUrl'),
      newQuery: t('common.newQuery'),
      queryHistory: t('main.ctx.queryHistory'),
      executeSqlFile: t('common.executeSqlFile'),
      createDatabase: t('common.createDatabase'),
      createSchema: t('common.createSchema'),
      createUser: t('common.createUser'),
      refresh: t('main.ctx.refresh'),
      pinConnection: t('main.ctx.pinConnection'),
      unpinConnection: t('main.ctx.unpinConnection'),
      objectFilter: t('common.objectFilter'),
      processList: t('common.processList'),
      serverStatus: t('common.serverStatus'),
      backup: t('common.backupDatabase'),
      restore: t('common.restoreDatabase'),
      connection: t('main.ctx.connection'),
      server: t('main.ctx.server'),
      organize: t('main.ctx.organize'),
      createNew: t('main.ctx.createNew'),
      database: t('common.database'),
      user: t('common.user'),
    }),
    [t],
  );

  const schemaLabels = useMemo(
    () => ({
      open: t('schemaTree.openTable'),
      openStructure: t('schemaTree.openStructure'),
      copyName: t('common.copyName'),
      copyDdl: t('common.copyDdl'),
      focusEr: '',
      exportData: t('common.exportData'),
      importData: t('common.importData'),
      refresh: t('connWin.refresh'),
      newQuery: t('common.newQuery'),
      queryHistory: t('main.ctx.queryHistory'),
      copyDatabaseName: t('schemaTree.copyDatabaseName'),
      newTable: t('common.newTable'),
      batchExport: `${t('batchExport.title')}…`,
      truncate: t('schemaTree.truncate'),
      drop: t('schemaTree.drop'),
      dropView: t('schemaTree.dropView'),
      dropDatabase: t('schemaTree.dropDatabase'),
      closeDatabaseConnection: t('schemaTree.closeDatabaseConnection'),
      viewErDiagram: t('schemaTree.viewErDiagram'),
      newSchema: t('schemaTree.newSchema'),
      createSchema: t('common.createSchema'),
      dropSchema: t('schemaTree.dropSchema'),
      executeSqlFile: t('common.executeSqlFile'),
      dataTransfer: t('common.dataTransfer'),
      compareSchema: t('schemaTree.compareSchema'),
      compareData: t('schemaTree.compareData'),
      backup: t('common.backupDatabase'),
      restore: t('common.restoreDatabase'),
      generateSql: t('schemaTree.generateSql'),
      generateSelect: t('schemaTree.generateSelect'),
      generateInsert: t('schemaTree.generateInsert'),
      generateUpdate: t('schemaTree.generateUpdate'),
      generateDelete: t('schemaTree.generateDelete'),
      generateDdl: t('schemaTree.generateDdl'),
    }),
    [t],
  );

  const handleGroupContextMenu = useCallback(
    (e: React.MouseEvent, groupName: string) => {
      e.preventDefault();
      e.stopPropagation();
      const { menuPosition, returnFocusTarget } = prepareContextMenuOrigin(e);
      showWebContextMenu(
        buildMainGroupContextMenuItems({
          labels: contextLabels,
          isUngrouped: groupName === '',
          onNewGroup: () => {
            setNewGroupName('');
            setNewGroupDialogOpen(true);
          },
          onNewConnection: () => onNewConnection(groupName || undefined),
          onRenameGroup: () => {
            setRenamingGroup(groupName);
            setRenameValue(formatGroupLabel(groupName, t));
          },
          onDeleteGroup: () => {
            void (async () => {
              const ok = await confirmDeleteGroup({
                title: t('main.ctx.deleteGroup'),
                message: t('main.confirmDeleteGroup', { name: formatGroupLabel(groupName, t) }),
                confirmLabel: t('common.delete'),
                kind: 'warning',
              });
              if (ok) void deleteGroup(groupName);
            })();
          },
        }),
        menuPosition,
        returnFocusTarget,
      );
    },
    [
      contextLabels,
      confirmDeleteGroup,
      deleteGroup,
      setNewGroupDialogOpen,
      setNewGroupName,
      setRenamingGroup,
      setRenameValue,
      t,
      onNewConnection,
    ],
  );

  const handleConnectionContextMenu = useCallback(
    (e: React.MouseEvent<HTMLElement>, conn: ConnectionConfig, sectionGroup: string) => {
      e.preventDefault();
      e.stopPropagation();
      const { menuPosition, returnFocusTarget } = prepareContextMenuOrigin(e);

      void (async () => {
        const isConnected = activeConnections[conn.id]?.status === 'connected';
        const dbMeta = DB_REGISTRY[conn.databaseType];
        const isMultiDb = shouldUseMultiDatabaseTree(dbMeta, conn.database);
        const moveTargets = groups
          .filter((g) => g !== conn.group)
          .map((g) => ({ id: g, label: formatGroupLabel(g, t) }));

        const commands = await driverCommands
          .getDriverCommands(conn.databaseType)
          .catch(() => undefined);
        const supportsServerStatus =
          isConnected && hasCommand(commands, SERVER_STATUS_SNAPSHOT_COMMAND);
        const supportsProcessList = isConnected && hasCommand(commands, LIST_PROCESSES_COMMAND);
        const supportsBackup = dbMeta?.supportsBackup === true;

        showWebContextMenu(
          buildMainConnectionContextMenuItems({
            labels: contextLabels,
            isConnected,
            grouped: Boolean(conn.group),
            pinned: conn.pinned === true,
            moveTargets,
            onOpenOrDisconnect: () => {
              if (isConnected) {
                onDisconnect(conn.id);
              } else {
                onSelectConnection(conn.id);
                toggleConnection(conn.id, sectionGroup);
                void connect(conn);
              }
            },
            onCopyName: () => {
              void copyToClipboard(conn.name);
            },
            onCopyUrl: () => {
              const url = buildConnectionUrl(conn);
              if (url) void copyToClipboard(url);
            },
            onNewQuery: () => {
              onSelectConnection(conn.id);
              viewActions?.newQuery?.();
            },
            onQueryHistory: () => {
              onSelectConnection(conn.id);
              if (isConnected) {
                viewActions?.openQueryHistory?.();
              } else {
                // Connection not open yet — ContentView hasn't mounted, so
                // actionsRef.current is null. Store a pending intent; usePanelHandlers
                // will consume it once the connection context becomes available.
                usePanelStore.getState().setPendingQueryHistory(conn.id);
                toggleConnection(conn.id, sectionGroup);
                void connect(conn);
              }
            },
            onCreateDatabase:
              dbMeta?.supportsCreateDatabase && isMultiDb
                ? () => {
                    onSelectConnection(conn.id);
                    viewActions?.openCreateDatabase?.();
                  }
                : undefined,
            onCreateUser: dbMeta?.supportsCreateUser
              ? () => {
                  onSelectConnection(conn.id);
                  viewActions?.openCreateUser?.();
                }
              : undefined,
            onServerStatus: supportsServerStatus
              ? () => {
                  onSelectConnection(conn.id);
                  viewActions?.openServerStatus?.(buildOpenTarget(conn) ?? undefined);
                }
              : undefined,
            onPin: () => {
              void toggleConnectionPinned(conn.id);
            },
            onObjectFilter: () => {
              setObjectFilterConn(conn, returnFocusTarget);
            },
            onProcessList: supportsProcessList
              ? () => {
                  onSelectConnection(conn.id);
                  viewActions?.openProcessList?.(buildOpenTarget(conn) ?? undefined);
                }
              : undefined,
            onBackup: supportsBackup
              ? () => {
                  openBackupWindow('backup', { connectionId: conn.id, database: conn.database });
                }
              : undefined,
            onRestore: supportsBackup
              ? () => {
                  openBackupWindow('restore', { connectionId: conn.id, database: conn.database });
                }
              : undefined,
            onRefresh: () => {
              if (activeConnections[conn.id]?.dbSessionId) {
                void refreshConnection(conn.id);
              }
            },
            onEdit: () => onEditConnection(conn.id),
            onDuplicate: () => {
              void duplicateConnection(conn.id);
            },
            onMoveToGroup: (groupId) => {
              void moveConnectionToGroup(conn.id, groupId);
            },
            onRemoveFromGroup: () => {
              void moveConnectionToGroup(conn.id, undefined);
            },
            onDelete: () => onDeleteConnection(conn.id),
          }),
          menuPosition,
          returnFocusTarget,
          { focusTransferItemIds: ['object-filter', 'create-database', 'create-user'] },
        );
      })();
    },
    [
      activeConnections,
      buildOpenTarget,
      connect,
      contextLabels,
      duplicateConnection,
      groups,
      moveConnectionToGroup,
      onDeleteConnection,
      onDisconnect,
      onEditConnection,
      onSelectConnection,
      refreshConnection,
      setObjectFilterConn,
      t,
      toggleConnection,
      toggleConnectionPinned,
      viewActions,
    ],
  );

  const handleDatabaseContextMenu = useCallback(
    (e: React.MouseEvent, dbName: string, connectionId: string) => {
      e.preventDefault();
      e.stopPropagation();
      const { menuPosition, returnFocusTarget } = prepareContextMenuOrigin(e);
      const entry = activeConnections[connectionId];
      const dbSessionId = entry?.dbSessionId;
      const conn = connections.find((c) => c.id === connectionId);
      const dbMeta = conn ? DB_REGISTRY[conn.databaseType] : undefined;
      const readOnly = conn?.readOnly === true || dbMeta?.readOnly === true;
      const prefill = { sourceId: connectionId, sourceDatabase: dbName };
      showWebContextMenu(
        buildSchemaTreeContextMenuItems({
          kind: 'database',
          labels: schemaLabels,
          handlers: {
            onCloseDatabase: dbSessionId
              ? () => {
                  // Release the driver-side pool for this database and drop
                  // the tree's local cache, so the next expand re-fetches. The
                  // session itself stays connected. Tabs opened on that database
                  // are closed with it: their backend resources are gone, so
                  // leaving them open would only produce errors.
                  void (async () => {
                    try {
                      await connectionCommands.closeDatabase(dbSessionId, dbName);
                      usePanelStore
                        .getState()
                        .removePanelsForDatabase(
                          connectionId,
                          dbName,
                          useSchemaStore.getState().schemas.get(dbSessionId)?.currentDatabase ??
                            undefined,
                        );
                      clearDbLocalCache(connectionId, dbSessionId, dbName);
                    } catch (err) {
                      onShowMessage?.(
                        extractErrorMessage(err, t('schemaTree.closeDatabaseConnectionFailed')),
                        'error',
                      );
                    }
                  })();
                }
              : undefined,
            onRefresh: dbSessionId
              ? () => {
                  void refreshDatabase(connectionId, dbName);
                }
              : undefined,
            onNewQuery: () => {
              onSelectConnection(connectionId);
              if (dbSessionId) useSchemaStore.getState().setCurrentDatabase(dbName, dbSessionId);
              viewActions?.newQuery?.(undefined, { database: dbName, schema: null });
            },
            onQueryHistory: () => {
              onSelectConnection(connectionId);
              viewActions?.openQueryHistory?.();
            },
            onCopyDatabaseName: () => {
              void copyToClipboard(dbName);
            },
            onViewErDiagram: () => {
              onSelectConnection(connectionId);
              // Mirror onNewQuery: pin the clicked database, then pass it
              // explicitly so a reused ER tab re-binds even if this closure
              // holds props from a previous render (contextmenu fires without
              // a preceding click, so no fresh render is guaranteed).
              if (dbSessionId) useSchemaStore.getState().setCurrentDatabase(dbName, dbSessionId);
              viewActions?.openErDiagram?.(undefined, dbName);
            },
            onExecuteSqlFile:
              viewActions?.openSqlFile && !readOnly && !safeMode
                ? () => {
                    onSelectConnection(connectionId);
                    viewActions.openSqlFile!();
                  }
                : undefined,
            onNewTable:
              conn && dbSessionId && viewActions?.createTable
                ? () => {
                    const target = buildOpenTarget(conn);
                    if (!target) return;
                    onSelectConnection(connectionId);
                    viewActions.createTable?.({ ...target, database: dbName, schema: null });
                  }
                : undefined,
            onCreateSchema: dbMeta?.supportsCreateSchema
              ? () => {
                  onSelectConnection(connectionId);
                  if (dbSessionId)
                    useSchemaStore.getState().setCurrentDatabase(dbName, dbSessionId);
                  viewActions?.openCreateSchema?.(dbName);
                }
              : undefined,
            onDropDatabase: dbSessionId
              ? () => {
                  void (async () => {
                    const ok = await confirmDropDatabase({
                      title: t('schemaTree.dropDatabase'),
                      message: t('schemaTree.confirmDropDatabase', { name: dbName }),
                      confirmLabel: t('schemaTree.dropDatabase'),
                      kind: 'warning',
                    });
                    if (!ok || !conn) return;

                    const schemaBeforeDrop = useSchemaStore.getState().schemas.get(dbSessionId);
                    let availableDatabases = schemaBeforeDrop?.databases ?? [];
                    try {
                      availableDatabases = await databaseCommands.getDatabases(dbSessionId);
                    } catch {
                      // Keep the cached catalog as a best-effort fallback; the
                      // driver command below remains the authoritative drop.
                    }
                    const fallback = resolveDropDatabaseFallback(
                      availableDatabases,
                      dbName,
                      conn.database,
                      DB_REGISTRY[conn.databaseType]?.defaultDatabase,
                    );

                    // The DROP is the atomic step: only its failure is a "drop failed".
                    // The driver executes from an administrative database and
                    // terminates lingering backends before dropping the target.
                    try {
                      await driverCommands.execute({
                        dbSessionId,
                        command: 'drop_database',
                        input: { name: dbName },
                      });
                    } catch (err) {
                      onShowMessage?.(
                        extractErrorMessage(err, t('schemaTree.dropDatabaseFailed')),
                        'error',
                      );
                      return;
                    }

                    // Drop succeeded. Refresh + repoint the UI, best-effort only: a
                    // failure here must not be reported as a failed drop.
                    void (async () => {
                      try {
                        const schemaData = schemaBeforeDrop;
                        // Close tabs opened on the dropped database before the
                        // session fallback rewrites currentDatabase below.
                        usePanelStore
                          .getState()
                          .removePanelsForDatabase(
                            connectionId,
                            dbName,
                            schemaData?.currentDatabase ?? undefined,
                          );
                        const activeDb = schemaData?.currentDatabase;
                        await refreshAfterDatabaseDrop({
                          connection: conn,
                          dbSessionId,
                          database: dbName,
                          fallback,
                          activeDatabase: activeDb,
                          clearDbLocalCache,
                          loadForConnection,
                        });
                      } catch {
                        // Intentionally swallow refresh errors: the database was already
                        // dropped successfully, so a refresh hiccup is not a drop failure.
                      }
                    })();
                  })();
                }
              : undefined,
            onDataTransfer: isProductFeatureEnabled('dataTransfer')
              ? () => openDataTransferWindow(prefill)
              : undefined,
            onCompareSchema: isProductFeatureEnabled('schemaDiff')
              ? () => openSchemaDiffWindow(prefill)
              : undefined,
            onCompareData: isProductFeatureEnabled('dataSync')
              ? () => openDataSyncWindow(prefill)
              : undefined,
            onBackup: dbMeta?.supportsBackup
              ? () => {
                  openBackupWindow('backup', { connectionId, database: dbName });
                }
              : undefined,
            onRestore: dbMeta?.supportsBackup
              ? () => {
                  openBackupWindow('restore', { connectionId, database: dbName });
                }
              : undefined,
          },
          readOnly,
          safeMode,
          showNewTable: true,
        }),
        menuPosition,
        returnFocusTarget,
        { focusTransferItemIds: ['create-schema', 'drop-database'] },
      );
    },
    [
      activeConnections,
      buildOpenTarget,
      clearDbLocalCache,
      confirmDropDatabase,
      connections,
      loadForConnection,
      onSelectConnection,
      onShowMessage,
      refreshDatabase,
      safeMode,
      schemaLabels,
      t,
      viewActions,
    ],
  );

  const handleSchemaContextMenu = useCallback(
    (e: React.MouseEvent, schemaName: string, dbName: string, connectionId: string) => {
      e.preventDefault();
      e.stopPropagation();
      const { menuPosition, returnFocusTarget } = prepareContextMenuOrigin(e);
      const entry = activeConnections[connectionId];
      const dbSessionId = entry?.dbSessionId;
      const conn = connections.find((c) => c.id === connectionId);
      const dbMeta = conn ? DB_REGISTRY[conn.databaseType] : undefined;
      const readOnly = conn?.readOnly === true || dbMeta?.readOnly === true;
      const prefill = { sourceId: connectionId, sourceDatabase: dbName, sourceSchema: schemaName };
      showWebContextMenu(
        buildSchemaTreeContextMenuItems({
          kind: 'schema',
          labels: schemaLabels,
          handlers: {
            onRefresh: () => {
              void refreshSchema(connectionId, dbName, schemaName);
            },
            onNewQuery: () => {
              onSelectConnection(connectionId);
              if (dbSessionId) useSchemaStore.getState().setCurrentDatabase(dbName, dbSessionId);
              viewActions?.newQuery?.(undefined, { database: dbName, schema: null });
            },
            onQueryHistory: () => {
              onSelectConnection(connectionId);
              viewActions?.openQueryHistory?.();
            },
            onExecuteSqlFile:
              viewActions?.openSqlFile && !readOnly && !safeMode
                ? () => {
                    onSelectConnection(connectionId);
                    viewActions.openSqlFile!();
                  }
                : undefined,
            onNewTable:
              conn && dbSessionId && viewActions?.createTable
                ? () => {
                    const target = buildOpenTarget(conn);
                    if (!target) return;
                    onSelectConnection(connectionId);
                    viewActions.createTable?.({ ...target, database: dbName, schema: schemaName });
                  }
                : undefined,
            onCopyName: () => {
              void copyToClipboard(schemaName);
            },
            onViewErDiagram:
              conn && dbSessionId && dbMeta?.supportsErDiagram !== false
                ? () => {
                    const target = buildOpenTarget(conn);
                    if (!target) return;
                    onSelectConnection(connectionId);
                    viewActions?.openErDiagram?.(undefined, dbName, {
                      ...target,
                      schema: schemaName,
                    });
                  }
                : undefined,
            onDropSchema:
              dbSessionId && !schemaName.startsWith('pg_') && schemaName !== 'information_schema'
                ? () => {
                    void (async () => {
                      const ok = await confirmDropSchema({
                        title: t('schemaTree.dropSchema'),
                        message: t('schemaTree.confirmDropSchema', { name: schemaName }),
                        confirmLabel: t('schemaTree.dropSchema'),
                        kind: 'warning',
                      });
                      if (!ok || !conn) return;
                      try {
                        await driverCommands.execute({
                          dbSessionId,
                          command: 'drop_schema',
                          input: { name: schemaName, cascade: true },
                          database: dbName,
                        });
                        await refreshDatabase(connectionId, dbName);
                      } catch (err) {
                        onShowMessage?.(
                          extractErrorMessage(err, t('schemaTree.dropSchemaFailed')),
                          'error',
                        );
                      }
                    })();
                  }
                : undefined,
            onDataTransfer: isProductFeatureEnabled('dataTransfer')
              ? () => openDataTransferWindow(prefill)
              : undefined,
            onCompareSchema: isProductFeatureEnabled('schemaDiff')
              ? () => openSchemaDiffWindow(prefill)
              : undefined,
            onCompareData: isProductFeatureEnabled('dataSync')
              ? () => openDataSyncWindow(prefill)
              : undefined,
          },
          readOnly,
          safeMode,
        }),
        menuPosition,
        returnFocusTarget,
        { focusTransferItemIds: ['drop-schema'] },
      );
    },
    [
      activeConnections,
      buildOpenTarget,
      confirmDropSchema,
      connections,
      onSelectConnection,
      onShowMessage,
      refreshDatabase,
      refreshSchema,
      safeMode,
      schemaLabels,
      t,
      viewActions,
    ],
  );

  const handleTableContextMenu = useCallback(
    (
      e: React.MouseEvent,
      args: {
        kind: 'table' | 'view';
        materializedView?: boolean;
        name: string;
        schema: string | null;
        dbName: string;
        connectionId: string;
        dbSessionId: string;
      },
    ) => {
      e.preventDefault();
      e.stopPropagation();
      const { menuPosition, returnFocusTarget } = prepareContextMenuOrigin(e);
      const {
        kind,
        materializedView = false,
        name,
        schema,
        dbName,
        connectionId,
        dbSessionId,
      } = args;
      const conn = connections.find((c) => c.id === connectionId);
      const dbMeta = conn ? DB_REGISTRY[conn.databaseType] : undefined;
      const readOnly = conn?.readOnly === true || dbMeta?.readOnly === true;
      const quoted = quoteRelationName(name, schema, conn?.databaseType ?? 'postgresql');
      const isView = kind === 'view';
      const origin = returnFocusTarget;
      const supportsErDiagram = dbMeta?.supportsErDiagram !== false;

      const refreshAfterMutation = () => {
        invalidateSchemaCache(dbSessionId, name);
        removeRelation(name, dbSessionId);
        const tableKey = `${dbSessionId}::${dbName}`;
        setDbTablesMap((prev) => {
          const current = prev[tableKey];
          if (!current) return prev;
          return {
            ...prev,
            [tableKey]: current.filter((item) => item.name !== name),
          };
        });
        void reloadDbTables(dbSessionId, dbName);
      };

      const handleGenerateTableSql = async (type: GeneratedSqlType) => {
        onSelectConnection(connectionId);
        if (dbSessionId) useSchemaStore.getState().setCurrentDatabase(dbName, dbSessionId);
        await activateDatabase(dbSessionId, dbName);
        const dbType = conn?.databaseType ?? 'postgresql';
        const tableSchema = await fetchTableSchemaForSqlGeneration({
          dbSessionId,
          connectionId,
          tableName: name,
          schema,
          database: dbName,
          databaseType: dbType,
        });
        const tableRef = schema ? `${schema}.${name}` : name;
        const sql = generateTableSqlWithFallbacks(tableSchema, type, dbType, {
          schemaPrefix: schema,
          tableName: name,
          tableRefLabel: tableRef,
        });
        viewActions?.newQuery?.(sql, { database: dbName, schema: schema ?? null });
      };

      const handleGenerateDdl = async () => {
        onSelectConnection(connectionId);
        if (dbSessionId) useSchemaStore.getState().setCurrentDatabase(dbName, dbSessionId);
        try {
          let ddl = '';
          try {
            ddl = await databaseCommands.getObjectDdl(
              dbSessionId,
              'table',
              name,
              schema,
              null,
              null,
              null,
              dbName,
            );
          } catch {
            const dialect = getSqlDialect(conn?.databaseType ?? 'postgresql');
            if (dialect) {
              const { sql, extractColumnIndex } = dialect.ddl.getTableDdlQuery(name);
              ddl = await getCachedDDL(
                dbSessionId,
                name,
                sql,
                (rows) => {
                  const row = rows[0];
                  const val = row?.[extractColumnIndex];
                  return typeof val === 'string' ? val : val != null ? String(val) : '';
                },
                dbName,
              );
            }
          }
          viewActions?.newQuery?.(ddl || `/* No DDL found for ${name} */`, {
            database: dbName,
            schema: schema ?? null,
          });
        } catch (err) {
          console.warn('Failed to generate DDL:', err);
          viewActions?.newQuery?.(`/* Failed to get DDL for ${name} */`, {
            database: dbName,
            schema: schema ?? null,
          });
        }
      };

      showWebContextMenu(
        buildSchemaTreeContextMenuItems({
          kind,
          labels: schemaLabels,
          handlers: {
            onExport:
              !isView && conn && dbSessionId && supportsFullTableExport(resolveExportScope(dbMeta))
                ? () => {
                    origin.focus({ preventScroll: true });
                    onExportTable({
                      tableName: name,
                      schema,
                      database: dbName,
                      connectionId,
                      dbSessionId,
                      databaseType: conn.databaseType,
                    });
                  }
                : undefined,
            onOpen: () => {
              onSelectConnection(connectionId);
              void activateDatabase(dbSessionId, dbName);
              if (isView) {
                onSelectTable(name, schema, dbName, 'view');
              } else {
                onSelectTable(name, schema, dbName);
              }
            },
            onGenerateSelect:
              kind === 'table' ? () => void handleGenerateTableSql('select') : undefined,
            onOpenStructure:
              kind === 'table' && viewActions?.openTableStructure
                ? () => viewActions.openTableStructure?.(name)
                : undefined,
            onGenerateInsert:
              kind === 'table' ? () => void handleGenerateTableSql('insert') : undefined,
            onGenerateUpdate:
              kind === 'table' ? () => void handleGenerateTableSql('update') : undefined,
            onGenerateDelete:
              kind === 'table' ? () => void handleGenerateTableSql('delete') : undefined,
            onGenerateDdl: kind === 'table' ? () => void handleGenerateDdl() : undefined,
            onCopyName: () => {
              void copyToClipboard(name);
            },
            onCopyDdl: () => {
              void (async () => {
                try {
                  const ddl = await fetchRelationDdl(
                    dbSessionId,
                    name,
                    dbName,
                    conn?.databaseType ?? 'postgresql',
                    isView,
                    schema,
                  );
                  if (ddl) {
                    await copyToClipboard(ddl);
                  }
                } catch (err) {
                  console.warn('Failed to copy DDL:', err);
                }
              })();
            },
            onFocusEr:
              kind === 'table' && supportsErDiagram
                ? () => {
                    onSelectConnection(connectionId);
                    // Explicit database: pass the right-clicked table's own
                    // database so a reused ER tab re-binds to it.
                    viewActions?.openErDiagram?.(name, dbName);
                  }
                : undefined,
            onNewQuery: () => {
              onSelectConnection(connectionId);
              if (dbSessionId) useSchemaStore.getState().setCurrentDatabase(dbName, dbSessionId);
              if (kind === 'table') {
                const query = buildQueryOpenContext(
                  {
                    connectionId,
                    dbSessionId,
                    databaseType: conn?.databaseType ?? 'postgresql',
                    database: dbName,
                    schema: schema ?? null,
                    tableName: name,
                    tableSchema: schema ?? null,
                    viewSchema: null,
                  },
                  { kind: 'select', source: 'table-action' },
                );
                viewActions?.newQuery?.(query.initialSql, query);
              } else {
                viewActions?.newQuery?.(undefined, { database: dbName, schema: null });
              }
            },
            onTruncate:
              kind === 'table' && !readOnly && !safeMode
                ? () => {
                    void (async () => {
                      const ok = await confirmTruncateTable({
                        title: t('schemaTree.truncate'),
                        message: t('schemaTree.confirmTruncate', { name }),
                        confirmLabel: t('schemaTree.truncate'),
                        kind: 'warning',
                      });
                      window.setTimeout(() => {
                        if (origin.isConnected) origin.focus({ preventScroll: true });
                      }, 0);
                      if (!ok) return;
                      const dialect = getSqlDialect(conn?.databaseType ?? 'postgresql');
                      const sql = dialect?.getTruncateTableSql
                        ? dialect.getTruncateTableSql(quoted)
                        : `TRUNCATE TABLE ${quoted}`;
                      try {
                        await queryCommands.executeQuery(
                          dbSessionId,
                          sql,
                          undefined,
                          dbName,
                          schema ?? null,
                        );
                      } catch (err) {
                        onShowMessage?.(
                          extractErrorMessage(err, t('schemaTree.truncateFailed')),
                          'error',
                        );
                      }
                    })();
                  }
                : undefined,
            onDrop:
              !readOnly && !safeMode
                ? () => {
                    void (async () => {
                      const ok = await confirmDropRelation({
                        title: t(isView ? 'schemaTree.dropView' : 'schemaTree.drop'),
                        message: t(
                          isView ? 'schemaTree.confirmDropView' : 'schemaTree.confirmDrop',
                          { name },
                        ),
                        confirmLabel: t(isView ? 'schemaTree.dropView' : 'schemaTree.drop'),
                        kind: 'warning',
                      });
                      if (!ok) return;
                      const sql = materializedView
                        ? `DROP MATERIALIZED VIEW ${quoted}`
                        : isView
                          ? `DROP VIEW ${quoted}`
                          : `DROP TABLE ${quoted}`;
                      try {
                        await queryCommands.executeQuery(
                          dbSessionId,
                          sql,
                          undefined,
                          dbName,
                          schema ?? null,
                        );
                        usePanelStore
                          .getState()
                          .removePanelsForRelation(connectionId, name, dbName);
                        refreshAfterMutation();
                      } catch (err) {
                        onShowMessage?.(
                          extractErrorMessage(err, t('schemaTree.dropRelationFailed')),
                          'error',
                        );
                      }
                    })();
                  }
                : undefined,
          },
          readOnly,
          safeMode,
          showErFocus: supportsErDiagram,
          showOpenStructure: Boolean(viewActions?.openTableStructure),
        }),
        menuPosition,
        returnFocusTarget,
        { focusTransferItemIds: ['export', 'truncate', 'drop', 'drop-view'] },
      );
    },
    [
      activateDatabase,
      confirmDropRelation,
      confirmTruncateTable,
      connections,
      onSelectConnection,
      onSelectTable,
      onShowMessage,
      onExportTable,
      reloadDbTables,
      removeRelation,
      safeMode,
      schemaLabels,
      setDbTablesMap,
      t,
      viewActions,
    ],
  );

  const handleCategoryContextMenu = useCallback(
    (e: React.MouseEvent, catKey: string, catId: string, connectionId: string) => {
      e.preventDefault();
      e.stopPropagation();
      const { menuPosition, returnFocusTarget } = prepareContextMenuOrigin(e);
      const conn = connections.find((c) => c.id === connectionId);
      const dbMeta = conn ? DB_REGISTRY[conn.databaseType] : undefined;
      const readOnly = conn?.readOnly === true || dbMeta?.readOnly === true;
      showWebContextMenu(
        buildSchemaTreeContextMenuItems({
          kind: 'category',
          labels: schemaLabels,
          readOnly,
          handlers: {
            onRefresh: () => {
              const entry = activeConnections[connectionId];
              if (!entry?.dbSessionId) return;
              if (!conn) return;

              const parts = catKey.split('::');
              const dbName = parts[1];
              if (!dbName) return;

              if (catId === 'tables' || catId === 'views') {
                const meta = DB_REGISTRY[conn.databaseType];
                const isMultiDb = shouldUseMultiDatabaseTree(meta, conn.database);
                if (isMultiDb) {
                  void reloadDbTables(entry.dbSessionId, dbName);
                } else {
                  void loadForConnection(entry.dbSessionId, {
                    preferredDatabase: dbName,
                    skipLoadTables: false,
                    databaseType: conn.databaseType,
                  });
                }
              } else {
                void reloadDbObjectCategory(entry.dbSessionId, catKey, catId, dbName);
              }
            },
            onNewTable:
              catId === 'tables' && !readOnly && viewActions?.createTable
                ? () => {
                    onSelectConnection(connectionId);
                    viewActions.createTable!();
                  }
                : undefined,
          },
          categoryId: catId,
        }),
        menuPosition,
        returnFocusTarget,
      );
    },
    [
      activeConnections,
      connections,
      loadForConnection,
      onSelectConnection,
      reloadDbObjectCategory,
      reloadDbTables,
      schemaLabels,
      viewActions,
    ],
  );

  const handleObjectContextMenu = useCallback(
    (e: React.MouseEvent, name: string) => {
      e.preventDefault();
      e.stopPropagation();
      const { menuPosition, returnFocusTarget } = prepareContextMenuOrigin(e);
      showWebContextMenu(
        [
          {
            kind: 'item',
            id: 'copy-name',
            label: schemaLabels.copyName,
            action: () => void copyToClipboard(name),
          },
        ],
        menuPosition,
        returnFocusTarget,
      );
    },
    [schemaLabels],
  );

  return {
    handleGroupContextMenu,
    handleConnectionContextMenu,
    handleDatabaseContextMenu,
    handleSchemaContextMenu,
    handleTableContextMenu,
    handleCategoryContextMenu,
    handleObjectContextMenu,
  };
}
