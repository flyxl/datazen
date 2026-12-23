import { useCallback, useEffect, useRef, useState } from 'react';
import {
  Sparkles,
  Trash2,
  Settings,
  Square,
  Copy,
  Check,
  BookOpen,
  ChevronDown,
  ChevronRight,
} from 'lucide-react';
import { Button } from '../ui/Button';
import { SqlCodeBlock } from '../SqlCodeBlock';
import { useCopyFeedback } from '../ui/useCopyFeedback';
import { useI18n } from '../../hooks/useI18n';
import { useAiStore } from '../../stores/aiStore';
import { aiCommands } from '../../commands/ai';
import { openSettingsWindow } from '../../lib/windowManager';
import { AiInput } from './AiInput';
import { AiEgressNotice } from './AiEgressNotice';
import { splitContextItems } from '../../lib/contextItems';
import { memoryModeFor } from '../../lib/aiMemorySettings';
import type { AiMemoryReference, ContextItem } from '../../types';
import { Spinner } from '../ui/Spinner';

/** How long the copy button keeps its check icon before reverting. */
const COPIED_FEEDBACK_MS = 2000;

interface Nl2SqlPanelProps {
  dbSessionId: string;
  database: string;
  currentTable?: string;
  /** Persisted connection id of the active editor session. */
  connectionId?: string;
  /** Memory policy override; defaults keep memory on until T13 adds settings. */
  memoryMode?: 'off' | 'ask' | 'auto';
  memoryScope?: 'organization' | 'user' | 'connection' | 'database' | 'schema' | 'table' | 'column';
  /** Stream / write generated SQL into the SQL editor. */
  onSqlChange: (sql: string) => void;
}

export function Nl2SqlPanel({
  dbSessionId,
  database,
  currentTable,
  connectionId,
  memoryMode,
  memoryScope = 'user',
  onSqlChange,
}: Nl2SqlPanelProps) {
  const { t } = useI18n();
  const nl2sql = useAiStore((s) => s.nl2sql);
  const settingsConfig = useAiStore((s) => s.settingsConfig);
  const effectiveMemoryMode = memoryMode ?? memoryModeFor(settingsConfig?.memory);
  const [memoryOpen, setMemoryOpen] = useState(false);
  const memoryListRef = useRef<HTMLDivElement>(null);
  const memoryUsed: AiMemoryReference[] = nl2sql.memoryUsed ?? [];
  const nl2sqlError = useAiStore((s) => s.nl2sqlError);
  const isConfigured = useAiStore((s) => s.isConfigured);
  const setNl2SqlInput = useAiStore((s) => s.setNl2SqlInput);
  const generateSql = useAiStore((s) => s.generateSql);
  const clearNl2Sql = useAiStore((s) => s.clearNl2Sql);

  const [contextItems, setContextItems] = useState<ContextItem[]>([]);
  const { copied, copy } = useCopyFeedback(COPIED_FEEDBACK_MS);
  const lastWrittenRef = useRef('');

  // Write SQL into the editor only when generation finishes (not streaming).
  useEffect(() => {
    if (nl2sql.isGenerating) return;
    if (!nl2sql.generatedSql) return;
    if (nl2sql.generatedSql === lastWrittenRef.current) return;
    lastWrittenRef.current = nl2sql.generatedSql;
    onSqlChange(nl2sql.generatedSql);
  }, [nl2sql.isGenerating, nl2sql.generatedSql, onSqlChange]);

  const handleGenerate = useCallback(() => {
    if (!nl2sql.input.trim() || nl2sql.isGenerating || !database) return;
    const { contextFiles, contextTables } = splitContextItems(contextItems);
    lastWrittenRef.current = '';
    void generateSql({
      dbSessionId,
      database,
      currentTable,
      contextFiles: contextFiles.length > 0 ? contextFiles : undefined,
      contextTables: contextTables.length > 0 ? contextTables : undefined,
      connectionId,
      memoryMode: effectiveMemoryMode,
      memoryScope,
    });
    setContextItems([]);
  }, [
    generateSql,
    dbSessionId,
    database,
    currentTable,
    connectionId,
    effectiveMemoryMode,
    memoryScope,
    nl2sql.input,
    nl2sql.isGenerating,
    contextItems,
  ]);

  const handleStop = useCallback(() => {
    if (nl2sql.requestId) {
      void aiCommands.cancel(nl2sql.requestId);
    }
  }, [nl2sql.requestId]);

  const handleCopySql = useCallback(() => {
    const sql = nl2sql.generatedSql;
    if (!sql) return;
    copy(sql);
  }, [copy, nl2sql.generatedSql]);

  // Determine what SQL to show in the preview
  const showPreview = nl2sql.isGenerating || !!nl2sql.generatedSql;
  const previewSql = nl2sql.isGenerating ? nl2sql.streamingPreview : nl2sql.generatedSql;

  const focusMemory = useCallback((reference: string) => {
    setMemoryOpen(true);
    window.setTimeout(() => {
      const item = memoryListRef.current?.querySelector<HTMLElement>(
        `[data-memory-reference="${reference}"]`,
      );
      item?.scrollIntoView({ block: 'nearest' });
      item?.focus();
    }, 0);
  }, []);

  if (!isConfigured) {
    return (
      <div
        data-testid="nl2sql-panel-not-configured"
        className="flex items-center gap-2 px-3 py-2 text-xs text-fg-muted border-b border-edge bg-surface-alt"
      >
        <Sparkles className="h-3.5 w-3.5" />
        <span data-testid="nl2sql-panel-not-configured-text" className="flex-1">
          {t('common.aiNotConfigured')}
        </span>
        <Button
          data-testid="nl2sql-panel-open-settings"
          variant="primary"
          className="h-6 gap-1 px-2 text-[11px]"
          onClick={() => openSettingsWindow('ai')}
        >
          <Settings className="h-3 w-3" />
          {t('settings.ai.goToConfigure')}
        </Button>
      </div>
    );
  }

  return (
    <div className="flex shrink-0 flex-col border-b border-edge bg-surface-alt">
      <div className="px-2 pt-2">
        <AiEgressNotice contextItems={contextItems} />
      </div>
      <div className="flex shrink-0 items-center gap-2 p-2">
        <AiInput
          className="min-w-0 flex-1 [&_>div]:rounded [&_>div]:border"
          value={nl2sql.input}
          onChange={setNl2SqlInput}
          onSubmit={handleGenerate}
          placeholder={database ? undefined : t('nl2sql.selectDatabaseFirst')}
          disabled={!database || nl2sql.isGenerating}
          isLoading={nl2sql.isGenerating}
          contextItems={contextItems}
          onContextItemsChange={setContextItems}
          dbSessionId={dbSessionId}
          database={database}
          pickerPosition="below"
          hideSubmit
        />
        <div className="flex shrink-0 gap-1">
          {nl2sql.isGenerating ? (
            <Button variant="danger" className="h-7 gap-1 px-2 text-xs" onClick={handleStop}>
              <Square className="h-3 w-3" />
              {t('common.stop')}
            </Button>
          ) : (
            <>
              <Button
                variant="primary"
                className="h-7 gap-1 px-2 text-xs"
                disabled={!nl2sql.input.trim() || !database}
                onClick={handleGenerate}
              >
                <Sparkles className="h-3.5 w-3.5" />
                {t('nl2sql.generate')}
              </Button>
              {nl2sql.generatedSql && (
                <>
                  <Button
                    variant="ghost"
                    className="h-7 px-1.5 text-xs"
                    title={t('common.copy') ?? 'Copy'}
                    onClick={handleCopySql}
                  >
                    {copied ? (
                      <Check className="h-3.5 w-3.5 text-emerald-400" />
                    ) : (
                      <Copy className="h-3.5 w-3.5" />
                    )}
                  </Button>
                  <Button variant="ghost" className="h-7 px-1.5 text-xs" onClick={clearNl2Sql}>
                    <Trash2 className="h-3.5 w-3.5" />
                  </Button>
                </>
              )}
            </>
          )}
        </div>
      </div>

      {/* SQL Preview Area */}
      {showPreview && previewSql && (
        <div className="mx-2 mb-2 rounded border border-edge bg-surface overflow-hidden">
          <div className="flex items-center justify-between border-b border-edge bg-surface-alt px-2 py-1">
            <span className="text-[10px] text-fg-muted">
              {nl2sql.isGenerating ? t('nl2sql.preview') : t('nl2sql.result')}
            </span>
            {nl2sql.isGenerating && <Spinner size="sm" tone="accent" />}
          </div>
          <div className="max-h-60 overflow-auto">
            <SqlCodeBlock code={previewSql} />
          </div>
        </div>
      )}

      {memoryUsed.length > 0 && (
        <div className="mx-2 mb-2 rounded border border-edge bg-surface px-2 py-1.5">
          <div className="flex flex-wrap items-center gap-1.5">
            <button
              type="button"
              className="flex items-center gap-1 rounded px-1 py-0.5 text-[10px] text-fg-muted transition-colors hover:bg-surface-alt hover:text-fg"
              onClick={() => setMemoryOpen((open) => !open)}
              aria-expanded={memoryOpen}
              data-testid="ai-memory-chip"
            >
              <BookOpen className="h-2.5 w-2.5" />
              {t('chat.memory.used', { count: memoryUsed.length })}
              {memoryOpen ? (
                <ChevronDown className="h-3 w-3" />
              ) : (
                <ChevronRight className="h-3 w-3" />
              )}
            </button>
            {memoryUsed.map((memory) => (
              <button
                key={`${memory.id}-${memory.reference}`}
                type="button"
                className="rounded px-1 py-0.5 font-mono text-[10px] text-fg-muted hover:bg-surface-alt hover:text-fg"
                onClick={() => focusMemory(memory.reference)}
                data-testid={`ai-memory-citation-${memory.reference}`}
              >
                [{memory.reference}]
              </button>
            ))}
          </div>
          {memoryOpen && (
            <div ref={memoryListRef} className="mt-1 space-y-0.5" data-testid="ai-memory-expanded">
              {memoryUsed.map((memory) => (
                <div
                  key={`${memory.id}-${memory.reference}`}
                  tabIndex={-1}
                  data-memory-reference={memory.reference}
                  data-testid={`ai-memory-item-${memory.reference}`}
                  className="rounded px-1.5 py-1 text-[10px] text-fg-muted focus:bg-surface-alt focus:outline-none"
                >
                  <span className="mr-1 font-mono text-fg-secondary">[{memory.reference}]</span>
                  {memory.subject}
                  <span className="ml-1 text-fg-muted/70">
                    {memory.kind} · {memory.scope}
                  </span>
                </div>
              ))}
            </div>
          )}
        </div>
      )}

      {nl2sqlError && (
        <div className="select-text mx-2 mb-2 shrink-0 rounded border border-red-500/20 bg-red-500/10 px-3 py-2 text-xs text-red-400">
          {nl2sqlError}
        </div>
      )}
    </div>
  );
}
