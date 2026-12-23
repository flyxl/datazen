import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { createRequire } from 'node:module';
import { expect, browser, $ } from '@wdio/globals';
import { invokeBackend } from '../helpers.js';

type SqliteFile = {
  exec(sql: string): void;
  prepare(sql: string): { get(): { customer_name: string } | undefined };
  close(): void;
};

type HostSettings = Record<string, unknown> & {
  theme?: unknown;
};

type McpHttpStatus = {
  running: boolean;
  enabled: boolean;
  port?: number | null;
  token?: string;
};

type McpEnvelope = {
  result?: {
    isError?: boolean;
    content?: Array<{ text?: string }>;
  };
  error?: { message?: string };
};

type McpReply = {
  message: McpEnvelope;
  sessionId?: string;
};

const Sqlite = createRequire(import.meta.url)('better-sqlite3') as new (file: string) => SqliteFile;
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'datazen-r01-approval-dark-'));
const databasePath = path.join(root, 'customers.sqlite');
const connectionId = `r01-approval-${Date.now().toString(36)}`;
const connectionName = `R01 approval ${Date.now().toString(36)}`;
const sql = "UPDATE customers SET customer_name='cancelled-write' WHERE id=1";
let mcpPort = 0;
let mcpToken = '';
let mcpSessionId: string | undefined;
let rpcId = 0;

describe('R01 MCP approval Dark keyboard interaction', () => {
  let originalSettings: HostSettings | undefined;
  let pendingCall: Promise<McpEnvelope> | undefined;

  before(async () => {
    originalSettings = await invokeBackend<HostSettings>('get_host_settings');
    await invokeBackend('mcp_http_disable').catch(() => undefined);
    const currentTheme =
      typeof originalSettings.theme === 'object' && originalSettings.theme !== null
        ? (originalSettings.theme as Record<string, unknown>)
        : {};
    await invokeBackend('save_host_settings', {
      settings: {
        ...originalSettings,
        language: 'en',
        theme: { ...currentTheme, mode: 'dark', packId: null },
        mcpServerEnabled: false,
        mcpHttpEnabled: false,
        mcpHttpPort: 0,
        mcpPermissionMode: 'safe_write',
        mcpAllowedConnectionIds: [connectionId],
        mcpAllowedDatabases: [databasePath],
        mcpAllowedNamespaces: [],
        mcpDisabledTools: [],
      },
    });

    const fixture = new Sqlite(databasePath);
    try {
      fixture.exec(
        "CREATE TABLE customers (id INTEGER PRIMARY KEY, customer_name TEXT NOT NULL); INSERT INTO customers VALUES (1, 'fixture-ada'), (2, 'fixture-lin');",
      );
    } finally {
      fixture.close();
    }
    await invokeBackend('save_connection', {
      config: {
        id: connectionId,
        name: connectionName,
        databaseType: 'sqlite',
        host: '',
        port: 0,
        username: '',
        password: '',
        database: databasePath,
        group: 'E2E',
        sslMode: 'disable',
        readOnly: false,
      },
    });
    await browser.refresh();
    await $('[data-testid="workspace-nav-databases"]').waitForDisplayed({ timeout: 15000 });

    const tokenStatus = await invokeBackend<McpHttpStatus>('mcp_http_regenerate_token');
    mcpToken = tokenStatus.token ?? '';
    if (!mcpToken) throw new Error('MCP HTTP did not return its one-time test token');
    const httpStatus = await invokeBackend<McpHttpStatus>('mcp_http_enable', { port: 0 });
    if (!httpStatus.running || !httpStatus.port) {
      throw new Error('MCP HTTP did not start on an isolated loopback port');
    }
    mcpPort = httpStatus.port;
    const initialized = await mcpRequest(mcpPort, mcpToken, 'initialize', {
      protocolVersion: '2025-06-18',
      capabilities: {},
      clientInfo: { name: 'datazen-r01-headless', version: '1' },
    });
    mcpSessionId = initialized.sessionId;
    if (!mcpSessionId) throw new Error('MCP initialize did not create a session');
  });

  after(async () => {
    await invokeBackend('mcp_cancel_all_approvals').catch(() => undefined);
    if (pendingCall) await pendingCall.catch(() => undefined);
    await invokeBackend('mcp_http_disable').catch(() => undefined);
    await invokeBackend('delete_connection', { id: connectionId }).catch(() => undefined);
    if (originalSettings) {
      await invokeBackend('save_host_settings', { settings: originalSettings }).catch(
        () => undefined,
      );
    }
    await browser.refresh().catch(() => undefined);
    fs.rmSync(root, { recursive: true, force: true });
  });

  it('traps Tab, cancels the live request with Escape, and restores the opener focus', async () => {
    const opener = await $('[data-testid="workspace-nav-databases"]');
    await browser.execute(() => {
      document.querySelector<HTMLElement>('[data-testid="workspace-nav-databases"]')?.focus();
    });
    expect(await opener.isFocused()).toBe(true);

    pendingCall = mcpRequest(
      mcpPort,
      mcpToken,
      'tools/call',
      { name: 'query', arguments: { connection_id: connectionId, sql } },
      mcpSessionId,
    ).then((reply) => reply.message);
    await $('[data-testid="mcp-approval-host-approval"]').waitForDisplayed({ timeout: 10000 });
    await browser.waitUntil(
      async () =>
        browser.execute(
          () =>
            (document.activeElement as HTMLElement | null)?.dataset.testid ===
            'mcp-approval-host-deny',
        ),
      { timeout: 5000, timeoutMsg: 'MCP approval did not focus its initial Deny action' },
    );
    const sqlPreview = await browser.execute(
      () =>
        Array.from(document.querySelectorAll('[data-testid="mcp-approval-host-approval"] pre'))
          .map((element) => element.textContent ?? '')
          .find((text) => text.includes('UPDATE customers')) ?? '',
    );
    expect(sqlPreview).toContain(sql);

    await browser.execute(() => {
      document.querySelector<HTMLButtonElement>('[data-testid="mcp-approval-host-stop"]')?.focus();
    });
    await dispatchKey('Tab', true);
    expect(await activeTestId()).toBe('mcp-approval-host-allow-once');
    await dispatchKey('Tab');
    expect(await activeTestId()).toBe('mcp-approval-host-stop');

    await dispatchKey('Escape');
    await $('[data-testid="mcp-approval-host-approval"]').waitForExist({
      reverse: true,
      timeout: 5000,
    });
    await browser.waitUntil(() => opener.isFocused(), {
      timeout: 5000,
      timeoutMsg: 'MCP approval did not restore focus to the triggering navigation item',
    });

    const response = await pendingCall;
    expect(Boolean(response.error) || response.result?.isError === true).toBe(true);
    const responseMessage = response.error?.message ?? response.result?.content?.[0]?.text ?? '';
    expect(responseMessage.toLowerCase()).toContain('cancelled');
    expect(customerName()).toBe('fixture-ada');
  });
});

async function mcpRequest(
  port: number,
  token: string,
  method: string,
  params: Record<string, unknown>,
  sessionId?: string,
): Promise<McpReply> {
  if (port <= 0 || token.length === 0) throw new Error('MCP loopback fixture is unavailable');
  const headers: Record<string, string> = {
    Accept: 'application/json, text/event-stream',
    'Content-Type': 'application/json',
    'MCP-Protocol-Version': '2025-06-18',
    Authorization: `Bearer ${token}`,
  };
  if (sessionId) headers['Mcp-Session-Id'] = sessionId;
  const response = await fetch(`http://127.0.0.1:${port}/mcp`, {
    method: 'POST',
    headers,
    body: JSON.stringify({ jsonrpc: '2.0', id: ++rpcId, method, params }),
  });
  if (!response.ok) throw new Error(`MCP loopback request failed with HTTP ${response.status}`);
  const responseSessionId = response.headers.get('Mcp-Session-Id') ?? sessionId;
  const contentType = response.headers.get('Content-Type') ?? '';
  if (contentType.includes('application/json')) {
    return {
      message: (await response.json()) as McpEnvelope,
      sessionId: responseSessionId ?? undefined,
    };
  }

  const body = await response.text();
  for (const frame of body.split(/\r?\n\r?\n/)) {
    const data = frame
      .split(/\r?\n/)
      .filter((line) => line.startsWith('data:'))
      .map((line) => line.slice('data:'.length).trimStart())
      .join('\n')
      .trim();
    if (data.length > 0) {
      return {
        message: JSON.parse(data) as McpEnvelope,
        sessionId: responseSessionId ?? undefined,
      };
    }
  }
  throw new Error('MCP SSE response did not contain a JSON-RPC message');
}

async function activeTestId(): Promise<string | null> {
  return browser.execute(
    () => (document.activeElement as HTMLElement | null)?.dataset.testid ?? null,
  );
}

async function dispatchKey(key: string, shiftKey = false): Promise<void> {
  await browser.execute(
    (pressedKey: string, withShift: boolean) => {
      document.activeElement?.dispatchEvent(
        new KeyboardEvent('keydown', {
          key: pressedKey,
          shiftKey: withShift,
          bubbles: true,
          cancelable: true,
        }),
      );
    },
    key,
    shiftKey,
  );
}

function customerName(): string | undefined {
  const fixture = new Sqlite(databasePath);
  try {
    return fixture.prepare('SELECT customer_name FROM customers WHERE id = 1').get()?.customer_name;
  } finally {
    fixture.close();
  }
}
