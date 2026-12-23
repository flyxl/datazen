import { useEffect, useState } from 'react';
import { getCachedTableSchema } from '../../lib/schemaCache';
import type { ForeignKeyInfo, TableSchema } from '../../types';
import { useI18n } from '../../hooks/useI18n';
import { CopyableError } from '../../components/ui/CopyableError';
import { useSchemaStore } from '../../stores/schemaStore';
import { Spinner } from '../../components/ui/Spinner';

interface ForeignKeysViewProps {
  dbSessionId: string;
  tableName: string;
  database: string;
}

export function ForeignKeysView({ dbSessionId, tableName, database }: ForeignKeysViewProps) {
  const { t } = useI18n();
  const tableSchema = useSchemaStore((s) => s.schemaOfRelation(tableName, dbSessionId));
  const [foreignKeys, setForeignKeys] = useState<ForeignKeyInfo[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError(null);

    getCachedTableSchema(dbSessionId, tableName, database, tableSchema)
      .then((schema: TableSchema) => {
        if (!cancelled) {
          setForeignKeys(schema.foreignKeys);
          setLoading(false);
        }
      })
      .catch((e) => {
        if (!cancelled) {
          setError(typeof e === 'string' ? e : e instanceof Error ? e.message : t('fk.loadFailed'));
          setLoading(false);
        }
      });

    return () => {
      cancelled = true;
    };
  }, [dbSessionId, tableName, database, tableSchema, t]);

  if (loading) {
    return (
      <div className="flex flex-1 items-center justify-center gap-2 text-fg-muted">
        <Spinner size="xl" />
        {t('fk.loading')}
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

  if (foreignKeys.length === 0) {
    return (
      <div
        data-testid="foreign-keys-empty"
        className="flex min-h-[88px] items-center justify-center px-3 text-sm text-fg-muted"
      >
        {t('fk.noForeignKeys')}
      </div>
    );
  }

  const hasUpdate = foreignKeys.some((fk) => Boolean(fk.onUpdate));
  const hasDelete = foreignKeys.some((fk) => Boolean(fk.onDelete));
  const columns = [
    { id: 'name', title: t('fk.constraintName'), grow: 1 },
    { id: 'local', title: t('fk.localColumn'), grow: 1.3 },
    { id: 'table', title: t('fk.refTable'), grow: 1.2 },
    { id: 'referenced', title: t('fk.refColumn'), grow: 1.3 },
    ...(hasUpdate ? [{ id: 'on-update', title: 'ON UPDATE', grow: 1 }] : []),
    ...(hasDelete ? [{ id: 'on-delete', title: 'ON DELETE', grow: 1 }] : []),
  ];
  const gridTemplateColumns =
    hasUpdate && hasDelete
      ? 'calc(14.708333% + 2.8px) calc(19.125% - 3.6px) calc(17.645833% - 1.36px) calc(19.125% - 3.6px) calc(14.708333% + 2.8px) calc(14.708333% + 2.8px)'
      : columns.map((column) => `minmax(0, ${column.grow}fr)`).join(' ');

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex h-10 items-center gap-2 px-3">
        <span className="text-sm text-fg">{tableName}</span>
        <span className="text-sm text-fg-muted">
          {t('common.foreignKeyCount', { count: foreignKeys.length })}
        </span>
      </div>

      <div className="min-h-0 flex-1 overflow-auto">
        <div
          role="table"
          aria-label={`${tableName} · ${t('common.foreignKeyCount', { count: foreignKeys.length })}`}
          data-testid="foreign-keys-table"
          className="w-full text-sm"
        >
          <div role="rowgroup" className="sticky top-0 z-10">
            <div
              role="row"
              className="grid h-[34px] bg-surface-alt text-left text-xs font-medium text-fg-secondary"
              style={{ gridTemplateColumns }}
            >
              {columns.map((column) => (
                <div
                  key={column.id}
                  role="columnheader"
                  className="flex min-w-0 items-center overflow-hidden border-b border-edge px-3 font-medium"
                >
                  <span className="truncate" title={column.title}>
                    {column.title}
                  </span>
                </div>
              ))}
            </div>
          </div>
          <div role="rowgroup">
            {foreignKeys.map((fk) => (
              <div
                key={fk.name}
                role="row"
                data-fk-name={fk.name}
                className="group grid h-[34px] border-b border-edge bg-surface hover:bg-surface-alt/50"
                style={{ gridTemplateColumns }}
              >
                <div role="cell" className="flex min-w-0 items-center overflow-hidden px-3">
                  <span className="truncate" title={fk.name}>
                    {fk.name}
                  </span>
                </div>
                <div role="cell" className="flex min-w-0 items-center overflow-hidden px-3">
                  <span className="truncate" title={fk.columns.join(', ')}>
                    {fk.columns.join(', ')}
                  </span>
                </div>
                <div role="cell" className="flex min-w-0 items-center overflow-hidden px-3">
                  <span className="truncate" title={fk.referencedTable}>
                    {fk.referencedTable}
                  </span>
                </div>
                <div role="cell" className="flex min-w-0 items-center overflow-hidden px-3">
                  <span className="truncate" title={fk.referencedColumns.join(', ')}>
                    {fk.referencedColumns.join(', ')}
                  </span>
                </div>
                {hasUpdate && (
                  <div role="cell" className="flex min-w-0 items-center overflow-hidden px-3">
                    <span className="truncate" title={fk.onUpdate || '—'}>
                      {fk.onUpdate || '—'}
                    </span>
                  </div>
                )}
                {hasDelete && (
                  <div role="cell" className="flex min-w-0 items-center overflow-hidden px-3">
                    <span className="truncate" title={fk.onDelete || '—'}>
                      {fk.onDelete || '—'}
                    </span>
                  </div>
                )}
              </div>
            ))}
          </div>
        </div>
      </div>
    </div>
  );
}
