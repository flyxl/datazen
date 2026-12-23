import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { emptyJobProgress, toId, toTimestamp } from '@datazen/backend-client';
import type { DataSyncJobDetails } from '../../../commands/sync';
import { DataSyncJobStatusPanel } from '../DataSyncJobStatusPanel';

vi.mock('../../../hooks/useI18n', () => ({
  useI18n: () => ({ t: (key: string) => key }),
}));

afterEach(() => cleanup());

function createJob(jobId: string, updatedAt: string): DataSyncJobDetails {
  const id = toId(jobId);
  const timestamp = toTimestamp(Date.parse(updatedAt));
  if (!id || !timestamp) throw new Error('Test job id and timestamp must be valid');
  return {
    job: {
      jobId: id,
      kind: jobId,
      state: 'failed',
      stage: null,
      executionIds: [],
      artifactIds: [],
      createdAt: timestamp,
      updatedAt: timestamp,
      effectOutcome: null,
      cancelRequested: false,
      pendingVerificationReason: null,
      error: null,
      progress: emptyJobProgress(),
    },
    recoveryTargets: [],
    domainResults: [],
  };
}

describe('DataSyncJobStatusPanel', () => {
  it('shows the five most recently updated durable receipts first', () => {
    const jobs = [
      createJob('job-1-oldest', '2026-12-18T10:00:00.000Z'),
      createJob('job-2', '2026-12-18T10:00:01.000Z'),
      createJob('job-3', '2026-12-18T10:00:02.000Z'),
      createJob('job-4', '2026-12-18T10:00:03.000Z'),
      createJob('job-5', '2026-12-18T10:00:04.000Z'),
      createJob('job-6-newest', '2026-12-18T10:00:05.000Z'),
    ];

    render(
      <DataSyncJobStatusPanel
        pendingVerificationCount={0}
        hydrationError={null}
        notExecutedCount={0}
        durableJobs={jobs}
        verifyingRecoveryJob={null}
        cancellingDurableJob={null}
        onVerifyRecovery={vi.fn()}
        onCancelJob={vi.fn()}
      />,
    );

    const rows = Array.from(screen.getByTestId('data-sync-job-history').children);
    expect(rows.map((row) => row.firstElementChild?.textContent)).toEqual([
      'job-6-newest',
      'job-5',
      'job-4',
      'job-3',
      'job-2',
    ]);
    expect(screen.queryByText('job-1-oldest')).toBeNull();
  });
});
