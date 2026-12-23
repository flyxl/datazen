import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';

vi.mock('../observe/monitorInvoke', () => ({
  invokeMonitorStart: vi.fn(),
  invokeMonitorStop: vi.fn(),
  invokeMonitorGetBuffer: vi.fn(),
}));

import {
  invokeMonitorGetBuffer,
  invokeMonitorStart,
  invokeMonitorStop,
} from '../observe/monitorInvoke';
import { RealtimeMonitor } from '../observe/RealtimeMonitor';

afterEach(() => cleanup());

beforeEach(() => {
  vi.clearAllMocks();
  vi.mocked(invokeMonitorStart).mockResolvedValue('monitor-session-1');
  vi.mocked(invokeMonitorStop).mockResolvedValue(undefined);
  vi.mocked(invokeMonitorGetBuffer).mockResolvedValue([
    {
      timestamp: 1_798_000_000,
      db: 0,
      clientAddr: '127.0.0.1:43000',
      clientName: '',
      command: 'GET',
      args: ['native-key'],
    },
  ]);
});

describe('Realtime Redis Monitor journey', () => {
  it('starts, displays live command events, and stops its dedicated monitor session once', async () => {
    render(<RealtimeMonitor dbSessionId="redis-session" />);

    fireEvent.click(screen.getByTestId('redis-monitor-start'));
    await waitFor(() => {
      expect(screen.getByTestId('redis-monitor-panel').getAttribute('data-monitor-state')).toBe(
        'running',
      );
    });
    await waitFor(
      () =>
        expect(invokeMonitorGetBuffer).toHaveBeenCalledWith('redis-session', 'monitor-session-1'),
      { timeout: 1500 },
    );
    expect(screen.getByTestId('redis-monitor-event').getAttribute('data-command')).toBe('GET');
    expect(screen.getByTestId('redis-monitor-event').textContent).toContain('native-key');

    fireEvent.click(screen.getByTestId('redis-monitor-stop'));
    await waitFor(() => {
      expect(screen.getByTestId('redis-monitor-panel').getAttribute('data-monitor-state')).toBe(
        'idle',
      );
    });
    expect(invokeMonitorStop).toHaveBeenCalledTimes(1);
  });

  it('shows a safe error state when MONITOR is rejected by the server', async () => {
    vi.mocked(invokeMonitorStart).mockRejectedValueOnce(new Error('secret server detail'));
    render(<RealtimeMonitor dbSessionId="redis-session" />);

    fireEvent.click(screen.getByTestId('redis-monitor-start'));
    const error = await screen.findByTestId('redis-monitor-error');
    expect(error.textContent).not.toContain('secret server detail');
    expect(screen.getByTestId('redis-monitor-panel').getAttribute('data-monitor-state')).toBe(
      'idle',
    );
  });
});
