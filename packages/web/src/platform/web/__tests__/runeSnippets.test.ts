import { createBackendClient } from '@datazen/backend-client';
import { describe, expect, it, vi } from 'vitest';
import { createRuneDispatch } from '../../../rune-backend';
import { createWebBackendTransport, WEB_BACKEND_ID } from '../backendTransport';
import { HTTP_ROUTES } from '../httpRoutes';

const receipt = '{"organizationId":"org-fixture","principalId":"one","snippets":[{"id":"id","prefix":"qa","descriptionKey":"说明","template":"SELECT 1"}],"changed":false}';
const body = '{"organizationId":"org-fixture","principalId":"one","mutation":{"operation":"delete","expected":{"id":"id","prefix":"qa","descriptionKey":"说明","template":"SELECT 1"}}}';

describe('Rune exact-row SQL snippet transport', () => {
  it('sends the unmodified mutation and raw readback on the same login, no generic write route', async () => {
    const fetchImpl = vi.fn<typeof fetch>().mockResolvedValueOnce(new Response(receipt))
      .mockResolvedValueOnce(new Response(receipt.replace('"changed":false', '"changed":true')));
    const transport = createWebBackendTransport({ fetchImpl, csrfTokenProvider: () => 'fixed' });
    const read = transport.bindRuneReads();
    const dispatch = createRuneDispatch(createBackendClient(WEB_BACKEND_ID, transport), 'client', transport.readTableDataJson, read);
    expect(read.snippets.current()).toBe(true);
    expect(await dispatch('readSqlSnippets', undefined)).toEqual(new TextEncoder().encode(receipt));
    expect(await dispatch('mutateSqlSnippets', body)).toEqual(new TextEncoder().encode(receipt.replace('"changed":false', '"changed":true')));
    expect(fetchImpl.mock.calls.map(([url]) => url)).toEqual(['/api/v1/settings/sql-snippets', '/api/v1/settings/sql-snippets']);
    expect(fetchImpl.mock.calls[0]![1]).toMatchObject({ method: 'GET', credentials: 'include', cache: 'no-store' });
    expect(fetchImpl.mock.calls[0]![1]!.body).toBeUndefined();
    expect(fetchImpl.mock.calls[1]![1]).toMatchObject({ method: 'PATCH', body, credentials: 'include', cache: 'no-store' });
    for (const [, init] of fetchImpl.mock.calls) {
      expect(new Headers(init!.headers).get('x-dz-csrf-token')).toBe('fixed');
    }
    expect(Object.values(HTTP_ROUTES).some(route => route.pathTemplate === '/settings/sql-snippets')).toBe(false);
    expect(() => dispatch('mutateSqlSnippets', {})).toThrow('Invalid Rune Web request.');
    expect(fetchImpl).toHaveBeenCalledTimes(2);
  });

  it('retires a bound login on rotation, drops a pending response and never retries or resurrects it', async () => {
    let csrf: string | null = 'session-one';
    let complete!: (reply: Response) => void;
    const fetchImpl = vi.fn<typeof fetch>().mockImplementationOnce(() => new Promise(resolve => { complete = resolve; }));
    const transport = createWebBackendTransport({ fetchImpl, csrfTokenProvider: () => csrf });
    const bound = transport.bindRuneReads().snippets;
    const pending = bound.mutate(body);
    csrf = 'same-principal-session-two';
    expect(bound.current()).toBe(false);
    complete(new Response(receipt));
    await expect(pending).rejects.toMatchObject({ code: 'PermissionDenied' });
    csrf = 'session-one';
    expect(bound.current()).toBe(false);
    await expect(bound.inventory()).rejects.toMatchObject({ code: 'PermissionDenied' });
    await expect(bound.mutate(body)).rejects.toMatchObject({ code: 'PermissionDenied' });
    csrf = null;
    await expect(transport.bindRuneReads().snippets.inventory()).rejects.toMatchObject({ code: 'PermissionDenied' });
    expect(fetchImpl).toHaveBeenCalledOnce();
  });

  it('retains a stale-CAS error and a lost response instead of inventing a successful inventory', async () => {
    const fetchImpl = vi.fn<typeof fetch>()
      .mockResolvedValueOnce(new Response(JSON.stringify({ code: 'ContextConflict', message: 'Refresh before editing.', requestId: null, retryDisposition: 'never' }), { status: 409 }))
      .mockRejectedValueOnce(new Error('synthetic disconnect'));
    const bound = createWebBackendTransport({ fetchImpl, csrfTokenProvider: () => 'fixed' }).bindRuneReads().snippets;
    await expect(bound.mutate(body)).rejects.toMatchObject({ code: 'ContextConflict' });
    await expect(bound.mutate(body)).rejects.toBeDefined();
    expect(fetchImpl).toHaveBeenCalledTimes(2);
    expect(bound.current()).toBe(true);
  });
});
