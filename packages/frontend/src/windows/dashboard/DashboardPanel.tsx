import { useCallback, useEffect, useRef, useState } from 'react';
import {
  BookOpen,
  Download,
  Gauge,
  Pause,
  Pencil,
  Play,
  Plus,
  RefreshCw,
  Trash2,
  Upload,
} from 'lucide-react';
import { Button } from '../../components/ui/Button';
import { Dialog } from '../../components/ui/Dialog';
import { Input } from '../../components/ui/Input';
import { LocaleDomainLoading } from '../../components/LocaleDomainLoading';
import { cn } from '../../lib/cn';
import { useI18n } from '../../hooks/useI18n';
import { useLocaleDomains } from '../../hooks/useLocaleDomains';
import { openDocsWindow, openWorkflowWindow } from '../../lib/windowManager';
import { dashboardCommands } from '../../commands/dashboard';
import { aiCommands } from '../../commands/ai';
import { useDashboardStore } from '../../stores/dashboardStore';
import { useWorkspacePanelStateStore } from '../../stores/workspacePanelStateStore';
import { DEFAULT_CHART_CONFIG } from '../../types/chart';
import type { ChartConfig, ChartType } from '../../types/chart';
import type { Dashboard, DashboardWidget, ViewMode } from '../../types/dashboard';
import type { WorkflowListItem } from '../../types';
import { DEFAULT_REFRESH } from '../../types/dashboard';
import { ChartWidgetTile } from './ChartWidgetTile';
import { DashboardLayoutGrid } from './DashboardLayoutGrid';
import { moveDashboardWidget, moveDashboardWidgetBy, resizeDashboardWidget } from './layout';
import { RunHistoryDrawer } from './RunHistoryDrawer';
import { WidgetEditorDrawer } from './WidgetEditorDrawer';
import { Spinner } from '../../components/ui/Spinner';

export function createEmptyDashboard(name: string): Dashboard {
  const now = new Date().toISOString();
  return {
    id: crypto.randomUUID(),
    name,
    createdAt: now,
    updatedAt: now,
    layout: { cols: 12, rowHeight: 80 },
    widgets: [],
    enabled: true,
  };
}

function nextWidgetLayout(widgets: DashboardWidget[]): DashboardWidget['layout'] {
  const maxY = widgets.reduce((m, w) => Math.max(m, w.layout.y + w.layout.h), 0);
  return { x: 0, y: maxY, w: 6, h: 4 };
}

export interface DashboardPanelProps {
  initialDashboardId?: string;
  onDashboardChange?: (id: string, name: string) => void;
  onOpenWorkflowEditor?: () => void;
}

export function DashboardPanel({
  initialDashboardId,
  onDashboardChange,
  onOpenWorkflowEditor,
}: DashboardPanelProps) {
  const localesReady = useLocaleDomains(['dashboard']);
  const { t } = useI18n();
  const savedSnapshot = useWorkspacePanelStateStore((s) => s.dashboard);
  // Re-mount after a mode switch restores the snapshot's board, not the
  // stale `initialDashboardId` prop (ConnectionPage keys remounts by it).
  const [activeDashboardId, setActiveDashboardId] = useState(
    () => initialDashboardId ?? savedSnapshot?.activeDashboardId ?? '',
  );
  const dashboardId = activeDashboardId;

  const entry = useDashboardStore((s) => s.dashboardsById[dashboardId]);
  const current = entry?.dashboard ?? null;
  const runs = entry?.runs ?? {};
  const busyWidgets = entry?.busyWidgets ?? {};
  const loading = entry?.loading ?? false;
  const error = entry?.error ?? null;
  const list = useDashboardStore((s) => s.list);
  const listLoading = useDashboardStore((s) => s.listLoading);
  const mountDashboard = useDashboardStore((s) => s.mountDashboard);
  const loadDashboard = useDashboardStore((s) => s.loadDashboard);
  const saveDashboard = useDashboardStore((s) => s.saveDashboard);
  const fetchDashboards = useDashboardStore((s) => s.fetchDashboards);
  const deleteDashboard = useDashboardStore((s) => s.deleteDashboard);
  const refreshWidget = useDashboardStore((s) => s.refreshWidget);
  const refreshAllWidgets = useDashboardStore((s) => s.refreshAllWidgets);
  const releaseDashboard = useDashboardStore((s) => s.releaseDashboard);

  const [editingWidget, setEditingWidget] = useState<DashboardWidget | null>(
    () => savedSnapshot?.editingWidget ?? null,
  );
  const [editorOpen, setEditorOpen] = useState(() => savedSnapshot?.editorOpen ?? false);
  const [historyWidget, setHistoryWidget] = useState<DashboardWidget | null>(
    () => savedSnapshot?.historyWidget ?? null,
  );
  const [historyOpen, setHistoryOpen] = useState(() => savedSnapshot?.historyOpen ?? false);
  const [isNewWidget, setIsNewWidget] = useState(() => savedSnapshot?.isNewWidget ?? false);
  const [refreshingAll, setRefreshingAll] = useState(false);
  const [monitorPaused, setMonitorPaused] = useState(false);
  const [renaming, setRenaming] = useState(() => savedSnapshot?.renaming ?? false);
  const [nameDraft, setNameDraft] = useState(() => savedSnapshot?.nameDraft ?? '');
  const [bootstrapping, setBootstrapping] = useState(
    () => !initialDashboardId && !savedSnapshot?.activeDashboardId,
  );
  const [deleteConfirmOpen, setDeleteConfirmOpen] = useState(false);
  const [widgetToDelete, setWidgetToDelete] = useState<string | null>(null);
  const [editorHiddenSql, setEditorHiddenSql] = useState<
    { connectionId: string; sql: string } | undefined
  >(() => savedSnapshot?.editorHiddenSql);
  const [userWorkflows, setUserWorkflows] = useState<WorkflowListItem[]>(
    () => savedSnapshot?.userWorkflows ?? [],
  );

  // Conditional render: the mode's DOM tree unmounts when switching away.
  // Persist the recreatable view state (editor/history drawers, rename draft)
  // so switching back restores it instead of starting over.
  const viewStateRef = useRef({
    activeDashboardId,
    editorOpen,
    editingWidget,
    isNewWidget,
    editorHiddenSql,
    userWorkflows,
    historyOpen,
    historyWidget,
    renaming,
    nameDraft,
  });
  viewStateRef.current = {
    activeDashboardId,
    editorOpen,
    editingWidget,
    isNewWidget,
    editorHiddenSql,
    userWorkflows,
    historyOpen,
    historyWidget,
    renaming,
    nameDraft,
  };
  useEffect(() => {
    return () => {
      useWorkspacePanelStateStore.getState().saveDashboardSnapshot(viewStateRef.current);
    };
    // Mount-only cleanup: snapshot on unmount, not on every state change.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    void fetchDashboards();
    // Explicit open (snapshot cleared by ConnectionPage): honor the prop.
    // Plain mode-switch remount (snapshot present): keep the snapshot's board.
    if (initialDashboardId && !savedSnapshot) {
      setActiveDashboardId(initialDashboardId);
      setBootstrapping(false);
      return;
    }
    let cancelled = false;
    void (async () => {
      setBootstrapping(true);
      await fetchDashboards();
      if (cancelled) return;
      const boards = useDashboardStore.getState().list;
      if (boards.length > 0) {
        setActiveDashboardId(boards[0]!.id);
      }
      setBootstrapping(false);
    })();
    return () => {
      cancelled = true;
    };
    // Mount-only: `initialDashboardId` changes remount via ConnectionPage key.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    if (!dashboardId) return;
    mountDashboard(dashboardId);
    void loadDashboard(dashboardId);
    return () => {
      releaseDashboard(dashboardId);
    };
  }, [dashboardId, mountDashboard, loadDashboard, releaseDashboard]);

  const switchDashboard = useCallback(
    (id: string) => {
      setActiveDashboardId(id);
      const board = useDashboardStore.getState().list.find((b) => b.id === id);
      if (board) onDashboardChange?.(id, board.name);
    },
    [onDashboardChange],
  );

  const handleCreatePanel = useCallback(async () => {
    const board = createEmptyDashboard(t('dashboard.newPanel'));
    await saveDashboard(board);
    await fetchDashboards();
    switchDashboard(board.id);
  }, [fetchDashboards, saveDashboard, switchDashboard, t]);

  const handleDeletePanel = useCallback(async () => {
    if (!current) return;
    const deletedId = current.id;
    setDeleteConfirmOpen(false);
    await deleteDashboard(deletedId);
    const remaining = useDashboardStore.getState().list;
    if (remaining.length === 0) {
      setActiveDashboardId('');
    } else {
      switchDashboard(remaining[0]!.id);
    }
  }, [current, deleteDashboard, switchDashboard]);

  const handleCreateFirstBoard = useCallback(async () => {
    const board = createEmptyDashboard(t('dashboard.defaultName'));
    await saveDashboard(board);
    await fetchDashboards();
    switchDashboard(board.id);
  }, [fetchDashboards, saveDashboard, switchDashboard, t]);

  useEffect(() => {
    if (current) setNameDraft(current.name);
  }, [current]);

  // Keep the shell title in sync (rename, board switch, snapshot restore).
  // `onDashboardChange` is an inline prop — read it via ref to avoid
  // re-firing on every parent render.
  const onDashboardChangeRef = useRef(onDashboardChange);
  onDashboardChangeRef.current = onDashboardChange;
  const lastSyncedBoardRef = useRef('');
  useEffect(() => {
    if (!current || lastSyncedBoardRef.current === `${current.id}:${current.name}`) return;
    lastSyncedBoardRef.current = `${current.id}:${current.name}`;
    onDashboardChangeRef.current?.(current.id, current.name);
  }, [current]);

  useEffect(() => {
    if (!current) return;
    setMonitorPaused(!!current.refreshPaused);
  }, [current]);

  useEffect(() => {
    if (!current) return;
    for (const widget of current.widgets) {
      if (widget.enabled && widget.refresh.mode === 'onOpen' && !runs[widget.id]) {
        void refreshWidget(current.id, widget.id);
      }
    }
  }, [current, runs, refreshWidget]);

  const handleRefreshAll = useCallback(async () => {
    if (!current) return;
    setRefreshingAll(true);
    try {
      await refreshAllWidgets(current.id);
    } finally {
      setRefreshingAll(false);
    }
  }, [current, refreshAllWidgets]);

  const openWidgetEditor = useCallback(async (widget: DashboardWidget, asNew: boolean) => {
    setEditingWidget(widget);
    setIsNewWidget(asNew);
    setEditorHiddenSql(undefined);
    setUserWorkflows([]);
    if (!asNew && widget.workflowId) {
      try {
        const wf = await aiCommands.workflowGet(widget.workflowId);
        if (wf.visibility === 'dashboardHidden') {
          const queryStep = wf.steps.find((s) => s.type === 'query');
          setEditorHiddenSql({
            connectionId: wf.connection ?? queryStep?.connection ?? '',
            sql: queryStep?.sql ?? 'SELECT 1 AS v',
          });
        } else {
          const workflows = await aiCommands.workflowList();
          setUserWorkflows(workflows);
        }
      } catch {
        /* keep read-only workflow id */
      }
    } else if (asNew) {
      setEditorHiddenSql({ connectionId: '', sql: 'SELECT 1 AS v' });
    }
    setEditorOpen(true);
  }, []);

  const handleAddWidget = useCallback(() => {
    if (!current) return;
    const draft: DashboardWidget = {
      id: crypto.randomUUID(),
      title: t('dashboard.newWidget'),
      workflowId: '',
      viewMode: 'chart',
      chartConfig: { ...DEFAULT_CHART_CONFIG, yAxes: ['v'] },
      layout: nextWidgetLayout(current.widgets),
      refresh: { ...DEFAULT_REFRESH },
      enabled: true,
    };
    void openWidgetEditor(draft, true);
  }, [current, openWidgetEditor, t]);

  const handleSaveWidget = useCallback(
    async (widget: DashboardWidget, hiddenSql?: { connectionId: string; sql: string }) => {
      if (!current) return;
      let savedWidget = widget;
      if (isNewWidget && hiddenSql) {
        const created = await dashboardCommands.createWidgetFromSql({
          dashboardId: current.id,
          connectionId: hiddenSql.connectionId,
          sql: hiddenSql.sql,
          title: widget.title,
          viewMode: widget.viewMode,
          chartConfig: widget.chartConfig,
        });
        savedWidget = created.widget;
        await loadDashboard(current.id);
      } else {
        if (!isNewWidget && hiddenSql) {
          await dashboardCommands.updateHiddenWidgetSql({
            workflowId: widget.workflowId,
            connectionId: hiddenSql.connectionId,
            sql: hiddenSql.sql,
          });
        }
        const widgets = isNewWidget
          ? [...current.widgets, widget]
          : current.widgets.map((w) => (w.id === widget.id ? widget : w));
        await saveDashboard({ ...current, widgets });
      }
      setEditorOpen(false);
      setEditingWidget(null);
      if (isNewWidget && !hiddenSql) {
        void refreshWidget(current.id, savedWidget.id);
      } else if (!isNewWidget) {
        void refreshWidget(current.id, savedWidget.id);
      }
      setIsNewWidget(false);
    },
    [current, isNewWidget, saveDashboard, refreshWidget, loadDashboard],
  );

  const handleViewModeChange = useCallback(
    async (widgetId: string, viewMode: ViewMode) => {
      if (!current) return;
      const widgets = current.widgets.map((w) => (w.id === widgetId ? { ...w, viewMode } : w));
      await saveDashboard({ ...current, widgets });
    },
    [current, saveDashboard],
  );

  const handleChartTypeChange = useCallback(
    async (widgetId: string, chartType: ChartType) => {
      if (!current) return;
      const widgets = current.widgets.map((w) =>
        w.id === widgetId && w.chartConfig
          ? { ...w, chartConfig: { ...w.chartConfig, chartType } }
          : w,
      );
      await saveDashboard({ ...current, widgets });
    },
    [current, saveDashboard],
  );

  const handleChartConfigChange = useCallback(
    async (widgetId: string, chartConfig: ChartConfig) => {
      if (!current) return;
      const widgets = current.widgets.map((w) => (w.id === widgetId ? { ...w, chartConfig } : w));
      await saveDashboard({ ...current, widgets });
    },
    [current, saveDashboard],
  );

  const handleDeleteWidget = useCallback(
    async (widgetId: string) => {
      if (!current) return;
      setWidgetToDelete(null);
      const widgets = current.widgets.filter((w) => w.id !== widgetId);
      await saveDashboard({ ...current, widgets });
    },
    [current, saveDashboard],
  );

  const handleMoveWidget = useCallback(
    async (widgetId: string, targetId: string) => {
      if (!current) return;
      const widgets = moveDashboardWidget(current.widgets, widgetId, targetId);
      if (widgets !== current.widgets) await saveDashboard({ ...current, widgets });
    },
    [current, saveDashboard],
  );

  const handleMoveWidgetBy = useCallback(
    async (widgetId: string, offset: number) => {
      if (!current) return;
      const widgets = moveDashboardWidgetBy(current.widgets, widgetId, offset);
      if (widgets !== current.widgets) await saveDashboard({ ...current, widgets });
    },
    [current, saveDashboard],
  );

  const handleResizeWidget = useCallback(
    async (widgetId: string, widthDelta: number, heightDelta: number) => {
      if (!current) return;
      const widgets = resizeDashboardWidget(current.widgets, widgetId, widthDelta, heightDelta);
      if (widgets !== current.widgets) await saveDashboard({ ...current, widgets });
    },
    [current, saveDashboard],
  );

  const handleRename = useCallback(async () => {
    if (!current || !nameDraft.trim()) return;
    await saveDashboard({ ...current, name: nameDraft.trim() });
    setRenaming(false);
  }, [current, nameDraft, saveDashboard]);

  const handleExport = useCallback(async () => {
    if (!current) return;
    const safeName = current.name.replace(/[^\w.-]+/g, '_') || 'dashboard';
    await dashboardCommands.exportWithDialog(current.id, `${safeName}.json`);
  }, [current]);

  const handleImport = useCallback(async () => {
    const imported = await dashboardCommands.importWithDialog();
    if (!imported) return;
    if (imported.id === dashboardId) {
      await loadDashboard(dashboardId);
    } else {
      switchDashboard(imported.id);
    }
  }, [dashboardId, loadDashboard, switchDashboard]);

  const handleToggleMonitorPause = useCallback(async () => {
    if (!current) return;
    const next = !monitorPaused;
    await dashboardCommands.setDashboardRefreshPaused(current.id, next);
    setMonitorPaused(next);
    await loadDashboard(current.id);
  }, [current, monitorPaused, loadDashboard]);

  const tabItems = list;

  // All hooks above. Gate the body on the `dashboard` locale pack so the UI
  // never renders raw/un-translated `t('dashboard.*')` keys before it loads.
  if (!localesReady) {
    return (
      <LocaleDomainLoading variant="section" testId="dashboard-locale-loading" className="h-full" />
    );
  }

  // Built AFTER the `localesReady` gate on purpose: the `t('dashboard.*')`
  // call below runs while this constant is *constructed*, and the guard only
  // stops the element from being *rendered*. Constructing it earlier let a
  // first frame with an already-populated store emit a bogus dev-only
  // "[i18n] Missing translation" line for a key that is perfectly well
  // registered in the lazy `dashboard` pack. Keep it below the gate.
  const dashboardMainContent = (
    <div className="min-h-0 flex-1 overflow-auto p-4" data-testid="dashboard-main">
      {loading && !current && !!dashboardId && (
        <div className="flex h-full items-center justify-center text-sm text-fg-muted">
          <Spinner size="lg" className="mr-2" />
          {t('common.loading')}
        </div>
      )}
      {error && (
        <div
          className="mb-3 rounded-md border border-red-500/30 bg-red-500/10 px-3 py-2 text-sm text-red-400"
          data-testid="dashboard-page-error"
        >
          {error}
        </div>
      )}
      {current && (
        <DashboardLayoutGrid
          widgets={current.widgets}
          onMove={handleMoveWidget}
          renderWidget={(widget, index) => (
            <ChartWidgetTile
              key={widget.id}
              widget={widget}
              run={runs[widget.id] ?? null}
              busy={!!busyWidgets[widget.id]}
              onEdit={() => void openWidgetEditor(widget, false)}
              onDelete={() => setWidgetToDelete(widget.id)}
              onHistory={() => {
                setHistoryWidget(widget);
                setHistoryOpen(true);
              }}
              onRefresh={() => void refreshWidget(current.id, widget.id)}
              onViewModeChange={(mode) => void handleViewModeChange(widget.id, mode)}
              onChartTypeChange={(type) => void handleChartTypeChange(widget.id, type)}
              onChartConfigChange={(cfg) => void handleChartConfigChange(widget.id, cfg)}
              onMoveUp={index > 0 ? () => void handleMoveWidgetBy(widget.id, -1) : undefined}
              onMoveDown={
                index < current.widgets.length - 1
                  ? () => void handleMoveWidgetBy(widget.id, 1)
                  : undefined
              }
              onResize={(widthDelta, heightDelta) =>
                void handleResizeWidget(widget.id, widthDelta, heightDelta)
              }
            />
          )}
          addWidget={
            <button
              type="button"
              className="flex min-h-[320px] w-full flex-col items-center justify-center gap-3 rounded-lg border-2 border-dashed border-edge/60 text-fg-muted transition-colors hover:border-accent/40 hover:bg-accent/5 hover:text-accent"
              data-testid="dashboard-add-widget"
              onClick={handleAddWidget}
              disabled={loading}
            >
              <Plus className="h-8 w-8 opacity-60" />
              <span className="text-sm">{t('dashboard.addWidget')}</span>
            </button>
          }
        />
      )}
    </div>
  );

  if (bootstrapping || (listLoading && !dashboardId && list.length === 0)) {
    return (
      <div className="flex h-full flex-col" data-testid="dashboard-panel">
        <div
          className="flex flex-1 items-center justify-center text-sm text-fg-muted"
          data-testid="dashboard-bootstrapping"
        >
          <Spinner size="lg" className="mr-2" />
          {t('common.loading')}
        </div>
      </div>
    );
  }

  if (!dashboardId && list.length === 0) {
    return (
      <div className="flex h-full flex-col" data-testid="dashboard-panel">
        <div
          className="flex flex-1 flex-col items-center justify-center gap-3 text-sm text-fg-muted"
          data-testid="dashboard-empty-boards"
        >
          <Gauge className="h-10 w-10 opacity-40" />
          <p>{t('dashboard.emptyBoards')}</p>
          <Button
            className="h-7 gap-1 px-2 text-xs"
            data-testid="dashboard-create-first"
            onClick={() => void handleCreateFirstBoard()}
          >
            <Plus className="mr-1 h-3.5 w-3.5" />
            {t('dashboard.createFirstBoard')}
          </Button>
        </div>
      </div>
    );
  }

  if (!dashboardId) {
    return (
      <div className="flex h-full flex-col" data-testid="dashboard-panel">
        <div className="flex flex-1 items-center justify-center text-sm text-fg-muted">
          {t('dashboard.missingId')}
        </div>
      </div>
    );
  }

  return (
    <div className="flex h-full min-h-0 flex-col" data-testid="dashboard-panel">
      {/* Tab bar */}
      {tabItems.length > 0 && (
        <div className="flex shrink-0 items-center border-b border-edge bg-surface-alt">
          <div
            data-testid="dashboard-tab-bar"
            className="scrollbar-hide flex min-w-0 flex-1 overflow-x-auto"
            onWheel={(e) => {
              if (Math.abs(e.deltaY) <= Math.abs(e.deltaX)) return;
              e.currentTarget.scrollLeft += e.deltaY;
            }}
          >
            {tabItems.map((board) => {
              const isActive = board.id === dashboardId;
              return (
                <button
                  key={board.id}
                  type="button"
                  data-testid="dashboard-tab"
                  data-dashboard-id={board.id}
                  className={cn(
                    'relative flex shrink-0 items-center gap-1.5 border-r border-edge px-3 py-2 text-xs transition-colors',
                    isActive
                      ? 'bg-surface font-medium text-fg'
                      : 'text-fg-secondary hover:bg-surface-raised hover:text-fg',
                  )}
                  onClick={() => switchDashboard(board.id)}
                >
                  <span className="max-w-[120px] truncate">{board.name}</span>
                  <span
                    className={cn(
                      'absolute inset-x-0 bottom-0 h-0.5 bg-accent transition-opacity duration-300',
                      isActive ? 'opacity-100' : 'opacity-0',
                    )}
                  />
                </button>
              );
            })}
          </div>
          <div className="flex shrink-0 items-center gap-0.5 px-1">
            <Button
              variant="ghost"
              className="h-7 w-7 !px-0"
              data-testid="dashboard-tab-add"
              onClick={() => void handleCreatePanel()}
              title={t('dashboard.newPanel')}
            >
              <Plus className="h-3.5 w-3.5" />
            </Button>
            <Button
              variant="ghost"
              className="h-7 w-7 !px-0"
              data-testid="dashboard-import"
              onClick={() => void handleImport()}
              disabled={loading}
              title={t('dashboard.import')}
            >
              <Upload className="h-3.5 w-3.5" />
            </Button>
            <Button
              variant="ghost"
              className="h-7 w-7 !px-0"
              data-testid="dashboard-docs-help"
              title={t('docs.openDashboardHelp')}
              onClick={() => openDocsWindow('opsDashboard')}
            >
              <BookOpen className="h-3.5 w-3.5" />
            </Button>
          </div>
        </div>
      )}

      {/* Toolbar */}
      {current && (
        <div className="flex shrink-0 items-center gap-1 border-b border-edge bg-surface px-3 py-1.5">
          <div className="flex min-w-0 flex-1 items-center gap-2">
            {renaming ? (
              <Input
                value={nameDraft}
                onChange={(e) => setNameDraft(e.target.value)}
                onBlur={() => void handleRename()}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') void handleRename();
                  if (e.key === 'Escape') setRenaming(false);
                }}
                className="h-7 w-48 text-xs"
                autoFocus
                data-testid="dashboard-rename-input"
              />
            ) : (
              <button
                type="button"
                className="flex min-w-0 items-center gap-1.5 rounded px-1.5 py-1 text-xs font-medium text-fg hover:bg-surface-raised"
                data-testid="dashboard-rename"
                onClick={() => setRenaming(true)}
                title={t('dashboard.name')}
              >
                <span className="truncate">{current.name}</span>
                <Pencil className="h-3 w-3 shrink-0 text-fg-muted" />
              </button>
            )}
          </div>
          <div className="flex items-center gap-0.5">
            <Button
              variant="ghost"
              className="h-7 w-7 !px-0"
              data-testid="dashboard-pause-toggle"
              onClick={() => void handleToggleMonitorPause()}
              title={
                monitorPaused ? t('dashboard.resumeMonitoring') : t('dashboard.pauseMonitoring')
              }
            >
              {monitorPaused ? <Play className="h-3.5 w-3.5" /> : <Pause className="h-3.5 w-3.5" />}
            </Button>
            <Button
              variant="ghost"
              className="h-7 w-7 !px-0"
              data-testid="dashboard-refresh-all"
              onClick={() => void handleRefreshAll()}
              disabled={refreshingAll}
            >
              {refreshingAll ? <Spinner size="md" /> : <RefreshCw className="h-3.5 w-3.5" />}
            </Button>
            <Button
              variant="ghost"
              className="h-7 w-7 !px-0"
              data-testid="dashboard-export"
              onClick={() => void handleExport()}
              disabled={loading}
              title={t('dashboard.export')}
            >
              <Download className="h-3.5 w-3.5" />
            </Button>
            <Button
              variant="ghost"
              className="h-7 w-7 !px-0 text-red-400 hover:text-red-300"
              data-testid="dashboard-delete-panel"
              onClick={() => setDeleteConfirmOpen(true)}
              disabled={loading}
              title={t('dashboard.deletePanel')}
            >
              <Trash2 className="h-3.5 w-3.5" />
            </Button>
          </div>
        </div>
      )}

      {dashboardMainContent}

      <WidgetEditorDrawer
        dashboardId={dashboardId}
        open={editorOpen}
        widget={editingWidget}
        isNew={isNewWidget}
        hiddenSql={editorHiddenSql}
        userWorkflows={userWorkflows}
        onOpenWorkflowEditor={onOpenWorkflowEditor ?? (() => openWorkflowWindow())}
        onClose={() => {
          setEditorOpen(false);
          setEditingWidget(null);
          setIsNewWidget(false);
          setEditorHiddenSql(undefined);
          setUserWorkflows([]);
        }}
        onSave={(w, hiddenSql) => void handleSaveWidget(w, hiddenSql)}
      />

      <RunHistoryDrawer
        open={historyOpen}
        dashboardId={dashboardId}
        widget={historyWidget}
        onClose={() => {
          setHistoryOpen(false);
          setHistoryWidget(null);
        }}
      />

      <Dialog
        open={deleteConfirmOpen}
        title={t('dashboard.deletePanel')}
        onClose={() => setDeleteConfirmOpen(false)}
        footer={
          <>
            <Button
              variant="ghost"
              className="h-8 px-3 text-xs"
              onClick={() => setDeleteConfirmOpen(false)}
            >
              {t('common.cancel')}
            </Button>
            <Button
              variant="danger"
              className="h-8 px-3 text-xs"
              data-testid="dashboard-delete-confirm"
              onClick={() => void handleDeletePanel()}
            >
              {t('common.delete')}
            </Button>
          </>
        }
      >
        <p className="text-sm text-fg-secondary">{t('dashboard.deletePanelConfirm')}</p>
      </Dialog>

      <Dialog
        open={!!widgetToDelete}
        title={t('dashboard.deleteWidget')}
        onClose={() => setWidgetToDelete(null)}
        footer={
          <>
            <Button
              variant="ghost"
              className="h-8 px-3 text-xs"
              onClick={() => setWidgetToDelete(null)}
            >
              {t('common.cancel')}
            </Button>
            <Button
              variant="danger"
              className="h-8 px-3 text-xs"
              data-testid="widget-delete-confirm"
              onClick={() => widgetToDelete && void handleDeleteWidget(widgetToDelete)}
            >
              {t('common.delete')}
            </Button>
          </>
        }
      >
        <p className="text-sm text-fg-secondary">{t('dashboard.deleteWidgetConfirm')}</p>
      </Dialog>
    </div>
  );
}
