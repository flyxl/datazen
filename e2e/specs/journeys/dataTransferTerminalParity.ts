import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

type TerminalRect = number[] | null;

export interface DataTransferTerminalGeometry {
  viewport: number[];
  window: TerminalRect;
  result: TerminalRect;
  verdict: TerminalRect;
  status: TerminalRect;
  cancel: TerminalRect;
  progress: TerminalRect;
  rows: TerminalRect;
  boundaries: TerminalRect;
  boundariesEmpty: TerminalRect;
  recoveryVerdict: TerminalRect;
  recoveryReason: TerminalRect;
  error: TerminalRect;
}

/** Captures a terminal Result state and its same-state layout measurements. */
export async function captureDataTransferTerminalParity(
  browser: WebdriverIO.Browser,
  label: string,
): Promise<DataTransferTerminalGeometry> {
  const encoded = await browser.execute(() => {
    const rect = (element: Element | null): number[] | null => {
      if (!element) return null;
      const bounds = element.getBoundingClientRect();
      return [bounds.x, bounds.y, bounds.width, bounds.height];
    };
    const byTestId = (testId: string): Element | null =>
      document.querySelector(`[data-testid="${testId}"]`);
    return JSON.stringify({
      viewport: [window.innerWidth, window.innerHeight],
      window: rect(byTestId('data-transfer-window')),
      result: rect(byTestId('data-transfer-result')),
      verdict: rect(byTestId('data-transfer-job-verdict')),
      status: rect(byTestId('data-transfer-job-verdict-status')),
      cancel: rect(byTestId('data-transfer-job-cancel')),
      progress: rect(byTestId('data-transfer-job-progress')),
      rows: rect(byTestId('data-transfer-job-rows')),
      boundaries: rect(byTestId('data-transfer-job-boundaries')),
      boundariesEmpty: rect(byTestId('data-transfer-job-boundaries-empty')),
      recoveryVerdict: rect(byTestId('data-transfer-job-recovery-verdict')),
      recoveryReason: rect(byTestId('data-transfer-job-recovery-reason')),
      error: rect(byTestId('data-transfer-job-error')),
    });
  });
  if (typeof encoded !== 'string') throw new Error('Terminal layout snapshot was not serialized');
  const geometry = JSON.parse(encoded) as DataTransferTerminalGeometry;

  const artifactDir = process.env.DATAZEN_TRANSFER_PARITY_DIR;
  if (artifactDir) {
    const outputDir = resolve(artifactDir);
    mkdirSync(outputDir, { recursive: true });
    await browser.saveScreenshot(join(outputDir, `${label}.png`));
    writeFileSync(join(outputDir, `${label}.json`), `${JSON.stringify(geometry, null, 2)}\n`);
  }
  return geometry;
}
