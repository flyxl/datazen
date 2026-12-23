import { useEffect, useRef } from 'react';
import { connectionCommands } from '../../commands/connection';
import { emitCrossWindow } from '../../lib/crossWindowBus';
import { getPlatformOrNull } from '../../platform/contracts';
import { askBeforeClosingRunningPanes, usePanelStore } from '../../stores/panelStore';
import type { ConnectionTab } from './connectionPageUtils';

export function useConnectionWindowClose(tabs: readonly ConnectionTab[]) {
  const currentTabs = useRef(tabs);
  currentTabs.current = tabs;

  useEffect(() => {
    const windows = getPlatformOrNull()?.windows;
    if (!windows) return;

    const { windowChrome: chrome } = windows;
    const hasOpenChildWindows = () => windows.hasOpenChildWindows();
    let phase: 'idle' | 'checking' | 'approved' = 'idle';
    let disposed = false;
    let unlisten: (() => void) | undefined;

    async function handleClose() {
      phase = 'checking';
      try {
        if (await hasOpenChildWindows()) {
          await chrome.minimizeCurrent();
          return;
        }

        for (const panel of usePanelStore.getState().panels) {
          if (!(await askBeforeClosingRunningPanes({ panel, panelId: panel.id }))) return;
        }

        for (const { dbSessionId } of currentTabs.current) {
          if (!dbSessionId) continue;
          try {
            if (await connectionCommands.releaseConnection(dbSessionId)) {
              await emitCrossWindow('datazen:connection-closed', { dbSessionId });
            }
          } catch {
            // Session release is best effort during shutdown.
          }
        }

        // The programmatic close raises another close request on desktop.
        phase = 'approved';
        await chrome.closeCurrent();
      } catch (error) {
        phase = 'idle';
        console.error('Failed to close the connection window', error);
      } finally {
        if (phase === 'checking') phase = 'idle';
      }
    }

    void chrome
      .onCloseRequested((event) => {
        if (phase === 'approved') return;
        event.preventDefault();
        if (phase === 'idle') return handleClose();
      })
      .then((stopListening) => {
        if (disposed) stopListening();
        else unlisten = stopListening;
      });

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);
}
