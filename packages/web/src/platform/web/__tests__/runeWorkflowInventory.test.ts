import { createBackendClient } from '@datazen/backend-client';
import { describe, expect, it, vi } from 'vitest';
import { createRuneDispatch } from '../../../rune-backend';
import { createWebBackendTransport, WEB_BACKEND_ID } from '../backendTransport';

const rows = '[{"id":"first","name":"Same","description":"","variables":[{"name":"limit","type":"number","description":"","default":9223372036854775807}]}]';

describe('Rune read-only Workflow inventory', () => {
  it('forwards the exact JSON with fixed login proof, while the old SDK GET remains unchanged', async () => {
    const fetchImpl = vi.fn<typeof fetch>().mockImplementation(() => Promise.resolve(new Response(rows)));
    const transport = createWebBackendTransport({ fetchImpl, csrfTokenProvider: () => 'fixed-login' });
    const bound = transport.bindRuneReads();
    const client = createBackendClient(WEB_BACKEND_ID, transport);
    const dispatch = createRuneDispatch(client, 'client-a', transport.readTableDataJson, bound);
    expect(await dispatch('listWorkflowInventory', undefined)).toEqual(new TextEncoder().encode(rows));
    expect(fetchImpl.mock.calls[0]![0]).toBe('/api/v1/workflows');
    const req = fetchImpl.mock.calls[0]![1]!;
    expect(req.method).toBe('GET');
    expect(req.cache).toBe('no-store');
    expect(req.credentials).toBe('include');
    expect(req.body).toBeUndefined();
    expect(new Headers(req.headers).get('x-dz-csrf-token')).toBe('fixed-login');
    await expect(dispatch('runWorkflow', {})).rejects.toThrow('unavailable');
    expect(fetchImpl).toHaveBeenCalledOnce();
    expect((await client.listWorkflows())[0]!.id).toBe('first');
    expect(new Headers(fetchImpl.mock.calls[1]![1]!.headers).has('x-dz-csrf-token')).toBe(false);
  });

  it('rejects a different login before a fetch and drops a late answer from an old login', async () => {
    let csrf: string | null = 'old';
    let complete!: (reply: Response) => void;
    const fetchImpl = vi.fn<typeof fetch>().mockImplementationOnce(() => new Promise(r => { complete = r; }));
    const transport = createWebBackendTransport({ fetchImpl, csrfTokenProvider: () => csrf });
    const bound = transport.bindRuneReads();
    const pending = bound.workflows.inventory();
    csrf = 'same-user-new-login';
    complete(new Response(rows));
    await expect(pending).rejects.toMatchObject({ code: 'PermissionDenied' });
    await expect(bound.workflows.inventory()).rejects.toMatchObject({ code: 'PermissionDenied' });
    csrf = null;
    await expect(transport.bindRuneReads().workflows.inventory()).rejects.toMatchObject({ code: 'PermissionDenied' });
    expect(fetchImpl).toHaveBeenCalledOnce();
  });

  it('retains the actual server auth denial, never an empty or successful list', async () => {
    const fetchImpl = vi.fn<typeof fetch>().mockResolvedValue(new Response(
      JSON.stringify({ code: 'PermissionDenied', message: 'The request was rejected.', retryDisposition: 'never' }),
      { status: 403 },
    ));
    const transport = createWebBackendTransport({ fetchImpl, csrfTokenProvider: () => 'stale-proof' });
    await expect(transport.bindRuneReads().workflows.inventory()).rejects.toMatchObject({ code: 'PermissionDenied' });
  });
  it('requests only existing history and the exact result report, with no JS numeric conversion', async () => {
    const list = '[{"id":"run&1","workflowId":"flow?2","workflowName":"Recorded","success":true,"totalTimeMs":7,"createdAt":"2026-12-30"}]';
    const report = '{"success":true,"steps":[{"result":{"integer":9223372036854775807}}],"totalTimeMs":7,"finalOutput":"from storage"}';
    let csrf = 'bound-login';
    const fetchImpl = vi.fn<typeof fetch>()
      .mockResolvedValueOnce(new Response(list))
      .mockResolvedValueOnce(new Response(report));
    const transport = createWebBackendTransport({ fetchImpl, csrfTokenProvider: () => csrf });
    const bound = transport.bindRuneReads();
    const dispatch = createRuneDispatch(createBackendClient(WEB_BACKEND_ID, transport), 'client', transport.readTableDataJson, bound);
    expect(await dispatch('listWorkflowHistory', undefined)).toEqual(new TextEncoder().encode(list));
    expect(await dispatch('getWorkflowReport', { historyId: 'run&1', workflowId: 'flow?2' }))
      .toEqual(new TextEncoder().encode(report));
    expect(fetchImpl.mock.calls.map(([url]) => url)).toEqual([
      '/api/v1/workflow-runs',
      '/api/v1/workflow-run-report?historyId=run%261&workflowId=flow%3F2',
    ]);
    for (const [, init] of fetchImpl.mock.calls) {
      expect(init).toMatchObject({ method: 'GET', credentials: 'include', cache: 'no-store' });
      expect(new Headers(init!.headers).get('x-dz-csrf-token')).toBe('bound-login');
      expect(init!.body).toBeUndefined();
    }
    await expect(dispatch('getWorkflowReport', { historyId: 'only' })).rejects.toThrow('required');
    csrf = 'another-login';
    await expect(dispatch('getWorkflowReport', { historyId: 'run&1', workflowId: 'flow?2' })).rejects.toThrow('PermissionDenied');
    await expect(bound.workflows.history()).rejects.toMatchObject({ code: 'PermissionDenied' });
    expect(fetchImpl).toHaveBeenCalledTimes(2);
  });

});
