import { existsSync } from 'node:fs';
import tailwindcss from '@tailwindcss/vite';
import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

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
export default defineConfig(({ command, mode }) => {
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
  return {
    base: './',
    plugins: runeOnly
      ? [
          {
            name: 'rune-no-react-bundle',
            generateBundle(_options, bundle) {
              for (const file of Object.values(bundle)) {
                if (
                  file.type === 'chunk' &&
                  Object.keys(file.modules).some((id) =>
                    /(?:^|[/\\])(?:frontend|react|react-dom)(?:[/\\]|$)/.test(id),
                  )
                ) {
                  this.error('The Rune-only Web build must not bundle the React frontend.');
                }
              }
            },
          },
        ]
      : [react(), tailwindcss()],
    clearScreen: false,
    server: {
      port: 5174,
      strictPort: true,
    },
    resolve: {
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
