import { render, screen, fireEvent, waitFor, cleanup } from '@testing-library/react';
import { describe, expect, it, vi, beforeEach, afterEach } from 'vitest';
import { MainPage } from '../MainPage';

const fetchConnectionsMock = vi.fn().mockResolvedValue(undefined);
const fetchGroupsMock = vi.fn().mockResolvedValue(undefined);
const listenCrossWindowMock = vi.fn().mockResolvedValue(() => {});
const openNewConnectionDialogMock = vi.fn();
const stopUpdateReminderMock = vi.fn();
const startUpdateReminderMock = vi.fn(() => stopUpdateReminderMock);

vi.mock('../../../lib/updateReminderSchedule', () => ({
  startUpdateReminderSchedule: () => startUpdateReminderMock(),
}));

const storeState = {
  connections: [] as Array<{ id: string }>,
  connectionsLoaded: false,
  loading: false,
  error: null as string | null,
  fetchConnections: fetchConnectionsMock,
  fetchGroups: fetchGroupsMock,
};

vi.mock('../../../hooks/useI18n', () => ({
  useI18n: () => ({ t: (key: string) => key }),
}));

vi.mock('../../../stores/connectionStore', () => ({
  useConnectionStore: (sel: (s: typeof storeState) => unknown) => sel(storeState),
  groupConnectionsWithPinnedSection: vi.fn().mockReturnValue([]),
}));

vi.mock('../../../lib/crossWindowBus', () => ({
  listenCrossWindow: (...args: unknown[]) => listenCrossWindowMock(...args),
  emitCrossWindow: vi.fn().mockResolvedValue(undefined),
}));

vi.mock('../../../lib/windowManager', () => ({
  openNewConnectionDialog: (...args: unknown[]) => openNewConnectionDialogMock(...args),
}));

vi.mock('../../connection/ConnectionPage', () => ({
  ConnectionPage: () => (
    <div data-testid="connection-page-shell">
      connection shell
      <button
        type="button"
        data-testid="new-connection-button"
        onClick={() => openNewConnectionDialogMock()}
      >
        create
      </button>
    </div>
  ),
}));

vi.mock('@datazen/extension-points', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@datazen/extension-points')>()),
  WindowChromeSlot: ({ title }: { title: string }) => <div data-testid="title-bar">{title}</div>,
}));

vi.mock('../../../components/MenuBar', () => ({
  MenuBar: () => <div data-testid="menu-bar">menu</div>,
}));

vi.mock('../../../components/ThemeToggle', () => ({
  ThemeToggle: () => <div data-testid="theme-toggle">theme</div>,
}));

vi.mock('../../../components/connection/NewConnectionDialog', () => ({
  ConnectionEditorDialogHost: () => null,
}));

vi.mock('../../../components/connection/ConnectionShareDialogHost', () => ({
  ConnectionShareDialogHost: () => null,
}));

vi.mock('../../../components/ui/Button', () => ({
  Button: ({
    children,
    onClick,
    ...rest
  }: {
    children: React.ReactNode;
    onClick?: () => void;
    'data-testid'?: string;
  }) => (
    <button type="button" onClick={onClick} {...rest}>
      {children}
    </button>
  ),
}));

beforeEach(() => {
  vi.clearAllMocks();
  storeState.connections = [];
  storeState.connectionsLoaded = false;
  storeState.loading = false;
  storeState.error = null;
});

afterEach(() => {
  cleanup();
});

describe('MainPage', () => {
  it('starts the update schedule on mount and stops it on unmount', () => {
    const view = render(<MainPage />);
    expect(startUpdateReminderMock).toHaveBeenCalledOnce();
    view.unmount();
    expect(stopUpdateReminderMock).toHaveBeenCalledOnce();
  });

  it('renders nothing until connections are loaded', () => {
    render(<MainPage />);
    expect(screen.queryByTestId('connection-page-shell')).not.toBeInTheDocument();
  });

  it('renders ConnectionPage workspace when loaded with no connections and no error', () => {
    storeState.connectionsLoaded = true;
    storeState.error = null;

    render(<MainPage />);
    expect(screen.getByTestId('connection-page-shell')).toBeInTheDocument();
    expect(screen.queryByTestId('main-load-error')).not.toBeInTheDocument();
  });

  it('shows load error instead of workspace when fetch failed with no connections', () => {
    storeState.connectionsLoaded = true;
    storeState.error = 'network down';

    render(<MainPage />);
    expect(screen.getByTestId('main-load-error')).toBeInTheDocument();
    expect(screen.getByText('network down')).toBeInTheDocument();
    expect(screen.queryByTestId('connection-page-shell')).not.toBeInTheDocument();
  });

  it('retry button refetches connections after load error', () => {
    storeState.connectionsLoaded = true;
    storeState.error = 'network down';

    render(<MainPage />);
    fireEvent.click(screen.getByTestId('main-load-retry'));
    expect(fetchConnectionsMock).toHaveBeenCalled();
  });

  it('retains Retry focus and ignores duplicate activation while reloading', () => {
    storeState.connectionsLoaded = true;
    storeState.error = 'first failure';
    const { rerender } = render(<MainPage />);
    const retry = screen.getByTestId('main-load-retry');
    retry.focus();
    fireEvent.click(retry);
    const calls = fetchConnectionsMock.mock.calls.length;

    storeState.loading = true;
    rerender(<MainPage />);
    expect(retry).toHaveFocus();
    expect(retry).toHaveAttribute('aria-disabled', 'true');
    fireEvent.click(retry);
    expect(fetchConnectionsMock).toHaveBeenCalledTimes(calls);

    storeState.error = 'second failure';
    storeState.loading = false;
    rerender(<MainPage />);
    expect(screen.getByText('second failure')).toBeVisible();
    expect(retry).toHaveFocus();
    expect(retry).not.toHaveAttribute('aria-disabled');
    fireEvent.click(retry);
    expect(fetchConnectionsMock).toHaveBeenCalledTimes(calls + 1);
  });

  it('renders ConnectionPage when connections exist even if load error is set', () => {
    storeState.connectionsLoaded = true;
    storeState.error = 'stale error';
    storeState.connections = [{ id: 'conn-1' }];

    render(<MainPage />);
    expect(screen.getByTestId('connection-page-shell')).toBeInTheDocument();
    expect(screen.queryByTestId('main-load-error')).not.toBeInTheDocument();
  });

  it('renders ConnectionPage when connections exist', () => {
    storeState.connectionsLoaded = true;
    storeState.connections = [{ id: 'conn-1' }];

    render(<MainPage />);
    expect(screen.getByTestId('connection-page-shell')).toBeInTheDocument();
  });

  it('empty-state CTA calls openNewConnectionDialog', () => {
    storeState.connectionsLoaded = true;

    render(<MainPage />);
    fireEvent.click(screen.getByTestId('new-connection-button'));
    expect(openNewConnectionDialogMock).toHaveBeenCalledOnce();
  });

  it('listens for menu:new-connection', async () => {
    storeState.connectionsLoaded = true;
    render(<MainPage />);
    await waitFor(() =>
      expect(listenCrossWindowMock).toHaveBeenCalledWith(
        'menu:new-connection',
        expect.any(Function),
      ),
    );
  });

  it('listens for menu:import-connections on empty workspace state', async () => {
    storeState.connectionsLoaded = true;
    render(<MainPage />);
    await waitFor(() =>
      expect(listenCrossWindowMock).toHaveBeenCalledWith(
        'menu:import-connections',
        expect.any(Function),
      ),
    );
  });

  it('fetches connections on mount and listens for cross-window updates', async () => {
    render(<MainPage />);
    expect(fetchConnectionsMock).toHaveBeenCalled();
    expect(fetchGroupsMock).toHaveBeenCalled();
    await waitFor(() =>
      expect(listenCrossWindowMock).toHaveBeenCalledWith(
        'datazen:connections-changed',
        expect.any(Function),
      ),
    );
  });
});
