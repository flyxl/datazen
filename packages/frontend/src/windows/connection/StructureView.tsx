import { useEffect, useState } from 'react';
import { Pencil } from 'lucide-react';
import { getCachedTableSchema } from '../../lib/schemaCache';
import { dataTypeTextClass } from '../../lib/dataTypeColors';
import { Button } from '../../components/ui/Button';
import type { TableSchema } from '../../types';
import { cn } from '../../lib/cn';
import { useI18n } from '../../hooks/useI18n';
import { CopyableError } from '../../components/ui/CopyableError';
import { useSchemaStore } from '../../stores/schemaStore';
import { Spinner } from '../../components/ui/Spinner';

interface StructureViewProps {
  dbSessionId: string;
  tableName: string;
  database: string;
  connectionId?: string;
  relationSchema?: string | null;
  targetColumn?: string;
  onEditStructure?: (tableName: string) => void;
}

function KeyBadge({ label, tone }: { label: string; tone: 'blue' | 'amber' | 'green' }) {
  const colorMap = {
    blue: 'bg-accent/20 text-accent',
    amber: 'bg-amber-500/20 text-amber-400',
    green: 'bg-green-500/20 text-green-400',
  };
  return (
    <span
      className={cn(
        'inline-flex items-center rounded px-1.5 py-0.5 text-[10px] font-semibold',
        colorMap[tone],
      )}
    >
      {label}
    </span>
  );
}

export function StructureView({
  dbSessionId,
  tableName,
  database,
  connectionId,
  relationSchema,
  targetColumn,
  onEditStructure,
}: StructureViewProps) {
  const { t } = useI18n();
  const tableSchema = useSchemaStore((s) =>
    relationSchema !== undefined ? relationSchema : s.schemaOfRelation(tableName, dbSessionId),
  );
  const [schema, setSchema] = useState<TableSchema | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [highlightedCol, setHighlightedCol] = useState<string | null>(null);

  useEffect(() => {
    if (!targetColumn || !schema) return;
    const lower = targetColumn.toLowerCase();
    const matched = schema.columns.find((c) => c.name.toLowerCase() === lower);
    if (!matched) return;

    setHighlightedCol(matched.name);

    const scrollTimer = setTimeout(() => {
      const el = document.querySelector(`[data-struct-col="${matched.name}"]`);
      if (el) {
        el.scrollIntoView({ behavior: 'smooth', block: 'center' });
      }
    }, 150);

    const fadeTimer = setTimeout(() => {
      setHighlightedCol(null);
    }, 1400);

    return () => {
      clearTimeout(scrollTimer);
      clearTimeout(fadeTimer);
    };
  }, [targetColumn, schema]);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError(null);
    if (import.meta.env.DEV) {
      console.log('[StructureView] loading schema', dbSessionId, tableName, database);
    }

    getCachedTableSchema(dbSessionId, tableName, database, tableSchema, connectionId)
      .then((result) => {
        if (!cancelled) {
          setSchema(result);
          setLoading(false);
        }
      })
      .catch((e) => {
        if (!cancelled) {
          const msg =
            typeof e === 'string'
              ? e
              : e instanceof Error
                ? e.message
                : t('common.loadTableStructureFailed');
          console.error('[StructureView] error', msg);
          setError(msg);
          setLoading(false);
        }
      });

    return () => {
      cancelled = true;
    };
  }, [dbSessionId, tableName, database, tableSchema, connectionId, t]);

  if (loading) {
    return (
      <div className="flex flex-1 items-center justify-center gap-2 text-fg-muted">
        <Spinner size="xl" />
        {t('common.loadingTableStructure')}
      </div>
    );
  }

  if (error) {
    return (
      <div className="flex flex-1 items-center justify-center p-4">
        <CopyableError message={error} className="max-w-lg text-sm text-red-400" />
      </div>
    );
  }

  if (!schema) return null;

  const pkSet = new Set(schema.primaryKeys);
  const uniqueCols = new Set(
    schema.indexes.filter((idx) => idx.isUnique && !idx.isPrimary).flatMap((idx) => idx.columns),
  );
  const columnGrid =
    'grid grid-cols-[minmax(140.95px,calc(38.46154%_-_104.81923px))_minmax(82.48px,calc(19.23077%_-_40.40462px))_94px_minmax(117.56px,calc(30.76923%_-_79.05538px))_116px_minmax(88px,calc(11.53846%_+_14.26923px))]';
  const columnCell = 'flex min-w-0 items-center px-3';

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {/* Table name header */}
      <div data-testid="structure-view-header" className="flex items-center gap-2 px-4 py-2">
        <span className="text-base font-semibold leading-5 text-fg">{schema.tableName}</span>
        <div className="flex-1" />
        {onEditStructure && (
          <Button
            variant="secondary"
            className="h-7 gap-1 px-2 text-xs"
            data-testid="struct-edit-structure"
            onClick={() => onEditStructure(tableName)}
          >
            <Pencil className="h-3.5 w-3.5" />
            {t('common.editStructure')}
          </Button>
        )}
      </div>

      {/* Column table */}
      <div className="min-h-0 flex-1 overflow-auto">
        <div role="table" aria-label={schema.tableName} className="w-full min-w-[600px] text-xs">
          <div role="rowgroup">
            <div
              role="row"
              className={cn(
                columnGrid,
                'sticky top-0 z-10 h-[34px] border-b border-edge bg-surface-alt text-left font-medium text-fg-secondary',
              )}
            >
              <div role="columnheader" className={cn(columnCell, 'truncate font-medium')}>
                {t('structView.fieldName')}
              </div>
              <div role="columnheader" className={cn(columnCell, 'truncate font-medium')}>
                {t('structView.type')}
              </div>
              <div role="columnheader" className={cn(columnCell, 'truncate font-medium')}>
                {t('structView.nullable')}
              </div>
              <div role="columnheader" className={cn(columnCell, 'truncate font-medium')}>
                {t('structView.defaultValue')}
              </div>
              <div role="columnheader" className={cn(columnCell, 'truncate font-medium')}>
                {t('structView.primaryKey')}
              </div>
              <div role="columnheader" className={cn(columnCell, 'truncate font-medium')}>
                {t('structView.comment')}
              </div>
            </div>
          </div>
          <div role="rowgroup">
            {schema.columns.map((col) => {
              const isPk = pkSet.has(col.name);
              const isUq = uniqueCols.has(col.name);
              const isTarget = highlightedCol === col.name;
              return (
                <div
                  role="row"
                  key={col.name}
                  data-struct-col={col.name}
                  className={cn(
                    columnGrid,
                    'h-[34px] border-b border-edge transition-all duration-500',
                    isTarget
                      ? 'bg-accent/25 ring-2 ring-accent/70 ring-inset animate-pulse'
                      : 'bg-surface hover:bg-surface-alt/50',
                  )}
                >
                  <div
                    role="cell"
                    title={col.name}
                    className={cn(columnCell, 'selectable truncate font-mono text-fg')}
                  >
                    {col.name}
                  </div>
                  <div
                    role="cell"
                    title={col.dataType}
                    className={cn(
                      columnCell,
                      'copyable truncate font-mono',
                      dataTypeTextClass(col.dataType),
                    )}
                  >
                    {col.dataType}
                  </div>
                  <div role="cell" className={columnCell}>
                    {col.nullable ? (
                      <span className="text-green-400">YES</span>
                    ) : (
                      <span className="text-fg-muted">NO</span>
                    )}
                  </div>
                  <div role="cell" className={columnCell}>
                    {col.defaultValue ? (
                      <span
                        title={col.defaultValue}
                        className="copyable min-w-0 truncate text-green-400"
                      >
                        {col.defaultValue}
                      </span>
                    ) : (
                      <span className="text-fg-muted">—</span>
                    )}
                  </div>
                  <div role="cell" className={columnCell}>
                    <div className="flex flex-wrap gap-1">
                      {isPk && <KeyBadge label="PK" tone="blue" />}
                      {isUq && <KeyBadge label="UQ" tone="amber" />}
                      {col.isAutoIncrement && <KeyBadge label="AI" tone="green" />}
                    </div>
                  </div>
                  <div
                    role="cell"
                    title={col.comment ?? ''}
                    className={cn(columnCell, 'copyable truncate text-fg-muted')}
                  >
                    {col.comment ?? ''}
                  </div>
                </div>
              );
            })}
          </div>
        </div>
      </div>

      {/* Summary bar */}
      <div
        data-testid="structure-view-summary"
        className="flex flex-wrap items-center gap-x-4 gap-y-1 border-t border-edge bg-surface-alt px-4 py-2.5 text-xs text-fg-secondary"
      >
        <span>{t('structView.fields', { count: schema.columns.length })}</span>
        <span className="text-edge">|</span>
        <span>{t('structView.primaryKeys', { count: schema.primaryKeys.length })}</span>
        <span className="text-edge">|</span>
        <span>
          {t('structView.uniqueIndexes', {
            count: schema.indexes.filter((i) => i.isUnique && !i.isPrimary).length,
          })}
        </span>
        <span className="text-edge">|</span>
        <span>{t('common.indexCount', { count: schema.indexes.length })}</span>
        <span className="text-edge">|</span>
        <span>{t('common.foreignKeyCount', { count: schema.foreignKeys.length })}</span>
      </div>
    </div>
  );
}
