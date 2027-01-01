/** Shared React startup for the browser application. */
import React from 'react';
import ReactDOM from 'react-dom/client';

import App from '../App.tsx';
import '../styles/globals.css';

import * as extensionPoints from '@datazen/extension-points';
import { mark } from '../lib/startupTimer';
import { hideSplash } from '../lib/splash';
import { installDocumentScrollLock } from '../lib/documentScrollLock';
import { bootstrapDefaultIconResolver } from '../lib/bootstrapIconResolver';
import { startLocaleSync } from '../lib/localeSync';
import { getCachedTableSchema } from '../lib/schemaCache';
import { registerBundledValuePresentationContributions } from '../lib/valuePresentation/registerBundledContributions';
import { useSchemaStore } from '../stores/schemaStore';
import { useTableDataStore } from '../stores/tableDataStore';
import { useFkNavigationStore } from '../stores/fkNavigationStore';
import { usePanelStore } from '../stores/panelStore';

interface E2EStoreBridge {
  __schemaStore?: typeof useSchemaStore;
  __tableDataStore?: typeof useTableDataStore;
  __fkNavigationStore?: typeof useFkNavigationStore;
  __panelStore?: typeof usePanelStore;
}

function registerE2eStoreBridge(): void {
  const globals = globalThis as typeof globalThis & E2EStoreBridge;
  globals.__schemaStore = useSchemaStore;
  if (import.meta.env.VITE_E2E || import.meta.env.DEV) {
    globals.__tableDataStore = useTableDataStore;
    globals.__fkNavigationStore = useFkNavigationStore;
    globals.__panelStore = usePanelStore;
    return;
  }
  globals.__tableDataStore = undefined;
  globals.__fkNavigationStore = undefined;
  globals.__panelStore = undefined;
}

/** Initialize shared browser services and mount the React application. */
export function startSharedApp(): void {
  const htmlStart = (globalThis as Record<string, unknown>).__HTML_START__ as number | undefined;
  mark(
    htmlStart
      ? `HTML → JS module (${Math.round(performance.now() - htmlStart)}ms from HTML)`
      : 'JS module start',
  );
  mark('core imports done (React, ReactDOM)');
  mark('App module loaded');
  mark('CSS loaded');

  startLocaleSync();
  extensionPoints.setTableSchemaProvider(getCachedTableSchema);
  bootstrapDefaultIconResolver();
  registerBundledValuePresentationContributions();
  installDocumentScrollLock();
  registerE2eStoreBridge();

  try {
    const root = document.getElementById('root');
    if (!root) throw new Error('Missing #root application element.');
    ReactDOM.createRoot(root).render(
      <React.StrictMode>
        <App />
      </React.StrictMode>,
    );
    mark('React.render() called (Suspense shell)');
  } catch (error: unknown) {
    console.error('[bootstrap] fatal initialization error:', error);
    hideSplash(document.getElementById('splash'));
  }

  requestAnimationFrame(() => {
    requestAnimationFrame(() => mark('first paint (2× rAF)'));
  });
}
