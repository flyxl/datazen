import {
  ApiError,
  toCounter,
  toId,
  type BackendClient,
  type CommandCall,
  type ExecutionReceipt,
  type ExecutionView,
  type NamespaceTarget,
  type OwnerRef,
  type ProfileView,
  type SessionView,
} from '@datazen/backend-client';
import { waitForRuneExecution } from './rune-execution-events';
import type { RuneReadPorts } from './platform/web/backendTransport';
import {
  createConnection,
  loadConnectionRename,
  probeConnection,
  readCurrentConnection,
  renameConnection,
} from './rune-connection-mutations';

const RESULT_ROWS = 1000;
const EXECUTION_TIMEOUT_MS = 60_000;
// Existing Core result-artifact budget (orchestration/results.rs).
const RESULT_ARTIFACT_BYTES = 256 * 1024 * 1024;

export type RuneDispatch = (operation: string, argument: unknown) => Promise<unknown>;

type ConnectionBinding = Pick<ProfileView, 'connectionId' | 'configRevision'>;
type EditorOwner = Extract<OwnerRef, { kind: 'editor' }>;

interface WorkspaceSession extends ConnectionBinding {
  // The opening receipt fences workspace reads. Table reads use their own
  // exact target and never borrow this handle as a manual session.
  scope: SessionView['handle']['dbSessionId'];
  databases: ReadonlySet<string>;
  initialNamespace: NamespaceTarget;
  defaultDatabase: string | null;
  seed?: SessionView;
  editors: Map<number, SessionView>;
}

interface RunningQuery {
  generation: number;
  tab: number;
  workspace: WorkspaceSession;
  cancelled: boolean;
  submission?: Promise<{ receipt: ExecutionReceipt; session: SessionView }>;
  stop?: Promise<boolean>;
}

function isCounter(value: unknown): value is number {
  return (
    typeof value === 'number' && Number.isSafeInteger(value) && value >= 0 && value <= 0xffff_ffff
  );
}

function stringArgument(value: unknown): string {
  if (typeof value === 'string') return value;
  throw new Error('Invalid Rune Web request.');
}

const STALE_QUERY = 'The selected query session changed. Reopen the query.';

function databaseOf(session: SessionView): string | null {
  return session.observedContext.namespace.database;
}

function sameOwner(actual: OwnerRef, expected: OwnerRef): boolean {
  return (
    actual.kind === 'editor' &&
    expected.kind === 'editor' &&
    actual.clientInstanceId === expected.clientInstanceId &&
    actual.editorSessionId === expected.editorSessionId
  );
}

function matchesConnection(session: SessionView, binding: ConnectionBinding): boolean {
  return (
    session.connectionId === binding.connectionId &&
    session.configRevision === binding.configRevision
  );
}

function readyForQuery(session: SessionView, database: string): boolean {
  return (
    session.state === 'ready' &&
    session.attachmentState === 'attached' &&
    databaseOf(session) === database
  );
}

type RawTableRead = (request: string, preview?: boolean) => Promise<Uint8Array>;

async function* readChunks(client: BackendClient, execution: ExecutionView) {
  for (const artifactId of execution.artifactIds) {
    let count = 1;
    for (let index = 0; index < count; index++) {
      const chunkIndex = toCounter(index);
      if (chunkIndex === undefined) throw new Error('Invalid result chunk index.');
      const chunk = await client.readArtifact({ artifactId, chunkIndex });
      if (chunk.artifactId !== artifactId || Number(chunk.chunkIndex) !== index) {
        throw new Error('The server returned a different result chunk.');
      }
      if (index === 0) {
        const total = Number(chunk.totalChunks ?? chunk.publishedChunkCount);
        if (!Number.isSafeInteger(total) || total < 1) {
          throw new Error('The server did not publish a complete result index.');
        }
        count = total;
      }
      const reported = Number(chunk.totalChunks ?? chunk.publishedChunkCount);
      if (reported !== count) throw new Error('The server changed the published result index.');
      yield chunk.bytes;
    }
  }
}

async function* catalogCommandChunks(
  client: BackendClient,
  profile: ConnectionBinding,
  database: string | null,
  call: CommandCall,
) {
  const namespace: NamespaceTarget = { database, schema: null, catalog: null, path: [] };
  const token = await client.issueSubmissionToken('executeAtTarget', null);
  const receipt = await client.executeAtTarget(
    {
      target: { connectionId: profile.connectionId, namespace, object: null },
      expectedConfigRevision: profile.configRevision,
      call,
      idempotencyKey: token.idempotencyKey,
    },
    token,
  );
  const execution = await waitForRuneExecution(
    client,
    receipt,
    { connectionId: profile.connectionId, configRevision: profile.configRevision, namespace },
    EXECUTION_TIMEOUT_MS,
  );
  if (execution.state !== 'succeeded') throw new Error('The database catalog could not be read.');
  if (execution.resultCompleteness === 'truncated')
    throw new Error('The database catalog was incomplete.');
  yield* readChunks(client, execution);
}

async function readDatabaseNames(client: BackendClient, profile: ProfileView): Promise<string[]> {
  const decoder = new TextDecoder('utf-8', { fatal: true });
  for await (const bytes of catalogCommandChunks(client, profile, null, {
    command: 'list_databases',
    input: {},
  })) {
    let chunk: { output?: { kind?: string; data?: unknown } };
    try {
      chunk = JSON.parse(decoder.decode(bytes));
    } catch {
      throw new Error('The server returned an invalid database catalog.');
    }
    if (chunk?.output?.kind !== 'commandResult') continue;
    const databases = (chunk.output.data as { databases?: unknown } | null)?.databases;
    if (
      !Array.isArray(databases) ||
      !databases.every((name) => typeof name === 'string' && name.length > 0) ||
      new Set(databases).size !== databases.length
    ) {
      throw new Error('The server returned an invalid database list.');
    }
    return databases;
  }
  throw new Error('The server did not publish a database catalog.');
}

async function readDatabaseCatalogChunks(
  client: BackendClient,
  binding: ConnectionBinding,
  database: string,
): Promise<Uint8Array[]> {
  const chunks: Uint8Array[] = [];
  let bytes = 0;
  for await (const chunk of catalogCommandChunks(client, binding, database, {
    command: 'list_catalog',
    input: { database, schema: null },
  })) {
    bytes += chunk.byteLength;
    if (bytes > RESULT_ARTIFACT_BYTES)
      throw new Error('The database catalog exceeds the result artifact budget.');
    chunks.push(chunk);
  }
  return chunks;
}

export function createRuneDispatch(
  client: BackendClient,
  clientInstanceId: string,
  readTableData: RawTableRead,
  reads?: RuneReadPorts,
): RuneDispatch {
  let active: WorkspaceSession | undefined;
  let tail: Promise<unknown> = Promise.resolve();
  let running: RunningQuery | undefined;

  async function close(session: SessionView): Promise<boolean> {
    try {
      const receipt = await client.closeSession({
        handle: session.handle,
        mode: 'rollbackAndClose',
      });
      return (
        receipt.dbSessionId === session.handle.dbSessionId &&
        receipt.state === 'closed' &&
        receipt.resourceRelease === 'confirmed'
      );
    } catch {
      // Never reuse this lease. The server owns idle reclamation if cleanup is unconfirmed.
      return false;
    }
  }

  async function closeWorkspace(workspace: WorkspaceSession): Promise<void> {
    if (running?.workspace === workspace) running = undefined;
    const leases = [...workspace.editors.values()];
    if (workspace.seed) leases.push(workspace.seed);
    workspace.seed = undefined;
    workspace.editors.clear();
    for (const lease of leases) await close(lease);
  }

  async function openLease(binding: ConnectionBinding, namespace: NamespaceTarget) {
    const instance = toId(clientInstanceId);
    const editor = toId(crypto.randomUUID());
    if (!instance || !editor) throw new Error('The server did not provide an editor identity.');
    const owner: EditorOwner = {
      kind: 'editor',
      clientInstanceId: instance,
      editorSessionId: editor,
    };
    const initialTarget = { connectionId: binding.connectionId, namespace, object: null };
    const token = await client.issueSubmissionToken('openSession', null, {
      connectionId: binding.connectionId,
      owner,
    });
    const { session } = await client.openSession(
      { initialTarget, owner, idempotencyKey: token.idempotencyKey },
      token,
    );
    if (!sameOwner(session.owner, owner) || session.connectionId !== binding.connectionId)
      throw new Error(STALE_QUERY);
    if (!matchesConnection(session, binding)) {
      await close(session);
      throw new Error('The connection changed while opening its catalog. Refresh and try again.');
    }
    return session;
  }

  async function bindEditor(query: RunningQuery, database: string) {
    const { workspace, tab } = query;
    const previous = workspace.editors.get(tab);
    if (previous && databaseOf(previous) === database) return previous;
    const seed = workspace.seed;
    let opened: SessionView;
    if (seed && database === workspace.defaultDatabase) {
      // This seed is single-use by one logical editor, even after that tab closes.
      workspace.seed = undefined;
      opened = seed;
    } else {
      const namespace: NamespaceTarget =
        database === workspace.defaultDatabase
          ? { ...workspace.initialNamespace, database }
          : { database, schema: null, catalog: null, path: [] };
      opened = await openLease(workspace, namespace);
    }
    if (active !== workspace || query.cancelled || !readyForQuery(opened, database)) {
      await close(opened);
      if (query.cancelled) return null;
      throw new Error(STALE_QUERY);
    }
    workspace.editors.set(tab, opened);
    if (previous) await close(previous);
    return opened;
  }

  async function runQuery(argument: unknown): Promise<unknown> {
    const workspace = active;
    if (!workspace) throw new Error('Open a connection before running a query.');
    if (running) throw new Error('A query is still running.');
    if (!Array.isArray(argument) || argument.length !== 6)
      throw new Error('Invalid Rune Web query request.');
    const [generation, tab, scope, database, sql, sink] = argument;
    if (
      !isCounter(generation) ||
      !isCounter(tab) ||
      tab === 0 ||
      typeof database !== 'string' ||
      !database ||
      typeof sql !== 'string' ||
      !sql.trim() ||
      typeof sink !== 'function'
    )
      throw new Error('Invalid Rune Web query request.');
    if (
      scope !== workspace.scope ||
      (database !== workspace.defaultDatabase && !workspace.databases.has(database))
    )
      throw new Error(STALE_QUERY);
    const started = performance.now();
    const query: RunningQuery = { generation, tab, workspace, cancelled: false };
    running = query;
    try {
      const editor = await bindEditor(query, database);
      if (!editor || query.cancelled) return { state: 'cancelled' };
      const current = await client.getSession(editor.handle);
      if (query.cancelled) return { state: 'cancelled' };
      if (
        active !== workspace ||
        !matchesConnection(current, workspace) ||
        !sameOwner(current.owner, editor.owner) ||
        current.handle.dbSessionId !== editor.handle.dbSessionId ||
        current.handle.runtimeEpoch !== editor.handle.runtimeEpoch ||
        !readyForQuery(current, database)
      )
        throw new Error(STALE_QUERY);
      const token = await client.issueSubmissionToken('executeInSession', current.handle, {
        connectionId: current.connectionId,
        owner: current.owner,
      });
      if (query.cancelled) return { state: 'cancelled' };
      if (active !== workspace) throw new Error(STALE_QUERY);
      query.submission = client
        .executeInSession(
          {
            handle: current.handle,
            expectedContextRevision: current.contextRevision,
            call: {
              command: 'query',
              input: { sql, database, readOnly: true, limit: RESULT_ROWS },
            },
            idempotencyKey: token.idempotencyKey,
          },
          token,
        )
        .then((receipt) => ({ receipt, session: current }));
      const { receipt } = await query.submission;
      const execution = await waitForRuneExecution(client, receipt, current, EXECUTION_TIMEOUT_MS);
      if (active !== workspace) throw new Error(STALE_QUERY);
      if (execution.state !== 'succeeded') return { state: execution.state };
      let receiving = true;
      try {
        for await (const bytes of readChunks(client, execution)) {
          if (!receiving) continue;
          if (active !== workspace || running !== query) {
            receiving = false;
            continue;
          }
          try {
            receiving = sink(bytes, RESULT_ROWS) === true;
          } catch {
            receiving = false;
          }
        }
      } catch {
        // SQL was observed terminal even if the artifact could not be read.
        return { state: 'succeeded', artifactUnavailable: true };
      }
      if (active !== workspace) throw new Error(STALE_QUERY);
      if (!receiving) return { state: 'succeeded', artifactUnavailable: true };
      return {
        state: execution.state,
        truncated: execution.resultCompleteness === 'truncated',
        limit: RESULT_ROWS,
        elapsedMs: Math.round(performance.now() - started),
      };
    } catch (error) {
      if (query.cancelled && !query.submission) return { state: 'cancelled' };
      throw error;
    } finally {
      if (running === query) running = undefined;
    }
  }

  async function stopQuery(generation: unknown): Promise<boolean> {
    const query = running;
    if (!query || query.generation !== generation) return false;
    if (!query.submission) {
      query.cancelled = true;
      return true;
    }
    if (query.stop) return query.stop;
    const submission = query.submission;
    query.stop = (async () => {
      const { receipt, session } = await submission;
      const { handle, owner, connectionId } = session;
      const token = await client.issueSubmissionToken('cancelExecution', handle, {
        owner,
        connectionId,
      });
      const result = await client.cancelExecution(receipt.executionId, token);
      return result.executionId === receipt.executionId && result.disposition !== 'unsupported';
    })();
    try {
      const stopped = await query.stop;
      if (!stopped) delete query.stop;
      return stopped;
    } catch (error) {
      delete query.stop;
      throw error;
    }
  }

  async function retireQueryTab(argument: unknown): Promise<boolean> {
    const workspace = active;
    if (
      !workspace ||
      !Array.isArray(argument) ||
      argument.length !== 2 ||
      argument[0] !== workspace.scope ||
      !isCounter(argument[1])
    )
      return false;
    const tab = argument[1];
    if (running?.workspace === workspace && running.tab === tab) return false;
    const lease = workspace.editors.get(tab);
    if (!lease) return false;
    workspace.editors.delete(tab);
    return close(lease);
  }

  async function dispatch(operation: string, argument: unknown): Promise<unknown> {
    switch (operation) {
      case 'listConnectionDrivers':
        return client.listConnectionDrivers();
      case 'createConnection':
        return createConnection(client, argument);
      case 'loadConnectionRename':
        return loadConnectionRename(client, argument);
      case 'renameConnection':
        return renameConnection(client, argument);
      case 'listConnections': {
        const profiles = await client.listConnections();
        // This is already the shared display projection, not another wire
        // JSON document. The WASM adapter reads the four values directly.
        return profiles
          .filter((profile) => profile.enabled)
          .map((profile) => ({
            id: profile.connectionId,
            name: profile.name,
            engine: profile.driverId,
            host:
              typeof profile.publicOptions.host === 'string' ? profile.publicOptions.host : null,
          }));
      }
      case 'openConnection': {
        if (!Array.isArray(argument) || argument.length !== 2 || typeof argument[1] !== 'function')
          throw new Error('Invalid Rune Web connection request.');
        const [id, acceptOpening] = argument;
        const profile = await readCurrentConnection(client, id);
        // A saved driver name is not a capability. Use only actual linked
        // metadata from this authorized fresh profile response. Older servers
        // that omit it cannot confirm the SQL workspace contract.
        if (
          profile.driverCategory !== 'sql' ||
          typeof profile.driverId !== 'string' ||
          profile.driverId.length === 0
        ) {
          throw new Error('Rune Web requires a server-confirmed linked SQL driver.');
        }
        const databases = await readDatabaseNames(client, profile);
        const session = await openLease(profile, profile.initialNamespace);
        const defaultDatabase = databaseOf(session);
        try {
          // Rust validates the candidate before committing its lease. Keep an
          // existing workspace untouched if decoding or the generation fails.
          const catalog =
            defaultDatabase !== null &&
            databases.length === 1 &&
            databases[0] === defaultDatabase
              ? await readDatabaseCatalogChunks(client, session, defaultDatabase)
              : null;
          const accepted = acceptOpening([
            session.handle.dbSessionId, profile.driverId, defaultDatabase, databases, catalog,
          ]);
          if (accepted !== true)
            throw new Error('Rune rejected the candidate database catalog.');
        } catch (error) {
          if (!(await close(session)))
            throw new Error('The candidate connection was rejected, but cleanup could not be confirmed.');
          throw error;
        }
        const previous = active;
        active = {
          scope: session.handle.dbSessionId,
          connectionId: session.connectionId,
          configRevision: session.configRevision,
          initialNamespace: profile.initialNamespace,
          defaultDatabase,
          databases: new Set(databases),
          seed: session,
          editors: new Map(),
        };
        if (previous) await closeWorkspace(previous);
        return active.scope;
      }
      case 'readDatabaseCatalog': {
        const session = active;
        if (
          !session ||
          !Array.isArray(argument) ||
          argument.length !== 2 ||
          argument[0] !== session.scope ||
          typeof argument[1] !== 'string' ||
          !session.databases.has(argument[1])
        ) {
          throw new Error('The database catalog session changed. Reopen the connection.');
        }
        const chunks = await readDatabaseCatalogChunks(client, session, argument[1]);
        if (active !== session)
          throw new Error('The database catalog session changed. Reopen the connection.');
        return chunks;
      }
      case 'previewTableRead':
      case 'readTable': {
        if (!active) throw new Error('Open a connection before reading a table.');
        const body = stringArgument(argument);
        const request = JSON.parse(body) as {
          context?: { connectionId?: unknown; dbSessionId?: unknown };
          rawWhere?: unknown;
          unbounded?: unknown;
          manualHandle?: unknown;
        };
        if (
          request.context?.connectionId !== active.connectionId ||
          request.context?.dbSessionId !== active.scope
        ) {
          throw new Error('The selected table connection changed. Reopen the table.');
        }
        const preview = operation === 'previewTableRead';
        if (preview && (request.rawWhere != null || request.unbounded === true || request.manualHandle != null)) {
          throw new Error('Rune Web supports only the bound structured page preview.');
        }
        // Use the original JSON bytes, not the JS-parsed copy, for arbitrary i64 filters.
        return readTableData(body, preview);
      }
      case 'closeSession': {
        const previous = active;
        active = undefined;
        if (previous) await closeWorkspace(previous);
        return null;
      }
      default:
        throw new Error('This operation is unavailable in Rune Web.');
    }
  }

  return (operation, argument) => {
    let next: Promise<unknown>;
    switch (operation) {
      // Unsaved probes have their own server-owned lifetime and no workspace
      // session. They cannot serialize Stop or other workspace operations.
      case 'probeConnection':
        next = probeConnection(client, argument);
        break;
      case 'listWorkflowInventory':
        next = reads?.workflows.inventory() ?? Promise.reject(new Error('Workflow inventory is unavailable.'));
        break;
      case 'listWorkflowHistory':
        next = reads?.workflows.history() ?? Promise.reject(new Error('Workflow history is unavailable.'));
        break;
      case 'readSqlSnippets':
        if (!reads) throw new Error('Saved SQL snippets are unavailable.');
        return reads.snippets.inventory();
      case 'mutateSqlSnippets':
        if (!reads) throw new Error('Saved SQL snippets are unavailable.');
        return reads.snippets.mutate(stringArgument(argument));
      case 'readEditorPreferences':
        if (!reads) throw new Error('Saved editor preferences are unavailable.');
        return reads.editor.inventory();
      case 'mutateEditorPreference':
        if (!reads) throw new Error('Saved editor preferences are unavailable.');
        return reads.editor.mutate(stringArgument(argument));
      case 'getWorkflowReport': {
        const ids = argument as { historyId?: unknown; workflowId?: unknown } | null;
        next = reads && typeof ids?.historyId === 'string' && typeof ids.workflowId === 'string'
          ? reads.workflows.report(ids.historyId, ids.workflowId)
          : Promise.reject(new Error('The recorded workflow and run are required.'));
        break;
      }
      case 'listDashboardInventory':
        next = reads?.dashboards.inventory() ?? Promise.reject(new Error('Dashboard inventory is unavailable.'));
        break;
      case 'getDashboardSnapshot':
        next = reads && typeof argument === 'string'
          ? reads.dashboards.board(argument)
          : Promise.reject(new Error('The exact dashboard is required.'));
        break;
      case 'listDashboardWidgetLatest':
      case 'getDashboardWidgetRun': {
        const ids = argument as { dashboardId?: unknown; widgetId?: unknown; workflowId?: unknown; boardUpdatedAt?: unknown; runId?: unknown } | null;
        if (!reads || typeof ids?.dashboardId !== 'string' || typeof ids.widgetId !== 'string'
          || typeof ids.workflowId !== 'string' || typeof ids.boardUpdatedAt !== 'string') {
          next = Promise.reject(new Error('The exact dashboard, widget, workflow and revision are required.'));
        } else if (operation === 'listDashboardWidgetLatest') {
          next = reads.dashboards.latestIndex(ids.dashboardId, ids.widgetId, ids.workflowId, ids.boardUpdatedAt);
        } else {
          next = typeof ids.runId === 'string'
            ? reads.dashboards.report(ids.dashboardId, ids.widgetId, ids.workflowId, ids.boardUpdatedAt, ids.runId)
            : Promise.reject(new Error('The exact recorded dashboard run is required.'));
        }
        break;
      }
      case 'runQuery':
        next = runQuery(argument);
        break;
      case 'stopQuery':
        next = stopQuery(argument);
        break;
      case 'retireQueryTab':
        next = retireQueryTab(argument);
        break;
      default:
        next = tail.then(() => dispatch(operation, argument));
        tail = next.catch(() => undefined);
    }
    return next.catch((error: unknown) => {
      if (error instanceof ApiError) {
        // Use the stable error code. Server/driver diagnostics can contain private details.
        const message =
          error.code === 'Unauthenticated'
            ? 'Sign in to DataZen Server and reload Rune Web.'
            : `The server rejected the request (${error.code}).`;
        const rejected = new Error(message);
        if (error.code === 'ConfigRevisionMismatch' &&
            (operation === 'listDashboardWidgetLatest' || operation === 'getDashboardWidgetRun')) {
          // Keep the safe typed conflict for the Rune read-only refresh action.
          throw Object.assign(rejected, { code: error.code });
        }
        throw rejected;
      }
      throw error;
    });
  };
}
