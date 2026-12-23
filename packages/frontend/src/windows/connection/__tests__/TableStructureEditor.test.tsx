import { describe, expect, it, vi, beforeEach, afterEach } from 'vitest';
import { render, waitFor, cleanup, screen, fireEvent } from '@testing-library/react';
import { TableStructureEditor } from '../TableStructureEditor';
import { invalidateSchemaCache } from '../../../lib/schemaCache';
import { useSchemaStore } from '../../../stores/schemaStore';
import { createEmptyConnectionSchema } from '../../../stores/schemaStoreState';

// The mount effect lists `t` in its deps — a fresh function per render would
// retrigger it endlessly, so the mock must return a stable reference.
const stableT = (key: string) => key;
vi.mock('../../../hooks/useI18n', () => ({
  useI18n: () => ({ t: stableT }),
}));

const {
  mockPlanTableStructureChanges,
  mockExecuteTargetCommand,
  mockGetTableSchema,
  mockGetStructureCapabilities,
  mockConfirmApply,
  mockExportTableStructureToFile,
  indexView,
} = vi.hoisted(() => ({
  mockPlanTableStructureChanges: vi.fn().mockResolvedValue({ statements: [] }),
  mockExecuteTargetCommand: vi.fn().mockResolvedValue({}),
  mockGetTableSchema: vi.fn().mockResolvedValue(null),
  mockGetStructureCapabilities: vi.fn().mockResolvedValue({ createTable: true }),
  mockConfirmApply: vi.fn().mockResolvedValue(true),
  mockExportTableStructureToFile: vi.fn().mockResolvedValue('ok'),
  indexView: { real: false },
}));

vi.mock('../../../lib/schemaCache', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../../../lib/schemaCache')>()),
  getCachedTableSchema: (...args: unknown[]) => mockGetTableSchema(...args),
}));

vi.mock('../../../commands/structure', () => ({
  structureCommands: {
    getStructureCapabilities: (...args: unknown[]) => mockGetStructureCapabilities(...args),
    planTableStructureChanges: (...args: unknown[]) => mockPlanTableStructureChanges(...args),
  },
}));

vi.mock('../../../lib/session/targetCommand', () => ({
  executeTargetCommand: (...args: unknown[]) => mockExecuteTargetCommand(...args),
  metadataTarget: (...args: unknown[]) => ({ targetArgs: args }),
}));

vi.mock('../../../hooks/useConfirmDialog', () => ({
  useConfirmDialog: () => [mockConfirmApply, null],
}));

vi.mock('../../../lib/exportTableStructure', () => ({
  exportTableStructureToFile: (...args: unknown[]) => mockExportTableStructureToFile(...args),
}));

vi.mock('../../../lib/databaseTypes', () => ({
  DB_REGISTRY: {
    postgresql: {
      supportsSQL: true,
      structureEditor: {
        enabled: true,
        defaultColumnType: 'text',
        indexMethods: ['btree', 'hash'],
        columnTypes: [{ value: 'text', label: 'text' }],
        fields: {},
      },
    },
    kiwi: {
      supportsSQL: true,
      exportScope: 'none',
      structureEditor: {
        enabled: true,
        defaultColumnType: 'text',
        indexMethods: ['btree'],
        columnTypes: [{ value: 'text', label: 'text' }],
        fields: {},
      },
    },
    // supportsSQL but no structure editor config → unsupported branch.
    sqlite: {
      supportsSQL: true,
    },
  },
}));

vi.mock('../structure/StructureColumnTable', () => ({
  StructureColumnTable: (props: {
    onUpdate: (id: string, patch: Record<string, unknown>) => void;
    onRemove: (id: string) => void;
    onDragStart: (idx: number) => void;
    onDragOver: (e: unknown, targetIdx: number) => void;
    onDragEnd: () => void;
  }) => (
    <div data-testid="column-table">
      <button
        type="button"
        data-testid="col-update"
        onClick={() => props.onUpdate('c1', { name: 'title' })}
      >
        col-update
      </button>
      <button type="button" data-testid="col-remove" onClick={() => props.onRemove('c1')}>
        col-remove
      </button>
      <button type="button" data-testid="col-dragstart" onClick={() => props.onDragStart(0)}>
        col-dragstart
      </button>
      <button
        type="button"
        data-testid="col-dragover"
        onClick={() => props.onDragOver({ preventDefault: () => undefined } as never, 1)}
      >
        col-dragover
      </button>
      <button type="button" data-testid="col-dragend" onClick={() => props.onDragEnd()}>
        col-dragend
      </button>
    </div>
  ),
}));

vi.mock('../structure/StructureIndexTable', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../structure/StructureIndexTable')>();
  return {
    StructureIndexTable: (props: Parameters<typeof actual.StructureIndexTable>[0]) =>
      indexView.real ? (
        <actual.StructureIndexTable {...props} />
      ) : (
        <div data-testid="index-table">
          <button
            type="button"
            data-testid="idx-update"
            onClick={() => props.onUpdate('i1', { name: 'idx_a' })}
          >
            idx-update
          </button>
          <button type="button" data-testid="idx-remove" onClick={() => props.onRemove('i1')}>
            idx-remove
          </button>
        </div>
      ),
    suggestedIndexName: actual.suggestedIndexName,
  };
});

vi.mock('../structure/StructurePlanPreview', () => ({
  StructurePlanPreview: (props: { onClose: () => void }) => (
    <div data-testid="plan-preview">
      <button type="button" data-testid="plan-close" onClick={props.onClose}>
        close
      </button>
    </div>
  ),
}));

beforeEach(() => {
  vi.clearAllMocks();
  indexView.real = false;
  useSchemaStore.setState({ schemas: new Map() });
  mockPlanTableStructureChanges.mockResolvedValue({ statements: [] });
  mockExecuteTargetCommand.mockResolvedValue({});
  mockGetTableSchema.mockResolvedValue(null);
  mockGetStructureCapabilities.mockResolvedValue({ createTable: true });
  mockConfirmApply.mockResolvedValue(true);
  mockExportTableStructureToFile.mockResolvedValue('ok');
});

afterEach(cleanup);

function baseProps(mode: 'create' | 'alter', overrides?: Record<string, unknown>) {
  return {
    dbSessionId: 'conn-1',
    connectionId: 'connection-1',
    databaseType: 'postgresql' as const,
    database: 'db_b',
    mode,
    tableName: mode === 'alter' ? 'users' : undefined,
    onSuccess: vi.fn(),
    onCancel: vi.fn(),
    ...overrides,
  };
}

async function mountAndLoad(props: Record<string, unknown>) {
  render(<TableStructureEditor {...baseProps('create' as const)} {...props} />);
  await waitFor(() => {
    expect(screen.getByTestId('column-table')).toBeInTheDocument();
  });
}

function fillTableName(name: string) {
  fireEvent.change(screen.getByPlaceholderText('new_table'), { target: { value: name } });
}

/** Alter-mode TableSchema fixture matching the camelCase TS shape. */
const ALTER_SCHEMA = {
  table_name: 'users',
  columns: [
    {
      name: 'id',
      dataType: 'integer',
      nullable: false,
      defaultValue: null,
      comment: null,
      isAutoIncrement: false,
    },
  ],
  primaryKeys: ['id'],
  indexes: [],
};

describe('TableStructureEditor mount (no use_database IPC)', () => {
  it('renders without a session database switch when database prop is set', async () => {
    await mountAndLoad({});

    // The useDatabase-on-mount behavior was removed; the editor must come up
    // directly (queries pin the database explicitly instead).
    expect(screen.getByTestId('column-table')).toBeInTheDocument();
  });
});

describe('TableStructureEditor targets the panel database', () => {
  it.each([
    { schema: 'panel_schema', targetSchemas: ['target_schema'], expected: 'panel_schema' },
    { schema: null, targetSchemas: ['target_schema'], expected: 'target_schema' },
    { schema: null, targetSchemas: [], expected: null },
    { schema: null, targetSchemas: ['first_schema', 'second_schema'], expected: null },
  ])(
    'keeps the database-qualified relation schema ($expected, $targetSchemas)',
    async ({ schema, targetSchemas, expected }) => {
      useSchemaStore.setState({
        schemas: new Map([
          [
            'conn-1',
            {
              ...createEmptyConnectionSchema(),
              currentDatabase: 'db_a',
              tables: [{ name: 'users', schema: 'active_schema', tableType: 'table' }],
              tableCatalogs: {
                db_b: targetSchemas.map((schema) => ({
                  name: 'users',
                  schema,
                  tableType: 'table' as const,
                })),
              },
            },
          ],
        ]),
      });
      mockGetTableSchema.mockResolvedValue(ALTER_SCHEMA);
      await mountAndLoad(baseProps('alter', { schema }));
      expect(mockGetStructureCapabilities).toHaveBeenCalledWith(
        'conn-1',
        'db_b',
        expected,
        'connection-1',
      );
      expect(mockGetTableSchema).toHaveBeenCalledWith(
        'conn-1',
        'users',
        'db_b',
        expected,
        'connection-1',
      );
      fireEvent.click(screen.getByRole('button', { name: 'structEditor.previewSQL' }));
      await waitFor(() =>
        expect(mockPlanTableStructureChanges).toHaveBeenCalledWith(
          'conn-1',
          expect.objectContaining({ table: 'users', schema: expected }),
          'db_b',
          'connection-1',
        ),
      );
    },
  );

  it('previews DDL against the target database', async () => {
    await mountAndLoad({});
    fillTableName('t_f1');

    fireEvent.click(screen.getByRole('button', { name: 'structEditor.previewSQL' }));

    await waitFor(() => {
      expect(mockPlanTableStructureChanges).toHaveBeenCalledTimes(1);
    });
    expect(mockPlanTableStructureChanges).toHaveBeenCalledWith(
      'conn-1',
      expect.objectContaining({ table: 't_f1' }),
      'db_b',
      'connection-1',
    );
  });

  it('executes DDL against the target database and succeeds', async () => {
    mockPlanTableStructureChanges.mockResolvedValue({
      statements: [
        {
          sql: 'CREATE TABLE "t_f1" ("id" integer NOT NULL)',
          summary: 'create table',
          risk: 'additive',
        },
      ],
    });
    const onSuccess = vi.fn();
    await mountAndLoad({ onSuccess });
    fillTableName('t_f1');

    fireEvent.click(screen.getByRole('button', { name: 'structEditor.createTable' }));

    await waitFor(() => {
      expect(onSuccess).toHaveBeenCalled();
    });
    expect(mockPlanTableStructureChanges).toHaveBeenCalledWith(
      'conn-1',
      expect.objectContaining({ table: 't_f1' }),
      'db_b',
      'connection-1',
    );
    expect(mockExecuteTargetCommand).toHaveBeenCalledWith(
      { targetArgs: ['conn-1', 'db_b', null, undefined, 'connection-1'] },
      {
        command: 'query',
        input: { sql: 'CREATE TABLE "t_f1" ("id" integer NOT NULL)' },
      },
      'completion',
    );
    expect(mockExecuteTargetCommand).not.toHaveBeenCalledWith(
      expect.anything(),
      expect.objectContaining({ command: 'refresh_schema_metadata' }),
    );
  });

  it('previews and submits a hash index in the same schema as the new table', async () => {
    indexView.real = true;
    mockGetStructureCapabilities.mockResolvedValue({
      createTable: true,
      createIndex: true,
      indexType: true,
      indexMethods: ['btree', 'hash'],
    });
    const statements = [
      {
        sql: 'CREATE TABLE "reviewed"."notes" ("id" integer PRIMARY KEY)',
        summary: 'table',
        risk: 'additive',
      },
      {
        sql: 'CREATE INDEX "notes_id_hash" ON "reviewed"."notes" USING hash ("id")',
        summary: 'index',
        risk: 'additive',
      },
    ];
    mockPlanTableStructureChanges.mockResolvedValue({ statements });
    const onSuccess = vi.fn();
    await mountAndLoad({ schema: 'reviewed', onSuccess });
    fillTableName('notes');

    fireEvent.click(screen.getByRole('button', { name: 'structEditor.addIndex' }));
    fireEvent.click(screen.getByRole('button', { name: 'indexes.addColumn' }));
    fireEvent.mouseDown(screen.getByRole('option', { name: 'id' }));
    fireEvent.click(screen.getByRole('button', { name: 'indexes.indexType' }));
    fireEvent.mouseDown(screen.getByRole('option', { name: 'hash' }));
    fireEvent.change(screen.getByRole('textbox', { name: 'indexes.indexName' }), {
      target: { value: 'notes_id_hash' },
    });

    fireEvent.click(screen.getByRole('button', { name: 'structEditor.previewSQL' }));
    await waitFor(() => expect(screen.getByTestId('plan-preview')).toBeInTheDocument());
    expect(mockPlanTableStructureChanges).toHaveBeenCalledWith(
      'conn-1',
      expect.objectContaining({
        table: 'notes',
        schema: 'reviewed',
        currentIndexes: [
          expect.objectContaining({ name: 'notes_id_hash', columns: ['id'], indexType: 'hash' }),
        ],
      }),
      'db_b',
      'connection-1',
    );
    expect(mockExecuteTargetCommand).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole('button', { name: 'structEditor.createTable' }));
    await waitFor(() => expect(onSuccess).toHaveBeenCalledOnce());
    for (const [index, statement] of statements.entries()) {
      expect(mockExecuteTargetCommand).toHaveBeenNthCalledWith(
        index + 1,
        { targetArgs: ['conn-1', 'db_b', 'reviewed', undefined, 'connection-1'] },
        { command: 'query', input: { sql: statement.sql } },
        'completion',
      );
    }
  });

  it('passes null when no target database is set', async () => {
    await mountAndLoad({ database: null });
    fillTableName('t_f1');

    fireEvent.click(screen.getByRole('button', { name: 'structEditor.previewSQL' }));

    await waitFor(() => {
      expect(mockPlanTableStructureChanges).toHaveBeenCalledTimes(1);
    });
    expect(mockPlanTableStructureChanges).toHaveBeenCalledWith(
      'conn-1',
      expect.objectContaining({ table: 't_f1' }),
      null,
      'connection-1',
    );
  });
});

describe('TableStructureEditor branches', () => {
  beforeEach(() => {
    invalidateSchemaCache();
  });

  it('shows the unsupported view when the driver has no SQL support', async () => {
    render(<TableStructureEditor {...baseProps('create')} databaseType={'mysql' as never} />);
    await waitFor(() => {
      expect(screen.getByText('structEditor.notSupported')).toBeInTheDocument();
    });
  });

  it('shows the unsupported view when structure editing is not configured', async () => {
    render(<TableStructureEditor {...baseProps('create')} databaseType="sqlite" />);
    await waitFor(() => {
      expect(screen.getByText('structEditor.notSupported')).toBeInTheDocument();
    });
  });

  it('loads an alter draft from the current table schema', async () => {
    mockGetTableSchema.mockResolvedValue(ALTER_SCHEMA);
    await mountAndLoad({ mode: 'alter', tableName: 'users' });

    expect(mockGetTableSchema).toHaveBeenCalledWith(
      'conn-1',
      'users',
      'db_b',
      null,
      'connection-1',
    );
    expect(screen.getByTestId('column-table')).toBeInTheDocument();
    expect(mockGetStructureCapabilities).toHaveBeenCalledWith(
      'conn-1',
      'db_b',
      null,
      'connection-1',
    );
  });

  it('surfaces schema-load failures in alter mode', async () => {
    mockGetTableSchema.mockRejectedValue(new Error('relation missing'));
    render(<TableStructureEditor {...baseProps('alter')} />);
    await waitFor(() => {
      expect(screen.getByText(/relation missing/)).toBeInTheDocument();
    });
  });

  it('reports preview failures', async () => {
    mockPlanTableStructureChanges.mockRejectedValue(new Error('planner exploded'));
    await mountAndLoad({});
    fillTableName('t_f1');

    fireEvent.click(screen.getByRole('button', { name: 'structEditor.previewSQL' }));

    await waitFor(() => {
      expect(screen.getByText(/planner exploded/)).toBeInTheDocument();
    });
  });

  it('shows and closes the plan preview dialog', async () => {
    mockPlanTableStructureChanges.mockResolvedValue({
      statements: [{ sql: 'CREATE TABLE t ()', summary: 's', risk: 'additive' }],
    });
    await mountAndLoad({});
    fillTableName('t_f1');
    fireEvent.click(screen.getByRole('button', { name: 'structEditor.previewSQL' }));

    await waitFor(() => {
      expect(screen.getByTestId('plan-preview')).toBeInTheDocument();
    });
    fireEvent.click(screen.getByTestId('plan-close'));
    await waitFor(() => {
      expect(screen.queryByTestId('plan-preview')).not.toBeInTheDocument();
    });
  });

  it('reports "no changes" when the plan has no statements', async () => {
    const onSuccess = vi.fn();
    await mountAndLoad({ onSuccess });
    fillTableName('t_f1');

    fireEvent.click(screen.getByRole('button', { name: 'structEditor.createTable' }));

    await waitFor(() => {
      expect(screen.getByText('structEditor.noChanges')).toBeInTheDocument();
    });
    expect(onSuccess).not.toHaveBeenCalled();
  });

  it('reports partially executed DDL when a later statement fails', async () => {
    mockPlanTableStructureChanges.mockResolvedValue({
      statements: [
        { sql: 'ALTER TABLE t ADD c1 int', summary: 'add', risk: 'additive' },
        { sql: 'ALTER TABLE t ADD c2 int', summary: 'add', risk: 'additive' },
      ],
    });
    // First statement applies, second fails → partial-failure message.
    mockExecuteTargetCommand.mockResolvedValueOnce({});
    mockExecuteTargetCommand.mockRejectedValueOnce(new Error('boom'));
    const onSuccess = vi.fn();
    await mountAndLoad({ onSuccess });
    fillTableName('t_f1');

    fireEvent.click(screen.getByRole('button', { name: 'structEditor.createTable' }));

    await waitFor(() => {
      expect(screen.getByText(/structEditor.executePartial/)).toBeInTheDocument();
    });
    expect(onSuccess).not.toHaveBeenCalled();
  });

  it('surfaces execution failures from the outer catch', async () => {
    mockPlanTableStructureChanges.mockRejectedValue(new Error('ddl refused'));
    await mountAndLoad({});
    fillTableName('t_f1');

    fireEvent.click(screen.getByRole('button', { name: 'structEditor.createTable' }));

    await waitFor(() => {
      expect(screen.getByText(/ddl refused/)).toBeInTheDocument();
    });
  });

  it('estimates rows and confirms before applying risky alters', async () => {
    mockGetTableSchema.mockResolvedValue(ALTER_SCHEMA);
    mockExecuteTargetCommand.mockResolvedValue({ estimatedRows: 12345 });
    mockPlanTableStructureChanges.mockResolvedValue({
      statements: [{ sql: 'DROP COLUMN legacy', summary: 'drop', risk: 'destructive' }],
    });
    const onSuccess = vi.fn();
    await mountAndLoad({ mode: 'alter', tableName: 'users', onSuccess });

    fireEvent.click(screen.getByRole('button', { name: 'structEditor.saveChanges' }));

    await waitFor(() => {
      expect(onSuccess).toHaveBeenCalled();
    });
    // estimate_table_rows carries its target through the command input, not the
    // ExecutionTarget object: the driver's default target requirements mark it
    // `allows_object: false`, so a relation identity on the target would be
    // rejected with TargetUnsupported by runtime admission.
    expect(mockExecuteTargetCommand).toHaveBeenCalledWith(
      { targetArgs: ['conn-1', 'db_b', null, undefined, 'connection-1'] },
      expect.objectContaining({
        command: 'estimate_table_rows',
        input: expect.objectContaining({ table: 'users' }),
      }),
    );
    expect(mockConfirmApply).toHaveBeenCalled();
    expect(mockExecuteTargetCommand).toHaveBeenCalledWith(
      { targetArgs: ['conn-1', 'db_b', null, undefined, 'connection-1'] },
      { command: 'query', input: { sql: 'DROP COLUMN legacy' } },
      'completion',
    );
  });

  it('aborts risky alters when the user declines the confirmation', async () => {
    mockPlanTableStructureChanges.mockResolvedValue({
      statements: [{ sql: 'DROP COLUMN legacy', summary: 'drop', risk: 'destructive' }],
    });
    mockConfirmApply.mockResolvedValue(false);
    const onSuccess = vi.fn();
    await mountAndLoad({ mode: 'alter', tableName: 'users', onSuccess });

    fireEvent.click(screen.getByRole('button', { name: 'structEditor.saveChanges' }));

    await waitFor(() => {
      expect(mockConfirmApply).toHaveBeenCalled();
    });
    // The risky-alter flow estimates rows *before* the dialog — that number is
    // what the warning message shows — so the estimate read legitimately runs
    // even when the user declines. Aborting means the planned DDL never reaches
    // the target command path, not that no read happened at all.
    expect(mockExecuteTargetCommand).not.toHaveBeenCalledWith(
      expect.anything(),
      { command: 'query', input: { sql: 'DROP COLUMN legacy' } },
      'completion',
    );
    expect(onSuccess).not.toHaveBeenCalled();
  });

  it('handles column, index and drag interactions without crashing', async () => {
    mockGetStructureCapabilities.mockResolvedValue({
      createTable: true,
      createIndex: true,
      reorderColumn: true,
      indexMethods: ['btree'],
    });
    mockPlanTableStructureChanges.mockResolvedValue({
      statements: [{ sql: 'CREATE TABLE t ()', summary: 's', risk: 'additive' }],
    });
    await mountAndLoad({});
    fillTableName('t_f1');

    // Open the preview so later edits clear it (setPreviewPlan(null) paths).
    fireEvent.click(screen.getByRole('button', { name: 'structEditor.previewSQL' }));
    await waitFor(() => {
      expect(screen.getByTestId('plan-preview')).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId('col-update'));
    fireEvent.click(screen.getByTestId('col-remove'));
    fireEvent.click(screen.getByRole('button', { name: 'structEditor.addColumn' }));
    fireEvent.click(screen.getByRole('button', { name: 'structEditor.addIndex' }));
    fireEvent.click(screen.getByTestId('idx-update'));
    fireEvent.click(screen.getByTestId('idx-remove'));
    fireEvent.click(screen.getByTestId('col-dragstart'));
    fireEvent.click(screen.getByTestId('col-dragover'));
    fireEvent.click(screen.getByTestId('col-dragend'));

    // Editing a column resets the stale preview plan.
    await waitFor(() => {
      expect(screen.queryByTestId('plan-preview')).not.toBeInTheDocument();
    });
  });

  it('exports the table structure and reports unsupported drivers', async () => {
    mockExportTableStructureToFile.mockResolvedValue('unsupported');
    await mountAndLoad({ mode: 'alter', tableName: 'users' });

    fireEvent.click(screen.getByTestId('struct-editor-export-structure'));

    await waitFor(() => {
      expect(screen.getByText('structEditor.exportUnsupported')).toBeInTheDocument();
    });
    expect(mockExportTableStructureToFile).toHaveBeenCalledWith(
      expect.objectContaining({ dbSessionId: 'conn-1', tableName: 'users' }),
    );
  });

  it('exports the table structure silently on success', async () => {
    mockExportTableStructureToFile.mockResolvedValue('ok');
    await mountAndLoad({ mode: 'alter', tableName: 'users' });

    fireEvent.click(screen.getByTestId('struct-editor-export-structure'));

    await waitFor(() => {
      expect(mockExportTableStructureToFile).toHaveBeenCalledTimes(1);
    });
    expect(screen.queryByText('structEditor.exportUnsupported')).not.toBeInTheDocument();
  });

  it('passes the table schema through to the structure export', async () => {
    mockExportTableStructureToFile.mockResolvedValue('saved');
    await mountAndLoad({ mode: 'alter', tableName: 'users', schema: 'panel_schema' });

    fireEvent.click(screen.getByTestId('struct-editor-export-structure'));

    await waitFor(() => {
      expect(mockExportTableStructureToFile).toHaveBeenCalledTimes(1);
    });
    expect(mockExportTableStructureToFile).toHaveBeenCalledWith(
      expect.objectContaining({
        dbSessionId: 'conn-1',
        tableName: 'users',
        schema: 'panel_schema',
      }),
    );
  });

  it('hides export structure when driver exportScope is none', async () => {
    mockGetTableSchema.mockResolvedValueOnce(ALTER_SCHEMA);
    render(<TableStructureEditor {...baseProps('alter', { databaseType: 'kiwi' })} />);
    await waitFor(() => {
      expect(screen.getByTestId('column-table')).toBeInTheDocument();
    });
    expect(screen.queryByTestId('struct-editor-export-structure')).not.toBeInTheDocument();
  });

  it('shows the back button when requested', async () => {
    await mountAndLoad({ showBackButton: true });
    expect(screen.getAllByText('common.back').length).toBeGreaterThan(0);
  });
});
