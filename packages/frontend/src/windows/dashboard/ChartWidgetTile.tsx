import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import {
  AlertTriangle,
  BarChart3,
  ChevronDown,
  ChevronUp,
  GripVertical,
  History,
  LineChart as LineChartIcon,
  Maximize2,
  Minimize2,
  Pencil,
  PieChart as PieChartIcon,
  RefreshCw,
  ScatterChart as ScatterChartIcon,
  Trash2,
  TrendingUp,
} from 'lucide-react';
import { ChartCanvas } from '../../components/chart/ChartCanvas';
import { AxisConfigurator } from '../../components/chart/AxisConfigurator';
import { DataTable } from '../../components/DataTable/DataTable';
import type { ColumnDef } from '../../components/DataTable/TableHeader';
import { Button } from '../../components/ui/Button';
import { hasRenderableChart, widgetRunToChartData } from '../../lib/dashboard/runToChart';
import { widgetRunToStatementResult } from '../../lib/dashboard/runToResult';
import { inferAllFields } from '../../lib/chart/fieldInference';
import { cn } from '../../lib/cn';
import { useI18n } from '../../hooks/useI18n';
import type { DashboardWidget, ViewMode, WidgetRun } from '../../types/dashboard';
import type { ChartConfig, ChartType } from '../../types/chart';
import { Spinner } from '../../components/ui/Spinner';

const CHART_TYPE_ICONS: { type: ChartType; icon: React.ElementType; labelKey: string }[] = [
  { type: 'bar', icon: BarChart3, labelKey: 'chart.type.bar' },
  { type: 'line', icon: LineChartIcon, labelKey: 'chart.type.line' },
  { type: 'pie', icon: PieChartIcon, labelKey: 'chart.type.pie' },
  { type: 'scatter', icon: ScatterChartIcon, labelKey: 'chart.type.scatter' },
  { type: 'area', icon: TrendingUp, labelKey: 'chart.type.area' },
];

export interface ChartWidgetTileProps {
  widget: DashboardWidget;
  run: WidgetRun | null;
  busy?: boolean;
  onEdit: () => void;
  onDelete?: () => void;
  onHistory: () => void;
  onRefresh: () => void;
  onViewModeChange?: (mode: ViewMode) => void;
  onChartTypeChange?: (type: ChartType) => void;
  onChartConfigChange?: (config: ChartConfig) => void;
  onMoveUp?: () => void;
  onMoveDown?: () => void;
  onResize?: (widthDelta: number, heightDelta: number) => void;
}

export function ChartWidgetTile({
  widget,
  run,
  busy,
  onEdit,
  onDelete,
  onHistory,
  onRefresh,
  onViewModeChange,
  onChartTypeChange,
  onChartConfigChange,
  onMoveUp,
  onMoveDown,
  onResize,
}: Readonly<ChartWidgetTileProps>) {
  const { t } = useI18n();
  const viewMode = widget.viewMode;
  const [expanded, setExpanded] = useState(false);
  const resizeStart = useRef<{ x: number; y: number } | null>(null);
  const tileRootRef = useRef<HTMLDivElement>(null);
  const restoreExpandedFocusRef = useRef(false);

  const openExpanded = useCallback(() => {
    restoreExpandedFocusRef.current = true;
    setExpanded(true);
  }, []);

  const closeExpanded = useCallback(() => setExpanded(false), []);

  useEffect(() => {
    if (expanded && run?.status !== 'ok') setExpanded(false);
  }, [expanded, run?.status]);

  useLayoutEffect(() => {
    if (expanded || !restoreExpandedFocusRef.current) return;
    restoreExpandedFocusRef.current = false;
    const testId = run?.status === 'ok' ? 'dashboard-tile-expand' : 'dashboard-tile-refresh';
    const target = tileRootRef.current?.querySelector<HTMLButtonElement>(
      `[data-testid="${testId}"]`,
    );
    target?.focus();
  }, [expanded, run?.status]);

  const finishResize = useCallback(
    (event: React.PointerEvent<HTMLButtonElement>) => {
      const start = resizeStart.current;
      resizeStart.current = null;
      if (!start || !onResize) return;
      const widthDelta = Math.round((event.clientX - start.x) / 80) * 2;
      const heightDelta = Math.round((event.clientY - start.y) / 80);
      if (widthDelta !== 0 || heightDelta !== 0) onResize(widthDelta, heightDelta);
    },
    [onResize],
  );

  const chartData = useMemo(
    () =>
      run && viewMode === 'chart' && widget.chartConfig
        ? widgetRunToChartData(run, widget.chartConfig)
        : null,
    [run, widget.chartConfig, viewMode],
  );

  const tableColumns = useMemo<ColumnDef[]>(
    () =>
      run?.columns.map((name) => ({
        id: name,
        name,
        type: 'unknown',
      })) ?? [],
    [run?.columns],
  );

  const hasChart = widget.chartConfig ? hasRenderableChart(chartData, widget.chartConfig) : false;

  return (
    <div
      ref={tileRootRef}
      className={cn(
        'relative flex h-full min-h-80 flex-col overflow-hidden rounded-lg border border-edge bg-surface-raised',
        !widget.enabled && 'opacity-60',
      )}
      data-testid="dashboard-tile"
      data-widget-id={widget.id}
    >
      <div
        className="flex shrink-0 items-center gap-1 border-b border-edge px-2 py-1.5"
        data-no-drag
      >
        <button
          type="button"
          draggable
          aria-label={t('dashboard.moveWidget')}
          title={t('dashboard.moveWidget')}
          data-testid="dashboard-tile-drag-handle"
          className="flex h-6 w-5 shrink-0 cursor-grab items-center justify-center text-fg-muted active:cursor-grabbing"
          onDragStart={(event) => {
            event.dataTransfer.setData('application/x-datazen-dashboard-widget', widget.id);
            event.dataTransfer.effectAllowed = 'move';
          }}
        >
          <GripVertical className="h-3.5 w-3.5" />
        </button>
        <span className="selectable min-w-0 flex-1 truncate text-xs font-medium text-fg">
          {widget.title}
        </span>
        {run?.alertFired && (
          <span title={t('dashboard.alertFired')}>
            <AlertTriangle className="h-3.5 w-3.5 shrink-0 text-amber-500" />
          </span>
        )}
        {onChartTypeChange && viewMode === 'chart' && (
          <div
            className="flex items-center gap-0.5 rounded border border-edge p-0.5"
            data-testid="dashboard-chart-type-toggle"
          >
            {CHART_TYPE_ICONS.map(({ type, icon: Icon, labelKey }) => (
              <button
                key={type}
                type="button"
                title={t(labelKey as never)}
                className={cn(
                  'rounded p-0.5 transition-colors',
                  widget.chartConfig?.chartType === type
                    ? 'bg-accent/20 text-accent'
                    : 'text-fg-muted hover:text-fg-secondary',
                )}
                onClick={() => onChartTypeChange(type)}
              >
                <Icon className="h-3 w-3" />
              </button>
            ))}
          </div>
        )}
        {onViewModeChange && (
          <div
            className="flex rounded border border-edge text-[10px]"
            data-testid="dashboard-view-toggle"
          >
            {(['chart', 'table'] as const).map((mode) => (
              <button
                key={mode}
                type="button"
                data-testid={mode === 'chart' ? 'widget-view-chart' : 'widget-view-table'}
                className={cn(
                  'px-1.5 py-0.5 capitalize',
                  viewMode === mode ? 'bg-accent/20 text-accent' : 'text-fg-muted hover:text-fg',
                )}
                onClick={() => onViewModeChange(mode)}
              >
                {mode === 'chart' ? t('dashboard.viewChart') : t('dashboard.viewTable')}
              </button>
            ))}
          </div>
        )}
        <Button
          variant="ghost"
          className="h-6 w-6 px-0"
          data-testid="dashboard-tile-refresh"
          title={t('dashboard.refreshWidget')}
          disabled={busy}
          onClick={onRefresh}
        >
          {busy ? <Spinner size="md" /> : <RefreshCw className="h-3.5 w-3.5" />}
        </Button>
        <Button
          variant="ghost"
          className="h-6 w-6 px-0"
          data-testid="dashboard-tile-history"
          title={t('dashboard.history')}
          onClick={onHistory}
        >
          <History className="h-3.5 w-3.5" />
        </Button>
        {run?.status === 'ok' && (
          <Button
            variant="ghost"
            className="h-6 w-6 px-0"
            data-testid="dashboard-tile-expand"
            title={t('dashboard.expand')}
            aria-label={t('dashboard.expand')}
            onClick={openExpanded}
          >
            <Maximize2 className="h-3.5 w-3.5" />
          </Button>
        )}
        <Button
          variant="ghost"
          className="h-6 w-6 px-0"
          data-testid="dashboard-tile-edit"
          title={t('dashboard.editWidget')}
          onClick={onEdit}
        >
          <Pencil className="h-3.5 w-3.5" />
        </Button>
        {onDelete && (
          <Button
            variant="ghost"
            className="h-6 w-6 px-0 text-red-400 hover:text-red-300"
            data-testid="dashboard-tile-delete"
            title={t('dashboard.deleteWidget')}
            onClick={onDelete}
          >
            <Trash2 className="h-3.5 w-3.5" />
          </Button>
        )}
        {onMoveUp && (
          <Button
            variant="ghost"
            className="h-6 w-6 px-0"
            data-testid="dashboard-tile-move-up"
            title={t('dashboard.moveUp')}
            aria-label={t('dashboard.moveUp')}
            onClick={onMoveUp}
          >
            <ChevronUp className="h-3.5 w-3.5" />
          </Button>
        )}
        {onMoveDown && (
          <Button
            variant="ghost"
            className="h-6 w-6 px-0"
            data-testid="dashboard-tile-move-down"
            title={t('dashboard.moveDown')}
            aria-label={t('dashboard.moveDown')}
            onClick={onMoveDown}
          >
            <ChevronDown className="h-3.5 w-3.5" />
          </Button>
        )}
      </div>

      <div className="relative min-h-0 flex-1">
        {busy && !run && (
          <div className="absolute inset-0 flex items-center justify-center text-xs text-fg-muted">
            <Spinner size="lg" className="mr-1.5" />
            {t('dashboard.running')}
          </div>
        )}
        {!busy && !run && (
          <div className="absolute inset-0 flex items-center justify-center px-3 text-center text-xs text-fg-muted">
            {t('dashboard.noRunYet')}
          </div>
        )}
        {run?.status === 'error' && (
          <div className="absolute inset-0 flex items-center justify-center px-3 text-center text-xs text-red-400">
            {run.error ?? t('dashboard.runError')}
          </div>
        )}
        {run?.status === 'timeout' && (
          <div className="absolute inset-0 flex items-center justify-center px-3 text-center text-xs text-amber-400">
            {t('dashboard.runTimeout')}
          </div>
        )}
        {run?.status === 'ok' && viewMode === 'chart' && !hasChart && (
          <div className="absolute inset-0 flex flex-col items-center justify-center gap-2 px-3 text-center text-xs text-fg-muted">
            <span>
              {run.rowCount === 0 ? t('dashboard.emptyResult') : t('dashboard.chartNotConfigured')}
            </span>
            {run.rowCount > 0 && (
              <Button
                variant="ghost"
                className="h-7 gap-1 px-2 text-xs text-accent"
                onClick={onEdit}
              >
                <Pencil className="h-3 w-3" />
                {t('dashboard.editWidget')}
              </Button>
            )}
          </div>
        )}
        {hasChart && chartData && viewMode === 'chart' && (
          <div className="h-full min-h-0" data-testid="dashboard-tile-chart">
            <ChartCanvas data={chartData.data} config={widget.chartConfig!} compact />
          </div>
        )}
        {run?.status === 'ok' && viewMode === 'table' && run.rows.length > 0 && (
          <div className="flex h-full min-h-0 flex-col" data-testid="dashboard-tile-table">
            <DataTable
              columns={tableColumns}
              rows={run.rows}
              rowHeight={28}
              exportTableName={widget.title}
            />
          </div>
        )}
        {run?.status === 'ok' && viewMode === 'table' && run.rows.length === 0 && (
          <div className="absolute inset-0 flex items-center justify-center px-3 text-center text-xs text-fg-muted">
            {t('dashboard.emptyResult')}
          </div>
        )}
      </div>

      {onResize && (
        <button
          type="button"
          aria-label={t('dashboard.resizeWidget')}
          title={t('dashboard.resizeWidget')}
          data-testid="dashboard-tile-resize"
          className="absolute bottom-0 right-0 z-10 flex h-6 w-6 touch-none cursor-nwse-resize items-center justify-center rounded-tl border border-edge bg-surface-raised text-fg-muted"
          onPointerDown={(event) => {
            event.preventDefault();
            resizeStart.current = { x: event.clientX, y: event.clientY };
            event.currentTarget.setPointerCapture?.(event.pointerId);
          }}
          onPointerUp={finishResize}
          onPointerCancel={() => {
            resizeStart.current = null;
          }}
          onKeyDown={(event) => {
            const delta = {
              ArrowRight: [2, 0],
              ArrowLeft: [-2, 0],
              ArrowDown: [0, 1],
              ArrowUp: [0, -1],
            }[event.key];
            if (delta) {
              event.preventDefault();
              onResize(delta[0], delta[1]);
            }
          }}
        >
          <GripVertical className="h-3.5 w-3.5 rotate-45" />
        </button>
      )}

      {expanded &&
        run?.status === 'ok' &&
        createPortal(
          <TileExpandOverlay
            widget={widget}
            run={run}
            chartData={chartData}
            tableColumns={tableColumns}
            hasChart={hasChart}
            viewMode={viewMode}
            t={t}
            onClose={closeExpanded}
            onChartConfigChange={onChartConfigChange}
          />,
          document.body,
        )}
    </div>
  );
}

function TileExpandOverlay({
  widget,
  run,
  tableColumns,
  viewMode,
  t,
  onClose,
  onChartConfigChange,
}: {
  widget: DashboardWidget;
  run: WidgetRun;
  chartData: ReturnType<typeof widgetRunToChartData> | null;
  tableColumns: ColumnDef[];
  hasChart: boolean;
  viewMode: string;
  t: ReturnType<typeof useI18n>['t'];
  onClose: () => void;
  onChartConfigChange?: (config: ChartConfig) => void;
}) {
  const closeButtonRef = useRef<HTMLButtonElement>(null);
  const [localConfig, setLocalConfig] = useState<ChartConfig>(
    () =>
      widget.chartConfig ?? {
        chartType: 'bar',
        xAxis: null,
        yAxes: [],
        showLegend: true,
        showGrid: true,
        showValues: false,
        aggregation: 'none',
        groupBy: null,
        sortBy: 'none',
        colorScheme: 'default',
      },
  );

  const fields = useMemo(() => {
    try {
      const sr = widgetRunToStatementResult(run);
      return inferAllFields(sr);
    } catch {
      return [];
    }
  }, [run]);

  const chartData = useMemo(() => widgetRunToChartData(run, localConfig), [run, localConfig]);
  const hasChart = hasRenderableChart(chartData, localConfig);

  const handleConfigChange = useCallback(
    (cfg: ChartConfig) => {
      setLocalConfig(cfg);
      onChartConfigChange?.(cfg);
    },
    [onChartConfigChange],
  );

  useEffect(() => {
    closeButtonRef.current?.focus();
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || event.defaultPrevented) return;
      event.preventDefault();
      onClose();
    };
    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [onClose]);

  return (
    <div
      className="fixed inset-0 top-10 z-50 flex flex-col bg-surface/95 backdrop-blur-sm"
      data-testid="dashboard-tile-fullscreen"
      role="dialog"
      aria-modal="true"
      aria-label={widget.title}
    >
      <div className="flex shrink-0 items-center gap-2 border-b border-edge px-4 py-2">
        <span className="text-sm font-medium text-fg">{widget.title}</span>
        <div className="flex-1" />
        <button
          ref={closeButtonRef}
          type="button"
          data-testid="dashboard-tile-collapse"
          aria-label={t('dashboard.collapse')}
          className="flex items-center gap-1 rounded px-2 py-1 text-xs text-fg-muted hover:bg-surface-alt hover:text-fg-secondary transition-colors"
          onClick={onClose}
          title={t('dashboard.collapse')}
        >
          <Minimize2 className="h-3.5 w-3.5" />
        </button>
      </div>
      <div className="flex min-h-0 flex-1">
        {viewMode === 'chart' && fields.length > 0 && (
          <AxisConfigurator
            fields={fields}
            config={localConfig}
            onChange={handleConfigChange}
            recommendation={null}
          />
        )}
        <div className="relative min-h-0 flex-1">
          {viewMode === 'chart' && hasChart && chartData && (
            <div className="h-full min-h-0">
              <ChartCanvas data={chartData.data} config={localConfig} />
            </div>
          )}
          {viewMode === 'chart' && !hasChart && (
            <div className="flex h-full items-center justify-center text-xs text-fg-muted">
              {run.rowCount === 0 ? t('dashboard.emptyResult') : t('dashboard.chartNotConfigured')}
            </div>
          )}
          {viewMode === 'table' && run.rows.length > 0 && (
            <div className="flex h-full min-h-0 flex-col">
              <DataTable
                columns={tableColumns}
                rows={run.rows}
                rowHeight={28}
                exportTableName={widget.title}
              />
            </div>
          )}
          {viewMode === 'table' && run.rows.length === 0 && (
            <div className="flex h-full items-center justify-center text-xs text-fg-muted">
              {t('dashboard.emptyResult')}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
