import { connectionCommands } from '../../../commands/connection';
import type { ConnectionConfig } from '../../../types';
import { useSchemaStore } from '../../../stores/schemaStore';
import type { LoadForConnectionOptions } from '../../../stores/schemaStoreHelpers';
import { useActiveConnectionStore } from '../../../stores/activeConnectionStore';

type LoadForConnection = (
  dbSessionId: string,
  options: LoadForConnectionOptions & { databaseType: ConnectionConfig['databaseType'] },
) => Promise<void>;

/** Refresh the navigator after a confirmed database drop, including a dropped primary catalog. */
export async function refreshAfterDatabaseDrop(args: {
  connection: ConnectionConfig;
  dbSessionId: string;
  database: string;
  fallback: string | null;
  activeDatabase: string | null | undefined;
  clearDbLocalCache: (connectionId: string, dbSessionId: string, database: string) => void;
  loadForConnection: LoadForConnection;
}): Promise<void> {
  const {
    connection,
    dbSessionId,
    database,
    fallback,
    activeDatabase,
    clearDbLocalCache,
    loadForConnection,
  } = args;
  clearDbLocalCache(connection.id, dbSessionId, database);
  useSchemaStore.getState().removeDatabase(database, dbSessionId, fallback);
  if (activeDatabase === database && fallback) {
    useSchemaStore.getState().setCurrentDatabase(fallback, dbSessionId);
  }

  let refreshSessionId = dbSessionId;
  if (connection.database?.trim() === database && fallback) {
    const replacement = await connectionCommands.connectDedicated(connection.id, fallback);
    useSchemaStore.getState().removeConnection(dbSessionId);
    useSchemaStore.getState().setCurrentDatabase(fallback, replacement.dbSessionId);
    const previousSessionId = useActiveConnectionStore
      .getState()
      .replaceSession(connection.id, replacement.dbSessionId, fallback);
    if (previousSessionId) {
      await connectionCommands.disconnect(previousSessionId).catch(() => undefined);
    }
    refreshSessionId = replacement.dbSessionId;
  }
  await loadForConnection(refreshSessionId, {
    databaseType: connection.databaseType,
    skipLoadTables: true,
  });
}
