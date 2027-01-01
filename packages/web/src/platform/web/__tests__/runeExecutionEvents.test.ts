import {
  createBackendClient,
  toId,
  type ExecutionReceipt,
  type ExecutionState,
  type SessionView,
} from '@datazen/backend-client';
import { expect, it, vi } from 'vitest';
import { waitForRuneQuery } from '../../../rune-execution-events';
import { createWebBackendTransport } from '../backendTransport';

const receipt: ExecutionReceipt = {
  executionId: toId('query-execution')!,
  streamId: toId('runtime-stream')!,
  state: 'queued',
};
const scope = {
  connectionId: 'profile',
  configRevision: '42',
  contextRevision: '7',
  handle: { dbSessionId: 'session-a', runtimeEpoch: 'runtime-a' },
} as unknown as SessionView;

class TestSource extends EventTarget {
  closes = 0;
  constructor(readonly url: string) {
    super();
  }
  close() {
    this.closes++;
  }
  send(kind: string, data: object) {
    this.dispatchEvent(new MessageEvent(kind, { data: JSON.stringify(data) }));
  }
}

function frame(sequence: string, state: ExecutionState, overrides: Record<string, unknown> = {}) {
  return {
    streamId: receipt.streamId,
    executionId: receipt.executionId,
    runtimeEpoch: scope.handle.runtimeEpoch,
    sessionHandle: scope.handle,
    contextRevision: scope.contextRevision,
    sequence,
    payload: { kind: 'executionChanged', execution: { executionId: receipt.executionId, state } },
    ...overrides,
  };
}

function setup(mode: 'current' | 'old' | 'denied' = 'current') {
  let current: ExecutionState = 'running';
  let reads = 0;
  let registrations = 0;
  const sources: TestSource[] = [];
  const transport = createWebBackendTransport({
    baseUrl: '/api/v1',
    csrfTokenProvider: () => 'test-csrf',
    eventSourceFactory(url) {
      const source = new TestSource(url);
      sources.push(source);
      return source as unknown as EventSource;
    },
    fetchImpl: async (input, init) => {
      switch (String(input)) {
        case '/api/v1/executions/query-execution':
          reads++;
          return Response.json({ executionId: receipt.executionId, state: current });
        case '/api/v1/events/subscriptions': {
          registrations++;
          expect(JSON.parse(String(init?.body))).toEqual({
            executionId: receipt.executionId,
            streamId: receipt.streamId,
          });
          if (mode === 'denied') {
            return Response.json({ code: 'PermissionDenied' }, { status: 403 });
          }
          if (mode === 'old') {
            current = 'succeeded';
            return Response.json({ streamId: 'unbound-legacy-ticket' });
          }
          return Response.json({
            streamId: `wire-ticket-${registrations}`,
            executionId: receipt.executionId,
            executionStreamId: receipt.streamId,
          });
        }
        default:
          throw new Error('The observer tried to make an unexpected request.');
      }
    },
  });
  const client = createBackendClient('web', transport);
  return {
    sources,
    reads: () => reads,
    run: () => waitForRuneQuery(client, receipt, scope, 4500),
    finish: (state: ExecutionState = 'succeeded') => (current = state),
  };
}

it('uses one status snapshot before and after an authorized stream, without polling', async () => {
  const test = setup();
  const settled = test.run();
  await vi.waitFor(() => expect(test.sources).toHaveLength(1));
  const source = test.sources[0];
  expect(source.url).toBe('/api/v1/events/wire-ticket-1');
  source.send('executionChanged', frame('1', 'succeeded', { streamId: 'foreign-stream' }));
  source.send(
    'executionChanged',
    frame('1', 'succeeded', { sessionHandle: { ...scope.handle, dbSessionId: 'b' } }),
  );
  source.send('executionChanged', frame('1', 'succeeded', { contextRevision: '8' }));
  source.send('executionChanged', frame('1', 'running'));
  await new Promise<void>((resolve) => setTimeout(resolve, 225));
  expect(test.reads()).toBe(1);

  // A duplicate terminal frame is ignored. The current terminal signal is only a wake-up.
  source.send('executionChanged', frame('1', 'succeeded'));
  test.finish();
  source.send('executionChanged', frame('2', 'succeeded'));
  await expect(settled).resolves.toMatchObject({ state: 'succeeded' });
  expect(test.reads()).toBe(2);
  expect(source.closes).toBe(1);
});

it('gets an exact snapshot and exchanges a new ticket after a reset, without restarting SQL', async () => {
  const test = setup();
  const settled = test.run();
  await vi.waitFor(() => expect(test.sources).toHaveLength(1));
  test.sources[0].send('executionChanged', frame('1', 'running'));
  test.sources[0].send('streamResetRequired', { reason: 'test replay reset' });
  await vi.waitFor(() => expect(test.sources).toHaveLength(2));
  expect(test.sources[1].url).toBe('/api/v1/events/wire-ticket-2');
  expect(test.sources[0].closes).toBe(1);
  expect(test.reads()).toBe(2);

  test.finish('cancelled');
  test.sources[1].send('executionChanged', frame('1', 'cancelled'));
  await expect(settled).resolves.toMatchObject({ state: 'cancelled' });
  expect(test.sources[1].closes).toBe(1);
  expect(test.reads()).toBe(3);
});

it('rejects an old ticket without a receipt binding and falls back to exact GET', async () => {
  const test = setup('old');
  await expect(test.run()).resolves.toMatchObject({ state: 'succeeded' });
  expect(test.sources).toHaveLength(0);
  expect(test.reads()).toBe(2);
});

it('does not fall back or retry when the event grant is denied', async () => {
  const test = setup('denied');
  await expect(test.run()).rejects.toMatchObject({ code: 'PermissionDenied' });
  expect(test.sources).toHaveLength(0);
  expect(test.reads()).toBe(1);
});
