import {
  AlertCircle,
  Braces,
  ChevronDown,
  ChevronRight,
  Database,
  Eye,
  FolderClosed,
  FolderOpen,
  Plus,
  Table2,
} from 'lucide-react';
import { DbTypeBadge } from '../../../components/DbTypeBadge';
import { ThemedIcon } from '../../../components/ThemedIcon';
import type { VirtualTreeItemAria } from '@datazen/ui';
import { cn } from '../../../lib/cn';
import { useSchemaStore } from '../../../stores/schemaStore';
import type { I18nKey } from '../../../locales';
import type { ConnectionConfig } from '../../../types';
import { DB_REGISTRY } from '../../../lib/databaseTypes';
import { capabilitiesForDbSession, relationSchemaFor } from '../../../lib/driverCapabilities';
import type { ConnectionEntry } from '../../../stores/activeConnectionStore';
import { LEAF_KIND_ICON } from '../schema-tree/schemaTreeCategories';
import { setDragPayload } from '../schema-tree/schemaTreeDrag';
import { PINNED_GROUP_KEY, RECENT_GROUP_KEY } from '../../../lib/connectionLocator';
import type { ConnectionNavigatorTreeProps, UnifiedRow } from './types';
import { connectionExpandedState } from './treeRowAria';
import { createDragGhost, depthPadding, namespaceLeafContext, removeDragGhost } from './utils';
import { useKvDbCounts } from './useKvDbCounts';
import { Spinner } from '../../../components/ui/Spinner';

/** Parse the numeric database index from a `db{n}` name; NaN when not a db name. */
function dbIndexFromName(dbName: string): number {
  return Number(dbName.replace(/^db/, ''));
}

export type GroupDropTarget = { groupName: string; target: 'header' | 'empty' };

export interface NavigatorTreeRowProps {
  row: UnifiedRow;
  /**
   * `role` / `aria-level` / `aria-expanded` for this row, computed once by
   * `navigatorRowAria` and spread at the position where those three attributes
   * used to be written out by hand. Empty for the two decoration rows.
   */
  itemProps: VirtualTreeItemAria;
  t: (key: I18nKey, params?: Record<string, string | number>) => string;
  connections: ConnectionConfig[];
  activeConnections: Record<string, ConnectionEntry | undefined>;
  dropTarget: { id: string; position: 'before' | 'after'; targetGroup?: string } | null;
  expandedDbs: Set<string>;
  onNewConnection: () => void;
  onSelectConnection: (connectionId: string) => void;
  onSelectTable: ConnectionNavigatorTreeProps['onSelectTable'];
  onSelectKvDb?: (connectionId: string, dbName: string) => void;
  toggleGroup: (group: string) => void;
  toggleConnection: (connectionId: string, sectionGroup: string) => void;
  toggleDb: (connectionId: string, dbSessionId: string, dbName: string) => void;
  toggleSchema: (schemaKey: string) => void;
  toggleCategory: (catKey: string, catId: string, dbSessionId: string, dbName: string) => void;
  activateDatabase: (dbSessionId: string, dbName: string) => Promise<void>;
  ensureNamespacePath: (segments: string[], dbSessionId: string) => Promise<void>;
  setExpandedDbs: React.Dispatch<React.SetStateAction<Set<string>>>;
  handleGroupContextMenu: (e: React.MouseEvent, groupName: string) => void;
  handleConnectionContextMenu: (
    e: React.MouseEvent<HTMLElement>,
    conn: ConnectionConfig,
    sectionGroup: string,
  ) => void;
  handleDatabaseContextMenu: (e: React.MouseEvent, dbName: string, connectionId: string) => void;
  handleSchemaContextMenu: (
    e: React.MouseEvent,
    schemaName: string,
    dbName: string,
    connectionId: string,
  ) => void;
  handleTableContextMenu: (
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
  ) => void;
  handleCategoryContextMenu: (
    e: React.MouseEvent,
    catKey: string,
    catId: string,
    connectionId: string,
  ) => void;
  handleObjectContextMenu: (e: React.MouseEvent, name: string) => void;
  handleConnectionClick: (conn: ConnectionConfig, sectionGroup: string) => void;
  handleConnectionDoubleClick: (conn: ConnectionConfig, sectionGroup: string) => void;
  handleDragStart: (e: React.DragEvent, connId: string) => void;
  handleDragOver: (e: React.DragEvent, targetId: string, targetSectionGroup?: string) => void;
  handleDragLeave: (e: React.DragEvent) => void;
  handleDragEnd: () => void;
  handleDrop: (e: React.DragEvent) => void;
  groupDropTarget?: GroupDropTarget | null;
  handleGroupDragOver?: (
    e: React.DragEvent,
    groupName: string,
    target?: 'header' | 'empty',
  ) => void;
  handleGroupDragLeave?: (e: React.DragEvent) => void;
  handleGroupDrop?: (e: React.DragEvent, groupName: string) => void;
  handleSectionDragOver?: (e: React.DragEvent, section: string) => void;
  handleSectionDrop?: (e: React.DragEvent, section: string) => void;
  renderStatusDot: (connectionId: string) => React.ReactNode;
  viewActions?: {
    openObject?: (
      kind: 'function' | 'procedure' | 'trigger' | 'sequence' | 'type',
      name: string,
      schema?: string,
      signature?: string,
      targetSchema?: string,
      targetName?: string,
      database?: string,
    ) => void;
  };
}

export function NavigatorTreeRow({
  row,
  itemProps,
  t,
  connections,
  activeConnections,
  dropTarget,
  expandedDbs,
  onNewConnection,
  onSelectConnection,
  onSelectTable,
  onSelectKvDb,
  toggleGroup,
  toggleConnection,
  toggleDb,
  toggleSchema,
  toggleCategory,
  activateDatabase,
  ensureNamespacePath,
  setExpandedDbs,
  handleGroupContextMenu,
  handleConnectionContextMenu,
  handleDatabaseContextMenu,
  handleSchemaContextMenu,
  handleTableContextMenu,
  handleCategoryContextMenu,
  handleObjectContextMenu,
  handleConnectionClick,
  handleConnectionDoubleClick,
  handleDragStart,
  handleDragOver,
  handleDragLeave,
  handleDragEnd,
  handleDrop,
  groupDropTarget,
  handleGroupDragOver,
  handleGroupDragLeave,
  handleGroupDrop,
  handleSectionDragOver,
  handleSectionDrop,
  renderStatusDot,
  viewActions,
}: NavigatorTreeRowProps) {
  const kvDb = row.type === 'kv-db' ? row : null;
  const dbCounts = useKvDbCounts(kvDb?.dbSessionId, kvDb?.dbCountsCommand);
  switch (row.type) {
    case 'section':
      return (
        <div
          data-section-header
          data-section={row.section}
          {...itemProps}
          tabIndex={0}
          className={cn(
            'flex w-full select-none items-center gap-1.5 px-2 py-1 text-[11px] font-semibold uppercase tracking-wider text-fg-muted cursor-pointer hover:bg-surface-raised/50',
          )}
          onClick={() =>
            toggleGroup(row.section === 'pinned' ? PINNED_GROUP_KEY : RECENT_GROUP_KEY)
          }
          onKeyDown={(e) => {
            if (e.key === 'Enter' || e.key === ' ') {
              e.preventDefault();
              toggleGroup(row.section === 'pinned' ? PINNED_GROUP_KEY : RECENT_GROUP_KEY);
            }
          }}
          onDragOver={(e) => handleSectionDragOver?.(e, row.section)}
          onDrop={(e) => handleSectionDrop?.(e, row.section)}
        >
          {row.expanded ? (
            <ChevronDown className="pointer-events-none h-3 w-3 shrink-0 text-fg-muted" />
          ) : (
            <ChevronRight className="pointer-events-none h-3 w-3 shrink-0 text-fg-muted" />
          )}
          <ThemedIcon
            id="schema.schema"
            className="pointer-events-none h-3.5 w-3.5 shrink-0 text-amber-400"
            fallback={row.expanded ? FolderOpen : FolderClosed}
          />
          <span className="pointer-events-none">{row.displayName}</span>
          <span className="pointer-events-none text-[10px] font-normal">({row.count})</span>
        </div>
      );

    case 'group': {
      const isDropTarget =
        groupDropTarget?.groupName === row.groupName && groupDropTarget?.target === 'header';
      return (
        <div
          data-group-header
          data-group-name={row.groupName}
          {...itemProps}
          className={cn(
            'flex cursor-pointer select-none items-center gap-1.5 px-2 py-1 transition-colors hover:bg-surface-raised/50',
            isDropTarget && 'bg-accent/20 ring-1 ring-accent rounded-sm',
          )}
          onClick={() => toggleGroup(row.groupName)}
          onContextMenu={(e) => handleGroupContextMenu(e, row.groupName)}
          onDragOver={(e) => handleGroupDragOver?.(e, row.groupName, 'header')}
          onDragLeave={handleGroupDragLeave}
          onDrop={(e) => handleGroupDrop?.(e, row.groupName)}
        >
          {row.expanded ? (
            <ChevronDown className="pointer-events-none h-3 w-3 shrink-0 text-fg-muted" />
          ) : (
            <ChevronRight className="pointer-events-none h-3 w-3 shrink-0 text-fg-muted" />
          )}
          <ThemedIcon
            id="schema.schema"
            className="pointer-events-none h-3.5 w-3.5 shrink-0 text-amber-400"
            fallback={row.expanded ? FolderOpen : FolderClosed}
          />
          <span className="pointer-events-none text-[13px] font-semibold text-fg">
            {row.displayName}
          </span>
          <span className="pointer-events-none text-[11px] text-fg-muted">({row.count})</span>
        </div>
      );
    }

    case 'connection': {
      const isTargetGroup =
        row.sectionGroup !== RECENT_GROUP_KEY &&
        row.sectionGroup !== PINNED_GROUP_KEY &&
        (dropTarget?.targetGroup ?? '') === (row.sectionGroup ?? '');
      const showDropBefore =
        isTargetGroup && dropTarget?.id === row.conn.id && dropTarget.position === 'before';
      const showDropAfter =
        isTargetGroup && dropTarget?.id === row.conn.id && dropTarget.position === 'after';
      const matchTitle = row.match ? `${row.match.reason}: ${row.match.context}` : undefined;
      // One owner, two consumers: the chevron button below and the treeitem
      // itself (via `navigatorRowAria`) both read this, so a screen reader
      // walking the treeitem and a mouse user on the chevron can never disagree
      // about whether the connection is open.
      const expandedState = connectionExpandedState(row);

      return (
        <div
          className="select-none"
          onDragOver={(e) => handleDragOver(e, row.conn.id, row.sectionGroup)}
          onDrop={handleDrop}
        >
          {showDropBefore && (
            <div className="pointer-events-none mx-2 h-[2px] rounded-full bg-accent" />
          )}
          <div
            data-conn-item
            data-conn-id={row.conn.id}
            data-conn-name={row.conn.name}
            data-conn-group={row.sectionGroup}
            {...itemProps}
            tabIndex={-1}
            draggable
            onDragStart={(e) => handleDragStart(e, row.conn.id)}
            onDragOver={(e) => handleDragOver(e, row.conn.id, row.sectionGroup)}
            onDragLeave={handleDragLeave}
            onDragEnd={handleDragEnd}
            onDrop={handleDrop}
            title={matchTitle}
            data-search-match-reason={row.match?.reason}
            data-search-match-context={row.match?.context}
            className={cn(
              'group relative flex cursor-default select-none items-center gap-1.5 py-1 pr-2 text-[13px] transition-colors',
              row.isSelected
                ? 'bg-accent/10 text-fg'
                : 'text-fg-secondary hover:bg-surface-raised hover:text-fg',
            )}
            style={{ paddingLeft: depthPadding(row.depth) }}
            onClick={() => handleConnectionClick(row.conn, row.sectionGroup)}
            onDoubleClick={() => handleConnectionDoubleClick(row.conn, row.sectionGroup)}
            onContextMenu={(e) => handleConnectionContextMenu(e, row.conn, row.sectionGroup)}
          >
            {row.isSelected && <span className="absolute inset-y-0 left-0 w-0.5 bg-accent" />}
            <button
              type="button"
              className="flex h-4 w-4 shrink-0 items-center justify-center rounded text-fg-muted hover:text-fg"
              onClick={(e) => {
                e.stopPropagation();
                if (row.status === 'connected') {
                  toggleConnection(row.conn.id, row.sectionGroup);
                } else {
                  handleConnectionDoubleClick(row.conn, row.sectionGroup);
                }
              }}
              onDoubleClick={(e) => e.stopPropagation()}
              aria-expanded={expandedState}
            >
              {(row.status === 'connected' || row.status === 'connecting') && row.expanded ? (
                <ChevronDown className="h-3 w-3" />
              ) : (
                <ChevronRight className="h-3 w-3" />
              )}
            </button>
            <DbTypeBadge databaseType={row.conn.databaseType} size={18} className="shrink-0" />
            <span className="min-w-0 flex-1 truncate font-medium">{row.conn.name}</span>
            {renderStatusDot(row.conn.id)}
          </div>
          {showDropAfter && (
            <div className="pointer-events-none mx-2 h-[2px] rounded-full bg-accent" />
          )}
        </div>
      );
    }

    case 'db':
      return (
        <button
          type="button"
          data-testid="schema-tree-node"
          data-tree-node="db"
          data-conn-id={row.connectionId}
          data-db-name={row.dbName}
          {...itemProps}
          className="flex w-full items-center gap-1.5 py-1 pr-2 text-left text-[13px] hover:bg-surface-raised text-fg-secondary"
          style={{ paddingLeft: depthPadding(row.depth) }}
          onClick={() => void toggleDb(row.connectionId, row.dbSessionId, row.dbName)}
          onContextMenu={(e) => handleDatabaseContextMenu(e, row.dbName, row.connectionId)}
        >
          {row.expanded ? (
            <ChevronDown className="h-3 w-3 shrink-0" />
          ) : (
            <ChevronRight className="h-3 w-3 shrink-0" />
          )}
          <ThemedIcon
            id="schema.database"
            className="h-3.5 w-3.5 shrink-0 text-teal-400"
            fallback={Database}
          />
          <span className="selectable min-w-0 truncate">{row.dbName}</span>
          {row.loading && <Spinner size="sm" tone="muted" className="shrink-0" />}
          {!row.loading && row.isOpen && (
            // Only open databases carry a marker: a solid green dot meaning the
            // database is open (expanded, or still holding a pool that "Close
            // Database Connection" would release). A closed database shows
            // nothing — an empty ring on every closed node said no more than
            // the absence of a dot, while implying the tree knew more than it did.
            <span
              data-db-open="true"
              title={t('schemaTree.databaseOpen')}
              aria-label={t('schemaTree.databaseOpenAria')}
              className={cn('h-1.5 w-1.5 shrink-0 rounded-full bg-green-500')}
            />
          )}
        </button>
      );

    case 'schema':
      return (
        <button
          type="button"
          data-testid="schema-tree-node"
          data-tree-node="schema"
          data-schema-name={row.schemaName}
          {...itemProps}
          className="flex w-full items-center gap-1.5 py-1 pr-2 text-left text-[13px] hover:bg-surface-raised text-fg-secondary"
          style={{ paddingLeft: depthPadding(row.depth) }}
          onClick={() => toggleSchema(`${row.connectionId}::${row.dbName}::${row.schemaName}`)}
          onContextMenu={(e) =>
            handleSchemaContextMenu(e, row.schemaName, row.dbName, row.connectionId)
          }
        >
          {row.expanded ? (
            <ChevronDown className="h-3 w-3 shrink-0" />
          ) : (
            <ChevronRight className="h-3 w-3 shrink-0" />
          )}
          <ThemedIcon
            id="schema.schema"
            className="h-3.5 w-3.5 shrink-0 text-teal-400"
            fallback={row.expanded ? FolderOpen : FolderClosed}
          />
          <span className="min-w-0 truncate">{row.schemaName || t('common.default')}</span>
        </button>
      );

    case 'category': {
      const catConnectionId = row.key.split('::')[0];
      return (
        <button
          type="button"
          data-testid="schema-tree-node"
          data-tree-node="category"
          data-cat-id={row.cat.id}
          data-cat-key={row.key}
          {...itemProps}
          className="flex w-full items-center gap-1.5 py-1 pr-2 text-left text-[13px] text-fg-secondary hover:bg-surface-raised"
          style={{ paddingLeft: depthPadding(row.depth) }}
          onClick={() => {
            const conn = connections.find((c) => c.id === catConnectionId);
            const dbSessionId = conn ? (activeConnections[conn.id]?.dbSessionId ?? '') : '';
            void toggleCategory(row.key, row.cat.id, dbSessionId, row.dbName);
          }}
          onContextMenu={(e) => handleCategoryContextMenu(e, row.key, row.cat.id, catConnectionId)}
        >
          {row.expanded ? (
            <ChevronDown className="h-3 w-3 shrink-0" />
          ) : (
            <ChevronRight className="h-3 w-3 shrink-0" />
          )}
          <ThemedIcon
            id={row.cat.iconId}
            className={`h-3.5 w-3.5 shrink-0 ${row.cat.color}`}
            fallback={row.cat.icon}
          />
          <span className="min-w-0 truncate">{t(row.cat.labelKey as Parameters<typeof t>[0])}</span>
        </button>
      );
    }

    case 'table': {
      const isView = row.catId === 'views';
      const iconColor = isView ? 'text-purple-400' : 'text-blue-400';
      const iconId = isView ? 'schema.view' : 'schema.table';
      const Icon = isView ? Eye : Table2;
      return (
        <button
          type="button"
          data-testid="schema-tree-node"
          data-tree-node={row.catId === 'views' ? 'view' : 'table'}
          data-item-name={row.item.name}
          data-object-schema={row.item.schema ?? undefined}
          {...itemProps}
          draggable
          onDragStart={(e) => {
            const sel = window.getSelection();
            if (sel && !sel.isCollapsed) sel.removeAllRanges();
            const conn = connections.find((c) => c.id === row.connectionId);
            setDragPayload(e.dataTransfer, {
              kind: isView ? 'view' : 'table',
              database: row.dbName,
              schema: row.item.schema ?? null,
              table: row.item.name,
              connectionId: row.connectionId,
              dbSessionId: row.dbSessionId || undefined,
              databaseType: conn?.databaseType ?? '',
            });
            if (e.dataTransfer.setDragImage) {
              const ghost = createDragGhost(row.item.name);
              e.dataTransfer.setDragImage(ghost, 16, 14);
            }
          }}
          onDragEnd={removeDragGhost}
          className={cn(
            'flex w-full cursor-pointer select-none items-center gap-1.5 py-1 pr-2 text-left text-[13px] hover:bg-surface-raised',
            row.isSelected ? 'bg-surface-raised text-fg' : 'text-fg-secondary',
          )}
          style={{ paddingLeft: depthPadding(row.depth) }}
          onClick={() => {
            void (async () => {
              onSelectConnection(row.connectionId);
              await activateDatabase(row.dbSessionId, row.dbName);
              if (isView) {
                onSelectTable(row.item.name, row.item.schema ?? null, row.dbName, 'view');
              } else {
                onSelectTable(row.item.name, row.item.schema ?? null, row.dbName);
              }
            })();
          }}
          onContextMenu={(e) => {
            handleTableContextMenu(e, {
              kind: row.catId === 'views' ? 'view' : 'table',
              materializedView: row.item.tableType === 'materializedView',
              name: row.item.name,
              schema: row.item.schema ?? null,
              dbName: row.dbName,
              connectionId: row.connectionId,
              dbSessionId: row.dbSessionId,
            });
          }}
        >
          <ThemedIcon id={iconId} className={`h-3.5 w-3.5 shrink-0 ${iconColor}`} fallback={Icon} />
          <span className="min-w-0 truncate">{row.item.name}</span>
        </button>
      );
    }

    case 'object': {
      const objectIcon = LEAF_KIND_ICON[row.catId] ?? {
        icon: Braces,
        iconId: 'schema.function' as const,
        color: 'text-orange-400',
      };
      return (
        <button
          type="button"
          data-testid="schema-tree-node"
          data-tree-node={row.catId}
          data-item-name={row.obj.name}
          data-object-schema={row.obj.schema ?? undefined}
          {...itemProps}
          className="flex w-full items-center gap-1.5 py-1 pr-2 text-left text-[13px] text-fg-secondary hover:bg-surface-raised"
          style={{ paddingLeft: depthPadding(row.depth) }}
          onClick={() => {
            const kind = row.obj.kind ?? row.catId;
            if (kind === 'function' || kind === 'procedure' || kind === 'trigger') {
              const signature = row.obj.signature ?? undefined;
              const targetSchema = row.obj.targetSchema ?? undefined;
              const targetName = row.obj.targetName ?? undefined;
              const hasTargetIdentity = row.obj.targetSchema != null || row.obj.targetName != null;
              const hasSignature = row.obj.signature != null;
              if (hasTargetIdentity) {
                viewActions?.openObject?.(
                  kind,
                  row.obj.name,
                  row.obj.schema ?? undefined,
                  signature,
                  targetSchema,
                  targetName,
                  row.dbName,
                );
              } else if (hasSignature) {
                viewActions?.openObject?.(
                  kind,
                  row.obj.name,
                  row.obj.schema ?? undefined,
                  signature,
                  undefined,
                  undefined,
                  row.dbName,
                );
              } else {
                viewActions?.openObject?.(
                  kind,
                  row.obj.name,
                  row.obj.schema ?? undefined,
                  undefined,
                  undefined,
                  undefined,
                  row.dbName,
                );
              }
            }
          }}
          onContextMenu={(e) => handleObjectContextMenu(e, row.obj.name)}
        >
          <ThemedIcon
            id={objectIcon.iconId}
            className={`h-3.5 w-3.5 shrink-0 ${objectIcon.color}`}
            fallback={objectIcon.icon}
          />
          <span className="min-w-0 truncate">{row.obj.name}</span>
        </button>
      );
    }

    case 'kv-db':
      return (
        <button
          type="button"
          data-testid="schema-tree-node"
          data-tree-node="kv-db"
          data-db-name={row.dbName}
          {...itemProps}
          className="flex w-full items-center gap-1.5 py-1 pr-2 text-left text-[13px] hover:bg-surface-raised text-fg-secondary"
          style={{ paddingLeft: depthPadding(row.depth) }}
          onClick={() => {
            if (onSelectKvDb) {
              onSelectKvDb(row.connectionId, row.dbName);
            } else {
              onSelectConnection(row.connectionId);
              onSelectTable(row.dbName, null, row.dbName);
            }
          }}
        >
          <ThemedIcon
            id="schema.redisDatabase"
            className="h-3.5 w-3.5 shrink-0 text-teal-400"
            fallback={Database}
          />
          <span className="selectable min-w-0 truncate">{row.dbName}</span>
          {dbCounts[dbIndexFromName(row.dbName)] != null && (
            <span
              className="ml-auto shrink-0 pl-1 text-[11px] text-fg-muted"
              data-testid={`kv-db-count-${row.dbName}`}
            >
              ({dbCounts[dbIndexFromName(row.dbName)]})
            </span>
          )}
        </button>
      );

    case 'db-loading':
      return (
        <div
          {...itemProps}
          className="flex items-center gap-2 py-1 text-xs text-fg-muted"
          style={{ paddingLeft: depthPadding(row.depth) }}
        >
          <Spinner size="sm" />
          {t('common.loading')}
        </div>
      );

    case 'db-error':
      return (
        <div
          {...itemProps}
          className="flex items-center gap-2 py-1 text-xs text-red-400"
          style={{ paddingLeft: depthPadding(row.depth) }}
          data-testid="db-load-error"
          title={row.message}
        >
          <AlertCircle className="h-3.5 w-3.5 shrink-0" />
          <span className="selectable min-w-0 truncate">
            {t('schema.loadTablesFailed')}
            <span className="text-fg-muted"> — {row.message}</span>
          </span>
        </div>
      );

    case 'namespace-node': {
      if (row.isLeaf) {
        const leafIcon = LEAF_KIND_ICON[row.leafKind ?? 'table'];
        const menuKind =
          row.leafKind === 'view' || row.leafKind === 'materializedView'
            ? 'view'
            : row.leafKind === 'function' ||
                row.leafKind === 'procedure' ||
                row.leafKind === 'trigger'
              ? row.leafKind
              : 'table';
        return (
          <button
            type="button"
            data-testid="schema-tree-node"
            data-tree-node={menuKind}
            data-item-name={row.name}
            {...itemProps}
            draggable
            onDragStart={(e) => {
              const sel = window.getSelection();
              if (sel && !sel.isCollapsed) sel.removeAllRanges();
              const conn = connections.find((c) => c.id === row.connectionId);
              const schemaState = useSchemaStore.getState().schemas.get(row.dbSessionId);
              const pathAliases = schemaState?.pathAliases ?? {};
              const { tableName, schema, database } = namespaceLeafContext(
                row.segments,
                pathAliases,
              );
              const meta = conn?.databaseType ? DB_REGISTRY[conn.databaseType] : undefined;
              const openSchema =
                meta?.namespaceEnsure === 'path-hierarchy'
                  ? null
                  : relationSchemaFor(capabilitiesForDbSession(row.dbSessionId), schema);
              const dbName = database ?? conn?.database ?? schemaState?.currentDatabase ?? '';
              const relationKind =
                row.leafKind === 'view' || row.leafKind === 'materializedView' ? 'view' : 'table';
              setDragPayload(e.dataTransfer, {
                kind: relationKind,
                database: dbName,
                schema: openSchema,
                table: tableName,
                connectionId: row.connectionId,
                dbSessionId: row.dbSessionId || undefined,
                databaseType: conn?.databaseType ?? '',
              });
              if (e.dataTransfer.setDragImage) {
                const ghost = createDragGhost(tableName);
                e.dataTransfer.setDragImage(ghost, 16, 14);
              }
            }}
            onDragEnd={removeDragGhost}
            className="flex w-full cursor-pointer select-none items-center gap-1.5 py-1 pr-2 text-left text-[13px] text-fg-secondary hover:bg-surface-raised"
            style={{ paddingLeft: depthPadding(row.depth) }}
            onClick={() => {
              void (async () => {
                onSelectConnection(row.connectionId);
                const schemaState = useSchemaStore.getState().schemas.get(row.dbSessionId);
                const pathAliases = schemaState?.pathAliases ?? {};
                const { tableName, schema, database } = namespaceLeafContext(
                  row.segments,
                  pathAliases,
                );
                const conn = connections.find((c) => c.id === row.connectionId);
                const meta = conn?.databaseType ? DB_REGISTRY[conn.databaseType] : undefined;
                const openSchema =
                  meta?.namespaceEnsure === 'path-hierarchy'
                    ? null
                    : relationSchemaFor(capabilitiesForDbSession(row.dbSessionId), schema);
                const parentSegments = row.segments.length > 1 ? row.segments.slice(0, -1) : [];
                if (parentSegments.length > 0) {
                  await ensureNamespacePath(parentSegments, row.dbSessionId);
                }
                if (database) {
                  await activateDatabase(row.dbSessionId, database);
                }
                onSelectTable(tableName, openSchema, database ?? row.segments[0] ?? '');
              })();
            }}
            onContextMenu={(e) => {
              if (
                row.leafKind === 'function' ||
                row.leafKind === 'procedure' ||
                row.leafKind === 'trigger'
              ) {
                handleObjectContextMenu(e, row.name);
                return;
              }
              const schemaState = useSchemaStore.getState().schemas.get(row.dbSessionId);
              const pathAliases = schemaState?.pathAliases ?? {};
              const { tableName, schema, database } = namespaceLeafContext(
                row.segments,
                pathAliases,
              );
              const connForMenu = connections.find((c) => c.id === row.connectionId);
              const meta = connForMenu?.databaseType
                ? DB_REGISTRY[connForMenu.databaseType]
                : undefined;
              const openSchema =
                meta?.namespaceEnsure === 'path-hierarchy'
                  ? null
                  : relationSchemaFor(capabilitiesForDbSession(row.dbSessionId), schema);
              const dbName =
                database ?? connForMenu?.database ?? schemaState?.currentDatabase ?? '';
              const relationKind =
                row.leafKind === 'view' || row.leafKind === 'materializedView' ? 'view' : 'table';
              handleTableContextMenu(e, {
                kind: relationKind,
                materializedView: row.leafKind === 'materializedView',
                name: tableName,
                schema: openSchema,
                dbName,
                connectionId: row.connectionId,
                dbSessionId: row.dbSessionId,
              });
            }}
          >
            <ThemedIcon
              id={leafIcon.iconId}
              className={`h-3.5 w-3.5 shrink-0 ${leafIcon.color}`}
              fallback={leafIcon.icon}
            />
            <span className="min-w-0 truncate">{row.name}</span>
          </button>
        );
      }
      return (
        <button
          type="button"
          data-testid="schema-tree-node"
          data-tree-node="namespace"
          {...itemProps}
          className="flex w-full items-center gap-1.5 py-1 pr-2 text-left text-[13px] text-fg-secondary hover:bg-surface-raised"
          style={{ paddingLeft: depthPadding(row.depth) }}
          onClick={() => {
            const willExpand = !expandedDbs.has(row.key);
            setExpandedDbs((prev) => {
              const next = new Set(prev);
              if (next.has(row.key)) next.delete(row.key);
              else next.add(row.key);
              return next;
            });
            if (willExpand) {
              void ensureNamespacePath(row.segments, row.dbSessionId);
            }
          }}
        >
          {row.expanded ? (
            <ChevronDown className="h-3 w-3 shrink-0" />
          ) : (
            <ChevronRight className="h-3 w-3 shrink-0" />
          )}
          <ThemedIcon
            id="schema.schema"
            className="h-3.5 w-3.5 shrink-0 text-amber-400"
            fallback={FolderOpen}
          />
          <span className="min-w-0 truncate">{row.name}</span>
        </button>
      );
    }

    case 'empty-group': {
      const isDropTarget =
        row.groupName !== undefined &&
        groupDropTarget?.groupName === row.groupName &&
        groupDropTarget?.target === 'empty';
      return (
        <div
          data-empty-group={row.groupName}
          className={cn(
            'px-4 py-1.5 text-[11px] italic text-fg-muted select-none rounded-sm transition-colors',
            isDropTarget && 'bg-accent/20 ring-1 ring-accent text-accent',
          )}
          onDragOver={(e) => {
            if (row.groupName !== undefined) handleGroupDragOver?.(e, row.groupName, 'empty');
          }}
          onDragLeave={handleGroupDragLeave}
          onDrop={(e) => {
            if (row.groupName !== undefined) handleGroupDrop?.(e, row.groupName);
          }}
        >
          {t('main.noConnections')}
        </div>
      );
    }

    case 'no-connections':
      return (
        <div className="flex flex-col items-center justify-center px-4 py-12 text-center">
          <p className="text-[13px] text-fg-muted">{t('main.noConnections')}</p>
          <button
            type="button"
            className="mt-3 inline-flex items-center gap-1.5 rounded-md px-2 py-1.5 text-[13px] text-fg-muted hover:bg-surface-raised hover:text-fg"
            onClick={onNewConnection}
            data-testid="new-connection-button"
          >
            <ThemedIcon id="common.newConnection" className="h-4 w-4" fallback={Plus} />
            {t('main.createFirst')}
          </button>
        </div>
      );
  }
}
