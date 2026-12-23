/**
 * Real-time MONITOR panel — captures Redis commands on a dedicated connection
 * and streams them to the UI with a circular buffer and auto-scroll.
 */

import { useCallback, useEffect, useRef, useState } from 'react';
import { Button, useI18n } from '@datazen/ui';
import {
  invokeMonitorStart,
  invokeMonitorStop,
  invokeMonitorGetBuffer,
  MonitorEvent,
} from './monitorInvoke';

interface Props {
  dbSessionId: string;
}

const BUFFER_OPTIONS = [100, 500, 1000, 5000];

export function RealtimeMonitor({ dbSessionId }: Props) {
  const { t } = useI18n();
  const [monitorId, setMonitorId] = useState<string | null>(null);
  const [events, setEvents] = useState<MonitorEvent[]>([]);
  const [bufferSize, setBufferSize] = useState(1000);
  const [paused, setPaused] = useState(false);
  const [autoScroll, setAutoScroll] = useState(true);
  const [starting, setStarting] = useState(false);
  const [error, setError] = useState(false);
  const listRef = useRef<HTMLDivElement>(null);
  const activeMonitorIdRef = useRef<string | null>(null);
  const intervalRef = useRef<ReturnType<typeof setInterval> | null>(null);

  // Poll for new events
  const poll = useCallback(async () => {
    if (!monitorId || paused) return;
    try {
      const newEvents = await invokeMonitorGetBuffer(dbSessionId, monitorId);
      setEvents(newEvents);
    } catch {
      // Connection may have dropped — stop monitoring
      setMonitorId(null);
      setError(true);
    }
  }, [monitorId, paused, dbSessionId]);

  // Start polling
  useEffect(() => {
    if (monitorId && !paused) {
      intervalRef.current = setInterval(poll, 500);
    }
    return () => {
      if (intervalRef.current) clearInterval(intervalRef.current);
    };
  }, [monitorId, paused, poll]);

  // Auto-scroll to bottom
  useEffect(() => {
    if (autoScroll && listRef.current) {
      listRef.current.scrollTop = listRef.current.scrollHeight;
    }
  }, [events, autoScroll]);

  // Stop exactly once if the panel closes while monitoring is active.
  useEffect(() => {
    return () => {
      const activeMonitorId = activeMonitorIdRef.current;
      activeMonitorIdRef.current = null;
      if (activeMonitorId) {
        invokeMonitorStop(dbSessionId, activeMonitorId).catch(() => {});
      }
    };
  }, [dbSessionId]);

  const handleStart = async () => {
    setStarting(true);
    setError(false);
    try {
      const id = await invokeMonitorStart(dbSessionId, bufferSize);
      activeMonitorIdRef.current = id;
      setMonitorId(id);
      setEvents([]);
      setPaused(false);
    } catch {
      setError(true);
    } finally {
      setStarting(false);
    }
  };

  const handleStop = async () => {
    if (monitorId) {
      const activeMonitorId = activeMonitorIdRef.current ?? monitorId;
      activeMonitorIdRef.current = null;
      try {
        await invokeMonitorStop(dbSessionId, activeMonitorId);
      } catch {
        setError(true);
      }
      setMonitorId(null);
    }
  };

  const formatTimestamp = (ts: number) => {
    const d = new Date(ts * 1000);
    return d.toLocaleTimeString('en-US', {
      hour12: false,
      hour: '2-digit',
      minute: '2-digit',
      second: '2-digit',
      fractionalSecondDigits: 3,
    } as Intl.DateTimeFormatOptions);
  };

  return (
    <div
      className="flex min-h-0 flex-1 flex-col gap-2 p-2 text-fg"
      data-testid="redis-monitor-panel"
      data-monitor-state={monitorId ? (paused ? 'paused' : 'running') : 'idle'}
    >
      {/* Controls */}
      <div className="flex shrink-0 flex-wrap items-center gap-2">
        {!monitorId ? (
          <Button
            onClick={handleStart}
            size="sm"
            disabled={starting}
            data-testid="redis-monitor-start"
          >
            {t('redis.monitorStart')}
          </Button>
        ) : (
          <>
            <Button
              onClick={handleStop}
              variant="secondary"
              size="sm"
              data-testid="redis-monitor-stop"
            >
              {t('redis.monitorStop')}
            </Button>
            <Button
              onClick={() => setPaused(!paused)}
              variant="secondary"
              size="sm"
              data-testid="redis-monitor-pause"
            >
              {paused ? t('redis.monitorResume') : t('redis.monitorPause')}
            </Button>
          </>
        )}

        <select
          value={bufferSize}
          onChange={(e) => setBufferSize(Number(e.target.value))}
          aria-label={t('redis.monitorBufferSize')}
          data-testid="redis-monitor-buffer-size"
          disabled={!!monitorId || starting}
          className="h-7 rounded border border-edge bg-surface-inset px-2 text-xs text-fg disabled:opacity-60"
        >
          {BUFFER_OPTIONS.map((n) => (
            <option key={n} value={n}>
              {n}
            </option>
          ))}
        </select>

        <label className="flex items-center gap-1.5 text-xs text-fg-secondary">
          <input
            type="checkbox"
            checked={autoScroll}
            onChange={(e) => setAutoScroll(e.target.checked)}
            className="accent-accent"
            data-testid="redis-monitor-auto-scroll"
          />
          {t('redis.monitorAutoScroll')}
        </label>

        <span className="ml-auto text-xs text-fg-muted" data-testid="redis-monitor-event-count">
          {events.length} {t('redis.monitorEventCount')}
        </span>
      </div>

      {error && (
        <div
          className="shrink-0 rounded-md border border-danger/20 bg-danger/10 px-3 py-2 text-xs text-danger"
          data-testid="redis-monitor-error"
          role="status"
        >
          {t('redis.overview.loadFailed')}
        </div>
      )}

      {/* Status */}
      {monitorId && (
        <div className="flex shrink-0 items-center gap-2 text-xs text-success">
          <span className="inline-block h-2 w-2 animate-pulse rounded-full bg-success" />
          {t('redis.monitorRunning')}
          {paused && <span className="text-warning">({t('redis.monitorPause')})</span>}
        </div>
      )}

      {/* Event list */}
      <div
        ref={listRef}
        className="min-h-0 flex-1 overflow-auto rounded border border-edge bg-surface font-mono text-xs"
        data-testid="redis-monitor-events"
      >
        {events.length === 0 ? (
          <div className="p-4 text-center text-fg-muted" data-testid="redis-monitor-empty">
            {monitorId ? t('redis.monitorWaiting') : t('redis.monitorEmpty')}
          </div>
        ) : (
          <table className="w-full">
            <thead className="sticky top-0 border-b border-edge bg-surface-alt text-fg-secondary">
              <tr>
                <th className="px-2 py-1 text-left font-medium">{t('redis.monitorTime')}</th>
                <th className="px-2 py-1 text-left font-medium">{t('redis.monitorDatabase')}</th>
                <th className="px-2 py-1 text-left font-medium">{t('redis.monitorClient')}</th>
                <th className="px-2 py-1 text-left font-medium">{t('redis.monitorCommand')}</th>
              </tr>
            </thead>
            <tbody>
              {events.map((ev, i) => (
                <tr
                  key={`${ev.timestamp}-${i}`}
                  className="border-b border-edge hover:bg-surface-raised"
                  data-testid="redis-monitor-event"
                  data-command={ev.command}
                >
                  <td className="whitespace-nowrap px-2 py-0.5 text-fg-muted">
                    {formatTimestamp(ev.timestamp)}
                  </td>
                  <td className="px-2 py-0.5 text-fg-secondary">{ev.db}</td>
                  <td className="px-2 py-0.5 text-fg-secondary">{ev.clientAddr}</td>
                  <td className="px-2 py-0.5 text-fg">
                    <span className="font-semibold text-accent">{ev.command}</span>
                    {ev.args.length > 0 && <span> {ev.args.join(' ')}</span>}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>
    </div>
  );
}
