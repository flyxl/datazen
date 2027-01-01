import { createBackendClient } from '@datazen/backend-client';
import { describe, expect, it, vi } from 'vitest';
import { createRuneDispatch } from '../../../rune-backend';
import { createWebBackendTransport, WEB_BACKEND_ID } from '../backendTransport';

const namespace = { database: 'test_db', schema: null, catalog: null, path: [] };
const profile = {
  connectionId: 'profile-a',
  driverId: 'postgresql',
  name: 'Old',
  enabled: true,
  configRevision: '22',
  initialNamespace: namespace,
  publicOptions: { host: 'fixture.local', port: 5432, username: 'fixture' },
};

function setup(failure?: 'viewer' | 'stale' | 'create' | 'revision' | 'lost-create-response' | 'lost-mint-response' | 'contradictory' | 'bad-password' | 'lost-probe' | 'malformed-probe') {
  const calls: { method?: string; path: string; body: unknown }[] = [];
  const fail = (code: string, status: number) =>
    Response.json({ code, message: 'private diagnosis' }, { status });
  const fetcher = vi.fn<typeof fetch>(async (input, init) => {
    const path = String(input).replace('/api/v1', '');
    const body = typeof init?.body === 'string' ? JSON.parse(init.body) : undefined;
    calls.push({ method: init?.method, path, body });
    if (init?.method !== 'GET') {
      expect(init?.credentials).toBe('include');
      expect(new Headers(init?.headers).get('x-dz-csrf-token')).toBe('csrf-fixture');
    }
    if (path === '/connection-drivers')
      return failure === 'viewer' ? fail('PermissionDenied', 403) : Response.json({ postgresql: 5432 });
    if (path === '/connection-probes') {
      if (failure === 'viewer') return fail('PermissionDenied', 403);
      if (failure === 'lost-probe') throw new Error('transport interrupted after probe');
      if (failure === 'malformed-probe') return Response.json({ outcome: true });
      return Response.json({ outcome: failure === 'bad-password' ? 'authenticationFailed' : 'succeeded' });
    }
    if (path === '/submission-tokens') {
      if (failure === 'lost-mint-response') throw new Error('transport interrupted before create');
      return Response.json({ idempotencyKey: 'real-ticket' });
    }
    if (path === '/connections' && init?.method === 'POST') {
      if (failure === 'lost-create-response') throw new Error('transport interrupted after create');
      return failure === 'create'
        ? fail('PermissionDenied', 403)
        : Response.json({ ...profile, name: 'New', enabled: failure !== 'contradictory' }, { status: 201 });
    }
    if (path === '/connections')
      return Response.json([{ ...profile, configRevision: failure === 'revision' ? '9007199254740993' : '22' }]);
    if (path === '/connections/profile-a' && init?.method === 'GET')
      return Response.json({ ...profile, configRevision: failure === 'revision' ? '9007199254740993' : '22' });
    if (path === '/connections/profile-a')
      return failure === 'stale'
        ? fail('ConfigRevisionMismatch', 409)
        : Response.json({ ...profile, name: 'New name', configRevision: '23' });
    throw new Error('Unexpected connection route.');
  });
  const transport = createWebBackendTransport({
    fetchImpl: fetcher,
    csrfTokenProvider: () => 'csrf-fixture',
  });
  const client = createBackendClient(WEB_BACKEND_ID, transport);
  return { dispatch: createRuneDispatch(client, 'client-a', transport.readTableDataJson), calls };
}

describe('Rune Web real profile mutations', () => {
  it('uses the linked driver catalog, and no invented options for a viewer', async () => {
    const { dispatch } = setup();
    expect(await dispatch('listConnectionDrivers', undefined)).toEqual({ postgresql: 5432 });
    const viewer = setup('viewer');
    expect(await viewer.dispatch('listConnections', undefined)).toEqual([
      { id: 'profile-a', name: 'Old', engine: 'postgresql', host: 'fixture.local' },
    ]);
    expect(viewer.calls.map(call => call.path)).toEqual(['/connections']);
    await expect(viewer.dispatch('listConnectionDrivers', undefined)).rejects.toThrow('The server rejected the request (PermissionDenied).');
    expect(viewer.calls.map(call => call.path)).toEqual(['/connections', '/connection-drivers']);
  });

  it('tests the same unsaved network draft once, without a saved-profile ticket or session', async () => {
    const draft = ['', 'postgresql', 'fixture.local', 5432, 'fixture', 'synthetic-password', 'test_db'];
    const expectedBody = {
      name: '', driverId: 'postgresql', initialNamespace: namespace,
      publicOptions: { host: 'fixture.local', port: 5432, username: 'fixture' },
      credentials: { password: 'synthetic-password' },
    };
    const { dispatch, calls } = setup();
    expect(await dispatch('probeConnection', draft)).toBe('succeeded');
    expect(calls).toEqual([{ method: 'POST', path: '/connection-probes', body: expectedBody }]);
    const bad = setup('bad-password');
    expect(await bad.dispatch('probeConnection', draft)).toBe('authenticationFailed');
    expect(bad.calls).toHaveLength(1);
    for (const failure of ['viewer', 'lost-probe', 'malformed-probe'] as const) {
      const rejected = setup(failure);
      await expect(rejected.dispatch('probeConnection', draft)).rejects.toThrow();
      expect(rejected.calls).toHaveLength(1);
      expect(rejected.calls[0].path).toBe('/connection-probes');
    }
    const invalid = setup();
    await expect(invalid.dispatch('probeConnection', ['', 'postgresql', 'fixture.local', 0, '', '', ''])).rejects.toThrow('Invalid Rune Web');
    expect(invalid.calls).toHaveLength(0);
  });

  it('does not serialize independent inventory work behind an unsaved probe', async () => {
    let finishProbe!: (reply: Response) => void;
    const pending = new Promise<Response>((resolve) => { finishProbe = resolve; });
    const fetcher: typeof fetch = async (input) => {
      return String(input).endsWith('/connection-probes') ? pending : Response.json([profile]);
    };
    const transport = createWebBackendTransport({ fetchImpl: fetcher, csrfTokenProvider: () => 'synthetic-csrf' });
    const client = createBackendClient(WEB_BACKEND_ID, transport);
    const dispatch = createRuneDispatch(client, 'client-a', transport.readTableDataJson);
    const probe = dispatch('probeConnection', ['', 'postgresql', 'fixture.local', 5432, '', '', '']);
    expect(await dispatch('listConnections', undefined)).toHaveLength(1);
    finishProbe(Response.json({ outcome: 'succeeded' }));
    expect(await probe).toBe('succeeded');
  });

  it('creates through an authorized write-only draft, without opening a session', async () => {
    const { dispatch, calls } = setup();
    expect(await dispatch('createConnection', [
      'New', 'postgresql', 'fixture.local', 5432, 'fixture', 'synthetic-password', 'test_db',
    ])).toBe(true);
    expect(calls).toHaveLength(2);
    expect(calls[0]).toMatchObject({ method: 'POST', path: '/submission-tokens', body: { operation: 'createProfile', handle: null } });
    expect(calls[1]).toMatchObject({
      method: 'POST', path: '/connections',
      body: {
        driverId: 'postgresql', name: 'New', initialNamespace: namespace,
        publicOptions: { host: 'fixture.local', port: 5432, username: 'fixture' },
        credentials: { password: 'synthetic-password' },
        submissionToken: { idempotencyKey: 'real-ticket' },
      },
    });
    expect((calls[1].body as { publicOptions: Record<string, unknown> }).publicOptions).not.toHaveProperty('password');
  });

  it('refuses invalid port and failed actual writes, with no false success/retry', async () => {
    const { dispatch, calls } = setup('create');
    await expect(dispatch('createConnection', ['New', 'postgresql', 'fixture.local', 0, '', '', ''])).rejects.toThrow('Invalid Rune Web');
    expect(calls).toHaveLength(0);
    await expect(dispatch('createConnection', ['New', 'postgresql', 'fixture.local', null, '', '', ''])).rejects.toThrow('PermissionDenied');
    expect(calls).toHaveLength(2);
    expect(calls[1].body).not.toHaveProperty('credentials');
  });

  it('distinguishes unknown submitted outcomes from a failure to obtain a ticket', async () => {
    const draft = ['New', 'postgresql', 'fixture.local', 5432, '', '', ''];
    for (const failure of ['lost-create-response', 'contradictory'] as const) {
      const { dispatch, calls } = setup(failure);
      expect(await dispatch('createConnection', draft)).toBeNull();
      expect(calls.filter(call => call.path === '/connections' && call.method === 'POST')).toHaveLength(1);
      expect(calls).toHaveLength(2);
    }
    const beforeSubmit = setup('lost-mint-response');
    await expect(beforeSubmit.dispatch('createConnection', draft)).rejects.toThrow('ServiceUnavailable');
    expect(beforeSubmit.calls).toHaveLength(1);
    expect(beforeSubmit.calls[0].path).toBe('/submission-tokens');
  });

  it('loads only the redacted name/revision and uses a target-specific rename ticket and CAS', async () => {
    const { dispatch, calls } = setup();
    expect(await dispatch('loadConnectionRename', 'profile-a')).toEqual(['Old', '22']);
    expect(await dispatch('renameConnection', ['profile-a', '22', 'New name'])).toBe(true);
    expect(calls).toHaveLength(3);
    expect(calls[0]).toMatchObject({ method: 'GET', path: '/connections/profile-a' });
    expect(calls[1]).toMatchObject({ path: '/submission-tokens', body: { operation: 'createProfile', connectionId: 'profile-a' } });
    expect(calls[2]).toMatchObject({ method: 'PATCH', path: '/connections/profile-a', body: { expectedRevision: 22, patch: { name: 'New name' }, submissionToken: { idempotencyKey: 'real-ticket' } } });
  });

  it('does not retry a stale rename or lose precision on a revision', async () => {
    const stale = setup('stale');
    await expect(stale.dispatch('renameConnection', ['profile-a', '22', 'New name'])).rejects.toThrow('ConfigRevisionMismatch');
    expect(stale.calls).toHaveLength(2);
    const oversized = setup('revision');
    await expect(oversized.dispatch('loadConnectionRename', 'profile-a')).rejects.toThrow('Invalid Rune Web');
    await expect(oversized.dispatch('renameConnection', ['profile-a', '9007199254740993', 'New name'])).rejects.toThrow('Invalid Rune Web');
    expect(oversized.calls).toHaveLength(1);
  });
});
