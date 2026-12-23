import { discoveryFailure } from './schemaDiffObjectDiscovery';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { ApiError, API_ERROR_CODES } from '@datazen/backend-client';
import { legacyInvoke as invoke } from '@datazen/backend-client';
import { databaseCommands } from '../../commands/database';
import { useI18n } from '../../hooks/useI18n';
import { listenCrossWindow } from '../../lib/crossWindowBus';
import { isSameEndpointIdentity } from '../../lib/endpointIdentity';
import {
  ensureDedicatedSession,
  ensureDedicatedSessionForEffect,
  listDatabasesDedicated,
  releaseDedicatedSession,
  type DedicatedSideSession,
} from '../../lib/dedicatedDbSession';
import { pickDefaultSchema } from '../data-sync/utils';
import { DB_REGISTRY } from '../../lib/databaseTypes';
import {
  pickPrefillDatabase,
  pickPrefillSchema,
  resolveDefaultDatabase,
  useMigrationEndpointPrefill,
} from '../../lib/migrationWindowPrefill';
import type { ConnectionConfig } from '../../types';

export interface SchemaDiffEndpointSessions {
  source: DedicatedSideSession | null;
  target: DedicatedSideSession | null;
}

export interface UseSchemaDiffEndpointsOptions {
  onError?: (message: string) => void;
  onClearError?: (message: string) => void;
  onDiscoveryFailure?: (diagnostic: string) => void;
}

function sessionDatabaseOverride(
  connection: ConnectionConfig | undefined,
  catalog: string,
): string | null {
  // SQLite's `main` is a catalog alias, while the configured database is a file path.
  // Passing `main` as a connection override would open a different file named `main`.
  return connection?.databaseType === 'sqlite' ? null : catalog;
}

export function useSchemaDiffEndpoints(options: UseSchemaDiffEndpointsOptions = {}) {
  const { onError } = options;
  const discoveryCallbacks = useRef(options);
  discoveryCallbacks.current = options;
  const discoveryErrors = useRef<{ source: string | null; target: string | null }>({
    source: null,
    target: null,
  });
  const clearDiscoveryError = useCallback((side: 'source' | 'target') => {
    const message = discoveryErrors.current[side];
    discoveryErrors.current[side] = null;
    if (message) discoveryCallbacks.current.onClearError?.(message);
  }, []);
  const { t } = useI18n();

  const [connections, setConnections] = useState<ConnectionConfig[]>([]);
  const [sourceSession, setSourceSession] = useState<DedicatedSideSession | null>(null);
  const [targetSession, setTargetSession] = useState<DedicatedSideSession | null>(null);
  const [sourceId, setSourceId] = useState('');
  const [targetId, setTargetId] = useState('');
  const discoveryOwners = useRef({ sourceId, targetId, connections });
  discoveryOwners.current = { sourceId, targetId, connections };
  const [sourceDatabases, setSourceDatabases] = useState<string[]>([]);
  const [targetDatabases, setTargetDatabases] = useState<string[]>([]);
  const [sourceDatabase, setSourceDatabase] = useState('');
  const [targetDatabase, setTargetDatabase] = useState('');
  const [sourceSchemas, setSourceSchemas] = useState<string[]>([]);
  const [targetSchemas, setTargetSchemas] = useState<string[]>([]);
  const [sourceSchema, setSourceSchema] = useState('');
  const [targetSchema, setTargetSchema] = useState('');

  const reportError = useCallback(
    (message: string) => {
      onError?.(message);
    },
    [onError],
  );

  const loadConnections = useCallback(() => {
    void invoke<ConnectionConfig[]>('get_connections')
      .then(setConnections)
      .catch(() => setConnections([]));
  }, []);

  useEffect(() => {
    loadConnections();
  }, [loadConnections]);

  const migrationPrefillRef = useMigrationEndpointPrefill(connections, setSourceId, setTargetId);

  useEffect(() => {
    let cleanup: (() => void) | undefined;
    listenCrossWindow('datazen:connections-changed', loadConnections).then((fn) => {
      cleanup = fn;
    });
    return () => cleanup?.();
  }, [loadConnections]);

  useEffect(() => {
    let cleanup: (() => void) | undefined;
    listenCrossWindow('datazen:connection-closed', (payload) => {
      const { dbSessionId } = (payload ?? {}) as { dbSessionId?: string };
      if (!dbSessionId) return;
      setSourceSession((prev) => (prev?.dbSessionId === dbSessionId ? null : prev));
      setTargetSession((prev) => (prev?.dbSessionId === dbSessionId ? null : prev));
    }).then((fn) => {
      cleanup = fn;
    });
    return () => cleanup?.();
  }, []);

  const sourceConn = useMemo(
    () => connections.find((c) => c.id === sourceId),
    [connections, sourceId],
  );
  const targetConn = useMemo(
    () => connections.find((c) => c.id === targetId),
    [connections, targetId],
  );

  const connOptions = useMemo(
    () =>
      connections.map((c) => ({
        value: c.id,
        label: `${c.name} (${c.databaseType})`,
      })),
    [connections],
  );

  const targetOptions = connOptions;

  const isCrossDialect = useMemo(() => {
    if (!sourceConn || !targetConn) return false;
    return sourceConn.databaseType !== targetConn.databaseType;
  }, [sourceConn, targetConn]);

  useEffect(() => {
    const dbSessionId = sourceSession?.dbSessionId;
    return () => {
      void releaseDedicatedSession(dbSessionId);
    };
  }, [sourceSession?.dbSessionId]);

  useEffect(() => {
    const dbSessionId = targetSession?.dbSessionId;
    return () => {
      void releaseDedicatedSession(dbSessionId);
    };
  }, [targetSession?.dbSessionId]);

  useEffect(() => {
    clearDiscoveryError('source');
    if (!sourceId) {
      setSourceDatabases([]);
      setSourceSchemas([]);
      setSourceSchema('');
      setSourceDatabase('');
      setSourceSession(null);
      return;
    }
    let cancelled = false;
    const cfg = connections.find((c) => c.id === sourceId);
    (async () => {
      try {
        const { databases } = await listDatabasesDedicated(sourceId, cfg?.database);
        if (
          cancelled ||
          discoveryOwners.current.sourceId !== sourceId ||
          discoveryOwners.current.connections !== connections
        )
          return;
        clearDiscoveryError('source');
        setSourceDatabases(databases ?? []);
        const preferred = cfg?.database ?? '';
        setSourceDatabase((prev) =>
          pickPrefillDatabase(
            migrationPrefillRef,
            'source',
            databases,
            (current) => resolveDefaultDatabase(databases, preferred, current),
            prev,
          ),
        );
      } catch (error) {
        if (
          !cancelled &&
          discoveryOwners.current.sourceId === sourceId &&
          discoveryOwners.current.connections === connections
        ) {
          setSourceDatabases([]);
          const code =
            error instanceof ApiError && API_ERROR_CODES.includes(error.code)
              ? error.code
              : 'unknown';
          const message = `databaseDiscovery.source:${code}`;
          discoveryErrors.current.source = message;
          discoveryCallbacks.current.onError?.(message);
        }
      }
    })();
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [sourceId, connections]);

  useEffect(() => {
    clearDiscoveryError('target');
    if (!targetId) {
      setTargetDatabases([]);
      setTargetSchemas([]);
      setTargetSchema('');
      setTargetDatabase('');
      setTargetSession(null);
      return;
    }
    let cancelled = false;
    const cfg = connections.find((c) => c.id === targetId);
    (async () => {
      try {
        const { databases } = await listDatabasesDedicated(targetId, cfg?.database);
        if (
          cancelled ||
          discoveryOwners.current.targetId !== targetId ||
          discoveryOwners.current.connections !== connections
        )
          return;
        clearDiscoveryError('target');
        setTargetDatabases(databases ?? []);
        const preferred = cfg?.database ?? '';
        setTargetDatabase((prev) =>
          pickPrefillDatabase(
            migrationPrefillRef,
            'target',
            databases,
            (current) => resolveDefaultDatabase(databases, preferred, current),
            prev,
          ),
        );
      } catch (error) {
        if (
          !cancelled &&
          discoveryOwners.current.targetId === targetId &&
          discoveryOwners.current.connections === connections
        ) {
          setTargetDatabases([]);
          const code =
            error instanceof ApiError && API_ERROR_CODES.includes(error.code)
              ? error.code
              : 'unknown';
          const message = `databaseDiscovery.target:${code}`;
          discoveryErrors.current.target = message;
          discoveryCallbacks.current.onError?.(message);
        }
      }
    })();
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [targetId, connections]);

  useEffect(() => {
    if (!sourceId || !sourceDatabase) {
      setSourceSession(null);
      return;
    }
    let cancelled = false;
    (async () => {
      const next = await ensureDedicatedSessionForEffect(
        sourceSession,
        sourceId,
        sourceDatabase,
        () => !cancelled,
        sessionDatabaseOverride(sourceConn, sourceDatabase),
      );
      if (!cancelled) setSourceSession(next);
    })();
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- reconnect when endpoint or catalog changes
  }, [sourceId, sourceDatabase]);

  useEffect(() => {
    if (!targetId || !targetDatabase) {
      setTargetSession(null);
      return;
    }
    let cancelled = false;
    (async () => {
      const next = await ensureDedicatedSessionForEffect(
        targetSession,
        targetId,
        targetDatabase,
        () => !cancelled,
        sessionDatabaseOverride(targetConn, targetDatabase),
      );
      if (!cancelled) setTargetSession(next);
    })();
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- reconnect when endpoint or catalog changes
  }, [targetId, targetDatabase]);

  useEffect(() => {
    const sourceMeta = sourceConn ? DB_REGISTRY[sourceConn.databaseType] : undefined;
    if (
      !sourceId ||
      !sourceDatabase ||
      sourceMeta?.supportsTables !== true ||
      sourceMeta.supportsSQL !== true
    ) {
      setSourceSchemas([]);
      setSourceSchema('');
      return;
    }
    const connId = sourceSession?.dbSessionId;
    if (
      !connId ||
      sourceSession.connectionId !== sourceId ||
      sourceSession.database !== sourceDatabase
    ) {
      return;
    }
    let cancelled = false;
    (async () => {
      try {
        const catalog = await databaseCommands.listCatalog(connId, sourceDatabase, null, sourceId);
        if (cancelled) return;
        const schemas = catalog.schemas;
        setSourceSchemas(schemas);
        setSourceSchema((prev) =>
          pickPrefillSchema(
            migrationPrefillRef,
            'source',
            schemas,
            (current) => {
              const configured = sourceConn?.schema?.trim();
              return configured && schemas.includes(configured)
                ? configured
                : pickDefaultSchema(schemas, current);
            },
            prev,
          ),
        );
      } catch {
        if (!cancelled) {
          setSourceSchemas([]);
          setSourceSchema('');
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [sourceId, sourceDatabase, sourceConn?.databaseType, sourceConn?.schema, sourceSession]);

  useEffect(() => {
    const targetMeta = targetConn ? DB_REGISTRY[targetConn.databaseType] : undefined;
    if (
      !targetId ||
      !targetDatabase ||
      targetMeta?.supportsTables !== true ||
      targetMeta.supportsSQL !== true
    ) {
      setTargetSchemas([]);
      setTargetSchema('');
      return;
    }
    const connId = targetSession?.dbSessionId;
    if (
      !connId ||
      targetSession.connectionId !== targetId ||
      targetSession.database !== targetDatabase
    ) {
      return;
    }
    let cancelled = false;
    (async () => {
      try {
        const catalog = await databaseCommands.listCatalog(connId, targetDatabase, null, targetId);
        if (cancelled) return;
        const schemas = catalog.schemas;
        setTargetSchemas(schemas);
        setTargetSchema((prev) =>
          pickPrefillSchema(
            migrationPrefillRef,
            'target',
            schemas,
            (current) => {
              const configured = targetConn?.schema?.trim();
              return configured && schemas.includes(configured)
                ? configured
                : pickDefaultSchema(schemas, current);
            },
            prev,
          ),
        );
      } catch {
        if (!cancelled) {
          setTargetSchemas([]);
          setTargetSchema('');
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [targetId, targetDatabase, targetConn?.databaseType, targetConn?.schema, targetSession]);

  const isSameEndpoint = useCallback(
    () =>
      isSameEndpointIdentity(
        { connectionId: sourceId, database: sourceDatabase, schema: sourceSchema },
        { connectionId: targetId, database: targetDatabase, schema: targetSchema },
      ),
    [sourceId, targetId, sourceDatabase, targetDatabase, sourceSchema, targetSchema],
  );

  const handleSwap = useCallback(() => {
    setSourceId(targetId);
    setTargetId(sourceId);
    setSourceDatabase(targetDatabase);
    setTargetDatabase(sourceDatabase);
    setSourceDatabases(targetDatabases);
    setTargetDatabases(sourceDatabases);
    setSourceSchemas(targetSchemas);
    setTargetSchemas(sourceSchemas);
    setSourceSchema(targetSchema);
    setTargetSchema(sourceSchema);
    setSourceSession(targetSession);
    setTargetSession(sourceSession);
  }, [
    sourceId,
    targetId,
    sourceDatabase,
    targetDatabase,
    sourceDatabases,
    targetDatabases,
    sourceSchemas,
    targetSchemas,
    sourceSchema,
    targetSchema,
    sourceSession,
    targetSession,
  ]);

  const refreshEndpointSessions = useCallback(async (): Promise<SchemaDiffEndpointSessions> => {
    if (!sourceId || !targetId || !sourceDatabase || !targetDatabase) {
      return { source: null, target: null };
    }
    try {
      const [source, target] = await Promise.all([
        ensureDedicatedSession(
          sourceSession,
          sourceId,
          sourceDatabase,
          sessionDatabaseOverride(sourceConn, sourceDatabase),
        ),
        ensureDedicatedSession(
          targetSession,
          targetId,
          targetDatabase,
          sessionDatabaseOverride(targetConn, targetDatabase),
        ),
      ]);
      setSourceSession(source);
      setTargetSession(target);
      return { source, target };
    } catch (e) {
      reportError(`${t('schemaDiff.connectFailed')} ${e instanceof Error ? e.message : String(e)}`);
      return { source: null, target: null };
    }
  }, [
    sourceSession,
    targetSession,
    sourceId,
    targetId,
    sourceDatabase,
    targetDatabase,
    sourceConn,
    targetConn,
    reportError,
    t,
  ]);

  const ensureConnected = useCallback(
    async (side: 'source' | 'target'): Promise<string | null> => {
      const connectionId = side === 'source' ? sourceId : targetId;
      const database = side === 'source' ? sourceDatabase : targetDatabase;
      const current = side === 'source' ? sourceSession : targetSession;
      if (!connectionId || !database) return null;
      if (
        current &&
        current.connectionId === connectionId &&
        current.database === database &&
        current.dbSessionId
      ) {
        try {
          const { connectionCommands } = await import('../../commands/connection');
          const alive = await connectionCommands.pingConnection(current.dbSessionId);
          if (alive) return current.dbSessionId;
        } catch {
          // Reconnect below.
        }
      }
      try {
        const connection = side === 'source' ? sourceConn : targetConn;
        const next = await ensureDedicatedSession(
          current,
          connectionId,
          database,
          sessionDatabaseOverride(connection, database),
        );
        if (side === 'source') setSourceSession(next);
        else setTargetSession(next);
        return next?.dbSessionId ?? null;
      } catch (e) {
        discoveryCallbacks.current.onDiscoveryFailure?.(
          discoveryFailure(side === 'source' ? 'ensure-source' : 'ensure-target', e),
        );
        reportError(
          `${t('schemaDiff.connectFailed')} ${e instanceof Error ? e.message : String(e)}`,
        );
        return null;
      }
    },
    [
      sourceId,
      targetId,
      sourceDatabase,
      targetDatabase,
      sourceSession,
      targetSession,
      sourceConn,
      targetConn,
      reportError,
      t,
    ],
  );

  const validateEndpoints = useCallback((): boolean => {
    if (!sourceId || !targetId) {
      reportError(t('schemaDiff.selectBoth'));
      return false;
    }
    if (isSameEndpoint()) {
      reportError(t('schemaDiff.cannotSameDb'));
      return false;
    }
    if (!sourceDatabase || !targetDatabase) {
      reportError(t('schemaDiff.selectDbRequired'));
      return false;
    }
    return true;
  }, [sourceId, targetId, sourceDatabase, targetDatabase, isSameEndpoint, reportError, t]);

  const restoreSourceScope = useCallback(
    (connectionId: string, database: string, schema: string) => {
      const databaseChanged = connectionId !== sourceId || database !== sourceDatabase;
      migrationPrefillRef.current = {
        ...migrationPrefillRef.current,
        sourceDatabase: databaseChanged ? database : undefined,
        sourceSchema: databaseChanged || schema !== sourceSchema ? schema || undefined : undefined,
      };
      setSourceDatabase(database);
      setSourceSchema(schema);
    },
    [migrationPrefillRef, sourceDatabase, sourceId, sourceSchema],
  );
  const restoreTargetScope = useCallback(
    (connectionId: string, database: string, schema: string) => {
      const databaseChanged = connectionId !== targetId || database !== targetDatabase;
      migrationPrefillRef.current = {
        ...migrationPrefillRef.current,
        targetDatabase: databaseChanged ? database : undefined,
        targetSchema: databaseChanged || schema !== targetSchema ? schema || undefined : undefined,
      };
      setTargetDatabase(database);
      setTargetSchema(schema);
    },
    [migrationPrefillRef, targetDatabase, targetId, targetSchema],
  );

  return {
    connections,
    sourceId,
    targetId,
    sourceDatabase,
    targetDatabase,
    sourceSchema,
    targetSchema,
    sourceDatabases,
    targetDatabases,
    sourceSchemas,
    targetSchemas,
    sourceSession,
    targetSession,
    sourceConn,
    targetConn,
    connOptions,
    targetOptions,
    isCrossDialect,
    setSourceId,
    setTargetId,
    setSourceDatabase,
    restoreSourceScope,
    restoreTargetScope,
    setTargetDatabase,
    setSourceSchema,
    setTargetSchema,
    handleSwap,
    ensureConnected,
    refreshEndpointSessions,
    validateEndpoints,
    isSameEndpoint,
  };
}

export type UseSchemaDiffEndpointsReturn = ReturnType<typeof useSchemaDiffEndpoints>;
