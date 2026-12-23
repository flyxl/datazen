import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { BookOpen, Copy } from 'lucide-react';
import { WindowChromeSlot } from '@datazen/extension-points';
import { StatusBar } from '../../components/StatusBar';
import { LocaleDomainLoading } from '../../components/LocaleDomainLoading';
import { Button } from '../../components/ui/Button';
import { Select } from '../../components/ui/Select';
import { CopyableError } from '../../components/ui/CopyableError';
import { formatSchemaDiffText } from '../../components/schema/SchemaDiffPanel';
import {
  dialectSupportsTransactionalDdl,
  exportPlanSql,
  planHasDestructive,
  schemaDiffCommands,
  type ColumnTypeOverride,
  type SchemaDiffDeployResult,
  type SchemaDiffPrepareEnvelope,
  type SchemaDiffObjectIdentity,
  type SchemaDiffPlan,
} from '../../commands/schemaDiff';
import {
  discoverSchemaDiffObjects,
  discoveryFailure,
  SchemaObjectDiscoveryError,
} from './schemaDiffObjectDiscovery';
import { useSettings } from '../../hooks/useSettings';
import { useI18n } from '../../hooks/useI18n';
import { useLocaleDomains } from '../../hooks/useLocaleDomains';
import { useResizable } from '../../hooks/useResizable';
import { useSettingsStore } from '../../stores/settingsStore';
import { openDocsWindow } from '../../lib/windowManager';
import { cn } from '../../lib/cn';
import { canRunDeploy } from '../../lib/schemaDiffConfirm';
import { MigrationRunHistoryDialog } from '../../components/migration/MigrationRunHistoryDialog';
import { SchemaDiffWindowJobSection } from './SchemaDiffWindowJobSection';
import { SchemaDiffWindowNavigation } from './SchemaDiffWindowNavigation';
import type { TableSchemaDiff } from '../../types';
import {
  isSchemaDiffLimitationsDismissed,
  setSchemaDiffLimitationsDismissed,
} from '../../lib/schemaDiffLimitationsPrefs';
import { LimitationsDialog } from '../../components/ui/LimitationsDialog';
import { SCHEMA_DIFF_LIMITATION_KEYS } from './schemaDiffLimitationKeys';
import { SchemaDiffExecutionPanels } from './SchemaDiffExecutionPanels';
import { SchemaDiffSelectionSteps } from './SchemaDiffSelectionSteps';
import { SchemaDiffSavedSetupDialogs } from './SchemaDiffSavedSetupDialogs';
import {
  SCHEMA_DIFF_NARROW_STEPS,
  SCHEMA_DIFF_STEPS,
  SchemaDiffWizardProgress,
  type SchemaDiffWizardStep,
} from './SchemaDiffWizardProgress';
import { useSchemaDiffUnifiedObjects } from './useSchemaDiffUnifiedObjects';
import { useSchemaDiffEndpoints } from './useSchemaDiffEndpoints';
import { useSchemaDiffSavedSetups } from './useSchemaDiffSavedSetups';
import { useSchemaDiffJobLifecycle } from './useSchemaDiffJobLifecycle';
import { useSchemaDiffJobRestore } from './useSchemaDiffJobRestore';
import { useSchemaDiffClipboardFeedback } from './useSchemaDiffClipboardFeedback';
import { isStalePlanError } from '../../lib/migrationJobHydration';
import {
  enabledTableNames,
  enabledSourceTableNames,
  enabledTargetOnlyTableNames,
  tableDiffHasChanges,
  type SchemaDiffTablePick,
} from './schemaDiffTableNames';

export function SchemaDiffWindow() {
  const localesReady = useLocaleDomains(['sync']);
  useSettings();
  const { t } = useI18n();
  const loadSettings = useSettingsStore((s) => s.loadSettings);

  const [step, setStep] = useState<SchemaDiffWizardStep>('endpoints');
  const [tablePicks, setTablePicks] = useState<SchemaDiffTablePick[]>([]);
  const [objectsLoading, setObjectsLoading] = useState(false);
  const unifiedObjects = useSchemaDiffUnifiedObjects();
  const [diffs, setDiffs] = useState<TableSchemaDiff[]>([]);
  const [plan, setPlan] = useState<SchemaDiffPlan | null>(null);
  const [planMeta, setPlanMeta] = useState<SchemaDiffPrepareEnvelope | null>(null);
  const [selectedTable, setSelectedTable] = useState<string | null>(null);
  const [allowDestructive, setAllowDestructive] = useState(false);
  const [includeIndexes, setIncludeIndexes] = useState(true);
  const [requireRollback, setRequireRollback] = useState(false);
  const [useTransaction, setUseTransaction] = useState(true);
  const [confirmText, setConfirmText] = useState('');
  const [deployResult, setDeployResult] = useState<SchemaDiffDeployResult | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState('');
  const [clipboardFeedback, showClipboardFeedback] = useSchemaDiffClipboardFeedback();
  const [limitationsOpen, setLimitationsOpen] = useState(false);
  const [typeOverrides, setTypeOverrides] = useState<ColumnTypeOverride[]>([]);
  const planAutoRequestedRef = useRef(false);

  const { size: tableListWidth, handleRef: tableListResizeRef } = useResizable({
    direction: 'horizontal',
    initialSize: 200,
    minSize: 120,
    maxSize: 400,
    storageKey: 'schema-diff.table-list',
  });

  const [discoveryDiagnostic, setDiscoveryDiagnostic] = useState('');
  const clearEndpointError = useCallback((message: string) => {
    setError((current) => (current === message ? '' : current));
  }, []);
  const endpoints = useSchemaDiffEndpoints({
    onError: setError,
    onClearError: clearEndpointError,
    onDiscoveryFailure: setDiscoveryDiagnostic,
  });
  const jobLifecycle = useSchemaDiffJobLifecycle();
  useSchemaDiffJobRestore({ currentJob: jobLifecycle.currentJob, setDeployResult });

  const selectedTables = useMemo(() => enabledTableNames(tablePicks), [tablePicks]);

  const savedSetups = useSchemaDiffSavedSetups({
    endpoints,
    tablePicks,
    setTablePicks,
    selectedTables,
    unifiedObjects,
    objectsLoading,
    setObjectsLoading,
    allowDestructive,
    setAllowDestructive,
    includeIndexes,
    setIncludeIndexes,
    requireRollback,
    setRequireRollback,
    typeOverrides,
    setTypeOverrides,
    setStep,
    setPlan,
    setDiffs,
    setDeployResult,
    setError,
    planAutoRequestedRef,
    onConfigExported: () => showClipboardFeedback('config'),
  });

  useEffect(() => {
    void loadSettings();
  }, [loadSettings]);

  useEffect(() => {
    if (!isSchemaDiffLimitationsDismissed()) {
      setLimitationsOpen(true);
    }
  }, []);

  useEffect(() => {
    if (savedSetups.shouldPreserveEndpointChange()) return;
    setTablePicks([]);
    unifiedObjects.clear();
    setDiffs([]);
    setPlan(null);
    setPlanMeta(null);
    setDeployResult(null);
    setSelectedTable(null);
    setTypeOverrides([]);
    planAutoRequestedRef.current = false;
    // eslint-disable-next-line react-hooks/exhaustive-deps -- clear compare artifacts when endpoints change
  }, [
    endpoints.sourceId,
    endpoints.targetId,
    endpoints.sourceDatabase,
    endpoints.targetDatabase,
    endpoints.sourceSchema,
    endpoints.targetSchema,
    unifiedObjects.clear,
    savedSetups.shouldPreserveEndpointChange,
  ]);

  useEffect(() => {
    if (selectedTables.length === 0) {
      setSelectedTable(null);
      return;
    }
    setSelectedTable((prev) =>
      prev && selectedTables.includes(prev) ? prev : (selectedTables[0] ?? null),
    );
  }, [selectedTables]);

  const tableHasDiff = useMemo(() => {
    const map: Record<string, boolean> = {};
    for (const diff of diffs) {
      map[diff.table] = tableDiffHasChanges(diff);
    }
    return map;
  }, [diffs]);

  const selectedDiff = useMemo(
    () => diffs.find((d) => d.table === selectedTable) ?? null,
    [diffs, selectedTable],
  );

  const targetLabel = useMemo(() => {
    const c = endpoints.targetConn;
    return c ? `${c.name} (${c.databaseType})` : endpoints.targetId;
  }, [endpoints.targetConn, endpoints.targetId]);

  const stepIndex = SCHEMA_DIFF_STEPS.indexOf(step);
  const selectedSavedProfile = savedSetups.profiles.find(
    (profile) => profile.id === savedSetups.selectedProfileId,
  );

  const loadSourceTables = useCallback(async (): Promise<boolean> => {
    if (!endpoints.validateEndpoints()) return false;
    setObjectsLoading(true);
    setError('');
    setDiscoveryDiagnostic('');
    try {
      const picks = await discoverSchemaDiffObjects(endpoints, unifiedObjects);
      if (!picks) return false;
      setTablePicks(picks);
      return true;
    } catch (error) {
      setError(error instanceof Error ? error.message : String(error));
      setDiscoveryDiagnostic(
        error instanceof SchemaObjectDiscoveryError
          ? error.diagnostic
          : discoveryFailure('object-catalog', error),
      );
      setTablePicks([]);
      return false;
    } finally {
      setObjectsLoading(false);
    }
  }, [
    endpoints,
    unifiedObjects.load,
    unifiedObjects.restoreSelection,
    unifiedObjects.selectedSourceObjects,
    unifiedObjects.selectedTargetObjects,
  ]);

  const runCompare = useCallback(async (): Promise<boolean> => {
    setError('');
    setDiffs([]);
    setPlan(null);
    setPlanMeta(null);
    setDeployResult(null);
    if (!endpoints.validateEndpoints()) return false;

    const selected = tablePicks.filter((row) => row.enabled);
    if (selected.length === 0) {
      setError(t('schemaDiff.tableRequired'));
      return false;
    }

    setLoading(true);
    try {
      const srcConnId = await endpoints.ensureConnected('source');
      const tgtConnId = await endpoints.ensureConnected('target');
      if (!srcConnId || !tgtConnId) return false;
      const results: TableSchemaDiff[] = [];
      for (const pick of selected) {
        if (pick.origin === 'target-only') {
          results.push({
            table: pick.name,
            targetOnly: true,
            missingOnTarget: [],
            extraOnTarget: [],
            added: [],
            removed: [],
            changed: [],
          });
          continue;
        }
        const sourceTable = pick.sourceName ?? pick.name;
        const targetTable = pick.targetName ?? pick.name.split('.').at(-1) ?? pick.name;
        results.push(
          await schemaDiffCommands.compareTableSchemas(
            srcConnId,
            tgtConnId,
            sourceTable,
            targetTable,
            endpoints.sourceSchema || undefined,
            endpoints.targetSchema || undefined,
          ),
        );
      }
      setDiffs(results);
      setSelectedTable(selected[0]?.name ?? null);
      return true;
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      return false;
    } finally {
      setLoading(false);
    }
  }, [endpoints, tablePicks, t]);

  const handleTypeOverrideChange = useCallback(
    (table: string, column: string, targetType: string) => {
      setTypeOverrides((prev) => {
        const filtered = prev.filter((o) => !(o.table === table && o.column === column));
        return [...filtered, { table, column, targetType }];
      });
    },
    [],
  );

  const buildPlan = useCallback(
    async (explicitOverrides?: ColumnTypeOverride[]) => {
      setError('');
      setDeployResult(null);
      const sourcePicks = tablePicks.filter((row) => row.enabled && row.origin !== 'target-only');
      const sourceTables = enabledSourceTableNames(tablePicks);
      const targetTables = sourcePicks.map(
        (row) => row.targetName ?? row.name.split('.').at(-1) ?? row.name,
      );
      const targetOnlyTables = enabledTargetOnlyTableNames(tablePicks);
      const sourceObjects = unifiedObjects.selectedSourceObjects;
      const targetObjects = unifiedObjects.selectedTargetObjects;
      if (
        sourceTables.length === 0 &&
        targetOnlyTables.length === 0 &&
        sourceObjects.length === 0 &&
        targetObjects.length === 0
      ) {
        setError(t('schemaDiff.selectionRequired'));
        return;
      }
      if (!endpoints.validateEndpoints()) return;

      setLoading(true);
      try {
        const srcConnId = await endpoints.ensureConnected('source');
        const tgtConnId = await endpoints.ensureConnected('target');
        if (!srcConnId || !tgtConnId) return;
        const overridesToUse = explicitOverrides ?? typeOverrides;
        const tablePlanParams = {
          sourceDbSessionId: srcConnId,
          targetDbSessionId: tgtConnId,
          tableNames: sourceTables,
          targetTableNames: targetTables,
          targetOnlyTableNames: targetOnlyTables.length > 0 ? targetOnlyTables : undefined,
          sourceSchema: endpoints.sourceSchema || undefined,
          targetSchema: endpoints.targetSchema || undefined,
          allowDestructive,
          includeIndexes,
          typeOverrides: overridesToUse.length > 0 ? overridesToUse : undefined,
        };
        const next =
          sourceObjects.length > 0 || targetObjects.length > 0
            ? await schemaDiffCommands.prepareUnifiedPlan({
                ...tablePlanParams,
                sourceObjects,
                targetObjects,
              })
            : await schemaDiffCommands.preparePlan(tablePlanParams);
        setPlan(next.plan);
        setPlanMeta(next);
        setUseTransaction(dialectSupportsTransactionalDdl(next.plan.targetDialect));
        setConfirmText('');
      } catch (e) {
        setError(e instanceof Error ? e.message : String(e));
      } finally {
        setLoading(false);
      }
    },
    [
      allowDestructive,
      endpoints,
      includeIndexes,
      tablePicks,
      t,
      typeOverrides,
      unifiedObjects.selectedSourceObjects,
      unifiedObjects.selectedTargetObjects,
    ],
  );

  const handleApplyTypeOverrides = useCallback(() => {
    void buildPlan(typeOverrides);
  }, [buildPlan, typeOverrides]);

  useEffect(() => {
    if (step !== 'plan') {
      planAutoRequestedRef.current = false;
      return;
    }
    if (plan || loading || planAutoRequestedRef.current) return;
    planAutoRequestedRef.current = true;
    void buildPlan();
  }, [step, plan, loading, buildPlan]);

  const transactionRequired = Boolean(
    plan?.statements.some((statement) => statement.requiresTransaction),
  );
  const transactionEnabled = transactionRequired || useTransaction;
  /**
   * Only `Unsupported` requirements block the deploy.
   *
   * `Backfill` is the plan being safe: a NOT NULL column without a default is
   * added nullable, and the requirement asks the user to populate existing rows
   * before enforcing NOT NULL. Counting it as a blocker left the plan
   * permanently undeployable — preparing again cannot clear it because the
   * statement is already the safe one.
   */
  const blockingRequirements = (plan?.requirements ?? []).filter(
    (requirement) => requirement.kind === 'Unsupported',
  );
  const deployAllowed = Boolean(
    plan &&
      !deployResult &&
      blockingRequirements.length === 0 &&
      (!transactionRequired ||
        (transactionEnabled && dialectSupportsTransactionalDdl(plan.targetDialect))) &&
      (!requireRollback ||
        (transactionEnabled && dialectSupportsTransactionalDdl(plan.targetDialect))) &&
      canRunDeploy({
        hasDestructive: planHasDestructive(plan),
        confirmText,
        requireRollback,
        rollbackComplete: plan.rollbackCompleteness.complete,
        statementCount: plan.statements.length,
      }),
  );

  const handleDeploy = useCallback(async () => {
    if (!plan || !deployAllowed) return;
    setError('');
    setLoading(true);
    try {
      const tgtConnId = await endpoints.ensureConnected('target');
      if (!tgtConnId) return;
      const result = await schemaDiffCommands.executeDeploy({
        targetDbSessionId: tgtConnId,
        plan,
        useTransaction: transactionEnabled,
        requireRollback,
        confirmDestructive: planHasDestructive(plan) ? confirmText.trim() : undefined,
        targetDatabase: endpoints.targetDatabase || null,
        targetSchema: endpoints.targetSchema || null,
        profile: selectedSavedProfile
          ? { id: selectedSavedProfile.id, revision: selectedSavedProfile.updatedAt }
          : undefined,
        planId: planMeta?.planId,
        selectionRevision: planMeta?.selectionRevision,
      });
      setDeployResult(result);
    } catch (e) {
      if (isStalePlanError(e)) {
        setError(t('migrationJob.reprepareOnStalePlan'));
        setPlan(null);
        setDeployResult(null);
        return;
      }
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  }, [
    confirmText,
    deployAllowed,
    endpoints,
    plan,
    requireRollback,
    selectedSavedProfile,
    t,
    transactionEnabled,
    useTransaction,
  ]);

  const canNext = useMemo(() => {
    switch (step) {
      case 'endpoints':
        return Boolean(
          endpoints.sourceId &&
            endpoints.targetId &&
            endpoints.sourceDatabase &&
            endpoints.targetDatabase &&
            !endpoints.isSameEndpoint(),
        );
      case 'objects':
        return !objectsLoading;
      case 'compare':
        return diffs.length > 0 && !loading;
      case 'plan':
        return plan !== null && !loading;
      default:
        return false;
    }
  }, [
    step,
    endpoints.sourceId,
    endpoints.targetId,
    endpoints.sourceDatabase,
    endpoints.targetDatabase,
    endpoints.isSameEndpoint,
    selectedTables.length,
    objectsLoading,
    diffs.length,
    loading,
    plan,
  ]);

  const goNext = useCallback(async () => {
    const next = SCHEMA_DIFF_STEPS[stepIndex + 1];
    if (step === 'objects' && next === 'compare') {
      if (
        endpoints.isCrossDialect &&
        (unifiedObjects.selectedSourceObjects.length > 0 ||
          unifiedObjects.selectedTargetObjects.length > 0)
      ) {
        setError(t('schemaDiff.crossDialectObjectBlocked'));
        return;
      }
      if (
        selectedTables.length === 0 &&
        unifiedObjects.selectedSourceObjects.length === 0 &&
        unifiedObjects.selectedTargetObjects.length === 0
      ) {
        setError(t('schemaDiff.selectionRequired'));
        return;
      }
      if (selectedTables.length === 0) {
        setStep('plan');
        return;
      }
      const ok = await runCompare();
      if (ok) setStep('compare');
      return;
    }
    if (step === 'plan' && next === 'deploy') {
      setStep('deploy');
      return;
    }
    if (next === 'objects' && tablePicks.length === 0) {
      if (!(await loadSourceTables())) return;
    }
    if (next) setStep(next);
  }, [
    step,
    stepIndex,
    runCompare,
    tablePicks.length,
    loadSourceTables,
    endpoints.isCrossDialect,
    selectedTables.length,
    unifiedObjects.selectedSourceObjects.length,
    unifiedObjects.selectedTargetObjects.length,
    t,
  ]);

  const goBack = () => {
    const prev = SCHEMA_DIFF_STEPS[stepIndex - 1];
    if (prev) setStep(prev);
  };

  const toggleTable = (name: string) => {
    setTablePicks((prev) =>
      prev.map((row) => (row.name === name ? { ...row, enabled: !row.enabled } : row)),
    );
  };

  const toggleUnifiedObject = (side: 'source' | 'target') => (object: SchemaDiffObjectIdentity) =>
    unifiedObjects.toggle(side, object);

  const handleCopySummary = async () => {
    if (diffs.length === 0) return;
    try {
      await navigator.clipboard.writeText(diffs.map(formatSchemaDiffText).join('\n\n'));
      showClipboardFeedback('summary');
    } catch {
      setError(t('schemaDiff.clipboardFailed'));
    }
  };

  const handleCopySql = async () => {
    if (!plan) return;
    try {
      await navigator.clipboard.writeText(exportPlanSql(plan));
      showClipboardFeedback('sql');
    } catch {
      setError(t('schemaDiff.clipboardFailed'));
    }
  };

  // All hooks have run. Do not evaluate lazy-domain translations until ready.
  if (!localesReady) {
    return <LocaleDomainLoading testId="schema-diff-locale-loading" />;
  }

  const endpointsCrossDialectNote = endpoints.isCrossDialect ? (
    <span
      data-testid="schema-diff-cross-dialect-note"
      className="mt-4 inline-block max-w-full rounded border border-edge bg-surface px-2 py-1 text-xs text-fg-muted"
    >
      {t('schemaDiff.crossDialectNote')}
    </span>
  ) : undefined;

  const planActions = (
    <div className="flex flex-wrap items-center gap-2">
      {plan && (
        <Button
          variant="secondary"
          data-testid="schema-diff-copy-sql"
          onClick={() => void handleCopySql()}
        >
          <Copy className="h-4 w-4" />
          {clipboardFeedback === 'sql' ? t('common.copied') : t('common.copySql')}
        </Button>
      )}
      <Select
        className="w-36 shrink-0"
        triggerDataAttrs={{ 'data-testid': 'schema-diff-profile-select' }}
        value={savedSetups.selectedProfileId}
        title={t('schemaDiff.profileSelect')}
        placeholder={t('schemaDiff.profileSelect')}
        options={savedSetups.profiles.map((profile) => ({
          value: profile.id,
          label: profile.name,
        }))}
        onChange={savedSetups.setSelectedProfileId}
      />
      <Button
        variant="secondary"
        data-testid="schema-diff-profile-load"
        disabled={!savedSetups.selectedProfileId || loading}
        onClick={savedSetups.handleLoadProfile}
      >
        {t('schemaDiff.profileLoad')}
      </Button>
      <Button
        variant="secondary"
        data-testid="schema-diff-profile-save"
        onClick={savedSetups.openProfileSave}
      >
        {t('schemaDiff.profileSave')}
      </Button>
      <Button
        variant="ghost"
        data-testid="schema-diff-profile-delete"
        disabled={!savedSetups.selectedProfileId || loading}
        onClick={() => void savedSetups.handleDeleteProfile()}
      >
        {t('schemaDiff.profileDelete')}
      </Button>
      <Button
        variant="ghost"
        data-testid="schema-diff-export-config"
        onClick={() => void savedSetups.handleExportConfig()}
      >
        {clipboardFeedback === 'config'
          ? t('schemaDiff.configExported')
          : t('schemaDiff.exportConfig')}
      </Button>
      <Button
        variant="ghost"
        data-testid="schema-diff-import-config"
        onClick={savedSetups.openImportConfig}
      >
        {t('schemaDiff.importConfig')}
      </Button>
    </div>
  );

  return (
    <div
      className="flex h-screen min-h-0 flex-col bg-surface text-fg"
      data-testid="schema-diff-window"
      data-discovery-failure={discoveryDiagnostic || undefined}
    >
      <WindowChromeSlot
        title={t('common.schemaDiff')}
        rightContent={
          <div className="flex items-center gap-1">
            <MigrationRunHistoryDialog operation="schemaDiff" />
            <Button
              variant="secondary"
              className="h-6 w-6 !px-0"
              title={t('docs.openSchemaDiffHelp')}
              onClick={() => openDocsWindow('schemaDiff')}
            >
              <BookOpen className="h-3 w-3" />
            </Button>
          </div>
        }
      />

      <SchemaDiffWizardProgress step={step} />

      <SchemaDiffWindowJobSection
        currentJob={jobLifecycle.currentJob}
        latestApply={jobLifecycle.latestApply}
        cancelOutcome={jobLifecycle.cancelOutcome}
        verifying={jobLifecycle.verifying}
        error={jobLifecycle.error}
        targetReady={Boolean(endpoints.targetId)}
        onCancel={() => void jobLifecycle.requestCancel()}
        onVerify={(jobId) => {
          void endpoints
            .ensureConnected('target')
            .then((sessionId) => {
              if (sessionId) void jobLifecycle.verifyRecovery(jobId, sessionId);
            })
            .catch((cause) => {
              setError(cause instanceof Error ? cause.message : String(cause));
            });
        }}
      />

      <div className="flex min-h-0 flex-1 flex-col overflow-hidden">
        <div
          className={cn(
            'mx-auto flex min-h-0 w-full flex-1 flex-col px-6 py-6',
            SCHEMA_DIFF_NARROW_STEPS.includes(step) ? 'max-w-2xl overflow-auto' : 'max-w-6xl',
            step === 'deploy' && 'scrollbar-hide',
          )}
        >
          {(step === 'endpoints' || step === 'objects') && (
            <SchemaDiffSelectionSteps
              step={step}
              endpoints={endpoints}
              endpointsCrossDialectNote={endpointsCrossDialectNote}
              loading={objectsLoading}
              tablePicks={tablePicks}
              setTablePicks={setTablePicks}
              onToggleTable={toggleTable}
              unifiedObjects={unifiedObjects}
              onToggleUnifiedObject={toggleUnifiedObject}
              onClearObjectSelections={() => {
                unifiedObjects.selectAll('source', false);
                unifiedObjects.selectAll('target', false);
              }}
              onRetryObjects={() => void loadSourceTables()}
            />
          )}

          {(step === 'compare' || step === 'plan' || step === 'deploy') && (
            <SchemaDiffExecutionPanels
              step={step}
              loading={loading}
              diffs={diffs}
              selectedDiff={selectedDiff}
              selectedTables={selectedTables}
              selectedTable={selectedTable}
              onSelectTable={setSelectedTable}
              tableHasDiff={tableHasDiff}
              tableListWidth={tableListWidth}
              tableListResizeRef={tableListResizeRef}
              clipboardFeedback={clipboardFeedback}
              onCopySummary={() => void handleCopySummary()}
              plan={plan}
              planActions={planActions}
              allowDestructive={allowDestructive}
              onAllowDestructiveChange={setAllowDestructive}
              includeIndexes={includeIndexes}
              onIncludeIndexesChange={setIncludeIndexes}
              typeOverrides={typeOverrides}
              onTypeOverrideChange={handleTypeOverrideChange}
              onApplyTypeOverrides={handleApplyTypeOverrides}
              targetLabel={targetLabel}
              useTransaction={useTransaction}
              onUseTransactionChange={setUseTransaction}
              requireRollback={requireRollback}
              onRequireRollbackChange={setRequireRollback}
              confirmText={confirmText}
              onConfirmTextChange={setConfirmText}
              deployResult={deployResult}
              onRegenerate={() => void buildPlan()}
              onDeploy={() => void handleDeploy()}
            />
          )}

          {error && <CopyableError message={error} className="error-message mt-3" />}
        </div>
      </div>

      <SchemaDiffWindowNavigation
        stepIndex={stepIndex}
        loading={loading}
        step={step}
        deployAllowed={deployAllowed}
        canNext={canNext}
        onBack={goBack}
        onDeploy={() => void handleDeploy()}
        onNext={() => void goNext()}
      />

      <LimitationsDialog
        open={limitationsOpen}
        onClose={() => setLimitationsOpen(false)}
        titleKey="schemaDiff.limitations.title"
        dontShowAgainKey="schemaDiff.limitations.dontShowAgain"
        limitationKeys={SCHEMA_DIFF_LIMITATION_KEYS}
        testIdPrefix="schema-diff"
        onDismiss={setSchemaDiffLimitationsDismissed}
      />
      <SchemaDiffSavedSetupDialogs savedSetups={savedSetups} />
      <StatusBar left={<span className="truncate">{t('common.schemaDiff')}</span>} />
    </div>
  );
}
