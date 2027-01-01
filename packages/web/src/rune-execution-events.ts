import {
  ApiError,
  toCounter,
  toId,
  type BackendClient,
  type ConnectionEvent,
  type ConnectionEventStream,
  type Counter,
  type EventEnvelope,
  type ExecutionReceipt,
  type ExecutionView,
  type NamespaceTarget,
  type SessionHandle,
  type SessionView,
} from '@datazen/backend-client';

function terminal(view: ExecutionView): boolean {
  return view.state === 'succeeded' || view.state === 'failed' || view.state === 'cancelled';
}

function sameHandle(value: SessionHandle | null, handle: SessionHandle): boolean {
  return value?.dbSessionId === handle.dbSessionId && value.runtimeEpoch === handle.runtimeEpoch;
}

function validHandle(handle: SessionHandle | null | undefined): handle is SessionHandle {
  return !!toId(handle?.dbSessionId) && !!toId(handle?.runtimeEpoch);
}

type ExecutionScope =
  | SessionView
  | (Pick<SessionView, 'connectionId' | 'configRevision'> & {
      namespace: NamespaceTarget;
    });

function matchesView(
  view: ExecutionView,
  receipt: ExecutionReceipt,
  scope: ExecutionScope,
  handle: SessionHandle | null,
): boolean {
  const binding = view.runtimeBinding;
  const provenance = view.provenance;
  if (
    view.executionId !== receipt.executionId ||
    (binding &&
      (binding.executionId !== receipt.executionId ||
        !validHandle(binding.handle) ||
        (handle && !sameHandle(binding.handle, handle)))) ||
    (provenance &&
      (provenance.connectionId !== scope.connectionId ||
        String(provenance.configRevision) !== String(scope.configRevision)))
  )
    return false;
  if ('handle' in scope) return true;

  // An explicit-target catalog execution has no editor lease in its receipt.
  // The authorized exact GET must prove the target even after its short-lived
  // physical binding has been closed.
  const target = provenance?.requestedTarget;
  const actual = target?.namespace;
  const wanted = scope.namespace;
  return (
    !!target &&
    !!actual &&
    target.connectionId === scope.connectionId &&
    target.object === null &&
    actual.database === wanted.database &&
    actual.catalog === wanted.catalog &&
    actual.schema === wanted.schema &&
    Array.isArray(actual.path) &&
    actual.path.length === wanted.path.length &&
    actual.path.every((part, index) => part === wanted.path[index])
  );
}

type Frame = IteratorResult<EventEnvelope<ConnectionEvent>>;
async function nextBefore(
  iterator: AsyncIterator<EventEnvelope<ConnectionEvent>>,
  deadline: number,
) {
  let cancelTimer: (() => void) | undefined;
  try {
    return await Promise.race([
      iterator.next(),
      new Promise<Frame | undefined>((resolve) => {
        const timer = setTimeout(resolve, Math.max(0, deadline - performance.now()));
        cancelTimer = () => clearTimeout(timer);
      }),
    ]);
  } finally {
    cancelTimer?.();
  }
}

/** Wait on the authorized execution stream; snapshots, not events, supply the result. */
export async function waitForRuneExecution(
  client: BackendClient,
  receipt: ExecutionReceipt,
  scope: ExecutionScope,
  timeoutMs: number,
): Promise<ExecutionView> {
  const deadline = performance.now() + timeoutMs;
  let handle = 'handle' in scope ? scope.handle : null;
  let contextRevision = 'handle' in scope ? scope.contextRevision : null;
  const readView = async (): Promise<ExecutionView> => {
    const view = await client.getExecution(receipt.executionId);
    if (!matchesView(view, receipt, scope, handle)) throw new Error('Execution ownership changed.');
    handle ??= view.runtimeBinding?.handle ?? null;
    return view;
  };
  let view = await readView();
  const streamId = toId(receipt.streamId);
  let cursor: Counter | null = null;
  for (
    let attempt = 0;
    streamId && !terminal(view) && attempt < 2 && performance.now() < deadline;
    attempt++
  ) {
    let retry = false;
    let stream: ConnectionEventStream | undefined;
    try {
      stream = client.subscribeEvents({
        streamId,
        executionId: receipt.executionId,
        afterSequence: cursor,
      });
      const iterator = stream[Symbol.asyncIterator]();
      // A valid first frame is replayed immediately. A silent old proxy/server
      // should not leave a finished query hidden for the entire run timeout.
      const handshakeDeadline = Math.min(deadline, performance.now() + 2500);
      let attached = false;
      while (performance.now() < deadline) {
        const step = await nextBefore(iterator, attached ? deadline : handshakeDeadline);
        if (step === undefined || step.done) {
          retry = step?.done === true;
          break;
        }
        const frame = step.value;
        if (frame.streamId !== streamId) continue;
        if (frame.payload.kind === 'streamResetRequired') {
          cursor = null;
          retry = true;
          break;
        }
        const candidate = frame.sessionHandle;
        const payload = frame.payload;
        if (
          !validHandle(candidate) ||
          frame.runtimeEpoch !== candidate.runtimeEpoch ||
          (handle && !sameHandle(candidate, handle)) ||
          (!handle && payload.kind !== 'executionChanged') ||
          (frame.executionId != null && frame.executionId !== receipt.executionId) ||
          (contextRevision != null &&
            frame.contextRevision != null &&
            String(frame.contextRevision) !== String(contextRevision)) ||
          (payload.kind === 'executionChanged' &&
            !matchesView(payload.execution, receipt, scope, candidate)) ||
          (payload.kind === 'resultChunk' && payload.source.executionId !== receipt.executionId)
        )
          continue;
        const sequence = toCounter(frame.sequence);
        if (sequence === undefined || !Number.isSafeInteger(sequence) || sequence <= 0) break;
        if (cursor !== null && sequence <= cursor) continue;
        if (sequence !== (cursor ?? 0) + 1) {
          retry = true;
          break;
        }
        // A queued target replay may be the first frame before runtimeBinding
        // exists. Only the accepted execution's proven provenance and sequence
        // can establish its actual ephemeral handle; later frames cannot rebind it.
        handle ??= candidate;
        contextRevision ??= frame.contextRevision;
        attached = true;
        cursor = sequence;
        if (payload.kind === 'executionChanged' && terminal(payload.execution)) {
          retry = true;
          break;
        }
      }
    } catch (error) {
      if (
        !(error instanceof ApiError) ||
        !['CapabilityUnsupported', 'NotFound', 'ServiceUnavailable', 'RateLimited'].includes(
          error.code,
        )
      ) {
        throw error;
      }
    } finally {
      await stream?.close();
    }
    view = await readView();
    if (!retry) break;
  }
  // Compatibility/recovery only. A healthy stream makes no polling requests.
  while (!terminal(view) && performance.now() < deadline) {
    await new Promise<void>((resolve) =>
      setTimeout(resolve, Math.min(750, Math.max(0, deadline - performance.now()))),
    );
    view = await readView();
  }
  if (!terminal(view))
    throw new Error('The server did not confirm a query result within 60 seconds.');
  return view;
}
