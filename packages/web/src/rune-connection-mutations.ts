// Only translate the common Rune form to the existing authorized Server client.
// Core owns profile creation, credentials, rename and revision checks.
import {
  ApiError,
  toCounter,
  toId,
  type BackendClient,
  type ProfileDraft,
} from '@datazen/backend-client';

function invalid(): Error {
  return new Error('Invalid Rune Web connection request.');
}

function profileDraft(argument: unknown): ProfileDraft {
  if (!Array.isArray(argument) || argument.length !== 7) throw invalid();
  const [name, driverId, host, port, username, password, database] = argument;
  if (
    typeof name !== 'string' ||
    typeof driverId !== 'string' ||
    typeof host !== 'string' ||
    (port !== null && (!Number.isInteger(port) || port < 1 || port > 65535)) ||
    typeof username !== 'string' ||
    typeof password !== 'string' ||
    typeof database !== 'string'
  )
    throw invalid();
  return {
    name,
    driverId,
    initialNamespace: { database: database || null, schema: null, catalog: null, path: [] },
    publicOptions: { host, ...(port === null ? {} : { port }), ...(username ? { username } : {}) },
    ...(password ? { credentials: { password } } : {}),
  };
}

export async function probeConnection(client: BackendClient, argument: unknown): Promise<string> {
  const response = await client.probeConnection(profileDraft(argument));
  switch (response?.outcome) {
    case 'succeeded':
    case 'authenticationFailed':
    case 'timedOut':
    case 'unavailable':
    case 'cannotConnect':
      return response.outcome;
    default:
      throw new Error('The server returned an invalid connection test outcome.');
  }
}

export async function createConnection(client: BackendClient, argument: unknown): Promise<true | null> {
  const draft = profileDraft(argument);
  // A failed ticket request cannot have submitted the profile. Only the
  // actual create call has an outcome that may require reconciliation.
  const token = await client.issueSubmissionToken('createProfile', null);
  try {
    const created = await client.createConnection(draft, token);
    return created.enabled && created.driverId === draft.driverId && created.name === draft.name ? true : null;
  } catch (error) {
    if (
      !(error instanceof ApiError) ||
      ['ServiceUnavailable', 'OutcomeUnknown', 'IdempotencyExpired', 'RollbackFailed', 'CleanupFailed'].includes(error.code)
    )
      return null;
    // Explicit authorization, argument, revision, etc. refusals remain errors.
    throw error;
  }
}

export async function readCurrentConnection(client: BackendClient, argument: unknown) {
  const id = toId(argument);
  if (id === undefined) throw invalid();
  const profile = await client.getConnection(id);
  if (!profile?.enabled || profile.connectionId !== id)
    throw new Error('The selected connection is unavailable. Refresh the connection list.');
  return profile;
}

export async function loadConnectionRename(client: BackendClient, argument: unknown) {
  const profile = await readCurrentConnection(client, argument);
  const revision = toCounter(profile.configRevision);
  if (revision === undefined || !Number.isSafeInteger(revision)) throw invalid();
  return [profile.name, String(revision)];
}

export async function renameConnection(client: BackendClient, argument: unknown): Promise<boolean> {
  if (!Array.isArray(argument) || argument.length !== 3) throw invalid();
  const [rawId, rawRevision, name] = argument;
  const id = toId(rawId);
  const revision = typeof rawRevision === 'string' ? toCounter(rawRevision) : undefined;
  if (id === undefined || revision === undefined || typeof name !== 'string') throw invalid();
  const updated = await client.updateConnection(id, revision, { name });
  return updated.enabled && updated.connectionId === id && updated.name === name;
}
