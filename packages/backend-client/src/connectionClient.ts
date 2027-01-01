/**
 * The Connection domain client (form-split F3).
 *
 * The connection profile CRUD: list, create, update, disable. It is the F4
 * demonstration domain for the reserved kernel commands
 * (`platform_create/update/disable_profile`) — until the frontend switches
 * onto them, this client delegates to the map keys exactly as the facade
 * always did, and the desktop transport maps them to whatever command name
 * the host registers today.
 */

import type { BackendGuard } from './guard';
import type { BackendTransport } from './transport';
import type {
  Id,
  ProfileDraft,
  ProfilePatch,
  ProfileView,
  SubmitRequest,
  SubmissionToken,
} from './types';

/** The Connection slice of `MethodMap`. */
export interface ConnectionMethodMap {
  listConnections: { request: undefined; response: readonly ProfileView[] };
  getConnection: { request: { connectionId: Id }; response: ProfileView };
  listConnectionDrivers: { request: undefined; response: Readonly<Record<string, number | null>> };
  /** Completed physical observation, never a session or saved profile. */
  probeConnection: {
    request: ProfileDraft;
    response: { outcome: 'succeeded' | 'authenticationFailed' | 'timedOut' | 'unavailable' | 'cannotConnect' };
  };
  createConnection: { request: ProfileDraft & SubmitRequest; response: ProfileView };
  updateConnection: {
    request: {
      connectionId: string;
      expectedRevision: number;
      patch: ProfilePatch;
      submissionToken?: SubmissionToken;
    };
    response: ProfileView;
  };
  disableConnection: {
    request: { connectionId: string; expectedRevision: number; submissionToken?: SubmissionToken };
    response: ProfileView;
  };
}

/** The Connection domain client surface. */
export interface ConnectionClient {
  listConnections(): Promise<readonly ProfileView[]>;
  getConnection(connectionId: Id): Promise<ProfileView>;
  /** Real directly provisionable driver IDs and optional default ports. */
  listConnectionDrivers(): Promise<Readonly<Record<string, number | null>>>;
  probeConnection(draft: ProfileDraft): Promise<ConnectionMethodMap['probeConnection']['response']>;
  createConnection(draft: ProfileDraft, submissionToken: SubmissionToken): Promise<ProfileView>;
  updateConnection(
    connectionId: Id,
    expectedRevision: number,
    patch: ProfilePatch,
    submissionToken?: SubmissionToken,
  ): Promise<ProfileView>;
  disableConnection(
    connectionId: Id,
    expectedRevision: number,
    submissionToken?: SubmissionToken,
  ): Promise<ProfileView>;
}

/** Build the Connection domain client over a transport. */
export function createConnectionMethods(
  transport: BackendTransport,
  guard: BackendGuard,
): ConnectionClient {
  async function configSubmission(
    connectionId: Id,
    token?: SubmissionToken,
  ): Promise<{ submissionToken?: SubmissionToken }> {
    if (!token && transport.requiresProfileSubmissionToken) {
      token = await guard('issueSubmissionToken', () =>
        transport.call('issueSubmissionToken', { operation: 'createProfile', handle: null, connectionId }),
      );
    }
    return token === undefined ? {} : { submissionToken: token };
  }
  return {
    listConnections: () =>
      guard('listConnections', () => transport.call('listConnections', undefined)),
    getConnection: (connectionId) =>
      guard('getConnection', () => transport.call('getConnection', { connectionId })),
    listConnectionDrivers: () =>
      guard('listConnectionDrivers', () => transport.call('listConnectionDrivers', undefined)),

    probeConnection: (draft) =>
      guard('probeConnection', () => transport.call('probeConnection', draft)),
    createConnection: (draft, submissionToken) =>
      guard('createConnection', () =>
        transport.call('createConnection', { ...draft, submissionToken }),
      ),

    updateConnection: (connectionId, expectedRevision, patch, submissionToken) =>
      guard('updateConnection', async () =>
        transport.call('updateConnection', {
          connectionId,
          expectedRevision,
          patch,
          ...(await configSubmission(connectionId, submissionToken)),
        }),
      ),

    disableConnection: (connectionId, expectedRevision, submissionToken) =>
      guard('disableConnection', async () =>
        transport.call('disableConnection', {
          connectionId,
          expectedRevision,
          ...(await configSubmission(connectionId, submissionToken)),
        }),
      ),
  };
}

/** Compile-time: every Connection map key is served by this domain client. */
type Assert<T extends true> = T;
export type ConnectionClientCoversMap = Assert<
  keyof ConnectionMethodMap extends keyof ConnectionClient ? true : false
>;
