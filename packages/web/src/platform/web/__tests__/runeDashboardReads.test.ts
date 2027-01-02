import { createBackendClient } from '@datazen/backend-client';
import { describe, expect, it, vi } from 'vitest';
import { createRuneDispatch } from '../../../rune-backend';
import { createWebBackendTransport, WEB_BACKEND_ID } from '../backendTransport';

const inventory = '[{"id":"board","widgets":[]}]';
const widgetRun = '{"id":"run","dashboardId":"board","widgetId":"widget","workflowId":"flow","rows":[[9223372036854775807]]}';

describe('Rune dashboard catalog and persisted runs use the same bound login', () => {
  it('uses the existing encoded GET paths and passes exact raw bytes without SQL execution', async () => {
    const fetchImpl = vi.fn<typeof fetch>()
      .mockResolvedValueOnce(new Response(inventory))
      .mockResolvedValueOnce(new Response('{"id":"board&1"}'))
      .mockResolvedValueOnce(new Response('[{"id":"run #3"}]'))
      .mockResolvedValueOnce(new Response(widgetRun));
    const transport = createWebBackendTransport({ fetchImpl, csrfTokenProvider: () => 'signed-login' });
    const reads = transport.bindRuneReads();
    const dispatch = createRuneDispatch(createBackendClient(WEB_BACKEND_ID, transport), 'client', transport.readTableDataJson, reads);
    expect(await dispatch('listDashboardInventory', undefined)).toEqual(new TextEncoder().encode(inventory));
    expect(await dispatch('getDashboardSnapshot', 'board&1')).toEqual(new TextEncoder().encode('{"id":"board&1"}'));
    const ids = { dashboardId: 'board&1', widgetId: 'widget/2', workflowId: 'flow&4', boardUpdatedAt: '2027-01-01T00:00:00+00:00', runId: 'run #3' };
    expect(await dispatch('listDashboardWidgetLatest', ids)).toEqual(new TextEncoder().encode('[{"id":"run #3"}]'));
    expect(await dispatch('getDashboardWidgetRun', ids)).toEqual(new TextEncoder().encode(widgetRun));
    expect(fetchImpl.mock.calls.map(([url]) => url)).toEqual([
      '/api/v1/dashboards',
      '/api/v1/dashboards/board%261',
      '/api/v1/dashboards/board%261/widgets/widget%2F2/runs?limit=1&expectedWorkflowId=flow%264&expectedBoardUpdatedAt=2027-01-01T00%3A00%3A00%2B00%3A00',
      '/api/v1/dashboards/board%261/widgets/widget%2F2/runs/run%20%233?expectedWorkflowId=flow%264&expectedBoardUpdatedAt=2027-01-01T00%3A00%3A00%2B00%3A00',
    ]);
    for (const [, init] of fetchImpl.mock.calls) {
      expect(init).toMatchObject({ method: 'GET', credentials: 'include', cache: 'no-store' });
      expect(init?.body).toBeUndefined();
      expect(new Headers(init?.headers).get('x-dz-csrf-token')).toBe('signed-login');
    }
    await expect(dispatch('getDashboardWidgetRun', { dashboardId: 'only' })).rejects.toThrow('required');
    await expect(dispatch('listDashboardWidgetLatest', { ...ids, boardUpdatedAt: undefined })).rejects.toThrow('required');
    await expect(dispatch('runDashboardWidget', ids)).rejects.toThrow('unavailable');
    expect(fetchImpl).toHaveBeenCalledTimes(4);
  });

  it('drops late results and refuses a replaced login for both domains without another request', async () => {
    let csrf = 'boot';
    let resolve!: (response: Response) => void;
    const fetchImpl = vi.fn<typeof fetch>().mockImplementationOnce(() => new Promise(r => { resolve = r; }));
    const transport = createWebBackendTransport({ fetchImpl, csrfTokenProvider: () => csrf });
    const reads = transport.bindRuneReads();
    const pending = reads.dashboards.inventory();
    csrf = 'replacement-login';
    resolve(new Response(inventory));
    await expect(pending).rejects.toMatchObject({ code: 'PermissionDenied' });
    await expect(reads.workflows.inventory()).rejects.toMatchObject({ code: 'PermissionDenied' });
    await expect(reads.dashboards.report('board','widget','flow','revision','run')).rejects.toMatchObject({ code: 'PermissionDenied' });
    expect(fetchImpl).toHaveBeenCalledOnce();
  });

  it('preserves the sanitized typed revision conflict without returning a stale report or retrying', async () => {
    const fetchImpl = vi.fn<typeof fetch>().mockResolvedValueOnce(new Response(
      JSON.stringify({ code: 'configRevisionMismatch', message: 'private backend detail', retryDisposition: 'never' }),
      { status: 409 },
    ));
    const transport = createWebBackendTransport({ fetchImpl, csrfTokenProvider: () => 'signed' });
    const dispatch = createRuneDispatch(createBackendClient(WEB_BACKEND_ID, transport), 'client', transport.readTableDataJson, transport.bindRuneReads());
    await expect(dispatch('getDashboardWidgetRun', { dashboardId: 'b', widgetId: 'w', workflowId: 'f', boardUpdatedAt: 'r', runId: 'run' })).rejects.toMatchObject({
      code: 'ConfigRevisionMismatch', message: 'The server rejected the request (ConfigRevisionMismatch).',
    });
    expect(fetchImpl).toHaveBeenCalledOnce();
  });

  it('preserves the existing SDK GET without fixed header and the real denied result', async () => {
    const fetchImpl = vi.fn<typeof fetch>()
      .mockResolvedValueOnce(new Response(inventory))
      .mockResolvedValueOnce(new Response(JSON.stringify({ code: 'PermissionDenied', message: 'The request was rejected.', retryDisposition: 'never' }), { status: 403 }));
    const transport = createWebBackendTransport({ fetchImpl, csrfTokenProvider: () => 'signed' });
    expect((await createBackendClient(WEB_BACKEND_ID, transport).listDashboards())[0]?.id).toBe('board');
    expect(new Headers(fetchImpl.mock.calls[0]![1]?.headers).has('x-dz-csrf-token')).toBe(false);
    await expect(transport.bindRuneReads().dashboards.inventory()).rejects.toMatchObject({ code: 'PermissionDenied' });
  });
});
