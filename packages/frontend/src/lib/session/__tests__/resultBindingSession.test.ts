import { describe, expect, it } from 'vitest';
import type { SessionView, StatementResult } from '@datazen/backend-client';
import { resultBindingMatchesSession } from '../resultBindingSession';

const context = {
  namespace: { database: 'datazen_e2e', catalog: null, schema: 'public', path: [] },
  searchPath: ['public'],
  effectiveIdentity: 'e2e_user',
  transactionState: 'none',
  autocommit: true,
  confidence: 'confirmed',
} as const;

function session(overrides: Partial<SessionView> = {}): SessionView {
  return {
    handle: { dbSessionId: 'session', runtimeEpoch: 'epoch-1' },
    connectionId: 'connection',
    configRevision: '7',
    owner: { kind: 'clientSession', clientInstanceId: 'client', purpose: 'test' },
    initialTarget: {
      connectionId: 'connection',
      namespace: context.namespace,
      object: null,
    },
    observedContext: context,
    contextRevision: '2',
    state: 'ready',
    attachmentState: 'attached',
    activeExecutionId: null,
    expiresAt: null,
    ...overrides,
  } as unknown as SessionView;
}

function result(overrides: Partial<StatementResult> = {}): StatementResult {
  return {
    source: {
      executionId: 'execution',
      statementIndex: 0,
      context,
      relation: {
        connectionId: 'connection',
        namespace: context.namespace,
        object: { kind: 'table', name: 'probe', signature: null },
      },
      writableMapping: 'verified',
    },
    runtimeBinding: {
      handle: { dbSessionId: 'session', runtimeEpoch: 'epoch-1' },
      resourceBindingId: 'binding',
      executionId: 'execution',
    },
    provenance: {
      organizationId: 'org',
      principalId: 'principal',
      connectionId: 'connection',
      configRevision: '7',
      contextBefore: context,
      contextAfter: context,
      requestedTarget: {
        connectionId: 'connection',
        namespace: context.namespace,
        object: null,
      },
      capabilitySnapshot: {
        driverId: 'postgresql',
        driverVersion: '17',
        protocolVersion: 1,
        capabilityRevision: '1',
        confirmed: {},
      },
      executedAt: 1,
    },
    sql: 'SELECT * FROM public.probe',
    columns: [],
    rows: [],
    executionTimeMs: 1,
    ...overrides,
  } as unknown as StatementResult;
}

describe('result binding session freshness', () => {
  it('retains a result for the same handle and write target across transaction-only changes', () => {
    expect(
      resultBindingMatchesSession(
        result(),
        session({
          observedContext: {
            ...context,
            searchPath: ['public', 'temporary'],
            transactionState: 'active',
            autocommit: false,
          },
        }),
      ),
    ).toBe(true);
  });

  it('invalidates results when the namespace or effective identity changes', () => {
    expect(
      resultBindingMatchesSession(
        result(),
        session({
          observedContext: {
            ...context,
            namespace: { ...context.namespace, database: 'postgres' },
          },
        }),
      ),
    ).toBe(false);
    expect(
      resultBindingMatchesSession(
        result(),
        session({ observedContext: { ...context, effectiveIdentity: 'different_user' } }),
      ),
    ).toBe(false);
  });

  it('invalidates results when the runtime, config revision, or observation confidence changes', () => {
    expect(
      resultBindingMatchesSession(
        result(),
        session({
          handle: { dbSessionId: 'session', runtimeEpoch: 'epoch-2' } as SessionView['handle'],
        }),
      ),
    ).toBe(false);
    expect(
      resultBindingMatchesSession(
        result(),
        session({ configRevision: '8' as unknown as SessionView['configRevision'] }),
      ),
    ).toBe(false);
    expect(
      resultBindingMatchesSession(
        result(),
        session({
          observedContext: { ...context, confidence: 'partial' } as SessionView['observedContext'],
        }),
      ),
    ).toBe(false);
  });
});
