#!/usr/bin/env node
import { isDirectInvocation } from './lib/isDirectInvocation.mjs';
/**
 * Platform crate dependency boundary gate — the rule table in
 * `docs/architecture/platform/shared-boundaries-and-ports.md` §2.4.
 *
 * The requirement this implements (platform-development-plan.md:80):
 * 「加入 CI 架构检查：对 server crate 的 normal/build 依赖闭包验证不含 Tauri
 * crate 和 UI runtime，并验证 server 独立构建；依赖检查失败即阻断合并。」
 *
 * ## What it actually prevents
 *
 * One failure, concretely: the `server` / `platform-api` / `application` crates
 * are being written so the same Rust logic can run behind a headless HTTP
 * process instead of a webview. The moment one of them takes a `tauri` /
 * `tauri-plugin-*` / host-crate edge — usually innocently, to reuse one helper
 * or one command struct — `cargo build` for the headless target starts pulling
 * in webkit2gtk / wry / the windows crate, which cannot link on a server
 * image, and the failure surfaces as a broken *deploy*, weeks later, as an
 * unreadable link error on a crate the author never touched. The same edge in
 * the other direction (a driver reaching into `datazen` or `runtime`) does the
 * mirror-image damage: F-01 exists because it turns a host-only build into one
 * that drags the whole desktop shell into every driver, so "宿主无关的构建被拖垮".
 *
 * ## Why this is not a hardcoded crate list
 *
 * Layers come from directory paths (see `lib/cargoWorkspace.mjs`), the
 * forbidden workspace crates come from `cargo metadata`'s own package names for
 * those layers, and the third-party families (`tauri*`, HTTP transports,
 * `react*`) come either straight out of the **spec table itself**
 * (`forbiddenCrates: 'spec'`, parsed from §2.4's rows) or from an explicit list
 * that the spec table is required to still name (`specTokens`, one-way: the row
 * must mention the family, and the two lists are compared both ways where the
 * rule says so). Three consequences:
 *
 *  1. a crate dropped under `packages/platform-api/`, `packages/application/` or
 *     `crates/datazen-server/` is covered with no edit here and no edit to ci.yml;
 *  2. editing §2.4 to add a family (say `yew` to F-05) arms it here;
 *  3. a workspace member matching no layer is an **error** — the one thing that
 *     must never happen is a green gate over a crate the gate does not know.
 *
 * ## Independent sources
 *
 *  (1) Cargo's feature-resolved dependency graph, (2) the filesystem path of
 *  each member's `manifest_path`, (3) the spec's own §2.4 table, cross-checked
 *  both ways. Honest limit, stated because it matters: **the rule table itself
 *  is hand-written**, so a *coordinated* wrong edit of the guard and the spec
 *  still passes. What the cross-check does buy is that a spec edit alone, or a
 *  guard edit alone, is caught. See `README`-free note in
 * `docs/development/ci-test-matrix.md`.
 */

import { existsSync, readFileSync, readdirSync } from 'fs';
import { join, resolve } from 'path';

import {
  LAYERS,
  buildWorkspaceIndex,
  declaredDependencies,
  layerById,
  manifestDir,
  matchesCrateFamily,
  normalBuildClosure,
  runCargoMetadata,
} from './lib/cargoWorkspace.mjs';
import { SCAN_EXTENSIONS, SKIP_DIR_NAMES, isSkippedPath } from './lib/scanTargets.mjs';
import { findCodeNeedle, lineAtOffset, scanCode } from './lib/scanSourceCode.mjs';

export const SPEC_PATH = 'docs/architecture/platform/shared-boundaries-and-ports.md';
export const PREFIX = '[check-platform-arch]';

/**
 * The crate family the declared-edge scan watches for.
 *
 * Independent of any single rule on purpose: the scan is a **canary** over
 * every workspace member, so a dormant `tauri*` edge anywhere is reported even
 * where no rule adjudicates it. The rules that *do* adjudicate it name the
 * same family in their own `forbiddenCrates`.
 */
export const TAURI_FAMILY = 'tauri';

/**
 * `forbiddenCrates: 'spec'` means "take the crate names straight out of this
 * rule's own §2.4 row", which is why F-03 needs no `axum`/`actix-web`/`warp`/
 * `tonic` literal here. `subjectsFromSpec` means "assert the layer ids I
 * declare against the paths the spec row names" — a two-way check, so a spec
 * row that gains or loses a subject path turns the gate red until the two are
 * reconciled.
 *
 * `forbiddenLayers` names layers, never crate names: their package names are
 * read from `cargo metadata`, so renaming or adding a crate in one of those
 * layers needs no edit here. `allowedLayers` is the inverted form used by F-01
 * and F-04, where a deny-list would quietly permit any layer added later.
 *
 * The cross-check against §2.4 is deliberately *not* uniform, and here is why:
 * the table writes layer paths (`packages/application`) in some cells and crate
 * names (`datazen-runtime`) in others, so only some rows can be compared both
 * ways. What is checked, per rule:
 *
 *   F-01  token presence + subject two-way + allow-list inversion
 *   F-02  token presence + subject two-way           (row also names `datazen`)
 *   F-03  token presence + subject two-way + crate-family two-way
 *   F-04  token presence + allow-list inversion      (row names forbidden paths)
 *   F-05  token presence + subject two-way + crate-family two-way
 *   F-06  token presence + subject two-way
 *   F-07  token presence + subject two-way
 *
 * "Two-way" means *equal on both sides*, so a §2.4 row edited without the guard
 * goes red and the guard edited without §2.4 goes red too.
 */
export const RULES = Object.freeze([
  {
    id: 'F-01',
    subjects: ['driver'],
    // §2.4's F-01 row names `crates/drivers/*` — the same path the guard
    // resolves its subject from — so the subject set is compared **both ways**
    // against the row: a doc edit that adds or drops a subject path turns the
    // gate red until the guard and the spec are reconciled.
    subjectsFromSpec: true,
    // F-01's row names its forbidden crates (`datazen`, `datazen-runtime`, …) as
    // crate *names*, not as paths, so the *crate* half of the rule is the
    // allow-list below rather than a two-way crate comparison.
    //
    // `allowedLayers` inverts the rule on purpose. Written as a deny-list, a
    // layer added to LAYERS six months from now would be *permitted* for drivers
    // until somebody remembered to add it here — the exact silent-pass failure
    // this guard exists to prevent. Written this way, a new layer is forbidden
    // for drivers the day it is declared, and relaxing it is a deliberate edit.
    allowedLayers: ['driver', 'driver-api', 'sql'],
    // The `tauri*` half, armed. §2.4's row says `tauri*`; `matchesCrateFamily`
    // turns that into `tauri-plugin` / `tauri-utils` / `tauri-build` (measured:
    // `tauri` matches `tauri-plugin`, `tauri-build`, `tauri_utils`; `taurium`
    // does not). It was `[]` until the redis driver dropped its `tauri` edges
    // (PR #95); the archived preconditions are
    // `docs/development/ci-test-matrix.md` §2.3.1.
    forbiddenCrates: ['tauri'],
    // Both halves of the row are pinned: the subject path and the forbidden
    // family. Drop either from §2.4 and the guard says so instead of quietly
    // enforcing a rule the document no longer states.
    specTokens: ['crates/drivers/*', 'datazen-sql', 'tauri'],
    // F-01's scope covers **both** sides — the resolved closure and the
    // manifest's declaration edges. See the note under §2.4's table: the
    // resolve graph is feature-resolved, so an optional edge behind a feature
    // nobody enables is not in `resolve.deps[]` and no closure walk can see it.
    // A declared-but-dormant `tauri*` edge in a driver is a violation.
    declaredEdges: true,
    // Explicit, visible exemptions. Empty on purpose today: **no** driver
    // legitimately needs `tauri*`, and the whole point of this list is that a
    // future exception is a written-down decision rather than an advisory that
    // lets the edge through. An exemption names the member, the family it is
    // exempt from, and why — the guard prints it on every run, so a reader sees
    // the edge being allowed instead of missing. A stale entry (a member that
    // is not a subject, or a family this rule does not forbid) is an **error**:
    // it protects nothing while looking like it does.
    exemptions: [],
    note: 'drivers stay host-free and platform-free',
  },
  {
    id: 'F-02',
    subjects: ['modules'],
    subjectsFromSpec: true,
    forbiddenLayers: ['host'],
    forbiddenCrates: ['tauri'],
    // One-way: the row also names `datazen`, which the host layer already covers.
    specSubsetOnly: true,
    specTokens: ['tauri'],
    note: 'core platform crates stay webview-free',
  },
  {
    id: 'F-03',
    subjects: ['modules'],
    subjectsFromSpec: true,
    forbiddenLayers: [],
    forbiddenCrates: 'spec',
    // Two-way: these are the row's own crate tokens, so adding `rocket` to §2.4
    // arms `rocket` here with no edit.
    specTokens: ['axum'],
    specCrates: ['axum', 'actix-web', 'warp', 'tonic'],
    note: 'no HTTP/transport framework in the business core',
  },
  {
    id: 'F-05',
    subjects: ['modules'],
    subjectsFromSpec: true,
    forbiddenLayers: [],
    forbiddenCrates: 'spec',
    // `@tauri-apps/api` is parsed as a *frontend* token and has no meaning on
    // the Rust side; §7's source scan is where the frontend half lives.
    specTokens: ['@tauri-apps/api'],
    specCrates: ['react'],
    note: 'no UI runtime markers on the Rust side',
  },
  {
    id: 'F-06',
    subjects: ['server'],
    subjectsFromSpec: true,
    forbiddenLayers: ['host'],
    forbiddenCrates: ['tauri'],
    specSubsetOnly: true,
    specTokens: ['tauri'],
    note: 'the headless server links no webview',
  },
  {
    id: 'F-07',
    subjects: ['backend-client'],
    subjectsFromSpec: true,
    forbiddenLayers: [],
    // F-07's subject is TypeScript, not Cargo: forbidden *literals* in source.
    tsForbid: ['@tauri-apps/', 'fetch(', 'XMLHttpRequest'],
    specTokens: ['packages/backend-client', '@tauri-apps/', 'fetch(', 'XMLHttpRequest'],
    note: 'the browser client stays transport-agnostic',
  },
  {
    id: 'F-11',
    subjects: ['infra'],
    subjectsFromSpec: true,
    // Inverted allow-list on purpose. infra is the shared
    // infrastructure kernel: redaction, path safety, clock, transport
    // policy. The moment it may depend on ANY other layer it stops being
    // a foundation and becomes the coupling hub every form must link,
    // which is exactly the `common` crate this repo must not grow. A
    // deny-list would silently permit every layer added from now on.
    allowedLayers: ['infra'],
    forbiddenCrates: 'spec',
    specTokens: ['crates/datazen-infra'],
    specCrates: ['tauri', 'axum', 'actix-web', 'warp', 'tonic', 'react'],
    note: 'the infrastructure kernel depends on no other layer and no platform transport',
  },
  {
    id: 'F-14',
    subjects: ['modules'],
    subjectsFromSpec: true,
    forbiddenLayers: ['host', 'runtime'],
    // D1.5（2026-10-26）：AI Provider 适配（含 reqwest 出站 HTTP）随 ai feature
    // 并入 modules::ai::providers，reqwest 不再对 modules 全 crate 禁用；
    // Web 框架与 Tauri 仍禁止。
    forbiddenCrates: ['tauri', 'axum', 'actix-web', 'warp', 'tonic'],
    specTokens: ['modules', 'tauri'],
    note: 'feature modules stay independent of host, legacy runtime, and transport layers',
  },
  {
    id: 'F-15',
    subjects: ['ui', 'ui-api', 'ui-runtime'],
    subjectsFromSpec: true,
    allowedLayers: ['ui', 'ui-api', 'ui-runtime', 'sql', 'domain-contracts'],
    forbiddenBySubject: {
      'ui-api': ['ui', 'ui-runtime'],
      'ui-runtime': ['ui', 'ui-api', 'domain-contracts'],
    },
    forbiddenCrates: 'spec',
    specTokens: [
      'crates/datazen-ui',
      'crates/datazen-ui-api',
      'crates/datazen-er-layout',
      'vendor/rune/crates/*',
      'vendor/rune/themes/*',
      'datazen-domain-contracts',
    ],
    specCrates: ['tauri*', 'axum', 'actix-web', 'warp', 'tonic', 'react'],
    note: 'Rune presentation stays independent of the native host, core, and drivers',
  },
  {
    id: 'F-16',
    subjects: ['sql'],
    subjectsFromSpec: true,
    // The closure walk skips its root. The two SQL crates are leaves even
    // with respect to each other; co-classification doesn't permit an edge.
    allowedLayers: [],
    forbiddenCrates: 'spec',
    specTokens: ['crates/datazen-sql', 'crates/datazen-sql-formatter'],
    specCrates: ['tauri*', 'axum', 'actix-web', 'warp', 'tonic', 'react'],
    note: 'each shared SQL crate has no other workspace dependency',
  },
  {
    id: 'F-17',
    subjects: ['regex-worker'],
    subjectsFromSpec: true,
    allowedLayers: [],
    forbiddenCrates: 'spec',
    specTokens: ['crates/datazen-regex-worker'],
    specCrates: [
      'tauri*',
      'axum',
      'react',
      'rquickjs*',
      'libquickjs-sys',
      'quick-js',
      'boa_engine',
      'v8',
      'deno_core',
    ],
    note: 'isolated Native regex helper cannot import the application, web framework or a JS engine',
  },
  {
    id: 'F-18',
    subjects: ['host'],
    directSubject: 'crates/datazen-rune-host',
    directLayer: 'driver',
    via: 'crates/drivers/bundle',
    specTokens: ['crates/datazen-rune-host', 'crates/drivers/bundle'],
    note: 'Rune must get concrete database services through the driver bundle',
  },
  {
    id: 'F-19',
    subjects: ['domain-contracts'],
    subjectsFromSpec: true,
    allowedLayers: [],
    allowedDirectCrates: ['serde', 'serde_json'],
    forbiddenCrates: 'spec',
    specTokens: ['crates/datazen-domain-contracts', 'serde', 'serde_json'],
    specCrates: ['tauri*', 'axum', 'actix-web', 'warp', 'tonic', 'react'],
    note: 'shared domain values have no workspace, runtime, transport or I/O dependency',
  },
]);

/**
 * Layers the spec makes subjects of some rule. Until they exist the rules
 * covering them are **vacuous** — reported loudly, exit 0 — because refusing to
 * pass on a repo that has not started the platform work yet would block every
 * unrelated PR. `--require-layers=a,b` (or `ARCH_GUARD_REQUIRED_LAYERS`)
 * converts vacuous into error, and that is the lever to arm once a layer lands.
 *
 * `backend-client` is armed: it has been on disk since P1 with F-07 actively
 * reading its source, so "armed but nothing to check" stopped being true and the
 * default no longer has anything to protect it. It could not be armed sooner —
 * until `resolveSubject` learned to answer a `ts` layer from the workspace
 * directory, this entry would have made every PR red by calling a present, clean
 * package a missing layer. `server` is armed since WR-D1 landed `datazen-server`
 * (2026-10-31): F-06 now has a real subject, and this entry is what makes the
 * server crate's disappearance an error rather than a silently vacuous rule.
 */
export const DEFAULT_REQUIRED_LAYERS = [
  'backend-client',
  'modules',
  'server',
  'ui',
  'ui-api',
  'domain-contracts',
  'ui-runtime',
  'sql',
  'regex-worker',
];

function specLayerId(pathToken) {
  const normalised = pathToken.replace(/\/\*$/, '/*');
  const layer = LAYERS.find(
    (l) => l.path === normalised || (normalised.endsWith('/*') && l.path === normalised),
  );
  if (layer) return layer.id;
  // W7-A layout rename: §2.4's F-rows name the `modules` / `server` layers by
  // id (they were also literal directory names before the crates/ migration).
  // Accept a bare layer id as a subject token so the spec rows keep reading
  // layer-first while LAYERS carries the post-rename paths.
  const byId = LAYERS.find((l) => l.id === pathToken);
  if (byId) return byId.id;
  // `crates/datazen-rune-host` never appears as a F-row subject, but keep the miss loud rather
  // than silently mapping it onto something plausible.
  return { unclassified: `spec names \`${pathToken}\`, which matches no LAYERS entry` };
}

/**
 * Split one §2.4 row's backticked tokens into the three kinds the rules need:
 * workspace paths (→ layer), third-party crate names (→ forbidden families),
 * and frontend/identifier tokens (F-05's `@tauri-apps/api`, F-07's `fetch(`),
 * which have no meaning on the Rust side.
 */
export function parseSpecRow(row) {
  const paths = [];
  const crates = [];
  const frontend = [];
  for (const match of row.matchAll(/`([^`]+)`/g)) {
    const token = match[1].trim();
    if (token === '') continue;
    if (/^(packages\/|apps\/|crates\/|vendor\/|src-tauri$|server$|modules$)/.test(token))
      paths.push(token);
    else if (token.includes('@') || token.includes('(') || token.includes('.'))
      frontend.push(token);
    else crates.push(token);
  }
  return { paths, crates, frontend };
}

function findSpecRow(specText, ruleId) {
  for (const line of specText.split('\n')) {
    if (new RegExp(`^\\|\\s*${ruleId}\\s*\\|`).test(line.trim())) return line;
  }
  return null;
}

/**
 * Cross-check the hand-written rule table against the spec table.
 *
 * Returns violations rather than throwing, so the caller reports them in the
 * guard's normal output format. Fails closed: a row that cannot be found, a
 * path with no layer, or a two-way subject mismatch all become red.
 */
export function checkSpecConsistency(specText, rules = RULES) {
  const violations = [];
  for (const rule of rules) {
    const row = findSpecRow(specText, rule.id);
    if (row === null) {
      violations.push(
        `${rule.id}: no row found in ${SPEC_PATH} §2.4. The rule table and the spec ` +
          `have diverged; the guard can no longer claim to implement the specification.`,
      );
      continue;
    }
    const parsed = parseSpecRow(row);
    for (const token of rule.specTokens ?? []) {
      // Layer paths must be complete tokens: datazen-sql-formatter does
      // not stand in for the separately governed datazen-sql crate.
      const layerPath = LAYERS.some((layer) => layer.path === token);
      if (!(layerPath ? parsed.paths.includes(token) : row.includes(token))) {
        violations.push(
          `${rule.id}: ${SPEC_PATH} §2.4 no longer mentions \`${token}\`, which this guard enforces.`,
        );
      }
    }
    if (!rule.subjectsFromSpec) continue;

    const specLayers = [];
    for (const token of parsed.paths) {
      const id = specLayerId(token);
      if (typeof id === 'string') {
        if (!specLayers.includes(id)) specLayers.push(id);
      } else {
        violations.push(`${rule.id}: ${id.unclassified}.`);
      }
    }
    const mine = [...rule.subjects].sort();
    const theirs = [...specLayers].sort();
    if (mine.join(',') !== theirs.join(',')) {
      violations.push(
        `${rule.id}: subjects disagree with ${SPEC_PATH} §2.4 — guard has ` +
          `[${mine.join(', ')}], spec row has [${theirs.join(', ')}]. ` +
          `Reconcile the guard and the spec.`,
      );
    }
    if (rule.forbiddenCrates === 'spec') {
      const mineCrates = [...rule.specCrates].sort();
      const theirsCrates = [...parsed.crates].sort();
      if (mineCrates.join(',') !== theirsCrates.join(',')) {
        violations.push(
          `${rule.id}: crate families disagree with ${SPEC_PATH} §2.4 — guard expects ` +
            `[${mineCrates.join(', ')}], spec row has [${theirsCrates.join(', ')}].`,
        );
      }
    }
  }
  return violations;
}

/** F-07: walk `layer.path`, feed each source file to the shared tokenizer. */
function checkTsLayer(root, layer, rule, errors, violations) {
  const dir = resolve(root, layer.path);
  if (!existsSync(dir)) return 0;
  let files = 0;
  const walk = (current) => {
    for (const entry of readdirSync(current, { withFileTypes: true })) {
      const rel = manifestDir(join(current, entry.name), root);
      if (entry.isDirectory()) {
        if (SKIP_DIR_NAMES.has(entry.name) || isSkippedPath(rel)) continue;
        walk(join(current, entry.name));
        continue;
      }
      const ext = entry.name.slice(entry.name.lastIndexOf('.'));
      if (!SCAN_EXTENSIONS.has(ext)) continue;
      files += 1;
      const { code, literals } = scanCode(readFileSync(join(current, entry.name), 'utf8'));
      for (const forbidden of rule.tsForbid) {
        // A bare `fetch(` is a call, so it is matched against the blanked-out
        // source (comments and string bodies are already gone); a bare
        // `@tauri-apps/` would also match inside a comment, so it is matched
        // against the literal list too. Both are checked for every token: a
        // literal-only check for `XMLHttpRequest` missed `new XMLHttpRequest()`,
        // which is precisely the use the rule exists to forbid.
        const line = findForbiddenLine(code, forbidden) ?? findLiteralLine(literals, forbidden);
        if (line !== undefined) {
          violations.push(
            `${rule.id}  ${rel}:${line} contains \`${forbidden}\` — ${layer.path} must reach ` +
              `the backend through the platform client, not through Tauri IPC or the network directly.`,
          );
        }
      }
    }
  };
  try {
    walk(dir);
  } catch (cause) {
    errors.push(`${rule.id}: could not scan ${layer.path}: ${cause.message}`);
  }
  return files;
}

/**
 * 1-based line of `token` in blanked source, or `undefined`.
 *
 * `findCodeNeedle`, not `indexOf`: the code-channel needles are `fetch(` and
 * `XMLHttpRequest`, and a bare substring search reports `store.refetch()` and
 * `cache.prefetch()` as transports. The first developer to name a handle after
 * the API the package is avoiding would be told their correct code was broken —
 * and a guard that reports correct code as broken is a guard the team learns to
 * delete rather than satisfy. Same matcher `check-module-layers.mjs` uses, so
 * the two guards cannot drift into disagreeing about what counts as a call.
 *
 * `lineAtOffset` replaces an open-coded `slice().split('\n').length` so line
 * counting lives in one place too.
 *
 * @param {string} code comment-blanked source (see `scanCode`)
 * @param {string} token
 * @returns {number | undefined}
 */
function findForbiddenLine(code, token) {
  const at = findCodeNeedle(code, token);
  return at === -1 ? undefined : lineAtOffset(code, at);
}

/** 1-based line of the first string literal containing `token`. */
function findLiteralLine(literals, token) {
  return literals.find((l) => l.value.includes(token))?.line;
}

/**
 * Is one of a rule's subjects present — and what is the subject made of?
 *
 * Presence is resolved **by layer kind**, because the two kinds answer the
 * question from different sources, and answering a `ts` layer out of cargo's
 * index is not a weaker check. It is a check that can only ever say "no":
 * `packages/backend-client` is a pnpm package with no `Cargo.toml`, so it never
 * appears in `workspace_members` — while F-07 spent the same run scanning its 13
 * source files. `--require-layers=backend-client` therefore exited 1 on a layer
 * that was present, clean, and fully evaluated, and an unqualified
 * `DEFAULT_REQUIRED_LAYERS` containing it would have wedged CI permanently.
 *
 * `rust` subjects stay with `cargo metadata`: a directory that owns no
 * `Cargo.toml` in the resolved graph genuinely is not a crate, and the layers
 * that are supposed to be crates (F-06's `server`) must keep reporting that.
 *
 * @param {string} layerId
 * @param {Map<string, object[]>} membersByLayer
 * @param {string} root
 * @returns {{ path: string, kind: 'directory' | 'cargo metadata', present: boolean, members: object[] }}
 */
function resolveSubject(layerId, membersByLayer, root) {
  const layer = layerById(layerId);
  const path = layer?.path ?? layerId;
  if (layer?.kind === 'ts') {
    return { path, kind: 'directory', present: existsSync(resolve(root, path)), members: [] };
  }
  const members = membersByLayer.get(layerId) ?? [];
  return { path, kind: 'cargo metadata', present: members.length > 0, members };
}

/**
 * Run every rule.
 *
 * @param {{
 *   root: string,
 *   metadata?: object,
 *   specText?: string,
 *   env?: NodeJS.ProcessEnv,
 *   requireLayers?: string[],
 *   rules?: readonly object[],
 *   log?: (s: string) => void,
 *   error?: (s: string) => void,
 * }} options
 */
export function checkPlatformCrateBoundaries(options) {
  const {
    root,
    requireLayers = DEFAULT_REQUIRED_LAYERS,
    log = () => {},
    error = console.error,
  } = options;
  // The rule table is a parameter, not a constant, for the same reason
  // `checkSpecConsistency` takes one: the exemption mechanism has to be
  // testable without editing the production table.
  const rules = options.rules ?? RULES;
  const violations = [];
  const errors = [];
  const vacuous = [];
  const advisories = [];
  const exemptions = [];
  const evaluated = [];

  const metadata =
    options.metadata ?? runCargoMetadata({ cwd: root, env: options.env, log, error });
  let specText = options.specText;
  if (specText === undefined) {
    const specFile = resolve(root, SPEC_PATH);
    if (!existsSync(specFile)) {
      errors.push(`missing ${SPEC_PATH}; the guard cannot verify it implements the specification`);
      return {
        violations,
        errors,
        vacuous,
        advisories,
        exemptions,
        evaluated,
        summary: 'aborted: no spec',
      };
    }
    specText = readFileSync(specFile, 'utf8');
  }
  violations.push(...checkSpecConsistency(specText, rules));

  const index = buildWorkspaceIndex(metadata);
  for (const bad of index.unclassified) {
    errors.push(
      `unclassified workspace member ${bad.name ?? bad.id} (${bad.relDir ?? '?'}): ${bad.reason}`,
    );
  }

  const membersByLayer = new Map();
  for (const member of index.members.values()) {
    if (!membersByLayer.has(member.layer)) membersByLayer.set(member.layer, []);
    membersByLayer.get(member.layer).push(member);
  }

  // Package name → layer, for the layer-derived half of every forbidden set.
  const nameToLayer = new Map();
  for (const member of index.members.values()) nameToLayer.set(member.name, member.layer);

  const required = new Set(requireLayers);

  // member id → the rule that also constrains its manifest **declaration**
  // edges. Filled in by the rule loop; read by the declared-edge scan below.
  // A member that is *not* in this map is still scanned — its dormant `tauri*`
  // edges are reported as advisories — but it is never adjudicated by F-01.
  const declaredEdgeScope = new Map();

  for (const rule of rules) {
    const subjects = [];
    const tsLayers = [];
    for (const layerId of rule.subjects) {
      const resolved = resolveSubject(layerId, membersByLayer, root);
      if (!resolved.present) {
        const what =
          resolved.kind === 'directory' ? 'has no source directory' : 'has no workspace member';
        if (required.has(layerId)) {
          errors.push(
            `${rule.id}: required layer \`${resolved.path}\` ${what}. ` +
              `Requested by --require-layers / ARCH_GUARD_REQUIRED_LAYERS.`,
          );
        } else {
          vacuous.push({ rule: rule.id, layer: layerId, path: resolved.path, reason: 'absent' });
        }
        continue;
      }
      if (resolved.kind === 'directory') tsLayers.push(layerId);
      else subjects.push(...resolved.members);
    }

    // Source-text rules never reach the closure walk below, so they answer here
    // and skip the layer-derived forbidden-set work that is meaningless for them.
    if (rule.tsForbid) {
      for (const layerId of tsLayers) {
        const layer = layerById(layerId);
        const files = checkTsLayer(root, layer, rule, errors, violations);
        // Present, scanned, nothing found — that is a pass, not a vacuous rule.
        // Only a directory holding no scannable source at all has nothing to
        // check, and conflating the two is what made a clean `backend-client`
        // report itself as "no packages/backend-client yet" in the same run that
        // evaluated it.
        if (files > 0)
          evaluated.push({ rule: rule.id, subjects: [`${layer.path}/ (${files} file(s))`] });
        else vacuous.push({ rule: rule.id, layer: layerId, path: layer.path, reason: 'empty' });
      }
      continue;
    }

    // A bundle necessarily links concrete drivers transitively. Check the
    // immediate edges, including renamed, dev and never-enabled optional deps.
    if (rule.directSubject) {
      for (const member of subjects.filter((m) => m.relDir === rule.directSubject)) {
        evaluated.push({ rule: rule.id, subjects: [member.name] });
        const direct = new Set(
          (index.byId.get(member.id)?.dependencies ?? []).map((dep) => dep.name),
        );
        for (const dep of index.nodeById.get(member.id)?.deps ?? []) {
          direct.add(index.byId.get(dep.pkg)?.name);
        }
        for (const pkg of membersByLayer.get(rule.directLayer) ?? []) {
          if (pkg.relDir !== rule.via && direct.has(pkg.name)) {
            violations.push(
              `${rule.id}  ${member.name} (${member.relDir}/Cargo.toml) → ${pkg.name}: ${rule.note}.`,
            );
          }
        }
      }
      continue;
    }

    const forbiddenNames = new Set();
    if (rule.allowedLayers) {
      // Fail-closed inversion: everything not explicitly allowed is forbidden.
      const allowed = new Set(rule.allowedLayers);
      for (const layer of LAYERS) {
        if (layer.kind !== 'rust' || allowed.has(layer.id)) continue;
        for (const member of membersByLayer.get(layer.id) ?? []) forbiddenNames.add(member.name);
      }
    } else {
      for (const member of index.members.values()) {
        if (rule.forbiddenLayers.includes(member.layer)) forbiddenNames.add(member.name);
      }
    }

    const families =
      rule.forbiddenCrates === 'spec'
        ? parseSpecRow(findSpecRow(specText, rule.id) ?? '').crates
        : rule.forbiddenCrates;
    // The family tokens, normalized: `tauri*` in §2.4 is the family `tauri`.
    const familyTokens = families.map((f) => f.replace(/\*$/, ''));
    if (subjects.length === 0) continue;
    evaluated.push({ rule: rule.id, subjects: subjects.map((s) => s.name) });

    // ── Exemptions ──────────────────────────────────────────────────────────
    //
    // The only legitimate way for a subject to keep a forbidden edge is a
    // written-down exemption: member + family + reason, listed in the rule
    // table. Two properties make it different from "an advisory instead of a
    // violation":
    //
    //   * it is **visible** — the guard prints it on every run, so a reader can
    //     see that the edge is allowed rather than missing;
    //   * it is **honest** — an entry that names a member which is not a
    //     subject, or a family the rule does not forbid, is an **error**. A
    //     stale exemption protects nothing while looking like it does, which
    //     is the silent-pass failure this guard exists to prevent.
    const ruleExemptions = rule.exemptions ?? [];
    for (const exemption of ruleExemptions) {
      if (!subjects.some((s) => s.name === exemption.member)) {
        errors.push(
          `${rule.id}: exemption names \`${exemption.member}\`, which is not a subject of this ` +
            `rule. A stale exemption protects nothing while looking like it does — delete it, ` +
            `or point it at a member this rule actually covers.`,
        );
      }
      if (!familyTokens.includes(exemption.family)) {
        errors.push(
          `${rule.id}: exemption for \`${exemption.member}\` names the family ` +
            `\`${exemption.family}\`, which this rule does not forbid ` +
            `(${familyTokens.join(', ') || 'none'}).`,
        );
      }
    }
    /** The exemption covering `member` for `family`, or null. */
    const exemptionFor = (memberName, family) =>
      ruleExemptions.find((e) => e.member === memberName && e.family === family) ?? null;

    // Rules that also constrain the manifest's **declaration** edges register
    // their subjects here, so the declared-edge scan below knows which members
    // it may adjudicate and which it may only report.
    if (rule.declaredEdges) {
      for (const member of subjects) {
        declaredEdgeScope.set(member.id, {
          ruleId: rule.id,
          note: rule.note,
          families: familyTokens,
          exemptions: ruleExemptions,
        });
      }
    }

    for (const member of subjects) {
      if (rule.allowedDirectCrates) {
        // Include optional/renamed and dev/build declarations as well as the
        // resolved normal/build graph. A neutral values leaf cannot import
        // another crate through an inactive feature.
        const direct = new Set(
          (index.byId.get(member.id)?.dependencies ?? []).map((dep) => dep.name),
        );
        for (const dep of index.nodeById.get(member.id)?.deps ?? []) {
          direct.add(index.byId.get(dep.pkg)?.name);
        }
        for (const name of direct) {
          if (!rule.allowedDirectCrates.includes(name)) {
            violations.push(
              `${rule.id}  ${member.name} (${member.relDir}/Cargo.toml) → ${name}: not an allowed direct dependency.`,
            );
          }
        }
      }
      const closure = normalBuildClosure(index, member.id);
      for (const pkgId of closure) {
        if (pkgId === member.id) continue;
        const pkg = index.byId.get(pkgId);
        if (!pkg) continue;
        const viaLayer =
          forbiddenNames.has(pkg.name) ||
          rule.forbiddenBySubject?.[member.layer]?.includes(index.members.get(pkgId)?.layer);
        const family = familyTokens.find((f) => matchesCrateFamily(pkg.name, f));
        const viaFamily = family !== undefined;
        if (!viaLayer && !viaFamily) continue;
        // An exemption covers the **family** side only: a member allowed to
        // depend on `tauri*` is still forbidden from depending on the host.
        if (viaFamily) {
          const exemption = exemptionFor(member.name, family);
          if (exemption) {
            exemptions.push(
              `${rule.id}  ${member.name} (${member.relDir}/Cargo.toml) → ${pkg.name} is exempt ` +
                `from the \`${family}\` ban: ${exemption.reason}`,
            );
            continue;
          }
        }
        const why = viaFamily
          ? 'crate family'
          : `${pkg.name}'s layer (${nameToLayer.get(pkg.name) ?? 'external'})`;
        violations.push(
          `${rule.id}  ${member.name} (${member.relDir}/Cargo.toml) → ${pkg.name} in its ` +
            `normal+build closure [${why}]: ${rule.note}.`,
        );
      }
    }
  }

  // ── The declared-edge half of F-01 ───────────────────────────────────────
  //
  // §2.4's note under the table: F-01 covers **both** sides — the resolved
  // closure and the manifest's declaration edges. The resolve graph is
  // feature-resolved, so an optional edge behind a feature nobody enables is
  // not in `resolve.deps[]` at all and no closure walk can ever see it.
  // Measured at 2530161ac, redis declared two tauri edges — `tauri-plugin`
  // (build-dependencies) and `tauri` (dependencies, `optional = true` behind a
  // feature no member enables) — and only the first was in the graph.
  //
  // **The subject scope is the rule's, not the workspace's.** F-01's subjects
  // are the `driver` layer (`crates/drivers/*`), so:
  //
  //   * a dormant `tauri*` edge in a **driver** is a violation;
  //   * the same edge in a non-driver member is not an F-01 violation because
  //     F-01's subjects are drivers. Other rules still reject such dependencies
  //     in core and server layers.
  //
  // Deliberately scoped to declared-minus-resolved (D∖R), not declared-in-full:
  //   * a declared edge that DID resolve is already a violation above, and
  //     printing it twice would make the count look like a second finding;
  //   * a purely transitive edge (`tauri-utils` for redis) appears in neither
  //     set here and stays the closure walk's to report.
  // The two are complements, not two views of one set. Measured on this repo:
  // redis DECLARES {tauri, tauri-plugin} and RESOLVES {tauri-plugin,
  // tauri-utils} — neither contains the other, so each scan sees exactly one
  // crate the other cannot. Take set differences, never sizes.
  for (const member of index.members.values()) {
    let manifest;
    try {
      manifest = readFileSync(member.manifestPath, 'utf8');
    } catch (err) {
      // **Fail-closed.** This used to be an advisory and a `continue`, which was
      // the one non-fail-closed asymmetry in the gate: the member's declaration
      // edges went unread and the gate still reported clean. Now that F-01
      // adjudicates declaration edges, that same hole would swallow a real
      // violation, so a manifest that cannot be read is an **error**. The
      // trigger is narrow — `member.manifestPath` is the very path
      // `cargo metadata` just read successfully — but narrow is not the same as
      // harmless.
      errors.push(
        `read?  ${member.name} (${member.relDir}/Cargo.toml) could not be read for declared ` +
          `dependencies (${err.code ?? err.message}). The gate refuses to report a member ` +
          `whose manifest it could not read.`,
      );
      continue;
    }
    const scope = declaredEdgeScope.get(member.id);
    const families = scope ? scope.families : [TAURI_FAMILY];
    const closure = normalBuildClosure(index, member.id);
    const resolvedNames = new Set(
      [...closure].map((id) => index.byId.get(id)?.name).filter(Boolean),
    );
    const dormant = declaredDependencies(manifest)
      .filter((d) => families.some((f) => matchesCrateFamily(d.name, f)))
      .filter((d) => !resolvedNames.has(d.name));
    if (dormant.length === 0) continue;
    const where = dormant
      .map((d) => `${d.name} in [${d.target === null ? d.kind : `target.${d.target}.${d.kind}`}]`)
      .sort()
      .join(', ');
    if (!scope) {
      advisories.push(
        `F-01?  ${member.name} (${member.relDir}/Cargo.toml) declares ${where}, which the ` +
          `resolved graph does not contain. Not blocking: F-01's subjects are ` +
          `\`crates/drivers/*\`, and \`${member.name}\` is not one of them.`,
      );
      continue;
    }
    // An exemption covers the family side here too: a member allowed to
    // declare `tauri*` is allowed to declare it, resolved or dormant.
    const exemption = scope.exemptions.find(
      (e) => e.member === member.name && scope.families.includes(e.family),
    );
    if (exemption) {
      exemptions.push(
        `${scope.ruleId}  ${member.name} (${member.relDir}/Cargo.toml) declares ${where}, which ` +
          `is exempt from the \`${exemption.family}\` ban: ${exemption.reason}`,
      );
      continue;
    }
    violations.push(
      `${scope.ruleId}  ${member.name} (${member.relDir}/Cargo.toml) declares ${where}, which ` +
        `the resolved graph does not contain: ${scope.note}.`,
    );
  }

  // `evaluated.length` counts only rules that found at least one subject, so a
  // bare count reads stronger than the evidence: measured at c3cf61fef this
  // guard says "1 rule(s) evaluated over 16 crate(s)" while 11 rule×subject
  // combos print VACUOUS, i.e. 6 of the 7 F-rows produced no verdict at all.
  // "PASS — …" then invites reading the spec as fully checked when the truth is
  // "everything that could be checked was checked". The vacuous count is
  // already computed and already printed per line; naming it here costs nothing
  // and is the only place a reader is told the denominator.
  const subjectSlots = evaluated.reduce((n, e) => n + e.subjects.length, 0);
  const summary =
    `${index.members.size} workspace member(s) classified, ${evaluated.length} rule(s) evaluated over ` +
    `${subjectSlots} crate(s), ${vacuous.length} rule×subject combo(s) vacuous: ` +
    `${violations.length} violation(s), ${errors.length} error(s), ${advisories.length} advisory(ies)` +
    `${exemptions.length > 0 ? `, ${exemptions.length} exemption(s)` : ''}`;
  return { violations, errors, vacuous, advisories, exemptions, evaluated, summary, index };
}

function parseArgs(argv) {
  const args = { requireLayers: [...DEFAULT_REQUIRED_LAYERS], root: process.cwd() };
  for (const arg of argv) {
    if (arg.startsWith('--root=')) args.root = resolve(arg.slice('--root='.length));
    else if (arg.startsWith('--require-layers='))
      args.requireLayers = arg
        .slice('--require-layers='.length)
        .split(',')
        .map((s) => s.trim())
        .filter(Boolean);
    else if (arg === '--help') args.help = true;
    else throw new Error(`unknown argument: ${arg}`);
  }
  const envRequired = process.env.ARCH_GUARD_REQUIRED_LAYERS;
  if (envRequired)
    args.requireLayers.push(
      ...envRequired
        .split(',')
        .map((s) => s.trim())
        .filter(Boolean),
    );
  return args;
}

/**
 * The verdict word for one evaluated rule's summary line.
 *
 * The per-rule line used to print `ok` unconditionally, so a run whose
 * `VIOLATION F-11 …` line sat six lines above also printed `ok F-11: …` — the
 * same run contradicting itself, and the last line a reader sees before the
 * `FAIL` summary. Attribution includes violations and scan errors, by prefix because every rule diagnostic in
 * this file opens with the rule id (`F-11: …` from the spec cross-check,
 * `F-11  …` from the closure walk and the F-07 source scan).
 *
 * Display only: the exit code still comes from `violations.length +
 * errors.length`, so this cannot turn a red gate green or the reverse.
 *
 * @param {string} ruleId
 * @param {string[]} violations
 * @param {string[]} errors
 * @returns {'ok' | 'fail'}
 */
export function ruleVerdict(ruleId, violations, errors = []) {
  const blamed = [...violations, ...errors].some(
    (line) => line.startsWith(`${ruleId}:`) || line.startsWith(`${ruleId} `),
  );
  return blamed ? 'fail' : 'ok';
}

export function runCli({ argv = process.argv.slice(2), env = process.env } = {}) {
  const out = (s) => process.stdout.write(`${s}\n`);
  const err = (s) => process.stderr.write(`${s}\n`);

  let args;
  try {
    args = parseArgs(argv);
  } catch (cause) {
    err(`${PREFIX} ${cause.message}`);
    return 2;
  }
  if (args.help) {
    out(
      `${PREFIX} usage: node scripts/check-platform-crate-boundaries.mjs ` +
        `[--root=<dir>] [--require-layers=<layerId,...>]\n` +
        `${PREFIX} layers: ${LAYERS.map((l) => `${l.id}=${l.path}`).join('  ')}`,
    );
    return 0;
  }

  let result;
  try {
    result = checkPlatformCrateBoundaries({ ...args, env, log: out, error: err });
  } catch (cause) {
    err(`${PREFIX} ${cause.message}`);
    return 2;
  }

  for (const layer of result.vacuous) {
    // Two different sentences for two different situations. "No <path> yet"
    // means the rule is armed against something that is not on disk; "no
    // scannable source" means the directory is there but empty of the files the
    // rule reads. Collapsing them would let the first hide behind the second.
    out(
      layer.reason === 'empty'
        ? `${PREFIX} VACUOUS  ${layer.rule}: \`${layer.path}\` holds no scannable source — rule armed, nothing to check`
        : `${PREFIX} VACUOUS  ${layer.rule}: no \`${layer.path}\` yet — rule armed, nothing to check`,
    );
  }
  for (const line of result.advisories) out(`${PREFIX} ADVISORY ${line}`);
  // Printed before the violations: an exemption is a *decision* the guard made
  // on the rule table's authority, and a reader who sees a red F-01 line has to
  // be able to tell "allowed on purpose" from "missed".
  for (const line of result.exemptions) out(`${PREFIX} EXEMPT   ${line}`);
  for (const line of result.violations) err(`${PREFIX} VIOLATION ${line}`);
  for (const line of result.errors) err(`${PREFIX} ERROR    ${line}`);
  for (const rule of result.evaluated) {
    out(
      `${PREFIX} ${ruleVerdict(rule.rule, result.violations, result.errors)} ${rule.rule}: ` +
        rule.subjects.join(', '),
    );
  }

  const failed = result.violations.length + result.errors.length;
  out(`${PREFIX} ${failed === 0 ? 'PASS' : 'FAIL'} — ${result.summary}`);
  return failed === 0 ? 0 : 1;
}

if (isDirectInvocation(import.meta.url)) {
  process.exitCode = runCli();
}
