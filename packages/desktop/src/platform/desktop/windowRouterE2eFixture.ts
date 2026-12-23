/**
 * Opt-in trigger for the production WindowRouter error path in an isolated
 * macOS WebDriver app. The alert itself remains the real Tauri/AppKit dialog.
 */
import { WebviewWindow } from '@tauri-apps/api/webviewWindow';
import { createDesktopWindowRouter } from './windowRouter';

interface WindowRouterFailureFixtureState {
  started: boolean;
  settled: boolean;
  outcome: 'idle' | 'resolved' | 'rejected';
  error: string | null;
  childWindowLabels: string[];
  activeElementId: string | null;
}

type WindowWithFixture = Window & {
  __DATAZEN_E2E_WINDOW_ROUTER_FAILURE__?: WindowRouterFailureFixtureState;
};

const WINDOW_LABEL = 'e2e-window-launch-failure';

export function installE2eWindowRouterFailureFixture(): void {
  const state: WindowRouterFailureFixtureState = {
    started: false,
    settled: false,
    outcome: 'idle',
    error: null,
    childWindowLabels: [],
    activeElementId: null,
  };
  (window as WindowWithFixture).__DATAZEN_E2E_WINDOW_ROUTER_FAILURE__ = state;

  const trigger = document.createElement('button');
  trigger.id = 'datazen-e2e-window-router-failure';
  trigger.dataset.testid = 'window-router-failure-trigger';
  trigger.textContent = 'E2E: fail sub-window launch';
  trigger.style.cssText = 'position:fixed;top:8px;right:8px;z-index:2147483647;padding:8px 12px;';
  trigger.addEventListener('click', async () => {
    state.started = true;
    state.settled = false;
    state.outcome = 'idle';
    state.error = null;

    try {
      await createDesktopWindowRouter().openSingletonWindow(WINDOW_LABEL, {
        params: { window: 'data-sync' },
        title: 'Data Sync',
      });
      state.outcome = 'resolved';
    } catch (error) {
      state.outcome = 'rejected';
      state.error = error instanceof Error ? error.message : String(error);
    }

    state.childWindowLabels = (await WebviewWindow.getAll()).map((webview) => webview.label);
    state.activeElementId = document.activeElement?.id || null;
    state.settled = true;
  });
  document.body.append(trigger);
}
