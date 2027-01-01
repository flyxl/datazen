import type { DriverCommandDefinition, QueryStreamEvent } from '@datazen/backend-client';
import { useBackendClient } from '@datazen/backend-client';

export interface ExecuteDriverCommandRequest {
  /** Runtime db session id (required for session-bound commands). */
  dbSessionId?: string;
  driverType?: string;
  command: string;
  input: Record<string, unknown>;
  /** F1: optional explicit database pin — the host switches the session to
   * this logical database before executing (session-bound commands only). */
  database?: string | null;
  /** F7: optional target schema (PG-family). Rewrite-capable drivers inline
   * it as a qualified name; others ignore it. */
  schema?: string | null;
}

export interface ExecuteDriverCommandStreamRequest {
  dbSessionId: string;
  command: string;
  input: Record<string, unknown>;
  onEvent: (event: QueryStreamEvent) => void;
  /** F1: optional explicit database pin, applied before streaming. */
  database?: string | null;
  /** F7: optional target schema (PG-family), forwarded with the stream
   * request like `database`. */
  schema?: string | null;
  applyResultLimit?: boolean;
  recordHistory?: boolean;
}

export interface CommandResult {
  data: unknown;
}

/**
 * Thin re-export over the bound `BackendTransport` (§7.2 薄再导出过渡).
 *
 * Driver commands go through the bound backend transport. Streaming callbacks
 * stay adapter-owned: HTTP adapters omit them from JSON and deliver events
 * through their event stream, while an in-process adapter can call them directly.
 */
export const driverCommands = {
  getConnectionCommands: (dbSessionId: string) =>
    useBackendClient().transport.call('get_connection_commands', { dbSessionId }) as Promise<
      DriverCommandDefinition[]
    >,

  getDriverCommands: (driverType: string) =>
    useBackendClient().transport.call('get_driver_commands', { driverType }) as Promise<
      DriverCommandDefinition[]
    >,

  execute: (request: ExecuteDriverCommandRequest) =>
    useBackendClient().transport.call('execute_driver_command', {
      request,
    }) as Promise<CommandResult>,

  executeStream: async (request: ExecuteDriverCommandStreamRequest) => {
    await useBackendClient().transport.call('execute_driver_command_stream', {
      request: {
        dbSessionId: request.dbSessionId,
        command: request.command,
        input: request.input,
        database: request.database ?? null,
        schema: request.schema ?? null,
      },
      onEvent: request.onEvent,
      applyResultLimit: request.applyResultLimit,
      recordHistory: request.recordHistory,
    });
  },
};
