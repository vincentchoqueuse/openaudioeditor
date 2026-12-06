// vite.config.js — dev server and build of the web app. The engines are served from where cargo builds them, without
// copies: editor.wasm and analysis.wasm from target/wasm32-unknown-unknown/release (`just wasm`); `vite build` emits
// them next to the app. Relative base: the site works from any folder (GitHub Pages).
import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { readFileSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';

const WASM_DIR = resolve(__dirname, '../../target/wasm32-unknown-unknown/release');
const ENGINES = ['editor.wasm', 'analysis.wasm'];
const missing = (f) => `${f} not built: run \`just wasm\``;

function engines() {
  return {
    name: 'oaeditor-engines',
    configureServer(server) {
      server.watcher.add(ENGINES.map((f) => resolve(WASM_DIR, f)));
      server.middlewares.use((req, res, next) => {
        const name = ENGINES.find((f) => (req.url ?? '').split('?')[0].endsWith('/' + f));
        if (!name) return next();
        const file = resolve(WASM_DIR, name);
        if (!existsSync(file)) { res.statusCode = 404; res.end(missing(name)); return; }
        res.setHeader('Content-Type', 'application/wasm');
        res.setHeader('Cache-Control', 'no-store');
        res.end(readFileSync(file));
      });
    },
    generateBundle() {
      for (const f of ENGINES) {
        const file = resolve(WASM_DIR, f);
        if (!existsSync(file)) this.error(missing(f));
        this.emitFile({ type: 'asset', fileName: f, source: readFileSync(file) });
      }
    },
  };
}

export default defineConfig({ plugins: [svelte(), engines()], base: './' });
