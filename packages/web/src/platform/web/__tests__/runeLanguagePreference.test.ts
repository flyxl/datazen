import { describe, expect, it, vi } from 'vitest';
import { createWebBackendTransport } from '../backendTransport';
import { HTTP_ROUTES } from '../httpRoutes';
import { withRuneLanguagePreference } from '../../../rune-language-preference';

const identity = { organizationId: 'fixture-org', principalId: 'fixture-user' };

function response(language: string, scope = identity) {
  return new Response(JSON.stringify({ ...scope, language }), {
    headers: { 'Content-Type': 'application/json' },
  });
}

describe('Rune language preference authenticated transport', () => {
  it('reads raw language and applies only a server-confirmed leaf, with pinned CSRF', async () => {
    const fetchImpl = vi.fn<typeof fetch>()
      .mockResolvedValueOnce(response('custom:fixture'))
      .mockResolvedValueOnce(response('zh-CN'));
    const transport = createWebBackendTransport({ fetchImpl, csrfTokenProvider: () => 'fixture-session-csrf' });
    const original = vi.fn().mockResolvedValue('other-operation');
    const dispatch = withRuneLanguagePreference(original, transport.bindLanguagePreference(identity));

    await expect(dispatch('readBuiltinLanguage', undefined)).resolves.toBe('custom:fixture');
    await expect(dispatch('writeBuiltinLanguage', { expected: 'custom:fixture', language: 'zh-CN' })).resolves.toBe('zh-CN');
    expect(fetchImpl.mock.calls[0]![0]).toBe('/api/v1/settings/language');
    const request = fetchImpl.mock.calls[1]![1]!;
    expect(request.method).toBe('PATCH');
    expect(request.credentials).toBe('include');
    expect(new Headers(request.headers).get('x-dz-csrf-token')).toBe('fixture-session-csrf');
    expect(JSON.parse(String(request.body))).toEqual({ ...identity, expected: 'custom:fixture', language: 'zh-CN' });
    await expect(dispatch('unrelated', {})).resolves.toBe('other-operation');
    expect(original).toHaveBeenCalledExactlyOnceWith('unrelated', {});
  });

  it('rejects missing or rotated login before issuing a request, even with the same principal', async () => {
    let csrf: string | null = 'old-fixture-login';
    const fetchImpl = vi.fn<typeof fetch>();
    const transport = createWebBackendTransport({ fetchImpl, csrfTokenProvider: () => csrf });
    const old = transport.bindLanguagePreference(identity);
    csrf = 'different-login-same-user';
    await expect(old.write('en', 'zh-CN')).rejects.toMatchObject({ code: 'PermissionDenied' });
    await expect(old.read()).rejects.toMatchObject({ code: 'PermissionDenied' });
    csrf = null;
    await expect(transport.bindLanguagePreference(identity).read()).rejects.toMatchObject({ code: 'PermissionDenied' });
    expect(fetchImpl).not.toHaveBeenCalled();
  });

  it('drops in-flight responses after the authenticated cookie changed, and verifies response scope', async () => {
    let csrf = 'old-fixture-login';
    let finish!: (response: Response) => void;
    const fetchImpl = vi.fn<typeof fetch>()
      .mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }))
      .mockResolvedValueOnce(response('zh-CN', { ...identity, principalId: 'different' }));
    const transport = createWebBackendTransport({ fetchImpl, csrfTokenProvider: () => csrf });
    const old = transport.bindLanguagePreference(identity);
    const pending = old.write('en', 'zh-CN');
    csrf = 'another-login';
    finish(response('zh-CN'));
    await expect(pending).rejects.toMatchObject({ code: 'PermissionDenied' });
    await expect(transport.bindLanguagePreference(identity).read()).rejects.toMatchObject({ code: 'ContextConflict' });
  });

  it('validates the shared bound receipt and never exposes the language route through generic call', async () => {
    const fetchImpl = vi.fn<typeof fetch>()
      .mockResolvedValueOnce(new Response(JSON.stringify({ ...identity, language: 42 })))
      .mockResolvedValueOnce(new Response(JSON.stringify({ organizationId: identity.organizationId, language: 'en' })));
    const transport = createWebBackendTransport({ fetchImpl, csrfTokenProvider: () => 'fixture-login' });
    const preference = transport.bindLanguagePreference(identity);
    await expect(preference.read()).rejects.toMatchObject({ code: 'ContextConflict' });
    await expect(preference.read()).rejects.toMatchObject({ code: 'ContextConflict' });
    expect(Object.values(HTTP_ROUTES).some(route => route.pathTemplate === '/settings/language')).toBe(false);
    expect(fetchImpl).toHaveBeenCalledTimes(2);
  });

  it('does not accept a different value, or rewrite a stale conflict as a success', async () => {
    const fetchImpl = vi.fn<typeof fetch>()
      .mockResolvedValueOnce(response('en'))
      .mockResolvedValueOnce(new Response(JSON.stringify({
        code: 'contextConflict', message: 'Refresh first.', requestId: null, retryDisposition: 'never',
      }), { status: 409, headers: { 'Content-Type': 'application/json' } }));
    const transport = createWebBackendTransport({ fetchImpl, csrfTokenProvider: () => 'fixture-login' });
    const preference = transport.bindLanguagePreference(identity);
    await expect(preference.write('en', 'zh-CN')).rejects.toMatchObject({ code: 'ContextConflict' });
    await expect(preference.write('en', 'zh-CN')).rejects.toMatchObject({ code: 'ContextConflict' });
    expect(fetchImpl).toHaveBeenCalledTimes(2);
  });
});
