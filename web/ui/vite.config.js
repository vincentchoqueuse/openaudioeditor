// vite.config.js — dev server and build of the web app. The engines are served from where cargo builds them, without
// copies: editor.wasm and analysis.wasm from target/wasm32-unknown-unknown/release (`just wasm`); `vite build` emits
// them next to the app. Relative base: the site works from any folder (GitHub Pages). The build ends by writing into
// the service worker (public/sw.js) the list of the site's files and a version made from their contents.
import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { readFileSync, writeFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve, relative, sep } from 'node:path';
import { createHash } from 'node:crypto';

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

// The built site's files, listed in its service worker with a version made from their contents: what it fetches
// to work with no network, and what tells a visit that a new build is there.
function offline() {
  let out = '';
  const walk = (dir) => readdirSync(dir, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? walk(resolve(dir, e.name)) : [resolve(dir, e.name)]));
  return {
    name: 'oaeditor-offline',
    apply: 'build',
    configResolved(config) { out = resolve(config.root, config.build.outDir); },
    closeBundle() {
      const sw = resolve(out, 'sw.js');
      if (!existsSync(sw)) return; // the build failed before writing
      const hash = createHash('sha256'), files = [];
      for (const f of walk(out).sort()) {
        const name = relative(out, f).split(sep).join('/');
        if (name === 'sw.js' || name.endsWith('.map')) continue;
        files.push(name);
        hash.update(name).update(readFileSync(f));
      }
      const blank = "const BUILD = { version: 'dev', files: [] };", code = readFileSync(sw, 'utf8');
      if (!code.includes(blank)) throw new Error('sw.js: the BUILD line the build fills in is not there');
      writeFileSync(sw, code.replace(blank, `const BUILD = ${JSON.stringify({ version: hash.digest('hex').slice(0, 12), files })};`));
    },
  };
}

export default defineConfig({ plugins: [svelte(), engines(), offline()], base: './' });
