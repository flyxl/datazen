import './rune-boot.css';
import { ApiError, createBackendClient } from '@datazen/backend-client';
import { createWebBackendTransport, WEB_BACKEND_ID } from './platform/web/backendTransport';
import { createRuneDispatch, type RuneDispatch } from './rune-backend';
import { withRuneLanguagePreference } from './rune-language-preference';
import { openRuneWebToolTab, parseRuneWebToolOperation } from './rune-tool-tabs';

type RuneWasmModule = {
  default: () => Promise<unknown>;
  start_web: (
    dispatch: RuneDispatch,
    openToolTab: (operation: string) => boolean,
    initialTool: string | null,
    organizationId: string,
    principalId: string,
    snippetLoginCurrent: () => boolean,
  ) => void;
};

function hideSplash(): void {
  const splash = document.getElementById('splash');
  splash?.classList.add('hide');
  window.setTimeout(() => splash?.remove(), 350);
}

async function launchRune(start: () => void): Promise<void> {
  return new Promise((resolve, reject) => {
    const listener = new AbortController();
    const timeout = window.setTimeout(() => {
      listener.abort();
      reject(new Error('Rune UI did not render a frame. Check your browser’s WebGPU support.'));
    }, 20_000);
    document.addEventListener(
      'runepresent',
      () => {
        window.clearTimeout(timeout);
        resolve();
      },
      { once: true, signal: listener.signal },
    );
    try {
      start();
    } catch (error) {
      listener.abort();
      window.clearTimeout(timeout);
      reject(error);
    }
  });
}

/** Boot the opt-in Rune view with the same-origin DataZen Server client. */
export async function startRuneUi(): Promise<void> {
  try {
    const toolParam = new URLSearchParams(window.location.search).get('tool');
    const initialTool = parseRuneWebToolOperation(toolParam);
    if (toolParam !== null && initialTool === null) {
      throw new Error('This Rune Web tool link is invalid.');
    }
    if (!('gpu' in navigator)) {
      throw new Error('Rune UI requires WebGPU and HTTPS or localhost.');
    }
    const transport = createWebBackendTransport();
    const client = createBackendClient(WEB_BACKEND_ID, transport);
    const reads = transport.bindRuneReads();
    const identity = await client.getPlatformIdentity();
    const language = transport.bindLanguagePreference(identity);
    const entrypoint = new URL('rune-ui/app.js', document.baseURI);
    const module = (await import(/* @vite-ignore */ entrypoint.href)) as RuneWasmModule;
    await module.default();
    const openToolTab = (operation: string): boolean => {
      const parsed = parseRuneWebToolOperation(operation);
      return parsed !== null && openRuneWebToolTab(parsed);
    };
    await launchRune(() =>
      module.start_web(
        withRuneLanguagePreference(
          createRuneDispatch(client, identity.clientInstanceId, transport.readTableDataJson, reads),
          language,
        ),
        openToolTab,
        initialTool,
        identity.organizationId,
        identity.principalId,
        reads.snippets.current,
      ),
    );
    hideSplash();
  } catch (error) {
    hideSplash();

    const root = document.querySelector<HTMLDivElement>('#root');
    if (!root) return;

    const panel = document.createElement('main');
    panel.className = 'rune-boot-error';

    const title = document.createElement('h1');
    title.textContent = 'Rune UI could not start';

    const detail = document.createElement('p');
    const authRequired = error instanceof ApiError && error.code === 'Unauthenticated';
    detail.textContent =
      error instanceof ApiError
        ? authRequired
          ? 'Sign in to DataZen Server, then open Rune Web again.'
          : `DataZen Server could not start the session (${error.code}).`
        : error instanceof Error
          ? error.message
          : 'Rune UI could not start.';

    panel.append(title, detail);
    if (authRequired) {
      const login = document.createElement('a');
      login.href = '/api/v1/auth/login';
      login.textContent = 'Sign in to DataZen Server';
      panel.append(login);
    }

    if (import.meta.env.MODE !== 'rune') {
      const fallback = document.createElement('a');
      const standardUrl = new URL(window.location.href);
      standardUrl.searchParams.delete('ui');
      standardUrl.searchParams.delete('tool');
      fallback.href = standardUrl.toString();
      fallback.textContent = 'Open the standard DataZen Web UI';
      panel.append(fallback);
    }
    root.replaceChildren(panel);
  }
}
