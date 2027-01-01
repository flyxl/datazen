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
  type SessionHandle,
  type SessionView,
} from '@datazen/backend-client';

function terminal(view: ExecutionView): boolean {
  return view.state === 'succeeded' || view.state === 'failed' || view.state === 'cancelled';
}

function sameHandle(value: SessionHandle | null, scope: SessionView): boolean {
  return (
    value?.dbSessionId === scope.handle.dbSessionId &&
    value.runtimeEpoch === scope.handle.runtimeEpoch
  );
}

function matchesView(view: ExecutionView, receipt: ExecutionReceipt, scope: SessionView): boolean {
  return (
    view.executionId === receipt.executionId &&
    (!view.runtimeBinding ||
      (view.runtimeBinding.executionId === receipt.executionId &&
        sameHandle(view.runtimeBinding.handle, scope))) &&
    (!view.provenance ||
      (view.provenance.connectionId === scope.connectionId &&
        String(view.provenance.configRevision) === String(scope.configRevision)))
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
export async function waitForRuneQuery(
  client: BackendClient,
  receipt: ExecutionReceipt,
  scope: SessionView,
  timeoutMs: number,
): Promise<ExecutionView> {
  const deadline = performance.now() + timeoutMs;
  const readView = async (): Promise<ExecutionView> => {
    const view = await client.getExecution(receipt.executionId);
    if (!matchesView(view, receipt, scope)) throw new Error('Execution ownership changed.');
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
        if (
          frame.runtimeEpoch !== scope.handle.runtimeEpoch ||
          !sameHandle(frame.sessionHandle, scope) ||
          (frame.executionId != null && frame.executionId !== receipt.executionId) ||
          (frame.contextRevision != null &&
            String(frame.contextRevision) !== String(scope.contextRevision))
        )
          continue;
        const payload = frame.payload;
        if (
          (payload.kind === 'executionChanged' &&
            !matchesView(payload.execution, receipt, scope)) ||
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
