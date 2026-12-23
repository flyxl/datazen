import { useCallback } from 'react';
import { useI18n } from '../../hooks/useI18n';
import { useValuePresentationSnapshot } from '../../hooks/useValuePresentationSnapshot';
import { cn } from '../../lib/cn';
import { DB_REGISTRY } from '../../lib/databaseTypes';
import { formatPanelContextPath } from '../../lib/panelContextPath';
import { canOpenStructureEditor } from '../../lib/structureEditor/canOpenStructureEditor';
import { resolveExportScope } from '../../lib/exportCapability';
import { resolveCreateTableSchema } from '../../lib/structureEditor/resolveCreateTableSchema';
import { invalidateSchemaCache } from '../../lib/schemaCache';
import { getConnectionView } from '../../lib/connectionViews';
import { useConnectionSchemaField } from '../../stores/schemaStore';
import { onPanelClosed } from '../../stores/panelStore';
import {
  type Panel,
  type SubTabId,
  type TablePanel,
  type ViewPanel,
  type ErDiagramPanel,
  type RedisDbPanel,
  type CreateTablePanel,
  type ServerStatusPanel,
  type ServerStatusCache,
  type ProcessesPanel,
  type ProcessListCacheData,
} from '../../stores/panelStore';
import { noPrimaryKeyEditSpec, type TableContextInput } from '../../lib/tableSqlActions';
import { useConnectionStore } from '../../stores/connectionStore';
import { getSubTabs, getViewSubTabs } from './contentViewHelpers';
import { StructureView } from './StructureView';
import { TableView } from './TableView';
import { IndexesView } from './IndexesView';
import { ForeignKeysView } from './ForeignKeysView';
import { DDLView } from './DDLView';
import { QueryPanel } from './QueryPanel';
import { TableStructureEditor } from './TableStructureEditor';
import { ErDiagramView } from './ErDiagramView';
import { ObjectBrowser } from './ObjectBrowser';
import { DatabaseObjectView } from './DatabaseObjectView';
import { PrivilegeView } from './PrivilegeView';
import { ProcessListView } from './ProcessListView';
import { ServerStatusView } from './ServerStatusView';
import type { ContentViewCallbacks } from './query/aiDraftBridge';
import type { KvSlotState } from '@datazen/driver-sdk';

export interface PanelContentRendererProps {
  activePanel: Panel | null;
  /** Pane the active tab's editor actions route to; `null` = not split yet. */
  focusedPaneId?: string | null;
  currentDatabase: string | null;
  onSetSubTab: (panelId: string, subTab: SubTabId) => void;
  onExitStructureEditing: (panelId: string) => void;
  onEditTableStructure: (name: string) => void;
  onSelectTable: (table: string, schema: string | null, database: string) => void;
  onOpenErDiagram: (focus?: string, database?: string) => void;
  onClosePanel: (panelId: string) => void;
  onRefresh: () => void;
  /** 将进程/仪表盘面板自身数据写回对应面板（与 connectionId 绑定）。 */
  onUpdatePanelData: (panelId: string, data: unknown) => void;
  /** S3-B2: Navigation and AI draft bridge callbacks from ContentView. */
  callbacks?: ContentViewCallbacks;
  /**
   * Host-owned selection/dirty atom of a KV panel, forwarded to the driver's
   * connection view so the workbench can publish what the KV slots read.
   * Undefined for non-KV panels.
   */
  kvSlotState?: KvSlotState;
}

export function PanelContentRenderer({
  activePanel,
  focusedPaneId,
  currentDatabase,
  onSetSubTab,
  onExitStructureEditing,
  onEditTableStructure,
  onSelectTable,
  onOpenErDiagram,
  onClosePanel,
  onRefresh,
  onUpdatePanelData,
  callbacks,
  kvSlotState,
}: PanelContentRendererProps) {
  // Bound before the early return below so the registrar keeps a stable identity
  // across renders; a fresh function per render would re-run the driver's
  // registration effect on every commit.
  const panelId = activePanel?.id;
  const registerPanelClose = useCallback(
    (handler: () => void) => onPanelClosed(panelId ?? '', handler),
    [panelId],
  );

  if (!activePanel) {
    return null;
  }

  const databaseMeta = DB_REGISTRY[activePanel.databaseType];
  if (databaseMeta?.connectionView === 'document' && activePanel.type === 'table') {
    const DocumentView = getConnectionView(databaseMeta.connectionView);
    return (
      <DocumentView
        key={activePanel.id}
        panelId={activePanel.id}
        onPanelClosed={registerPanelClose}
        dbSessionId={activePanel.dbSessionId}
        connectionId={activePanel.connectionId}
        connectionName={activePanel.connectionName}
        databaseType={activePanel.databaseType}
        initialDatabase={activePanel.database}
        initialCollection={activePanel.tableName}
        isActive
      />
    );
  }

  if (databaseMeta?.isKeyValue === true) {
    const kvPanel = activePanel as RedisDbPanel;
    const viewMode = databaseMeta.connectionView ?? 'sql';
    const KvView = getConnectionView(viewMode);
    return (
      <KvView
        key={activePanel.id}
        panelId={activePanel.id}
        onPanelClosed={registerPanelClose}
        dbSessionId={activePanel.dbSessionId}
        connectionId={activePanel.connectionId}
        connectionName={activePanel.connectionName}
        databaseType={activePanel.databaseType}
        initialDatabase={kvPanel.dbName}
        hideSidebar
        isActive
        kvSlotState={kvSlotState}
        {...(kvPanel.pendingAction ? { pendingAction: kvPanel.pendingAction } : {})}
      />
    );
  }

  return (
    <SqlPanelContent
      panel={activePanel}
      focusedPaneId={focusedPaneId}
      currentDatabase={currentDatabase}
      onSetSubTab={onSetSubTab}
      onExitStructureEditing={onExitStructureEditing}
      onEditTableStructure={onEditTableStructure}
      onSelectTable={onSelectTable}
      onOpenErDiagram={onOpenErDiagram}
      onClosePanel={onClosePanel}
      onRefresh={onRefresh}
      onUpdatePanelData={onUpdatePanelData}
      callbacks={callbacks}
    />
  );
}

interface SqlPanelContentProps {
  panel: Panel;
  /** Pane the tab's editor actions route to; `null` = not split yet. */
  focusedPaneId?: string | null;
  currentDatabase: string | null;
  onSetSubTab: (panelId: string, subTab: SubTabId) => void;
  onExitStructureEditing: (panelId: string) => void;
  onEditTableStructure: (name: string) => void;
  onSelectTable: (table: string, schema: string | null, database: string) => void;
  onOpenErDiagram: (focus?: string, database?: string) => void;
  onClosePanel: (panelId: string) => void;
  onRefresh: () => void;
  onUpdatePanelData: (panelId: string, data: unknown) => void;
  callbacks?: ContentViewCallbacks;
}

/**
 * The "Edit in SQL" escape-hatch click of a table panel whose grid cannot
 * address rows (DB-16). Returns `undefined` when this mount cannot open a
 * query tab (no callbacks threaded) — `TableView` then keeps the exact
 * pre-DB-16 banner shape.
 *
 * The handler goes through the generic `openSqlEditorForTable` callback so
 * the created query tab gets the same database/schema binding as the
 * schema-tree SELECT/INSERT actions: one code path, one context contract.
 */
function tablePanelEditInSql(
  panel: TablePanel,
  currentDatabase: string | null,
  callbacks?: ContentViewCallbacks,
): (() => void) | undefined {
  const open = callbacks?.openSqlEditorForTable;
  if (!open) return undefined;
  const input: TableContextInput = {
    connectionId: panel.connectionId,
    dbSessionId: panel.dbSessionId,
    databaseType: panel.databaseType,
    database: panel.database ?? currentDatabase ?? '',
    schema: panel.tableSchema ?? null,
    tableSchema: panel.tableSchema ?? null,
    viewSchema: null,
    tableName: panel.tableName,
  };
  return () => open(input, noPrimaryKeyEditSpec(input));
}

function SqlPanelContent({
  panel,
  focusedPaneId,
  currentDatabase,
  onSetSubTab,
  onExitStructureEditing,
  onEditTableStructure,
  onSelectTable,
  onOpenErDiagram,
  onClosePanel,
  onRefresh,
  onUpdatePanelData,
  callbacks,
}: SqlPanelContentProps) {
  const { t } = useI18n();
  const savedConnection = useConnectionStore((s) =>
    panel.connectionId ? s.connections.find((c) => c.id === panel.connectionId) : undefined,
  );
  const panelDbMeta = DB_REGISTRY[panel.databaseType];
  const panelIsReadOnly = panelDbMeta?.readOnly === true || savedConnection?.readOnly === true;
  const panelShowStructureEditor = canOpenStructureEditor(panelDbMeta) && !panelIsReadOnly;
  const panelExportScope = resolveExportScope(panelDbMeta);
  // Value presentation (issue-32 T06): the stored snapshot threads through
  // to the table / view grids below; DataTable falls back to its default
  // snapshot when the stored config is empty (default-off).
  const presentationSnapshot = useValuePresentationSnapshot();

  if (panel.type === 'table') {
    return (
      <>
        <SubTabBar
          tabs={getSubTabs(t, panelIsReadOnly)}
          activeTab={panel.subTab}
          onSelect={(id) => onSetSubTab(panel.id, id)}
          contextPath={formatPanelContextPath({
            connectionName: panel.connectionName,
            database: panel.database ?? currentDatabase,
            schema: panel.tableSchema,
          })}
        />
        <div className="flex min-h-0 flex-1 flex-col">
          {panel.subTab === 'data' && (
            <TableView
              panelId={panel.id}
              dbSessionId={panel.dbSessionId}
              database={panel.database ?? currentDatabase ?? ''}
              connectionId={panel.connectionId}
              schema={panel.tableSchema ?? null}
              tableName={panel.tableName}
              databaseType={panel.databaseType}
              readOnly={panelIsReadOnly}
              dataExportCapability={panelExportScope}
              onEditInSql={tablePanelEditInSql(panel, currentDatabase, callbacks)}
              presentationSnapshot={presentationSnapshot}
            />
          )}
          {panel.subTab === 'structure' &&
            (panel.structureEditing ? (
              <TableStructureEditor
                dbSessionId={panel.dbSessionId}
                connectionId={panel.connectionId}
                databaseType={panel.databaseType}
                database={panel.database ?? currentDatabase ?? ''}
                schema={panel.tableSchema ?? null}
                mode="alter"
                tableName={panel.tableName}
                showBackButton
                onSuccess={() => {
                  invalidateSchemaCache(panel.dbSessionId, panel.tableName);
                  onExitStructureEditing(panel.id);
                  onRefresh();
                }}
                onCancel={() => onExitStructureEditing(panel.id)}
              />
            ) : (
              <StructureView
                dbSessionId={panel.dbSessionId}
                tableName={panel.tableName}
                database={panel.database ?? currentDatabase ?? ''}
                targetColumn={panel.targetColumn}
                onEditStructure={
                  panelShowStructureEditor ? () => onEditTableStructure(panel.tableName) : undefined
                }
              />
            ))}
          {panel.subTab === 'indexes' && (
            <IndexesView
              dbSessionId={panel.dbSessionId}
              database={panel.database ?? currentDatabase ?? ''}
              tableName={panel.tableName}
              databaseType={panel.databaseType}
              onEditStructure={
                panelShowStructureEditor ? () => onSetSubTab(panel.id, 'structure') : undefined
              }
            />
          )}
          {panel.subTab === 'foreignKeys' && (
            <ForeignKeysView
              dbSessionId={panel.dbSessionId}
              database={panel.database ?? currentDatabase ?? ''}
              tableName={panel.tableName}
            />
          )}
          {panel.subTab === 'ddl' && (
            <DDLView
              dbSessionId={panel.dbSessionId}
              tableName={panel.tableName}
              database={panel.database ?? currentDatabase ?? ''}
              databaseType={panel.databaseType}
            />
          )}
        </div>
      </>
    );
  }

  if (panel.type === 'view') {
    return (
      <>
        <SubTabBar
          tabs={getViewSubTabs(t)}
          activeTab={(panel as ViewPanel).subTab}
          onSelect={(id) => onSetSubTab(panel.id, id)}
          contextPath={formatPanelContextPath({
            connectionName: panel.connectionName,
            database: (panel as ViewPanel).database ?? currentDatabase,
            schema: (panel as ViewPanel).viewSchema,
          })}
        />
        <div className="flex min-h-0 flex-1 flex-col">
          {(panel as ViewPanel).subTab === 'data' && (
            <TableView
              panelId={panel.id}
              dbSessionId={panel.dbSessionId}
              connectionId={panel.connectionId}
              database={(panel as ViewPanel).database ?? currentDatabase ?? ''}
              schema={(panel as ViewPanel).viewSchema ?? null}
              tableName={(panel as ViewPanel).viewName}
              databaseType={panel.databaseType}
              readOnly={true}
              // The view panel is read-only because it is a **view**, not
              // because the connection is (DB-05).
              readOnlyReason="view"
              dataExportCapability={panelExportScope}
              presentationSnapshot={presentationSnapshot}
            />
          )}
          {(panel as ViewPanel).subTab === 'structure' && (
            <StructureView
              dbSessionId={panel.dbSessionId}
              connectionId={panel.connectionId}
              relationSchema={panel.viewSchema ?? null}
              tableName={(panel as ViewPanel).viewName}
              database={(panel as ViewPanel).database ?? currentDatabase ?? ''}
            />
          )}
          {(panel as ViewPanel).subTab === 'ddl' && (
            <DDLView
              dbSessionId={panel.dbSessionId}
              relationSchema={panel.viewSchema ?? null}
              tableName={(panel as ViewPanel).viewName}
              database={(panel as ViewPanel).database ?? currentDatabase ?? ''}
              databaseType={panel.databaseType}
              isView
            />
          )}
        </div>
      </>
    );
  }

  if (panel.type === 'query') {
    return (
      <QueryPanel
        panelId={panel.id}
        focusedPaneId={focusedPaneId}
        dbSessionId={panel.dbSessionId}
        connectionId={panel.connectionId}
        connectionName={panel.connectionName}
        databaseType={panel.databaseType}
        database={panel.database}
        schema={panel.schema}
        namespacePath={panel.namespacePath}
        callbacks={callbacks}
      />
    );
  }

  if (panel.type === 'create-table') {
    const createPanel = panel as CreateTablePanel;
    const panelDatabase = createPanel.database ?? currentDatabase;
    const schema = resolveCreateTableSchema(panel.databaseType, {
      currentDatabase: panelDatabase,
      contextSchema: createPanel.tableSchema,
    });
    return (
      <CreateTablePanelContent
        dbSessionId={panel.dbSessionId}
        connectionId={panel.connectionId}
        databaseType={panel.databaseType}
        database={panelDatabase}
        schema={schema}
        onSuccess={() => {
          onClosePanel(panel.id);
          onRefresh();
        }}
        onCancel={() => onClosePanel(panel.id)}
      />
    );
  }

  if (panel.type === 'er-diagram') {
    const erDatabase = (panel as ErDiagramPanel).database ?? currentDatabase;
    if (!erDatabase) return null;
    return (
      <div className="flex min-h-0 flex-1 flex-col">
        <ErDiagramView
          dbSessionId={panel.dbSessionId}
          database={erDatabase}
          schema={(panel as ErDiagramPanel).schema ?? null}
          focusTable={(panel as ErDiagramPanel).focusTable}
          onSelectTable={onSelectTable}
          // A node focus inside the diagram must keep the diagram's own
          // database bound, not re-follow the session pointer.
          onFocusTable={(table) => onOpenErDiagram(table, erDatabase)}
        />
      </div>
    );
  }

  if (panel.type === 'objects') {
    return (
      <ObjectBrowser
        key={JSON.stringify([panel.dbSessionId, currentDatabase])}
        readOnly={panelIsReadOnly}
        dbSessionId={panel.dbSessionId}
        databaseType={panel.databaseType}
        database={currentDatabase ?? ''}
      />
    );
  }

  if (panel.type === 'privileges') {
    return (
      <PrivilegeView
        key={JSON.stringify([panel.dbSessionId, currentDatabase, panelIsReadOnly])}
        readOnly={panelIsReadOnly}
        dbSessionId={panel.dbSessionId}
        databaseType={panel.databaseType}
        database={currentDatabase}
      />
    );
  }

  if (panel.type === 'server-status') {
    const sp = panel as ServerStatusPanel;
    return (
      <ServerStatusView
        key={panel.id}
        dbSessionId={panel.dbSessionId}
        connectionName={panel.connectionName}
        panelId={panel.id}
        initialData={sp.data}
        onDataChange={(data) =>
          onUpdatePanelData(panel.id, {
            ...sp.data,
            status: data.status,
            variables: data.variables,
            history: data.history,
          } satisfies ServerStatusCache)
        }
      />
    );
  }

  if (panel.type === 'processes') {
    const pp = panel as ProcessesPanel;
    return (
      <ProcessListView
        key={JSON.stringify([panel.id, panel.dbSessionId, panelIsReadOnly])}
        readOnly={panelIsReadOnly}
        dbSessionId={panel.dbSessionId}
        connectionName={panel.connectionName}
        panelId={panel.id}
        initialData={pp.data}
        onDataChange={(data) =>
          onUpdatePanelData(panel.id, {
            ...pp.data,
            rows: data.rows,
            columns: data.columns,
          } satisfies ProcessListCacheData)
        }
      />
    );
  }

  if (panel.type === 'db-object') {
    return (
      <DatabaseObjectView
        dbSessionId={panel.dbSessionId}
        databaseType={panel.databaseType}
        database={
          (panel as import('../../stores/panelStore').DatabaseObjectPanel).objectDatabase ??
          currentDatabase ??
          ''
        }
        objectKind={(panel as import('../../stores/panelStore').DatabaseObjectPanel).objectKind}
        objectName={(panel as import('../../stores/panelStore').DatabaseObjectPanel).objectName}
        objectSchema={(panel as import('../../stores/panelStore').DatabaseObjectPanel).objectSchema}
        objectSignature={
          (panel as import('../../stores/panelStore').DatabaseObjectPanel).objectSignature
        }
        objectTargetSchema={
          (panel as import('../../stores/panelStore').DatabaseObjectPanel).objectTargetSchema
        }
        objectTargetName={
          (panel as import('../../stores/panelStore').DatabaseObjectPanel).objectTargetName
        }
      />
    );
  }

  return null;
}

interface CreateTablePanelContentProps {
  dbSessionId: string;
  connectionId: string;
  databaseType: import('../../types').DatabaseType;
  database: string | null;
  schema: string | null;
  onSuccess: () => void;
  onCancel: () => void;
}

/** Ensures multi-db session is on the target database before rendering the editor. */
function CreateTablePanelContent({
  dbSessionId,
  connectionId,
  databaseType,
  database,
  schema,
  onSuccess,
  onCancel,
}: CreateTablePanelContentProps) {
  const { t } = useI18n();
  const isMultiDb = useConnectionSchemaField(dbSessionId, 'isMultiDatabase');
  // No use_database IPC gate — the editor's queries pin `database`
  // explicitly and the backend switches the session lazily.
  if (isMultiDb && !database) {
    return (
      <div className="flex flex-1 items-center justify-center text-sm text-fg-muted">
        {t('common.loading')}
      </div>
    );
  }

  return (
    <TableStructureEditor
      dbSessionId={dbSessionId}
      connectionId={connectionId}
      databaseType={databaseType}
      database={database ?? ''}
      schema={schema}
      mode="create"
      onSuccess={onSuccess}
      onCancel={onCancel}
    />
  );
}

function SubTabBar({
  tabs,
  activeTab,
  onSelect,
  contextPath,
}: {
  tabs: { id: SubTabId; label: string }[];
  activeTab: SubTabId;
  onSelect: (id: SubTabId) => void;
  contextPath?: string;
}) {
  return (
    <div className="@container flex shrink-0 items-center border-b border-edge bg-surface-alt">
      <div className="flex min-w-0 flex-1 overflow-x-auto">
        {tabs.map((tab) => (
          <button
            key={tab.id}
            type="button"
            data-testid={`sub-tab-${tab.id}`}
            aria-pressed={activeTab === tab.id}
            className={cn(
              'relative shrink-0 whitespace-nowrap px-5 py-2 text-[13px] transition-colors',
              activeTab === tab.id
                ? 'bg-surface text-fg font-medium'
                : 'text-fg-secondary hover:text-fg',
            )}
            onClick={() => onSelect(tab.id)}
          >
            {tab.label}
            <span
              className={cn(
                'absolute inset-x-0 bottom-0 h-0.5 bg-accent transition-opacity duration-300',
                activeTab === tab.id ? 'opacity-100' : 'opacity-0',
              )}
            />
          </button>
        ))}
      </div>
      {contextPath ? (
        <span
          data-testid="panel-context-path"
          className="max-w-[45%] shrink-0 truncate px-4 text-xs text-fg-muted @max-[480px]:hidden"
          title={contextPath}
        >
          {contextPath}
        </span>
      ) : null}
    </div>
  );
}
