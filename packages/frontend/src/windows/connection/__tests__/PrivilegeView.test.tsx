import { describe, expect, it, vi, afterEach, beforeEach } from 'vitest';
import { render, fireEvent, cleanup, screen, waitFor } from '@testing-library/react';
import { PrivilegeView } from '../PrivilegeView';

vi.mock('../../../hooks/useI18n', () => ({
  useI18n: () => ({ t: (key: string) => key }),
}));

vi.mock('../../../hooks/useConfirmDialog', () => ({
  useConfirmDialog: () => [confirmAction, null],
}));

const confirmAction = vi.fn();
const getPrivileges = vi.fn();
const executeQuery = vi.fn();
const driverExecute = vi.fn();
const getConnectionCommands = vi.fn();

const mockCommandDefinitions = [
  {
    id: 'grant_privileges',
    label: 'Grant',
    inputSchema: {
      type: 'object',
      properties: {
        privileges: {
          type: 'array',
          items: { type: 'string', enum: ['SELECT', 'INSERT', 'UPDATE', 'DELETE'] },
        },
      },
    },
  },
  { id: 'revoke_privileges', label: 'Revoke', inputSchema: { type: 'object', properties: {} } },
  { id: 'drop_user', label: 'Drop user', inputSchema: { type: 'object', properties: {} } },
];

vi.mock('../../../commands/database', () => ({
  databaseCommands: {
    getPrivileges: (...args: unknown[]) => getPrivileges(...args),
  },
}));

vi.mock('../../../commands/query', () => ({
  queryCommands: {
    executeQuery: (...args: unknown[]) => executeQuery(...args),
  },
}));

vi.mock('../../../commands/driver', () => ({
  driverCommands: {
    execute: (...args: unknown[]) => driverExecute(...args),
    getConnectionCommands: (...args: unknown[]) => getConnectionCommands(...args),
  },
}));

afterEach(cleanup);

beforeEach(() => {
  vi.clearAllMocks();
  confirmAction.mockResolvedValue(true);
  getConnectionCommands.mockResolvedValue(mockCommandDefinitions);
  getPrivileges.mockResolvedValue([
    { grantee: 'alice', objectSchema: 'public', objectName: 'users', privilege: 'SELECT' },
  ]);
  executeQuery.mockResolvedValue({});
  driverExecute.mockResolvedValue({});
});

describe('PrivilegeView', () => {
  it('keeps both permission catalogs available without mutation controls for read-only connections', async () => {
    render(<PrivilegeView dbSessionId="c1" readOnly />);
    await screen.findByText('alice');
    for (const mode of ['privileges.byUser', 'privileges.byObject']) {
      fireEvent.click(screen.getByText(mode));
      expect(screen.getByText('SELECT')).toBeInTheDocument();
      expect(screen.queryByTitle('Revoke SELECT')).toBeNull();
      expect(screen.queryByTitle('privileges.revokeAll')).toBeNull();
      expect(screen.queryByTitle('privileges.dropUser')).toBeNull();
      expect(screen.queryByTitle('common.grantPrivileges')).toBeNull();
      expect(screen.queryByRole('textbox')).toBeNull();
    }
    expect(executeQuery).not.toHaveBeenCalled();
    expect(driverExecute).not.toHaveBeenCalled();
  });

  it('revokes one privilege on the selected schema when two tables share a name', async () => {
    getConnectionCommands.mockResolvedValueOnce([
      ...mockCommandDefinitions,
      { id: 'revoke_table_privilege' },
    ]);
    getPrivileges.mockResolvedValue([
      { grantee: 'alice', objectSchema: 'first', objectName: 'users', privilege: 'SELECT' },
      { grantee: 'alice', objectSchema: 'second', objectName: 'users', privilege: 'SELECT' },
    ]);
    render(<PrivilegeView dbSessionId="c1" database="fixture" />);
    const buttons = await screen.findAllByTitle('Revoke SELECT');
    expect(getPrivileges).toHaveBeenCalledWith('c1', 'fixture');
    expect(buttons).toHaveLength(2);
    expect(screen.queryByTitle('privileges.revokeAll')).toBeNull();
    fireEvent.click(buttons[1]);

    await waitFor(() =>
      expect(driverExecute).toHaveBeenCalledExactlyOnceWith({
        dbSessionId: 'c1',
        database: 'fixture',
        command: 'revoke_table_privilege',
        input: { username: 'alice', schema: 'second', table: 'users', privilege: 'SELECT' },
      }),
    );
  });

  it('keeps the selected role after cancelling its deletion and submits it only after confirmation', async () => {
    confirmAction.mockResolvedValueOnce(false);
    render(<PrivilegeView dbSessionId="c1" database="fixture" />);
    const drop = await screen.findByTitle('privileges.dropUser');

    fireEvent.click(drop);
    await waitFor(() => expect(confirmAction).toHaveBeenCalledTimes(1));
    expect(driverExecute).not.toHaveBeenCalled();
    expect(screen.getByText('alice')).toBeInTheDocument();

    fireEvent.click(drop);
    await waitFor(() =>
      expect(driverExecute).toHaveBeenCalledExactlyOnceWith({
        dbSessionId: 'c1',
        command: 'drop_user',
        input: { username: 'alice' },
      }),
    );
    await waitFor(() => expect(getPrivileges).toHaveBeenCalledTimes(2));
  });

  it('executes grant SQL against the panel database pin', async () => {
    render(<PrivilegeView dbSessionId="c1" database="goecoride" />);
    await screen.findByText('alice');
    expect(screen.getByText('public')).toBeInTheDocument();
    expect(screen.getByText('users')).toBeInTheDocument();
    expect(screen.getByText('SELECT')).toBeInTheDocument();

    fireEvent.click(screen.getByText('query.execute'));
    await waitFor(() => {
      expect(executeQuery).toHaveBeenCalledWith(
        'c1',
        expect.stringContaining('GRANT SELECT'),
        undefined,
        'goecoride',
        null,
      );
      expect(screen.getByText('privileges.executeOk')).toBeInTheDocument();
    });
  });

  it('shows empty and error states', async () => {
    getPrivileges.mockRejectedValueOnce(new Error('denied'));
    const { rerender } = render(<PrivilegeView dbSessionId="c1" />);
    await screen.findByText('denied');

    getPrivileges.mockReset();
    getPrivileges.mockResolvedValue([]);
    rerender(<PrivilegeView dbSessionId="c2" />);
    await screen.findByText('privileges.empty');
  });

  it('surfaces execute failures', async () => {
    executeQuery.mockRejectedValueOnce(new Error('cannot grant'));
    render(<PrivilegeView dbSessionId="c1" />);
    await screen.findByText('alice');
    fireEvent.click(screen.getByText('query.execute'));
    await screen.findByText('cannot grant');
  });

  it('switches between by-user and by-object views', async () => {
    render(<PrivilegeView dbSessionId="c1" />);
    await screen.findByText('alice');
    expect(screen.getByText('privileges.byUser')).toBeInTheDocument();
    expect(screen.getByText('privileges.byObject')).toBeInTheDocument();

    fireEvent.click(screen.getByText('privileges.byObject'));
    expect(screen.getByText('public')).toBeInTheDocument();
    expect(screen.getByText('users')).toBeInTheDocument();
  });

  it('can refresh data', async () => {
    render(<PrivilegeView dbSessionId="c1" />);
    await screen.findByText('alice');

    getPrivileges.mockClear();
    const refreshBtn = screen
      .getAllByRole('button')
      .find((btn) => btn.querySelector('.lucide-refresh-cw'));
    if (refreshBtn) {
      fireEvent.click(refreshBtn);
      await waitFor(() => expect(getPrivileges).toHaveBeenCalled());
    }
  });
});
