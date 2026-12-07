import {
  ApiError,
  toCounter,
  toId,
  type BackendClient,
  type ExecutionView,
  type ProfileView,
  type SessionView,
} from '@datazen/backend-client';

const RESULT_ROWS = 1000;
const EXECUTION_TIMEOUT_MS = 60_000;

export type RuneDispatch = (operation: string, argument: string) => Promise<string>;

async function waitForExecution(client: BackendClient, id: ExecutionView['executionId']) {
  const deadline = performance.now() + EXECUTION_TIMEOUT_MS;
  do {
    const view = await client.getExecution(id);
    if (view.executionId !== id) throw new Error('Execution identity mismatch.');
    if (view.state === 'succeeded') return view;
    if (view.state === 'failed' || view.state === 'cancelled') {
      throw new Error(`Query ${view.state} (${view.errorCode ?? 'outcome unavailable'}).`);
    }
    await new Promise<void>((resolve) => setTimeout(resolve, 200));
  } while (performance.now() < deadline);
  throw new Error('The server did not confirm a query result within 60 seconds.');
}

async function readQueryResult(client: BackendClient, execution: ExecutionView) {
  const chunks: string[] = [];
  const decoder = new TextDecoder('utf-8', { fatal: true });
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
      // Rust decodes the result JSON so int64 cells retain their precision.
      chunks.push(decoder.decode(chunk.bytes));
    }
  }
  return { chunks, truncated: execution.resultCompleteness === 'truncated' };
}

export function createRuneDispatch(client: BackendClient, clientInstanceId: string): RuneDispatch {
  let profiles: readonly ProfileView[] = [];
  let active: SessionView | undefined;
  let tail: Promise<unknown> = Promise.resolve();

  async function close(session: SessionView) {
    try {
      await client.closeSession({ handle: session.handle, mode: 'rollbackAndClose' });
    } catch {
      // A page can disappear mid-request. The server still owns idle reclamation.
    }
  }

  async function dispatch(operation: string, argument: string): Promise<unknown> {
    switch (operation) {
      case 'listConnections': {
        profiles = await client.listConnections();
        return profiles.filter((profile) => profile.enabled).map((profile) => ({
          id: profile.connectionId,
          name: profile.name,
          engine: profile.driverId,
          host: typeof profile.publicOptions.host === 'string' ? profile.publicOptions.host : null,
        }));
      }
      case 'openConnection': {
        const profile = profiles.find((candidate) => candidate.enabled && candidate.connectionId === argument);
        if (!profile) throw new Error('The selected connection is unavailable. Refresh the connection list.');
        const instance = toId(clientInstanceId);
        const editor = toId(crypto.randomUUID());
        if (!instance || !editor) throw new Error('The server did not provide an editor identity.');
        const owner = { kind: 'editor', clientInstanceId: instance, editorSessionId: editor } as const;
        const initialTarget = {
          connectionId: profile.connectionId,
          namespace: profile.initialNamespace,
          object: null,
        };
        const token = await client.issueSubmissionToken('openSession', null, {
          connectionId: profile.connectionId,
          owner,
        });
        const { session } = await client.openSession({
          initialTarget, owner, idempotencyKey: token.idempotencyKey,
        }, token);
        const previous = active;
        active = session;
        if (previous) await close(previous);
        return null;
      }
      case 'runQuery': {
        if (!active) throw new Error('Open a connection before running a query.');
        // Refresh the revision before each execution. A query can update observed context.
        const session = await client.getSession(active.handle);
        const token = await client.issueSubmissionToken('executeInSession', session.handle, {
          connectionId: session.connectionId,
          owner: session.owner,
        });
        const started = performance.now();
        const receipt = await client.executeInSession({
          handle: session.handle,
          expectedContextRevision: session.contextRevision,
          call: { command: 'query', input: { sql: argument, readOnly: true, limit: RESULT_ROWS } },
          idempotencyKey: token.idempotencyKey,
        }, token);
        const result = await readQueryResult(client, await waitForExecution(client, receipt.executionId));
        return { ...result, limit: RESULT_ROWS, elapsedMs: Math.round(performance.now() - started) };
      }
      case 'closeSession': {
        const previous = active;
        active = undefined;
        if (previous) await close(previous);
        return null;
      }
      default:
        throw new Error('This operation is unavailable in Rune Web.');
    }
  }

  return (operation, argument) => {
    const next = tail.then(() => dispatch(operation, argument));
    tail = next.catch(() => undefined);
    return next.then((result) => JSON.stringify(result)).catch((error: unknown) => {
      if (error instanceof ApiError) {
        // Use the stable error code. Server/driver diagnostics can contain private details.
        const message = error.code === 'Unauthenticated'
          ? 'Sign in to DataZen Server and reload Rune Web.'
          : `The server rejected the request (${error.code}).`;
        throw new Error(message);
      }
      throw error;
    });
  };
}
