import { useState } from 'react';
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Panel } from '../../../stores/panelStore';
import { PanelTabBar } from '../PanelTabBar';

vi.mock('../../../hooks/useI18n', () => ({
  useI18n: () => ({
    t: (key: string, params?: Record<string, string>) =>
      key === 'panel.closeTab' ? `panel.closeTab ${params?.title ?? ''}` : key,
  }),
}));

vi.mock('../../../stores/schemaStore', () => ({
  useSchemaStore: (selector: (state: { schemas: Map<string, unknown> }) => unknown) =>
    selector({ schemas: new Map() }),
}));

vi.mock('../../../components/ThemedIcon', () => ({
  ThemedIcon: () => <span aria-hidden="true" />,
}));

afterEach(cleanup);

const panels: Panel[] = [
  {
    id: 'panel-one',
    type: 'query',
    title: 'Query 1',
    database: 'app',
    schema: null,
    connectionId: 'connection-1',
    dbSessionId: 'session-1',
    connectionName: 'Local',
    databaseType: 'postgresql',
  },
  {
    id: 'panel-two',
    type: 'query',
    title: 'Query 2',
    database: 'app',
    schema: null,
    connectionId: 'connection-1',
    dbSessionId: 'session-1',
    connectionName: 'Local',
    databaseType: 'postgresql',
  },
];

describe('PanelTabBar accessibility and keyboard navigation', () => {
  it('exposes tabs and labelled close buttons', () => {
    render(
      <PanelTabBar
        panels={panels}
        activePanelId="panel-one"
        onSelectPanel={vi.fn()}
        onClosePanel={vi.fn()}
        onContextMenu={vi.fn()}
      />,
    );

    expect(screen.getByRole('tablist', { name: 'panel.tabListLabel' })).toBeInTheDocument();
    const tabs = screen.getAllByRole('tab');
    expect(tabs).toHaveLength(2);
    expect(tabs[0]).toHaveAttribute('aria-selected', 'true');
    expect(tabs[0]).toHaveAttribute('tabindex', '0');
    expect(tabs[1]).toHaveAttribute('tabindex', '-1');
    expect(
      screen.getByRole('button', { name: 'panel.closeTab Local · Query 1' }),
    ).toBeInTheDocument();
  });

  it('moves focus and selects the adjacent tab with arrow keys', () => {
    const onSelectPanel = vi.fn();
    render(
      <PanelTabBar
        panels={panels}
        activePanelId="panel-one"
        onSelectPanel={onSelectPanel}
        onClosePanel={vi.fn()}
        onContextMenu={vi.fn()}
      />,
    );

    const tabs = screen.getAllByRole('tab');
    tabs[0].focus();
    fireEvent.keyDown(tabs[0], { key: 'ArrowRight' });

    expect(document.activeElement).toBe(tabs[1]);
    expect(onSelectPanel).toHaveBeenCalledWith('panel-two');
  });

  it('returns to connection home without closing tabs and reopens a recent panel', () => {
    function Workspace() {
      const [activePanelId, setActivePanelId] = useState<string | null>('panel-one');
      return (
        <>
          <PanelTabBar
            panels={panels}
            activePanelId={activePanelId}
            onSelectPanel={setActivePanelId}
            onClosePanel={vi.fn()}
            onShowHome={() => setActivePanelId(null)}
            onContextMenu={vi.fn()}
          />
          <span data-testid="open-panel-count">{panels.length}</span>
          {activePanelId === null ? (
            <button type="button" onClick={() => setActivePanelId('panel-one')}>
              Recent panel Query 1
            </button>
          ) : (
            <div data-testid="active-panel">{activePanelId}</div>
          )}
        </>
      );
    }

    render(<Workspace />);
    fireEvent.click(screen.getByTestId('panel-home'));

    expect(screen.getByTestId('panel-home')).toHaveAttribute('aria-pressed', 'true');
    expect(screen.getByTestId('open-panel-count')).toHaveTextContent('2');
    expect(screen.queryByTestId('active-panel')).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Recent panel Query 1' }));
    expect(screen.getByTestId('active-panel')).toHaveTextContent('panel-one');
    expect(screen.getByTestId('panel-home')).toHaveAttribute('aria-pressed', 'false');
  });

  it('returns focus only after a close settles, including closing the last tab', async () => {
    let approve: (allowed: boolean) => void = () => {};
    function Workspace() {
      const [open, setOpen] = useState(panels);
      return (
        <>
          <PanelTabBar
            panels={open}
            activePanelId={open[0]?.id ?? null}
            onSelectPanel={vi.fn()}
            onClosePanel={async (id) => {
              const allowed = await new Promise<boolean>((resolve) => {
                approve = resolve;
              });
              if (allowed) setOpen((previous) => previous.filter((panel) => panel.id !== id));
            }}
            onContextMenu={vi.fn()}
            onFocusEmptyWorkspace={() => screen.getByRole('button', { name: 'New query' }).focus()}
          />
          {open.length === 0 && <button type="button">New query</button>}
        </>
      );
    }
    render(<Workspace />);
    const firstClose = screen.getByRole('button', { name: 'panel.closeTab Local · Query 1' });
    firstClose.focus();
    fireEvent.click(firstClose);
    expect(screen.getAllByRole('tab')).toHaveLength(2);
    await act(async () => approve(false));
    expect(firstClose).toHaveFocus();
    expect(screen.getAllByRole('tab')).toHaveLength(2);

    fireEvent.click(firstClose);
    await act(async () => approve(true));
    await waitFor(() => expect(screen.getByRole('tab', { name: 'Local · Query 2' })).toHaveFocus());

    const lastClose = screen.getByRole('button', { name: 'panel.closeTab Local · Query 2' });
    lastClose.focus();
    fireEvent.click(lastClose);
    await act(async () => approve(true));
    await waitFor(() => expect(screen.getByRole('button', { name: 'New query' })).toHaveFocus());
  });

  it('navigates to either end of the tab strip and leaves modified shortcuts alone', () => {
    const onSelectPanel = vi.fn();
    const manyPanels = Array.from({ length: 13 }, (_, index) => ({
      ...panels[0],
      id: `query-${index}`,
      title: `Query ${index + 1}`,
    }));
    render(
      <PanelTabBar
        panels={manyPanels}
        activePanelId={manyPanels[0].id}
        onSelectPanel={onSelectPanel}
        onClosePanel={vi.fn()}
        onContextMenu={vi.fn()}
      />,
    );

    const tabs = screen.getAllByRole('tab');
    const first = tabs[0];
    const last = tabs[tabs.length - 1];
    first.focus();

    expect(fireEvent.keyDown(first, { key: 'ArrowRight', altKey: true })).toBe(true);
    expect(first).toHaveFocus();
    expect(onSelectPanel).not.toHaveBeenCalled();

    fireEvent.keyDown(first, { key: 'End' });
    expect(last).toHaveFocus();
    expect(onSelectPanel).toHaveBeenLastCalledWith(manyPanels[12].id);

    fireEvent.keyDown(last, { key: 'Home' });
    expect(first).toHaveFocus();
    expect(onSelectPanel).toHaveBeenLastCalledWith(manyPanels[0].id);
  });
});
