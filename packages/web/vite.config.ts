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
export default defineConfig({
  base: './',
  plugins: [react(), tailwindcss()],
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
    outDir: 'dist',
  },
});
