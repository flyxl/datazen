#!/usr/bin/env node
import { isDirectInvocation } from './lib/isDirectInvocation.mjs';
/**
 * resolve-drivers.mjs
 *
 * Pre-build script that resolves which database drivers to include.
 * Controlled via:
 *   --drivers="postgres,mysql"   (explicit registry names)
 *   --drivers="basic"            (postgres, mysql, sqlite, redis) — default when omitted
 *   --drivers="all"              (all path drivers only; excludes git drivers)
 *   --drivers="basic,kiwi,superset"  (basic / :basic expands core path drivers, then adds listed ids)
 *   --drivers="all,kiwi,superset"   (all / :all expands to all path drivers, then adds listed ids)
 *   --drivers="stub"             (empty selection; empty generated.ts)
 *   --drivers=                   (same as stub — explicit empty value)
 *   --drivers="postgres,mongodb,kiwi"  (explicit list; use this for custom SKUs)
 *   --drivers="kiwi" / --drivers="superset"  (single git driver id from the registry)
 *
 * Environment variable: DATAZEN_DRIVERS="basic" (overrides default when no --drivers flag)
 *
 * Hard cutover: --plugins / DATAZEN_PLUGINS / presets none|core are rejected.
 * Custom release SKUs (e.g. akulaku) must pass an explicit comma list in CI —
 * do not add more named presets beyond basic|all|stub; use expanders in lists instead.
 *
 * This script only selects driver frontend modules and writes the generated
 * React/Web registry. Native host driver composition stays in its Rust bundle.
 */

import { readFileSync, writeFileSync, mkdirSync, existsSync } from 'fs';
import { resolve, dirname, join, relative } from 'path';
import { fileURLToPath } from 'url';
import { execSync } from 'child_process';
const __dirname = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(__dirname, '..');
const DRIVERS_DIR = resolve(ROOT, 'crates/drivers');

/**
 * Write a generated file only when its content actually changed.
 *
 * Avoid touching generated output when its content is unchanged. This keeps
 * incremental Web builds warm while still repairing stale generated files.
 *
 * @returns {boolean} true when the file was actually written.
 */
export function writeIfChanged(absPath, content) {
  mkdirSync(dirname(absPath), { recursive: true });
  if (existsSync(absPath) && readFileSync(absPath, 'utf-8') === content) {
    return false;
  }
  writeFileSync(absPath, content);
  return true;
}

/** Log whether a generated file was rewritten or was already up to date. */
function reportWrite(absPath, written, note = '') {
  console.log(
    `[resolve-drivers] ${written ? 'wrote' : 'unchanged'} ${absPath}${note ? ` ${note}` : ''}`,
  );
  return written;
}

function loadRegistry() {
  const raw = readFileSync(resolve(ROOT, 'drivers-registry.json'), 'utf-8');
  const registry = JSON.parse(raw);

  // Allow local development overrides via .drivers-dev.json (gitignored)
  const devOverridePath = resolve(ROOT, '.drivers-dev.json');
  if (existsSync(devOverridePath)) {
    const overrides = JSON.parse(readFileSync(devOverridePath, 'utf-8'));
    for (const [name, override] of Object.entries(overrides)) {
      if (registry[name]) {
        Object.assign(registry[name], override);
        console.log(`[resolve-drivers] dev override: ${name} → ${override.path || override.git}`);
      }
    }
  }

  return registry;
}

function parseArgs() {
  const args = process.argv.slice(2);

  const hasOldFlag = args.some((a) => a === '--plugins' || a.startsWith('--plugins='));
  if (hasOldFlag || process.env.DATAZEN_PLUGINS) {
    console.error(
      '[resolve-drivers] --plugins / DATAZEN_PLUGINS are no longer supported. Use --drivers=... or DATAZEN_DRIVERS.',
    );
    process.exit(1);
  }

  let drivers = null;
  let driversFlagSeen = false;
  for (const arg of args) {
    if (arg.startsWith('--drivers=')) {
      drivers = arg.slice('--drivers='.length);
      driversFlagSeen = true;
    }
  }

  if (!driversFlagSeen && process.env.DATAZEN_DRIVERS) {
    drivers = process.env.DATAZEN_DRIVERS;
  }

  // Default: basic (four core path drivers). Explicit `--drivers=` (empty) is stub.
  if (!driversFlagSeen && (drivers == null || drivers === '')) {
    drivers = 'basic';
  }
  if (driversFlagSeen && drivers === '') {
    drivers = 'stub';
  }

  return drivers;
}

const BASIC_DRIVERS = ['postgres', 'mysql', 'sqlite', 'redis'];

function pathDriverIds(registry) {
  return Object.entries(registry)
    .filter(([, entry]) => entry?.source === 'path')
    .map(([name]) => name);
}

/**
 * Resolve a --drivers / DATAZEN_DRIVERS value to registry ids.
 * Supports presets `basic` | `all` | `stub`, comma lists, and expanders
 * `basic` / `:basic` (core path drivers) and `all` / `:all` (all path drivers)
 * so e.g. `basic,kiwi,superset` or `all,kiwi,superset` include git drivers without
 * baking them into the bare presets alone.
 */
export function resolveDrivers(driversArg, registry) {
  if (driversArg === 'none' || driversArg === 'core') {
    console.error(
      `[resolve-drivers] preset "${driversArg}" is no longer supported. Use --drivers=basic for the four core drivers, or --drivers=stub for an empty generated registry.`,
    );
    process.exit(1);
  }

  // Empty / stub: generated.ts with DatabaseType = never. Do not use as a runtime SKU.
  if (driversArg === 'stub' || driversArg === '') {
    return [];
  }

  if (driversArg === 'basic' || driversArg === ':basic') {
    return [...BASIC_DRIVERS];
  }

  // Bare `all` remains path-only (same as expander below without extra ids).
  if (driversArg === 'all' || driversArg === ':all') {
    return pathDriverIds(registry);
  }

  const requested = driversArg
    .split(',')
    .map((x) => x.trim())
    .filter(Boolean);
  const resolved = [];
  const seen = new Set();

  for (const token of requested) {
    let names;
    if (token === 'all' || token === ':all') {
      names = pathDriverIds(registry);
    } else if (token === 'basic' || token === ':basic') {
      names = [...BASIC_DRIVERS];
    } else if (token.startsWith(':')) {
      console.error(
        `[resolve-drivers] Unknown expander "${token}". Supported expanders: basic, :basic, all, :all`,
      );
      process.exit(1);
    } else if (!registry[token]) {
      console.error(`[resolve-drivers] Unknown driver "${token}" — not in drivers-registry.json`);
      process.exit(1);
    } else {
      names = [token];
    }
    for (const name of names) {
      if (seen.has(name)) continue;
      seen.add(name);
      resolved.push(name);
    }
  }

  return resolved;
}

/**
 * Frontend driver configuration.
 *
 * Each driver declares:
 * - dbTypes: array of { id, metaExport } — database types provided by this driver
 * - metaPath: path to the file exporting meta objects
 * - connectionForm: { component, path, formVariant, advanced? } — custom connection form (optional)
 * - connectionView: { component, path, viewMode } — custom connection window view (optional)
 * - kvSlots: { contextBar?, statusBar?, keyPropsSidebar?, connectionHome? } — KV workspace slot
 *   components, each `{ component, path }` (optional; every slot is independent, so a
 *   driver may fill one, several, or none. The host only ever asks for a slot whose
 *   `kvWorkspace` capability the driver's meta declares.)
 * - sqlDialects: array of { family, export, path } — SQL dialect strategies (optional)
 */
/**
 * KV workspace slot names a driver may contribute a component for.
 * Mirrors `KvSlotName` in `packages/driver-sdk/src/types/kv-slots.ts`.
 */
export const KV_SLOT_NAMES = ['contextBar', 'statusBar', 'keyPropsSidebar', 'connectionHome'];

/**
 * Collect KV workspace slot contributions as `{ dbType, slot, component }` entries.
 *
 * Optional by design: contributions are read from `cfg.kvSlots` slot by slot, so a
 * driver that declares no `kvSlots` block (or only part of it) generates no import
 * and no registry row — nothing on disk has to exist for a slot the driver does not
 * fill. Entries fan out over the driver's dbTypes because the host resolves a slot
 * by the panel's database type.
 *
 * @param {Record<string, any>} [config] driver id → frontend config
 * @param {string[]} [ids] driver ids to read (defaults to every key of `config`)
 */
export function collectDriverKvSlotEntries(config = FRONTEND_DRIVER_CONFIG, ids) {
  const entries = [];
  for (const id of ids ?? Object.keys(config)) {
    const cfg = config[id];
    const slots = cfg?.kvSlots;
    if (!slots) continue;
    const dbTypes = (cfg.dbTypes ?? []).map((dt) => dt.id);
    for (const slot of KV_SLOT_NAMES) {
      const slotCfg = slots[slot];
      if (!slotCfg?.component || !slotCfg?.path) continue;
      for (const dbType of dbTypes) {
        entries.push({ dbType, slot, component: slotCfg.component, path: slotCfg.path });
      }
    }
  }
  return entries;
}

/** Protocol-reuse dbTypes → parent dbType used for composite badges when own SVG is missing. */
const DRIVER_ICON_PARENT = {
  questdb: 'postgresql',
  cloudberry: 'postgresql',
  doris: 'mysql',
  starrocks: 'mysql',
  manticore: 'mysql',
  ob_oracle: 'mysql',
};

/**
 * Candidate badge dirs for a driver, in probe order. Convention is
 * `crates/drivers/<id>/ui/icons/<dbType>.svg`, but a meta file may live in a
 * nested feature dir (redis: `ui/shared/meta.ts`), so probe both the meta file's
 * own directory and the enclosing `ui/` directory.
 */
function driverIconDirs(metaPath) {
  // metaPath like '../../../../crates/drivers/postgres/ui/meta' (from src/extensions)
  const absMetaTs = resolve(ROOT, 'packages/frontend/src/extensions', `${metaPath}.ts`);
  const dirs = [dirname(absMetaTs)];
  const segments = relative(ROOT, absMetaTs).split(/[\\/]/);
  const uiIdx = segments.lastIndexOf('ui');
  if (uiIdx > 0) dirs.push(resolve(ROOT, ...segments.slice(0, uiIdx + 1)));
  return dirs;
}

export function resolveDriverIconImport(metaPath, dbTypeId) {
  for (const dir of driverIconDirs(metaPath)) {
    const abs = join(dir, 'icons', `${dbTypeId}.svg`);
    if (!existsSync(abs)) continue;
    // import path relative to src/extensions/generated.ts
    const relFromExtensions = relative(
      resolve(ROOT, 'packages/frontend/src/extensions'),
      abs,
    ).replaceAll('\\', '/');
    const importPath = relFromExtensions.startsWith('.')
      ? relFromExtensions
      : `./${relFromExtensions}`;
    return { abs, importPath: `${importPath}?url`, fileKey: dbTypeId };
  }
  return null;
}

const BASIC_PATH_FRONTEND = {
  postgres: {
    dbTypes: [
      { id: 'postgresql', metaExport: 'postgresqlMeta' },
      { id: 'questdb', metaExport: 'questdbMeta' },
      { id: 'cloudberry', metaExport: 'cloudberryMeta' },
    ],
    metaPath: '../../../../crates/drivers/postgres/ui/meta',
  },
  mysql: {
    dbTypes: [
      { id: 'mysql', metaExport: 'mysqlMeta' },
      { id: 'mariadb', metaExport: 'mariadbMeta' },
      { id: 'doris', metaExport: 'dorisMeta' },
      { id: 'starrocks', metaExport: 'starrocksMeta' },
      { id: 'manticore', metaExport: 'manticoreMeta' },
      { id: 'ob_oracle', metaExport: 'obOracleMeta' },
    ],
    metaPath: '../../../../crates/drivers/mysql/ui/meta',
  },
  sqlite: {
    dbTypes: [{ id: 'sqlite', metaExport: 'sqliteMeta' }],
    metaPath: '../../../../crates/drivers/sqlite/ui/meta',
  },
  redis: {
    dbTypes: [{ id: 'redis', metaExport: 'redisMeta' }],
    metaPath: '../../../../crates/drivers/redis/ui/shared/meta',
    connectionForm: {
      component: 'RedisConnectionWizard',
      path: '../../../../crates/drivers/redis/ui/connection/ConnectionWizard',
      formVariant: 'redis',
      advanced: 'RedisTlsFields',
      validator: { export: 'redisValidate' },
    },
    clipboardParsers: [
      {
        dbType: 'redis',
        export: 'parseRedisConnectionClipboard',
        path: '../../../../crates/drivers/redis/ui/connection/parseRedisClipboard',
      },
    ],
    connectionView: {
      component: 'RedisConnectionView',
      path: '../../../../crates/drivers/redis/ui/connection/RedisConnectionView',
      viewMode: 'keyvalue',
    },
    // KV workspace slots (host contract F-3). Declared slot by slot, in
    // `KV_SLOT_NAMES` order, and only for the surfaces this package ships:
    // an undeclared slot generates neither an import nor a registry row, so the
    // host keeps its default rendering there instead of importing a placeholder.
    kvSlots: {
      statusBar: {
        component: 'RedisKvStatusBar',
        path: '../../../../crates/drivers/redis/ui/kv-bar',
      },
      keyPropsSidebar: {
        component: 'RedisKeyPropsSidebar',
        path: '../../../../crates/drivers/redis/ui/kv-bar',
      },
      connectionHome: {
        component: 'RedisOverviewHome',
        path: '../../../../crates/drivers/redis/ui/overview/RedisOverviewHome',
      },
    },
    settings: {
      driverId: 'redis',
      label: 'Redis',
      sectionExport: 'RedisSettingsSection',
      sectionPath: '../../../../crates/drivers/redis/ui/connection/settings',
      schemaExport: 'redisSettingsSchema',
      schemaPath: '../../../../crates/drivers/redis/ui/connection/settings',
    },
  },
  mongodb: {
    dbTypes: [{ id: 'mongodb', metaExport: 'mongodbMeta' }],
    metaPath: '../../../../crates/drivers/mongodb/ui/meta',
  },
  sqlserver: {
    dbTypes: [{ id: 'sqlserver', metaExport: 'sqlserverMeta' }],
    metaPath: '../../../../crates/drivers/sqlserver/ui/meta',
    connectionForm: {
      component: 'SqlServerConnectionFields',
      path: '../../../../crates/drivers/sqlserver/ui/ConnectionFields',
      formVariant: 'sqlserver',
      advanced: 'SqlServerConnectionAdvanced',
      validator: { export: 'sqlServerValidate' },
    },
  },
  clickhouse: {
    dbTypes: [{ id: 'clickhouse', metaExport: 'clickhouseMeta' }],
    metaPath: '../../../../crates/drivers/clickhouse/ui/meta',
  },
  duckdb: {
    dbTypes: [{ id: 'duckdb', metaExport: 'duckdbMeta' }],
    metaPath: '../../../../crates/drivers/duckdb/ui/meta',
  },
  elasticsearch: {
    dbTypes: [{ id: 'elasticsearch', metaExport: 'elasticsearchMeta' }],
    metaPath: '../../../../crates/drivers/elasticsearch/ui/meta',
  },
  rqlite: {
    dbTypes: [{ id: 'rqlite', metaExport: 'rqliteMeta' }],
    metaPath: '../../../../crates/drivers/rqlite/ui/meta',
  },
  turso: {
    dbTypes: [{ id: 'turso', metaExport: 'tursoMeta' }],
    metaPath: '../../../../crates/drivers/turso/ui/meta',
  },
  influxdb: {
    dbTypes: [{ id: 'influxdb', metaExport: 'influxdbMeta' }],
    metaPath: '../../../../crates/drivers/influxdb/ui/meta',
  },
  victoriametrics: {
    dbTypes: [{ id: 'victoriametrics', metaExport: 'victoriametricsMeta' }],
    metaPath: '../../../../crates/drivers/victoriametrics/ui/meta',
  },
  hbase: {
    dbTypes: [{ id: 'hbase', metaExport: 'hbaseMeta' }],
    metaPath: '../../../../crates/drivers/hbase/ui/meta',
  },
  vector: {
    dbTypes: [{ id: 'vector', metaExport: 'vectorMeta' }],
    metaPath: '../../../../crates/drivers/vector/ui/meta',
  },
};

/**
 * Frontend driver configuration (path + git).
 */
const FRONTEND_DRIVER_CONFIG = {
  ...BASIC_PATH_FRONTEND,
  kiwi: {
    dbTypes: [{ id: 'kiwi', metaExport: 'kiwiMeta' }],
    metaPath: '../../../../crates/drivers/kiwi/ui/plugin-meta',
    connectionForm: {
      component: 'KiwiConnectionFields',
      path: '../../../../crates/drivers/kiwi/ui/KiwiConnectionFields',
      formVariant: 'kiwi',
    },
    sqlDialects: [],
  },
  superset: {
    dbTypes: [{ id: 'superset', metaExport: 'supersetMeta' }],
    metaPath: '../../../../crates/drivers/superset/ui/plugin-meta',
    connectionForm: {
      component: 'SupersetConnectionFields',
      path: '../../../../crates/drivers/superset/ui/SupersetConnectionFields',
      formVariant: 'superset',
      validator: { export: 'supersetValidate' },
    },
    schemaTree: {
      component: 'SupersetSchemaTree',
      path: '../../../../crates/drivers/superset/ui/SupersetSchemaTree',
      dbType: 'superset',
    },
    sqlDialects: [],
  },
};

/**
 * Render the contents of `packages/frontend/src/extensions/generated.ts` for a driver list.
 *
 * Split out of `generateFrontendRegistry` so tests can obtain the artifact
 * without writing to the checkout. The emitted `DRIVER_VALIDATORS` map is the
 * only place that records "this driver form owns a validator", and asserting on
 * it needs the real generator rather than a restatement of
 * `FRONTEND_DRIVER_CONFIG`. Pure apart from reading `drivers-registry.json`.
 */
export function renderFrontendRegistry(drivers) {
  const importLines = [];
  const iconImportLines = [];
  const dbEntryLines = [];
  const iconEntryLines = [];
  const iconParentEntryLines = [];
  const formEntryLines = [];
  const validatorEntryLines = [];
  const clipboardParserEntryLines = [];
  const dialectEntryLines = [];
  const schemaTreeEntryLines = [];
  const connectionViewEntryLines = [];
  const kvSlotEntryLines = [];
  /** path → set of KV slot component bindings (one import statement per file). */
  const kvSlotImportsByPath = new Map();
  const settingsEntryLines = [];
  const driverDbTypes = [];
  const iconImportByAbs = new Map();

  for (const id of drivers) {
    const cfg = FRONTEND_DRIVER_CONFIG[id];
    if (!cfg) continue;

    // Import meta exports
    const metaExports = cfg.dbTypes.map((dt) => dt.metaExport).join(', ');
    importLines.push(`import { ${metaExports} } from '${cfg.metaPath}';`);

    // DB type entries
    for (const dt of cfg.dbTypes) {
      driverDbTypes.push(dt.id);
      dbEntryLines.push(`  ${dt.id}: ${dt.metaExport},`);

      const resolved = resolveDriverIconImport(cfg.metaPath, dt.id);
      if (resolved) {
        let binding = iconImportByAbs.get(resolved.abs);
        if (!binding) {
          binding = `driverIcon_${resolved.fileKey.replace(/[^a-zA-Z0-9]/g, '_')}`;
          let n = binding;
          let i = 2;
          while ([...iconImportByAbs.values()].includes(n)) {
            n = `${binding}_${i++}`;
          }
          binding = n;
          iconImportByAbs.set(resolved.abs, binding);
          iconImportLines.push(`import ${binding} from '${resolved.importPath}';`);
        }
        iconEntryLines.push(`  'db.${dt.id}': ${binding},`);
      } else if (DRIVER_ICON_PARENT[dt.id]) {
        iconParentEntryLines.push(`  ${dt.id}: '${DRIVER_ICON_PARENT[dt.id]}',`);
      }
    }

    // Connection form
    if (cfg.connectionForm) {
      const formImports = [cfg.connectionForm.component];
      if (cfg.connectionForm.advanced) {
        formImports.push(cfg.connectionForm.advanced);
      }
      if (cfg.connectionForm.validator) {
        formImports.push(cfg.connectionForm.validator.export);
        validatorEntryLines.push(
          `  ${cfg.connectionForm.formVariant}: ${cfg.connectionForm.validator.export},`,
        );
      }
      importLines.push(`import { ${formImports.join(', ')} } from '${cfg.connectionForm.path}';`);
      const advancedPart = cfg.connectionForm.advanced
        ? `, advanced: ${cfg.connectionForm.advanced}`
        : '';
      formEntryLines.push(
        `  { formVariant: '${cfg.connectionForm.formVariant}', component: ${cfg.connectionForm.component}${advancedPart} },`,
      );
    }

    // Schema tree
    if (cfg.schemaTree) {
      importLines.push(`import { ${cfg.schemaTree.component} } from '${cfg.schemaTree.path}';`);
      schemaTreeEntryLines.push(
        `  { dbType: '${cfg.schemaTree.dbType}', component: ${cfg.schemaTree.component} },`,
      );
    }

    // Connection view (e.g. Redis keyvalue shell)
    if (cfg.connectionView) {
      importLines.push(
        `import { ${cfg.connectionView.component} } from '${cfg.connectionView.path}';`,
      );
      connectionViewEntryLines.push(
        `  { viewMode: '${cfg.connectionView.viewMode}', component: ${cfg.connectionView.component} },`,
      );
    }

    // KV workspace slots (context bar / status bar / key-props sidebar / home).
    // Each slot is optional: undeclared slots generate neither import nor entry.
    for (const slot of collectDriverKvSlotEntries(FRONTEND_DRIVER_CONFIG, [id])) {
      const imports = kvSlotImportsByPath.get(slot.path);
      if (imports) {
        imports.add(slot.component);
      } else {
        kvSlotImportsByPath.set(slot.path, new Set([slot.component]));
      }
      kvSlotEntryLines.push(
        `  { dbType: '${slot.dbType}', slot: '${slot.slot}', component: ${slot.component} },`,
      );
    }

    // Clipboard parsers (new-connection auto-detect)
    for (const parser of cfg.clipboardParsers || []) {
      importLines.push(`import { ${parser.export} } from '${parser.path}';`);
      clipboardParserEntryLines.push(`  { dbType: '${parser.dbType}', parse: ${parser.export} },`);
    }

    // SQL dialects
    for (const dial of cfg.sqlDialects || []) {
      importLines.push(`import { ${dial.export} } from '${dial.path}';`);
      dialectEntryLines.push(`  ${dial.family}: ${dial.export},`);
    }

    // Driver settings (Extensions UI)
    if (cfg.settings) {
      const s = cfg.settings;
      const settingsImports = new Set();
      if (s.sectionExport) settingsImports.add(s.sectionExport);
      if (s.schemaExport) settingsImports.add(s.schemaExport);
      const settingsPath = s.sectionPath || s.schemaPath;
      if (settingsPath && settingsImports.size > 0) {
        importLines.push(`import { ${[...settingsImports].join(', ')} } from '${settingsPath}';`);
      }
      const entryParts = [`driverId: '${s.driverId}'`, `label: '${s.label.replace(/'/g, "\\'")}'`];
      if (s.sectionExport) {
        entryParts.push(`SettingsSection: ${s.sectionExport}`);
      }
      if (s.schemaExport) {
        entryParts.push(`schema: ${s.schemaExport}`);
      }
      settingsEntryLines.push(`  { ${entryParts.join(', ')} },`);
    }
  }

  // KV slot contributions: one import statement per contributing driver file.
  for (const [path, components] of kvSlotImportsByPath) {
    importLines.push(`import { ${[...components].join(', ')} } from '${path}';`);
  }

  const typeUnion =
    driverDbTypes.length > 0 ? driverDbTypes.map((t) => `'${t}'`).join(' | ') : 'never';

  const content = `/**
 * AUTO-GENERATED by resolve-drivers.mjs — DO NOT EDIT MANUALLY
 *
 * This file registers frontend components and metadata for active drivers.
 * Regenerated every time the build runs with different --drivers args.
 */
${importLines.length > 0 ? importLines.join('\n') + '\n' : ''}${iconImportLines.length > 0 ? iconImportLines.join('\n') + '\n' : ''}import type { DatabaseTypeMeta } from '@datazen/driver-sdk';
import type { SqlDialectStrategy } from '@datazen/driver-sdk';
import type { DriverFormValidator } from '@datazen/driver-sdk';
import type { ConnectionClipboardParser } from '@datazen/driver-sdk';
import type { DriverSettingsContribution } from '@datazen/driver-sdk';
import type { ComponentType } from 'react';

/**
 * Frontend driver protocol version.
 * Must match the version expected by the main app.
 * Bump when making breaking changes to driver interfaces.
 */
export const DRIVER_PROTOCOL_VERSION = 1;

/** The native and Web shells do not ship an in-app updater. */
export const DATAZEN_VARIANT: string = 'native';
export const DATAZEN_UPDATER_CHANNEL: boolean = false;

/** Database types contributed by active drivers in this build. */
export type DatabaseType = ${typeUnion};

/** Driver DB metadata entries (merged into DB_REGISTRY at runtime). */
export const DRIVER_DB_ENTRIES: Record<string, DatabaseTypeMeta> = {
${dbEntryLines.join('\n')}
};

/** Default driver badge icon URLs keyed by semantic id (\`db.<type>\`). */
export const DRIVER_ICON_ENTRIES: Record<string, string> = {
${iconEntryLines.join('\n')}
};

/** Protocol-reuse types without own badge SVG: parent dbType for composite badge. */
export const DRIVER_ICON_PARENTS: Record<string, string> = {
${iconParentEntryLines.join('\n')}
};

/** Driver-provided SQL dialect strategies (merged into DIALECTS). */
export const DRIVER_SQL_DIALECTS: Record<string, SqlDialectStrategy> = {
${dialectEntryLines.join('\n')}
};

/** Driver-provided connection form components. */
interface DriverFormEntry {
  formVariant: string;
  component: ComponentType<any>;
  advanced?: ComponentType<any>;
}

const DRIVER_FORMS: DriverFormEntry[] = [
${formEntryLines.join('\n')}
];

/** Lookup driver-provided connection form by form variant (e.g. 'kiwi', 'catalog'). */
export function getDriverConnectionForm(formVariant: string): ComponentType<any> | undefined {
  for (const entry of DRIVER_FORMS) {
    if (entry.formVariant === formVariant) {
      return entry.component;
    }
  }
  return undefined;
}

/** Lookup driver-provided Advanced-settings fields by form variant. */
export function getDriverConnectionAdvanced(formVariant: string): ComponentType<any> | undefined {
  for (const entry of DRIVER_FORMS) {
    if (entry.formVariant === formVariant) {
      return entry.advanced;
    }
  }
  return undefined;
}

/** Driver-provided form validators, keyed by form variant. */
const DRIVER_VALIDATORS: Record<string, DriverFormValidator> = {
${validatorEntryLines.join('\n')}
};

/** Lookup driver-provided form validator by form variant. */
export function getDriverValidator(formVariant: string): DriverFormValidator | undefined {
  return DRIVER_VALIDATORS[formVariant];
}

/** Driver-provided clipboard parsers for new-connection auto-detect. */
const DRIVER_CLIPBOARD_PARSERS: { dbType: string; parse: ConnectionClipboardParser }[] = [
${clipboardParserEntryLines.join('\n')}
];

export function getDriverClipboardParsers(): { dbType: string; parse: ConnectionClipboardParser }[] {
  return DRIVER_CLIPBOARD_PARSERS;
}

// ===== Driver Schema Trees =====

interface DriverSchemaTreeEntry {
  dbType: string;
  component: ComponentType<any>;
}

const DRIVER_SCHEMA_TREES: DriverSchemaTreeEntry[] = [
${schemaTreeEntryLines.join('\n')}
];

/** Lookup driver-provided schema tree by database type. */
export function getDriverSchemaTree(dbType: string): ComponentType<any> | undefined {
  for (const entry of DRIVER_SCHEMA_TREES) {
    if (entry.dbType === dbType) {
      return entry.component;
    }
  }
  return undefined;
}

// ===== Driver Connection Views =====

interface DriverConnectionViewEntry {
  viewMode: string;
  component: ComponentType<any>;
}

const DRIVER_CONNECTION_VIEWS: DriverConnectionViewEntry[] = [
${connectionViewEntryLines.join('\n')}
];

/** Lookup driver-provided connection view by connectionView mode (e.g. 'keyvalue'). */
export function getDriverConnectionView(viewMode: string): ComponentType<any> | undefined {
  for (const entry of DRIVER_CONNECTION_VIEWS) {
    if (entry.viewMode === viewMode) {
      return entry.component;
    }
  }
  return undefined;
}

// ===== Driver KV Workspace Slots =====

/** KV workspace slot a driver can contribute (mirrors KvSlotName in @datazen/driver-sdk). */
export type DriverKvSlotName = 'contextBar' | 'statusBar' | 'keyPropsSidebar' | 'connectionHome';

interface DriverKvSlotEntry {
  dbType: string;
  slot: DriverKvSlotName;
  component: ComponentType<any>;
}

/**
 * Driver-contributed KV workspace slot components. Populated only by drivers that
 * declare a \`kvSlots\` block in resolve-drivers' frontend config; a driver that
 * declares none adds no rows here (and the host renders its default UI).
 */
const DRIVER_KV_SLOTS: DriverKvSlotEntry[] = [
${kvSlotEntryLines.join('\n')}
];

/**
 * Lookup a driver-provided KV workspace slot component by database type and slot.
 * Returns \`undefined\` when the driver contributed nothing for that slot — callers
 * must fall back to their own default UI, never throw.
 */
export function getDriverKvSlot(
  dbType: string,
  slot: DriverKvSlotName,
): ComponentType<any> | undefined {
  for (const entry of DRIVER_KV_SLOTS) {
    if (entry.dbType === dbType && entry.slot === slot) {
      return entry.component;
    }
  }
  return undefined;
}

// ===== Driver Settings (Extensions UI) =====

/** Driver-provided settings sections and/or JSON Schema forms. */
export const DRIVER_SETTINGS_ENTRIES: DriverSettingsContribution[] = [
${settingsEntryLines.join('\n')}
];


`;

  return content;
}

function generateFrontendRegistry(drivers) {
  const outPath = resolve(ROOT, 'packages/frontend/src/extensions/generated.ts');
  reportWrite(outPath, writeIfChanged(outPath, renderFrontendRegistry(drivers)));
}

/**
 * Clone or update git/local drivers into crates/drivers/<name>/.
 * Supports git (clone from remote) and local (symlink from local path).
 * Git drivers may pin `ref` (commit SHA or tag) in drivers-registry.json.
 * These checkouts are gitignored and excluded from the Cargo workspace.
 */
function checkoutGitRef(driverDir, ref) {
  if (!ref) return;
  try {
    execSync(`git fetch --depth 1 origin ${ref}`, { cwd: driverDir, stdio: 'pipe' });
  } catch {
    // Shallow fetch by SHA can fail on some hosts; fall back to full fetch.
    execSync('git fetch origin', { cwd: driverDir, stdio: 'pipe' });
  }
  execSync(`git checkout --detach ${ref}`, { cwd: driverDir, stdio: 'pipe' });
}

function cloneDrivers(drivers, registry) {
  mkdirSync(DRIVERS_DIR, { recursive: true });

  for (const name of drivers) {
    const meta = registry[name];
    if (meta.source === 'path' || meta.source === 'builtin') continue;

    const driverDir = resolve(DRIVERS_DIR, name);

    if (meta.source === 'local' && meta.path) {
      const localPath = resolve(ROOT, meta.path);
      if (!existsSync(localPath)) {
        console.error(`[resolve-drivers] local plugin path not found: ${localPath}`);
        continue;
      }
      // Create symlink for local development
      if (existsSync(driverDir)) {
        execSync(`rm -rf ${driverDir}`, { stdio: 'pipe' });
      }
      execSync(`ln -s ${localPath} ${driverDir}`, { stdio: 'pipe' });
      console.log(`[resolve-drivers] linked ${name} → ${localPath}`);
    } else if (meta.source === 'git' && meta.git) {
      const pinnedRef = meta.ref || meta.commit;
      if (existsSync(resolve(driverDir, '.git'))) {
        console.log(`[resolve-drivers] updating ${name} ...`);
        try {
          execSync('git fetch origin', { cwd: driverDir, stdio: 'pipe' });
        } catch {
          console.warn(`  [warn] git fetch failed for "${name}", using existing checkout`);
        }
        if (pinnedRef) {
          try {
            checkoutGitRef(driverDir, pinnedRef);
            console.log(`  [resolve-drivers] ${name} checked out ${pinnedRef}`);
          } catch {
            console.warn(`  [warn] checkout ${pinnedRef} failed for "${name}", using HEAD`);
          }
        } else {
          try {
            execSync('git pull --ff-only', { cwd: driverDir, stdio: 'pipe' });
          } catch {
            console.warn(`  [warn] git pull failed for "${name}", using existing checkout`);
          }
        }
      } else if (existsSync(resolve(driverDir, 'Cargo.toml'))) {
        // Local development: directory exists with source but no .git — keep as-is
        console.log(`[resolve-drivers] using local ${name} (no .git, has Cargo.toml)`);
      } else {
        // Remove stale symlink or directory if source type changed
        if (existsSync(driverDir)) {
          execSync(`rm -rf ${driverDir}`, { stdio: 'pipe' });
        }
        console.log(`[resolve-drivers] cloning ${name} from ${meta.git} ...`);
        execSync(`git clone ${meta.git} ${driverDir}`, { stdio: 'pipe' });
        if (pinnedRef) {
          checkoutGitRef(driverDir, pinnedRef);
          console.log(`  [resolve-drivers] ${name} pinned to ${pinnedRef}`);
        }
      }
    }
  }
}

function main() {
  const registry = loadRegistry();
  const driversArg = parseArgs();
  const resolvedDrivers = resolveDrivers(driversArg, registry);
  console.log(`[resolve-drivers] selected drivers: [${resolvedDrivers.join(', ')}]`);
  cloneDrivers(resolvedDrivers, registry);
  generateFrontendRegistry(resolvedDrivers);
}

if (isDirectInvocation(import.meta.url)) {
  main();
}
