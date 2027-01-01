import { existsSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { defineConfig, normalizePath, type PluginOption } from 'vite';

/**
 * Browser host build config.
 *
 * This browser build uses Vite's default `VITE_` env prefix and does not
 * expose native host variables.
 *
 * `base: './'` keeps every asset reference relative, which is what the
 * same-origin static deployment (WR-E5: the server host serves `dist/`
 * directly) needs; a sub-path mount keeps working without a rebuild.
 *
 * The Tailwind pipeline is shared through `@datazen/frontend`'s global CSS
 * and the browser package's config.
 */
export default defineConfig(async ({ command, mode }) => {
  const runeOnly = mode === 'rune';
  if (command === 'build' && runeOnly) {
    for (const asset of ['app.js', 'app_bg.wasm']) {
      if (!existsSync(new URL(`./public/rune-ui/${asset}`, import.meta.url))) {
        throw new Error(
          `Missing Rune asset ${asset}. Run pnpm --filter datazen-web build:rune-only.`,
        );
      }
    }
  }
  const entry = normalizePath(fileURLToPath(new URL('./src/main.tsx', import.meta.url)));
  const plugins: PluginOption[] = runeOnly
    ? [
        {
          name: 'rune-only-entry',
          enforce: 'pre',
          load(id: string) {
            // Replace the HTML entry module before resolving its imports. Merely
            // tree-shaking the React branch still loads the legacy source graph.
            if (normalizePath(id) === entry) {
              return "import { startRuneUi } from './rune-ui'; void startRuneUi();";
            }
          },
          generateBundle() {
            for (const id of this.getModuleIds()) {
              if (/(?:^|[/\\])(?:frontend|react|react-dom)(?:[/\\]|$)/.test(id)) {
                this.error('The Rune-only Web build must not resolve the React frontend.');
              }
            }
          },
        },
      ]
    : [
        (await import('@vitejs/plugin-react')).default(),
        (await import('@tailwindcss/vite')).default(),
      ];
  return {
    base: './',
    plugins,
    clearScreen: false,
    server: {
      port: 5174,
      strictPort: true,
    },
    resolve: runeOnly
      ? undefined
      : {
          // The host editor and @codemirror/lint must share one @codemirror/state and
          // one @codemirror/view, or the linter's ViewPlugin attaches to a
          // different instance and never schedules.
          dedupe: ['@codemirror/state', '@codemirror/view'],
        },
    build: {
      outDir: runeOnly ? 'dist-rune' : 'dist',
    },
  };
});
