import { useCallback, useEffect, useState, type MouseEvent } from 'react';
import { Check, Copy } from 'lucide-react';
import { fetchRelationDdl, copyToClipboard } from '../../lib/fetchRelationDdl';
import { SqlCodeBlock } from '../../components/SqlCodeBlock';
import { Button } from '../../components/ui/Button';
import { useI18n } from '../../hooks/useI18n';
import { CopyableError } from '../../components/ui/CopyableError';
import { DB_REGISTRY } from '../../lib/databaseTypes';
import { showNativeContextMenu } from '../../lib/nativeContextMenu';
import type { DatabaseType } from '../../types';
import { Spinner } from '../../components/ui/Spinner';

interface DDLViewProps {
  dbSessionId: string;
  tableName: string;
  database: string;
  relationSchema?: string | null;
  databaseType?: string;
  isView?: boolean;
}

export function DDLView({
  dbSessionId,
  tableName,
  database,
  relationSchema,
  databaseType,
  isView,
}: DDLViewProps) {
  const { t } = useI18n();
  const [ddl, setDdl] = useState('');
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError(null);
    setDdl('');

    fetchRelationDdl(dbSessionId, tableName, database, databaseType, isView, relationSchema)
      .then((result) => {
        if (!cancelled) {
          if (!result) {
            setError(t('ddl.loadFailed'));
          } else {
            setDdl(result);
          }
          setLoading(false);
        }
      })
      .catch((e) => {
        if (!cancelled) {
          setError(
            typeof e === 'string' ? e : e instanceof Error ? e.message : t('ddl.loadFailed'),
          );
          setLoading(false);
        }
      });

    return () => {
      cancelled = true;
    };
  }, [dbSessionId, tableName, database, databaseType, isView, relationSchema, t]);

  const handleCopy = useCallback(async () => {
    if (!ddl) return;
    const ok = await copyToClipboard(ddl);
    if (ok) {
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    }
  }, [ddl]);

  const handleContextMenu = useCallback(
    (e: MouseEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (!ddl) return;
      void showNativeContextMenu(
        [
          {
            kind: 'item',
            id: 'copy-ddl',
            label: t('common.copy'),
            action: () => {
              void handleCopy();
            },
          },
        ],
        { x: e.clientX, y: e.clientY },
      );
    },
    [ddl, handleCopy, t],
  );

  if (loading) {
    return (
      <div className="flex flex-1 items-center justify-center gap-2 text-fg-muted">
        <Spinner size="xl" />
        {t('ddl.generating')}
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

  return (
    <div className="flex min-h-0 flex-1 flex-col" onContextMenu={handleContextMenu}>
      <div className="flex items-center justify-between px-4 py-3">
        <div className="flex items-baseline gap-2">
          <span className="text-base font-semibold text-fg">{tableName}</span>
          <span className="text-sm text-fg-muted">· DDL</span>
        </div>
        <Button
          variant="secondary"
          className="h-7 gap-1 px-2 text-xs"
          onClick={() => void handleCopy()}
        >
          {copied ? (
            <Check className="h-3.5 w-3.5 text-green-400" />
          ) : (
            <Copy className="h-3.5 w-3.5" />
          )}
          {copied ? t('common.copied') : t('common.copy')}
        </Button>
      </div>

      <div className="min-h-0 flex-1 overflow-auto bg-surface">
        <SqlCodeBlock code={ddl} dialect={DB_REGISTRY[databaseType as DatabaseType]?.sqlDialect} />
      </div>
    </div>
  );
}
