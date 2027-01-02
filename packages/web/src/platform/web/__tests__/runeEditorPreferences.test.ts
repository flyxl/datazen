import { createBackendClient } from '@datazen/backend-client';
import { describe, expect, it, vi } from 'vitest';
import { createRuneDispatch } from '../../../rune-backend';
import { createWebBackendTransport, WEB_BACKEND_ID } from '../backendTransport';
import { HTTP_ROUTES } from '../httpRoutes';

const body='{"organizationId":"org","principalId":"one","change":{"field":"fontSize","expected":13,"requested":19}}';
const receipt='{"organizationId":"org","principalId":"one","values":{"editorFontSize":19,"editorFontFamily":"old CSS ","sqlSyntaxTheme":null,"editorCompletionQuotePolicy":"unquoted","editorCompletionIncludeTablePrefix":true},"changed":true}';

describe('Rune five-leaf Editor preferences use the same bound Settings login', () => {
  it('does not parse and rewrite the raw five-field receipt or use generic PUT', async()=>{
    const fetchImpl=vi.fn<typeof fetch>().mockResolvedValueOnce(new Response(receipt.replace('"changed":true','"changed":false')))
      .mockResolvedValueOnce(new Response(receipt));
    const transport=createWebBackendTransport({fetchImpl,csrfTokenProvider:()=> 'fixed'});
    const bound=transport.bindRuneReads();
    const dispatch=createRuneDispatch(createBackendClient(WEB_BACKEND_ID,transport),'fixture',transport.readTableDataJson,bound);
    expect(bound.editor.current()).toBe(true);
    expect(await dispatch('readEditorPreferences',undefined)).toEqual(new TextEncoder().encode(receipt.replace('"changed":true','"changed":false')));
    expect(await dispatch('mutateEditorPreference',body)).toEqual(new TextEncoder().encode(receipt));
    expect(fetchImpl.mock.calls.map(([url])=>url)).toEqual(['/api/v1/settings/editor','/api/v1/settings/editor']);
    expect(fetchImpl.mock.calls[1]![1]).toMatchObject({method:'PATCH',body,cache:'no-store',credentials:'include'});
    for(const [,init] of fetchImpl.mock.calls)expect(new Headers(init!.headers).get('x-dz-csrf-token')).toBe('fixed');
    expect(Object.values(HTTP_ROUTES).some(route=>route.pathTemplate==='/settings/editor')).toBe(false);
  });

  it('retires both Editor and Snippets after any observed login rotation and never retries the lost update',async()=>{
    let token='first';
    let finish!:(reply:Response)=>void;
    const fetchImpl=vi.fn<typeof fetch>().mockImplementationOnce(()=>new Promise(r=>{finish=r;}));
    const port=createWebBackendTransport({fetchImpl,csrfTokenProvider:()=>token}).bindRuneReads();
    const pending=port.editor.mutate(body);
    token='second';
    expect(port.snippets.current()).toBe(false);
    finish(new Response(receipt));
    await expect(pending).rejects.toMatchObject({code:'PermissionDenied'});
    token='first';
    expect(port.editor.current()).toBe(false);
    await expect(port.editor.inventory()).rejects.toMatchObject({code:'PermissionDenied'});
    await expect(port.snippets.inventory()).rejects.toMatchObject({code:'PermissionDenied'});
    expect(fetchImpl).toHaveBeenCalledOnce();
  });

  it('preserves actual conflict and no retry without a fresh read',async()=>{
    const fetchImpl=vi.fn<typeof fetch>().mockResolvedValueOnce(new Response(JSON.stringify({code:'ContextConflict',message:'Refresh first.',retryDisposition:'never'}),{status:409}))
      .mockRejectedValueOnce(new Error('synthetic lost response'));
    const port=createWebBackendTransport({fetchImpl,csrfTokenProvider:()=> 'fixture'}).bindRuneReads().editor;
    await expect(port.mutate(body)).rejects.toMatchObject({code:'ContextConflict'});
    await expect(port.mutate(body)).rejects.toBeDefined();
    expect(fetchImpl).toHaveBeenCalledTimes(2);
  });
});
