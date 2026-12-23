/**
 * Isolated updater resolver for the R73 WebDriver build.
 *
 * The opt-in caller is compiled only when VITE_E2E_UPDATER_FIXTURE=1. It
 * injects an updater runtime before MainPage starts its automatic check, so
 * this journey never contacts a release host, installs an artifact, or
 * relaunches the test process.
 */
import { installE2eUpdaterRuntime } from './updater';

interface E2eUpdaterState {
  calls: string[];
  scenario: 'available' | 'resolver-error';
  errors: string[];
}

type E2eWindow = Window & {
  __DATAZEN_E2E_UPDATER_FIXTURE__?: E2eUpdaterState;
};

const VERSION = '0.3.1-r73-e2e';

export function installE2eUpdaterFixture(): void {
  const target = window as E2eWindow;
  const state: E2eUpdaterState = { calls: [], scenario: 'available', errors: [] };
  target.__DATAZEN_E2E_UPDATER_FIXTURE__ = state;

  const originalConsoleError = console.error.bind(console);
  console.error = function (...args: Parameters<Console['error']>): void {
    state.errors.push(args.map((value) => String(value)).join(' '));
    originalConsoleError(...args);
  };
  window.addEventListener('error', (event) => {
    state.errors.push(`${event.message} ${event.filename}:${event.lineno}`);
  });
  window.addEventListener('unhandledrejection', (event) => {
    state.errors.push(String(event.reason));
  });

  installE2eUpdaterRuntime({
    async check() {
      state.calls.push('plugin:updater|check');
      if (state.scenario === 'resolver-error') {
        throw new Error('isolated updater resolver failed');
      }
      return {
        version: VERSION,
        rawJson: { variant: 'basic' },
        async downloadAndInstall() {
          state.calls.push('plugin:updater|download_and_install');
        },
      };
    },
    async relaunch() {
      state.calls.push('plugin:process|restart');
    },
  });
}
