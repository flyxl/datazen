import type { SessionView, StatementResult } from '@datazen/backend-client';
import { sameHandle } from './counters';

type ResultBindingState = Pick<StatementResult, 'source' | 'runtimeBinding' | 'provenance'>;

function normalizedNamespaceValue(value: string | null): string | null {
  return value === '' ? null : value;
}

function sameWriteTarget(left: StatementResult['source'], right: SessionView): boolean {
  if (
    !left ||
    left.context.confidence !== 'confirmed' ||
    right.observedContext.confidence !== 'confirmed'
  )
    return false;
  const before = left.context;
  const current = right.observedContext;
  const a = before.namespace;
  const b = current.namespace;
  return (
    normalizedNamespaceValue(a.database) === normalizedNamespaceValue(b.database) &&
    normalizedNamespaceValue(a.catalog) === normalizedNamespaceValue(b.catalog) &&
    normalizedNamespaceValue(a.schema) === normalizedNamespaceValue(b.schema) &&
    a.path.length === b.path.length &&
    a.path.every((part, index) => part === b.path[index]) &&
    normalizedNamespaceValue(before.effectiveIdentity) ===
      normalizedNamespaceValue(current.effectiveIdentity)
  );
}

/** Whether a retained writable result still belongs to the live editor session. */
export function resultBindingMatchesSession(
  result: ResultBindingState,
  session: SessionView,
): boolean {
  const binding = result.runtimeBinding;
  const source = result.source;
  const provenance = result.provenance;
  if (
    !binding ||
    !source ||
    !source.relation ||
    !provenance ||
    (session.state !== 'ready' && session.state !== 'executing') ||
    session.attachmentState !== 'attached'
  ) {
    return false;
  }
  return (
    sameHandle(binding.handle, session.handle) &&
    binding.executionId === source.executionId &&
    source.relation.connectionId === session.connectionId &&
    String(provenance.configRevision) === String(session.configRevision) &&
    sameWriteTarget(source, session)
  );
}
