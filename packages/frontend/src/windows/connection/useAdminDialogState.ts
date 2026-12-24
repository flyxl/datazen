import { useCallback, useState } from 'react';

function focusNavigatorConnection(connectionId: string): void {
  const rows = Array.from(document.querySelectorAll<HTMLElement>('[data-conn-item]')).filter(
    (row) => row.dataset.connId === connectionId,
  );
  const target = rows.find((row) => row.dataset.connGroup !== '__recent__') ?? rows[0];
  target?.focus({ preventScroll: true });
}

function focusNavigatorDatabase(connectionId: string, database: string): boolean {
  const target = Array.from(
    document.querySelectorAll<HTMLElement>('[data-tree-node="db"][data-db-name]'),
  ).find(
    (row) =>
      row.dataset.dbName === database &&
      row.closest<HTMLElement>('[data-conn-id]')?.dataset.connId === connectionId,
  );
  if (!target) return false;
  target.focus({ preventScroll: true });
  return true;
}

export function useAdminDialogState(connectionId: string | undefined) {
  const [createDbOpen, setCreateDbOpen] = useState(false);
  const [createSchemaOpen, setCreateSchemaOpen] = useState(false);
  const [createSchemaDatabase, setCreateSchemaDatabase] = useState<string>();
  const [createUserOpen, setCreateUserOpen] = useState(false);

  const focusAfterClose = useCallback(
    (database?: string) => {
      if (!connectionId) return;
      window.setTimeout(() => {
        if (database && focusNavigatorDatabase(connectionId, database)) return;
        focusNavigatorConnection(connectionId);
      }, 0);
    },
    [connectionId],
  );

  const openCreateSchema = useCallback((database: string) => {
    setCreateSchemaDatabase(database);
    setCreateSchemaOpen(true);
  }, []);

  const closeCreateDb = useCallback(() => {
    setCreateDbOpen(false);
    focusAfterClose();
  }, [focusAfterClose]);
  const closeCreateSchema = useCallback(() => {
    setCreateSchemaOpen(false);
    focusAfterClose(createSchemaDatabase);
  }, [createSchemaDatabase, focusAfterClose]);
  const closeCreateUser = useCallback(() => {
    setCreateUserOpen(false);
    focusAfterClose();
  }, [focusAfterClose]);

  return {
    createDbOpen,
    setCreateDbOpen,
    closeCreateDb,
    createSchemaOpen,
    openCreateSchema,
    closeCreateSchema,
    createUserOpen,
    setCreateUserOpen,
    closeCreateUser,
  };
}
