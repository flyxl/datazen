import { useCallback, useEffect, useRef, useState } from 'react';
import { Play, RefreshCw } from 'lucide-react';
import { Button } from '../../components/ui/Button';
import { SqlEditor, type SqlEditorHandle } from '../../components/SqlEditor';
import { useI18n } from '../../hooks/useI18n';
import { CopyableError } from '../../components/ui/CopyableError';
import { databaseCommands } from '../../commands/database';
import { queryCommands } from '../../commands/query';
import { cn } from '../../lib/cn';
import { showNativeContextMenu } from '../../lib/nativeContextMenu';
import {
  buildObjectBrowserEditorMenuItems,
  buildObjectBrowserListMenuItems,
} from '../../lib/objectBrowserContextMenu';
import { formatSql } from '../../lib/sqlFormat';
import { copyToClipboard } from '../../lib/fetchRelationDdl';
import { databaseObjectIdentityKey } from '../../lib/databaseObjectIdentity';
import { DB_REGISTRY } from '../../lib/databaseTypes';
import type { DatabaseObject, DatabaseObjectKind, DatabaseType } from '../../types';
import { Spinner } from '../../components/ui/Spinner';

const KINDS: DatabaseObjectKind[] = ['function', 'procedure', 'trigger', 'sequence', 'type'];

function sameObjectIdentity(left: DatabaseObject | null, right: DatabaseObject): boolean {
  return left !== null && databaseObjectIdentityKey(left) === databaseObjectIdentityKey(right);
}

interface ObjectBrowserProps {
  dbSessionId: string;
  databaseType?: DatabaseType;
  readOnly?: boolean;
  database: string;
}

export function ObjectBrowser({
  dbSessionId,
  databaseType,
  database,
  readOnly = false,
}: ObjectBrowserProps) {
  const { t } = useI18n();
  const kinds = databaseType ? (DB_REGISTRY[databaseType]?.supportedObjectKinds ?? []) : KINDS;
  const [requestedKind, setKind] = useState<DatabaseObjectKind>('function');
  const kind = kinds.includes(requestedKind) ? requestedKind : kinds[0];
  const [objects, setObjects] = useState<DatabaseObject[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [selected, setSelected] = useState<DatabaseObject | null>(null);
  const [ddl, setDdl] = useState('');
  const [running, setRunning] = useState(false);
  const [runMessage, setRunMessage] = useState<string | null>(null);
  const editorRef = useRef<SqlEditorHandle>(null);
  const definitionRequest = useRef(0);

  const fetchObjectDdl = useCallback(
    (obj: DatabaseObject) => {
      const hasMetadata =
        obj.signature != null || obj.targetSchema != null || obj.targetName != null;
      if (!hasMetadata) {
        return databaseCommands.getObjectDdl(
          dbSessionId,
          obj.kind,
          obj.name,
          obj.schema,
          null,
          null,
          null,
          database,
        );
      }
      return databaseCommands.getObjectDdl(
        dbSessionId,
        obj.kind,
        obj.name,
        obj.schema,
        obj.signature,
        obj.targetSchema,
        obj.targetName,
        database,
      );
    },
    [database, dbSessionId],
  );

  const load = useCallback(
    async (nextKind: DatabaseObjectKind) => {
      setLoading(true);
      setError(null);
      try {
        const rows = await databaseCommands.getDatabaseObjects(dbSessionId, nextKind, database);
        setObjects(rows);
      } catch (e) {
        setError(e instanceof Error ? e.message : String(e));
        setObjects([]);
      } finally {
        setLoading(false);
      }
    },
    [database, dbSessionId],
  );

  useEffect(() => {
    if (kind) void load(kind);
  }, [kind, load]);

  const openObject = useCallback(
    async (obj: DatabaseObject) => {
      const request = ++definitionRequest.current;
      setSelected(obj);
      setDdl('');
      setRunMessage(null);
      try {
        const text = await fetchObjectDdl(obj);
        if (definitionRequest.current === request) setDdl(text);
      } catch (e) {
        if (definitionRequest.current === request) {
          setDdl(`-- ${e instanceof Error ? e.message : String(e)}`);
        }
      }
    },
    [fetchObjectDdl],
  );

  const copyObjectDdl = useCallback(
    async (obj: DatabaseObject) => {
      try {
        const text = sameObjectIdentity(selected, obj) && ddl ? ddl : await fetchObjectDdl(obj);
        await copyToClipboard(text);
      } catch (e) {
        setRunMessage(e instanceof Error ? e.message : String(e));
      }
    },
    [ddl, fetchObjectDdl, selected],
  );

  const handleExecute = useCallback(async () => {
    if (readOnly || !ddl.trim()) return;
    setRunning(true);
    setRunMessage(null);
    try {
      await queryCommands.executeQuery(
        dbSessionId,
        ddl,
        undefined,
        database,
        selected?.schema ?? null,
      );
      setRunMessage(t('objects.executeOk'));
      if (kind) void load(kind);
    } catch (e) {
      setRunMessage(e instanceof Error ? e.message : String(e));
    } finally {
      setRunning(false);
    }
  }, [database, dbSessionId, ddl, kind, load, readOnly, selected?.schema, t]);

  const handleListContextMenu = useCallback(
    (e: React.MouseEvent, obj: DatabaseObject) => {
      e.preventDefault();
      e.stopPropagation();
      void showNativeContextMenu(
        buildObjectBrowserListMenuItems({
          labels: {
            open: t('objects.open'),
            copyName: t('common.copyName'),
            copyDdl: t('common.copyDdl'),
            refresh: t('objects.refresh'),
          },
          handlers: {
            onOpen: () => void openObject(obj),
            onCopyName: () => {
              void copyToClipboard(obj.name);
            },
            onCopyDdl: () => {
              void copyObjectDdl(obj);
            },
            onRefresh: () => {
              if (kind) void load(kind);
            },
          },
        }),
        { x: e.clientX, y: e.clientY },
      );
    },
    [t, openObject, copyObjectDdl, load, kind],
  );

  const handleEditorContextMenu = useCallback(
    (e: MouseEvent, sqlText: string) => {
      const selection = editorRef.current?.getSelection() ?? '';
      void showNativeContextMenu(
        buildObjectBrowserEditorMenuItems({
          labels: {
            execute: t('query.execute'),
            format: t('query.format'),
            comment: t('query.comment'),
          },
          handlers: {
            onExecute: () => {
              void handleExecute();
            },
            onFormat: () => setDdl(formatSql(ddl, databaseType)),
            onComment: () => editorRef.current?.toggleLineComment(),
          },
          sqlText,
          hasSelection: selection.length > 0,
        }),
        { x: e.clientX, y: e.clientY },
      );
    },
    [t, handleExecute, ddl, databaseType],
  );

  return (
    <div className="flex min-h-0 flex-1" data-testid="object-browser">
      <aside className="flex w-64 shrink-0 flex-col border-r border-edge bg-surface-alt">
        <div className="flex gap-1 border-b border-edge p-2">
          {kinds.map((k) => (
            <button
              key={k}
              type="button"
              data-testid={`object-browser-${k}`}
              className={cn(
                'flex-1 rounded px-1.5 py-1 text-[11px]',
                kind === k ? 'bg-accent/15 text-accent' : 'text-fg-muted hover:text-fg',
              )}
              onClick={() => {
                ++definitionRequest.current;
                setKind(k);
                setSelected(null);
                setDdl('');
              }}
            >
              {k === 'function'
                ? t('objects.function')
                : k === 'procedure'
                  ? t('objects.procedure')
                  : k === 'trigger'
                    ? t('objects.trigger')
                    : k === 'sequence'
                      ? t('schemaTree.sequences')
                      : t('schemaTree.types')}
            </button>
          ))}
        </div>
        <div className="flex items-center justify-between px-2 py-1.5">
          <span className="text-[11px] text-fg-muted">{objects.length}</span>
          <button
            type="button"
            className="text-fg-muted hover:text-fg"
            onClick={() => void load(kind)}
          >
            <RefreshCw className="h-3.5 w-3.5" />
          </button>
        </div>
        <div className="min-h-0 flex-1 overflow-y-auto">
          {loading && (
            <div className="flex items-center gap-2 px-3 py-2 text-xs text-fg-muted">
              <Spinner size="md" />
              {t('common.loading')}
            </div>
          )}
          {error && <CopyableError message={error} className="px-3 py-2 text-xs text-danger" />}
          {!loading && objects.length === 0 && !error && (
            <div className="px-3 py-3 text-xs text-fg-muted">{t('objects.empty')}</div>
          )}
          {objects.map((obj) => (
            <button
              key={databaseObjectIdentityKey(obj)}
              type="button"
              data-testid="object-browser-item"
              className={cn(
                'flex w-full flex-col items-start px-3 py-1.5 text-left text-[13px] hover:bg-surface-raised',
                sameObjectIdentity(selected, obj)
                  ? 'bg-surface-raised text-fg'
                  : 'text-fg-secondary',
              )}
              onClick={() => void openObject(obj)}
              onContextMenu={(e) => handleListContextMenu(e, obj)}
            >
              <span className="truncate">{obj.name}</span>
              {obj.signature != null && (
                <span className="max-w-full truncate text-[10px] text-fg-muted">
                  ({obj.signature})
                </span>
              )}
              {obj.schema && <span className="text-[10px] text-fg-muted">{obj.schema}</span>}
            </button>
          ))}
        </div>
      </aside>
      <div className="flex min-w-0 flex-1 flex-col">
        <div className="flex h-9 shrink-0 items-center gap-2 border-b border-edge px-3">
          <span className="text-xs text-fg-muted">
            {selected ? `${selected.kind} · ${selected.name}` : t('objects.pick')}
          </span>
          <div className="flex-1" />
          {!readOnly && (
            <Button
              variant="run"
              data-testid="object-browser-execute"
              className="h-7 gap-1 px-2 text-xs"
              disabled={running || !ddl.trim()}
              onClick={() => void handleExecute()}
            >
              <Play className="h-3.5 w-3.5" />
              {t('query.execute')}
            </Button>
          )}
        </div>
        <div className="min-h-0 flex-1">
          {readOnly ? (
            <pre className="h-full overflow-auto whitespace-pre-wrap p-3 text-xs text-fg">
              {ddl}
            </pre>
          ) : (
            <SqlEditor
              ref={editorRef}
              value={ddl}
              onChange={setDdl}
              databaseType={databaseType}
              placeholder={t('objects.placeholder')}
              onContextMenu={handleEditorContextMenu}
            />
          )}
        </div>
        {runMessage && (
          <div className="border-t border-edge px-3 py-1.5 text-[11px] text-fg-muted">
            {runMessage}
          </div>
        )}
      </div>
    </div>
  );
}
