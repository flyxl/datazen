import { describe, expect, it, vi, beforeEach, afterEach } from 'vitest';
import { render, cleanup, waitFor, screen, fireEvent } from '@testing-library/react';
import type { ReactNode } from 'react';

const { executeMock, confirmMock } = vi.hoisted(() => ({
  executeMock: vi.fn(),
  confirmMock: vi.fn(),
}));

vi.mock('../../../hooks/useI18n', () => ({
  useI18n: () => ({ t: (key: string) => key }),
}));

vi.mock('../../../hooks/useConfirmDialog', () => ({
  useConfirmDialog: () => [confirmMock, null],
}));

vi.mock('../../../commands/driver', () => ({
  driverCommands: {
    execute: (...args: unknown[]) => executeMock(...args),
  },
}));

vi.mock('../../../components/DataTable/DataTable', () => ({
  DataTable: ({ rows, onRowClick }: { rows: unknown[][]; onRowClick: (index: number) => void }) => (
    <div data-testid="process-rows">
      {rows.map((row, index) => (
        <button key={String(row[0])} onClick={() => onRowClick(index)}>
          {String(row[0])}
        </button>
      ))}
    </div>
  ),
}));

vi.mock('../../../components/ui/Button', () => ({
  Button: ({ children, ...rest }: { children?: ReactNode }) => (
    <button type="button" {...rest}>
      {children}
    </button>
  ),
}));

vi.mock('../../../components/ui/CopyableError', () => ({
  CopyableError: ({ message }: { message: string }) => <div>{message}</div>,
}));

import { ProcessListView } from '../ProcessListView';

describe('ProcessListView connection binding', () => {
  beforeEach(() => {
    executeMock.mockReset();
    confirmMock.mockReset().mockResolvedValue(false);
    executeMock.mockImplementation(async ({ dbSessionId }: { dbSessionId: string }) => ({
      data: {
        columns: [{ name: 'pid', dataType: 'int' }],
        rows: [[dbSessionId === 'conn-pg' ? 111 : 222]],
      },
    }));
  });

  afterEach(() => {
    cleanup();
  });

  it('reloads when dbSessionId changes so PG/MySQL tabs do not share rows', async () => {
    const { rerender } = render(<ProcessListView dbSessionId="conn-pg" connectionName="pg" />);

    await waitFor(() => {
      expect(executeMock).toHaveBeenCalledWith(
        expect.objectContaining({ dbSessionId: 'conn-pg', command: 'list_processes' }),
      );
    });
    await waitFor(() => {
      expect(screen.getByTestId('process-rows').textContent).toContain('111');
    });

    rerender(<ProcessListView dbSessionId="conn-mysql" connectionName="mysql" />);

    await waitFor(() => {
      expect(executeMock).toHaveBeenCalledWith(
        expect.objectContaining({ dbSessionId: 'conn-mysql', command: 'list_processes' }),
      );
    });
    await waitFor(() => {
      expect(screen.getByTestId('process-rows').textContent).toContain('222');
      expect(screen.getByTestId('process-rows').textContent).not.toContain('111');
    });
  });

  it('lets read-only connections inspect a process without offering termination', async () => {
    render(<ProcessListView dbSessionId="conn-pg" connectionName="pg" readOnly />);
    fireEvent.click(await screen.findByRole('button', { name: '111' }));
    expect(screen.queryByRole('button', { name: 'processList.kill' })).toBeNull();
    expect(confirmMock).not.toHaveBeenCalled();
    expect(executeMock.mock.calls.map(([request]) => request.command)).toEqual(['list_processes']);
  });

  it('keeps the selected process when termination is cancelled', async () => {
    render(<ProcessListView dbSessionId="conn-pg" connectionName="pg" />);
    fireEvent.click(await screen.findByRole('button', { name: '111' }));
    fireEvent.click(screen.getByRole('button', { name: 'processList.kill' }));

    await waitFor(() =>
      expect(confirmMock).toHaveBeenCalledWith(
        expect.objectContaining({ message: expect.stringContaining('processList.colPid: 111') }),
      ),
    );
    expect(executeMock.mock.calls.map(([request]) => request.command)).toEqual(['list_processes']);
    expect(screen.getByRole('button', { name: '111' })).toBeInTheDocument();
  });

  it('sends the reviewed PID and reloads after a successful termination', async () => {
    confirmMock.mockResolvedValue(true);
    const initial = {
      data: { columns: [{ name: 'pid', dataType: 'int' }], rows: [[111], [222]] },
    };
    executeMock
      .mockResolvedValueOnce(initial)
      .mockResolvedValueOnce({ data: { ok: true } })
      .mockResolvedValueOnce({ data: { ...initial.data, rows: [[222]] } });
    render(<ProcessListView dbSessionId="conn-pg" connectionName="pg" />);
    fireEvent.click(await screen.findByRole('button', { name: '111' }));
    fireEvent.click(screen.getByRole('button', { name: 'processList.kill' }));

    await waitFor(() =>
      expect(screen.queryByRole('button', { name: '111' })).not.toBeInTheDocument(),
    );
    expect(screen.getByRole('button', { name: '222' })).toBeInTheDocument();
    expect(executeMock).toHaveBeenNthCalledWith(2, {
      dbSessionId: 'conn-pg',
      command: 'kill_process',
      input: { pid: 111, force: true },
    });
  });

  it('shows the driver rejection and retains the selected process', async () => {
    confirmMock.mockResolvedValue(true);
    executeMock
      .mockResolvedValueOnce({
        data: { columns: [{ name: 'pid', dataType: 'int' }], rows: [[111]] },
      })
      .mockRejectedValueOnce(new Error('permission denied'));
    render(<ProcessListView dbSessionId="conn-pg" connectionName="pg" />);
    fireEvent.click(await screen.findByRole('button', { name: '111' }));
    fireEvent.click(screen.getByRole('button', { name: 'processList.kill' }));

    expect(await screen.findByText('permission denied')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: '111' })).toBeInTheDocument();
    expect(executeMock).toHaveBeenCalledTimes(2);
  });

  it('keeps the current rows when the server does not terminate the PID', async () => {
    confirmMock.mockResolvedValue(true);
    executeMock
      .mockResolvedValueOnce({
        data: { columns: [{ name: 'pid', dataType: 'int' }], rows: [[111]] },
      })
      .mockResolvedValueOnce({ data: { ok: false } });
    render(<ProcessListView dbSessionId="conn-pg" connectionName="pg" />);
    fireEvent.click(await screen.findByRole('button', { name: '111' }));
    fireEvent.click(screen.getByRole('button', { name: 'processList.kill' }));

    expect(await screen.findByText('common.operationFailed')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: '111' })).toBeInTheDocument();
    expect(executeMock).toHaveBeenCalledTimes(2);
  });
});
