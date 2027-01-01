import { ApiError, createBackendClient, toId } from '@datazen/backend-client';
import { describe, expect, it, vi } from 'vitest';
import { createWebBackendTransport, WEB_BACKEND_ID } from '../backendTransport';

const TOKEN = { idempotencyKey: 'fixture-token', expiresAt: '2100-01-01T00:00:00Z' };
function setup(reject = false) {
  const fetcher = vi.fn<typeof fetch>(async (request, init) => {
    const path = String(request);
    const body = JSON.parse(String(init?.body));
    expect(init?.credentials).toBe('include');
    expect(new Headers(init?.headers).get('x-dz-csrf-token')).toBe('fixture-csrf');
    if (path.endsWith('/submission-tokens')) {
      expect(body).toEqual({ operation: 'createProfile', handle: null, connectionId: 'fixture' });
      return reject
        ? Response.json({ code: 'PermissionDenied', message: 'denied' }, { status: 403 })
        : Response.json(TOKEN, { status: 201 });
    }
    expect(body.submissionToken).toEqual(TOKEN);
    expect(path).toContain('/connections/fixture');
    expect(init?.method).toBe('PATCH');
    return Response.json({ configRevision: '2' });
  });
  const client = createBackendClient(
    WEB_BACKEND_ID,
    createWebBackendTransport({ fetchImpl: fetcher, csrfTokenProvider: () => 'fixture-csrf' }),
  );
  return { client, fetcher };
}

describe('Web connection configuration submission', () => {
  it('normal SDK update and disable mint a scoped configuration ticket once per request', async () => {
    const { client, fetcher } = setup();
    const id = toId('fixture')!;
    await client.updateConnection(id, 1, { name: 'Renamed' });
    await client.disableConnection(id, 2);
    expect(fetcher.mock.calls).toHaveLength(4);
    expect(JSON.parse(String(fetcher.mock.calls[1][1]?.body))).toEqual({
      expectedRevision: 1,
      patch: { name: 'Renamed' },
      submissionToken: TOKEN,
    });
    expect(JSON.parse(String(fetcher.mock.calls[3][1]?.body))).toEqual({
      expectedRevision: 2,
      enabled: false,
      submissionToken: TOKEN,
    });
  });
  it('honors an already prepared ticket and never sends a patch after token refusal', async () => {
    const { client, fetcher } = setup();
    await client.updateConnection(toId('fixture')!, 1, { name: 'Renamed' }, TOKEN as never);
    expect(fetcher.mock.calls).toHaveLength(1);
    const denied = setup(true);
    await expect(
      denied.client.updateConnection(toId('fixture')!, 1, { name: 'Denied' }),
    ).rejects.toMatchObject({ code: 'PermissionDenied' } as Partial<ApiError>);
    expect(denied.fetcher.mock.calls).toHaveLength(1);
  });
});
