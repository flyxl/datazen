import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { DocumentConnectionView } from '../DocumentConnectionView';

const { listTables, executeSQL, executeDriver, loadForConnection, profile, databases } = vi.hoisted(
  () => ({
    listTables: vi.fn(),
    executeSQL: vi.fn(),
    executeDriver: vi.fn(),
    loadForConnection: vi.fn(),
    profile: { id: 'document-config', readOnly: true },
    databases: ['fallback', 'sales'],
  }),
);

vi.mock('../../../hooks/useI18n', () => ({
  useI18n: () => ({ t: (key: string) => key }),
}));
vi.mock('../../../stores/schemaStore', () => ({
  useConnectionSchemaField: () => databases,
  useSchemaStore: (select: (state: { loadForConnection: typeof loadForConnection }) => unknown) =>
    select({ loadForConnection }),
}));
vi.mock('../../../stores/connectionStore', () => ({
  useConnectionStore: (select: (state: { connections: (typeof profile)[] }) => unknown) =>
    select({ connections: [profile] }),
}));
vi.mock('../../../commands/database', () => ({
  databaseCommands: { listTables, executeSQL },
}));
vi.mock('../../../commands/driver', () => ({
  driverCommands: { execute: executeDriver },
}));
vi.mock('../../../components/SqlEditor', () => ({ SqlEditor: () => null }));
vi.mock('@tanstack/react-virtual', () => ({
  useVirtualizer: ({ count }: { count: number }) => ({
    getTotalSize: () => count * 32,
    getVirtualItems: () =>
      Array.from({ length: count }, (_, index) => ({ index, start: index * 32 })),
  }),
}));

const documents = (id: string) => ({
  results: [{ columns: [{ name: '_id' }], rows: [[id]] }],
});

function open(database = 'sales') {
  render(
    <DocumentConnectionView
      panelId="orders-panel"
      onPanelClosed={() => () => {}}
      dbSessionId="document-session"
      connectionId={profile.id}
      connectionName="MongoDB"
      databaseType="mongodb"
      initialDatabase={database}
      initialCollection="orders"
    />,
  );
}

beforeEach(() => {
  vi.clearAllMocks();
  profile.readOnly = true;
  listTables.mockResolvedValue([{ name: 'orders' }]);
  executeSQL.mockResolvedValue({ results: [] });
});

afterEach(cleanup);

describe('DocumentConnectionView collection entry', () => {
  it('loads the exact initial database and collection on a read-only connection', async () => {
    open();

    await waitFor(() => expect(executeSQL).toHaveBeenCalledTimes(1));
    expect(listTables).toHaveBeenCalledExactlyOnceWith('document-session', 'sales');
    const [session, payload] = executeSQL.mock.calls[0];
    expect(session).toBe('document-session');
    expect(JSON.parse(payload)).toEqual({
      database: 'sales',
      collection: 'orders',
      filter: {},
      limit: 50,
    });
    expect(await screen.findByText('sales.orders')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'docView.insert' })).not.toBeInTheDocument();
  });

  it('keeps the insert action available for writable document connections', async () => {
    profile.readOnly = false;
    open();

    expect(await screen.findByRole('button', { name: 'docView.insert' })).toBeInTheDocument();
  });

  it('does not open a same-named collection in the fallback database', async () => {
    open('missing');

    expect(await screen.findByRole('button', { name: 'orders' })).toBeInTheDocument();
    expect(listTables).toHaveBeenCalledExactlyOnceWith('document-session', 'fallback');
    expect(executeSQL).not.toHaveBeenCalled();
  });

  it('does not update a different document when the draft changes its ID', async () => {
    profile.readOnly = false;
    executeSQL.mockResolvedValue(documents('original-id'));
    open();

    fireEvent.click(await screen.findByRole('button', { name: 'original-id' }));
    fireEvent.change(screen.getByDisplayValue(/original-id/), {
      target: { value: '{"_id":"different-id"}' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'common.save' }));

    expect(await screen.findByText('docView.idImmutable')).toBeInTheDocument();
    expect(executeSQL).toHaveBeenCalledTimes(1);
  });

  it('binds document mutations to the selected collection and confirms deletion', async () => {
    profile.readOnly = false;
    executeSQL.mockResolvedValue(documents('original-id'));
    executeDriver.mockResolvedValue({ data: { ok: true } });
    open();

    fireEvent.click(await screen.findByRole('button', { name: 'original-id' }));
    fireEvent.change(screen.getByDisplayValue(/original-id/), {
      target: { value: '{"_id":"original-id","name":"updated"}' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'common.save' }));
    await waitFor(() =>
      expect(executeDriver).toHaveBeenCalledExactlyOnceWith({
        dbSessionId: 'document-session',
        command: 'mutate_document',
        input: {
          action: 'update',
          database: 'sales',
          collection: 'orders',
          id: 'original-id',
          document: { name: 'updated' },
        },
      }),
    );

    const deleteButton = await screen.findByRole('button', { name: 'common.delete' });
    await waitFor(() => expect(deleteButton).toBeEnabled());
    fireEvent.click(deleteButton);
    const dialog = await screen.findByRole('dialog');
    expect(dialog).toHaveTextContent('sales.orders');
    fireEvent.click(within(dialog).getByTestId('confirm-dialog-cancel'));
    expect(executeDriver).toHaveBeenCalledTimes(1);

    fireEvent.click(deleteButton);
    fireEvent.click(
      within(await screen.findByRole('dialog')).getByRole('button', { name: 'common.delete' }),
    );
    await waitFor(() =>
      expect(executeDriver).toHaveBeenLastCalledWith({
        dbSessionId: 'document-session',
        command: 'mutate_document',
        input: { action: 'delete', database: 'sales', collection: 'orders', id: 'original-id' },
      }),
    );
  });

  it('drops a document result that arrives after switching databases', async () => {
    let finishOldRead: ((result: ReturnType<typeof documents>) => void) | undefined;
    executeSQL.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          finishOldRead = resolve;
        }),
    );
    executeSQL.mockResolvedValueOnce(documents('current-document'));
    open();
    await waitFor(() => expect(executeSQL).toHaveBeenCalledTimes(1));

    fireEvent.click(screen.getByRole('button', { name: 'fallback' }));
    fireEvent.click(await screen.findByRole('button', { name: 'orders' }));
    expect(await screen.findByRole('button', { name: 'current-document' })).toBeInTheDocument();

    await act(async () => finishOldRead?.(documents('discarded-document')));
    expect(screen.getByRole('button', { name: 'current-document' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'discarded-document' })).not.toBeInTheDocument();
  });

  it('clears the selected document before a new collection finishes loading', async () => {
    profile.readOnly = false;
    listTables.mockResolvedValue([{ name: 'orders' }, { name: 'returns' }]);
    executeSQL
      .mockResolvedValueOnce(documents('order-id'))
      .mockImplementationOnce(() => new Promise(() => {}));
    open();

    fireEvent.click(await screen.findByRole('button', { name: 'order-id' }));
    expect(screen.getByRole('button', { name: 'common.delete' })).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'returns' }));
    expect(screen.queryByRole('button', { name: 'common.delete' })).not.toBeInTheDocument();
    expect(screen.queryByDisplayValue(/order-id/)).not.toBeInTheDocument();
  });
});
