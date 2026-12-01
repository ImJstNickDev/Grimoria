import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig, type Plugin } from 'vite';

function precacheShell(): Plugin {
  const publicAssets = [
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
        for (const asset of publicAssets) {
          fingerprint.update(readFileSync(new URL(`./public/${asset}`, import.meta.url)));
        }
        for (const name of Object.keys(bundle).sort()) {
          const output = bundle[name];
          fingerprint.update(name).update(output.type === 'asset' ? output.source : output.code);
        }
        const cacheName = `grimoria-shell-${fingerprint.digest('hex').slice(0, 20)}`;
        const assets = ['/', ...publicAssets.map((asset) => `/${asset}`)];
        assets.push(...Object.keys(bundle).filter((name) => name.startsWith('assets/')).map((name) => `/${name}`));

        this.emitFile({
          type: 'asset',
          fileName: 'sw.js',
          source: worker
            .replace('__SHELL_CACHE_NAME__', JSON.stringify(cacheName))
            .replace('__SHELL_ASSETS__', JSON.stringify(assets)),
        });
      },
    },
  };
}

const devServer = process.env.GRIMORIA_DEV_SERVER_URL ?? 'http://127.0.0.1:8080';

export default defineConfig({
  plugins: [svelte(), precacheShell()],
  server: {
    proxy: {
      '/api': devServer,
      '/socket.io': { target: devServer, ws: true },
    },
  },
});
