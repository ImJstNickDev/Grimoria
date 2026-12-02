import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig, type Plugin } from 'vite';

function includeDependencyLicenses(): Plugin {
  const licenses = {
    'dm-sans-OFL.txt': new URL(import.meta.resolve('@fontsource-variable/dm-sans/LICENSE')),
    'marcellus-OFL.txt': new URL(import.meta.resolve('@fontsource/marcellus/LICENSE')),
    'newsreader-OFL.txt': new URL(import.meta.resolve('@fontsource-variable/newsreader/LICENSE')),
    'lucide-LICENSE.txt': new URL('../LICENSE', import.meta.resolve('@lucide/svelte')),
  };

  return {
    name: 'grimoria-dependency-licenses',
    apply: 'build',
    generateBundle() {
      for (const [name, path] of Object.entries(licenses)) {
        this.emitFile({ type: 'asset', fileName: `licenses/${name}`, source: readFileSync(path) });
      }
    },
  };
}

function precacheShell(): Plugin {
  const publicAssets = [
    'appearance.js',
    'design-tokens.css',
    'manifest.webmanifest',
    'icons/grimoria-192.png',
    'icons/grimoria-512.png',
  ];

  return {
    name: 'grimoria-precache-shell',
    apply: 'build',
    generateBundle: {
      order: 'post',
      handler(_options, bundle) {
        const worker = readFileSync(new URL('./service-worker.js', import.meta.url), 'utf8');
        const fingerprint = createHash('sha256').update(worker);
        const files = new Map(publicAssets.map((asset) => [
          `/${asset}`, readFileSync(new URL(`./public/${asset}`, import.meta.url)),
        ]));
        for (const [path, content] of files) fingerprint.update(path).update(content);
        for (const name of Object.keys(bundle).sort()) {
          const output = bundle[name];
          fingerprint.update(name).update(output.type === 'asset' ? output.source : output.code);
        }
        const cacheName = `grimoria-shell-${fingerprint.digest('hex').slice(0, 20)}`;
        const pin = (path: string) => `${path}?grimoria-shell=${cacheName}`;
        const index = bundle['index.html'];
        if (index?.type !== 'asset' || typeof index.source !== 'string') {
          throw new Error('Missing built Grimoria document');
        }
        index.source = index.source
          .replace('<head>', `<head>\n    <meta name="grimoria-shell" content="${cacheName}" />`);
        for (const path of files.keys()) {
          index.source = index.source
            .replaceAll(`href="${path}"`, `href="${pin(path)}"`)
            .replaceAll(`src="${path}"`, `src="${pin(path)}"`);
        }
        const manifestPath = '/manifest.webmanifest';
        const manifest = JSON.parse(files.get(manifestPath)!.toString()) as { icons: { src: string }[] };
        for (const icon of manifest.icons) icon.src = pin(icon.src);
        const manifestSource = JSON.stringify(manifest, null, 2) + '\n';
        this.emitFile({ type: 'asset', fileName: 'manifest.webmanifest', source: manifestSource });

        const contents = new Map<string, Uint8Array | string>(files);
        contents.set(manifestPath, manifestSource);
        contents.set('/', index.source);
        for (const [name, output] of Object.entries(bundle)) {
          if (name.startsWith('assets/')) contents.set(`/${name}`, output.type === 'asset' ? output.source : output.code);
        }
        const integrity = Object.fromEntries([...contents].map(([path, bytes]) => [
          path, `sha256-${createHash('sha256').update(bytes).digest('base64')}`,
        ]));

        this.emitFile({
          type: 'asset',
          fileName: 'sw.js',
          source: worker
            .replace('__SHELL_CACHE_NAME__', JSON.stringify(cacheName))
            .replace('__SHELL_ASSETS__', JSON.stringify([...contents.keys()]))
            .replace('__SHELL_INTEGRITY__', JSON.stringify(integrity)),
        });
      },
    },
  };
}

const devServer = process.env.GRIMORIA_DEV_SERVER_URL ?? 'http://127.0.0.1:8080';

export default defineConfig({
  plugins: [svelte(), includeDependencyLicenses(), precacheShell()],
  server: {
    proxy: {
      '/api': devServer,
      '/socket.io': { target: devServer, ws: true },
    },
  },
});
