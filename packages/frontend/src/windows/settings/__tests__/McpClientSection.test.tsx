import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { McpClientSection } from '../McpClientSection';
import { useAiStore } from '../../../stores/aiStore';
import { useSettingsStore } from '../../../stores/settingsStore';
import type { McpServerConfig } from '../../../types';

vi.mock('../../../hooks/useLocaleDomains', () => ({ useLocaleDomains: () => true }));
vi.mock('../../../hooks/useI18n', () => ({ useI18n: () => ({ t: (key: string) => key }) }));

afterEach(cleanup);

describe('McpClientSection help', () => {
  beforeEach(() => {
    useSettingsStore.setState((state) => ({
      settings: { ...state.settings, mcpClientServers: [] },
    }));
    useAiStore.setState({
      mcpServers: [],
      mcpTools: [],
      mcpError: null,
      mcpServerErrors: {},
      mcpConnecting: false,
      loadMcpServers: vi.fn().mockResolvedValue(undefined),
      loadMcpTools: vi.fn().mockResolvedValue(undefined),
    });
  });

  it('moves the section description into help without hiding empty states or errors', () => {
    useAiStore.setState({ mcpError: 'Connection unavailable' });
    render(<McpClientSection />);

    expect(screen.queryByText('mcpClient.description')).not.toBeInTheDocument();
    expect(screen.getByText('mcpClient.noSavedConfigs')).toBeInTheDocument();
    expect(screen.getByText('mcpClient.noServers')).toBeInTheDocument();
    expect(screen.getByText('Connection unavailable')).toBeInTheDocument();
    fireEvent.focus(screen.getByRole('button', { name: 'mcpClient.title' }));
    expect(screen.getByRole('tooltip')).toHaveTextContent('mcpClient.description');
  });

  it('shows tool descriptions beside tool names as help and keeps qualified names visible', () => {
    useAiStore.setState({
      mcpServers: [{ serverId: 'demo', serverName: 'Demo server', toolsCount: 2 }],
      mcpTools: [
        {
          serverId: 'demo',
          serverName: 'Demo server',
          toolName: 'query',
          qualifiedName: 'mcp__demo__query',
          description: 'Query available records.',
          inputSchema: {},
        },
        {
          serverId: 'demo',
          serverName: 'Demo server',
          toolName: 'ping',
          qualifiedName: 'mcp__demo__ping',
          inputSchema: {},
        },
      ],
    });
    render(<McpClientSection />);
    const expand = screen.getByRole('button', { name: /Demo server/ });
    fireEvent.click(expand);

    expect(screen.getByText('mcp__demo__query')).toBeInTheDocument();
    expect(screen.getByText('mcp__demo__ping')).toBeInTheDocument();
    expect(screen.queryByText('Query available records.')).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'ping' })).not.toBeInTheDocument();
    const help = screen.getByRole('button', { name: 'query' });
    expect(help.parentElement).toHaveTextContent('query');
    expect(help.closest('label')).toBeNull();
    expect(help.parentElement?.closest('button')).toBeNull();
    fireEvent.focus(help);
    expect(screen.getByRole('tooltip')).toHaveTextContent('Query available records.');
    fireEvent.click(help);
    expect(expand).toHaveAttribute('aria-expanded', 'true');
    fireEvent.keyDown(document, { key: 'Escape' });
    expect(screen.queryByRole('tooltip')).not.toBeInTheDocument();
  });

  it('saves, disables, connects, lists tools, disconnects and exposes a failed reconnect', async () => {
    let connectAttempts = 0;
    const saveMcpClientServers = vi.fn(async (configs: McpServerConfig[]) => {
      useSettingsStore.setState((state) => ({
        settings: { ...state.settings, mcpClientServers: configs },
      }));
    });
    const connectMcpServer = vi.fn(async (serverId: string) => {
      connectAttempts += 1;
      if (connectAttempts === 1) {
        useAiStore.setState({
          mcpServers: [{ serverId, serverName: 'Fixture server', toolsCount: 1 }],
          mcpTools: [
            {
              serverId,
              serverName: 'Fixture server',
              toolName: 'fixture_echo',
              qualifiedName: 'mcp/fixture/fixture_echo',
              description: 'Synthetic local tool',
              inputSchema: {},
            },
          ],
        });
      } else {
        useAiStore.setState({
          mcpServerErrors: { [serverId]: 'synthetic isolated failure' },
        });
      }
    });
    const disconnectMcpServer = vi.fn(async () => {
      useAiStore.setState({ mcpServers: [], mcpTools: [] });
    });
    useAiStore.setState({
      connectMcpServer,
      disconnectMcpServer,
      saveMcpClientServers,
    });

    render(<McpClientSection />);
    fireEvent.click(screen.getByTestId('mcp-add-server'));
    fireEvent.change(screen.getByTestId('mcp-server-id'), { target: { value: 'fixture' } });
    fireEvent.change(screen.getByTestId('mcp-server-name'), {
      target: { value: 'Fixture server' },
    });
    fireEvent.change(screen.getByTestId('mcp-server-command-input'), {
      target: { value: '/usr/bin/python3' },
    });
    fireEvent.click(screen.getByTestId('mcp-save'));

    await waitFor(() => expect(saveMcpClientServers).toHaveBeenCalledTimes(1));
    expect(saveMcpClientServers).toHaveBeenCalledWith([
      expect.objectContaining({
        id: 'fixture',
        name: 'Fixture server',
        transport: 'stdio',
        command: '/usr/bin/python3',
        args: [],
        env: {},
        enabled: true,
      }),
    ]);

    fireEvent.click(screen.getByRole('switch', { name: 'mcpClient.enabled' }));
    await waitFor(() => {
      expect(screen.queryByRole('button', { name: 'mcpClient.connect' })).not.toBeInTheDocument();
    });
    fireEvent.click(screen.getByRole('switch', { name: 'mcpClient.enabled' }));
    fireEvent.click(screen.getByRole('button', { name: 'mcpClient.connect' }));
    await waitFor(() => {
      expect(screen.getByRole('button', { name: /Fixture server/ })).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: /Fixture server/ }));
    expect(screen.getByText('mcp/fixture/fixture_echo')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'mcpClient.disconnect' }));
    await waitFor(() => expect(screen.getByText('mcpClient.noServers')).toBeInTheDocument());

    fireEvent.click(screen.getByRole('button', { name: 'mcpClient.connect' }));
    await waitFor(() => expect(screen.getByText('mcpClient.connectFailed')).toBeInTheDocument());
    expect(screen.getByRole('button', { name: 'mcpClient.reconnect' })).toBeInTheDocument();
  });
});
