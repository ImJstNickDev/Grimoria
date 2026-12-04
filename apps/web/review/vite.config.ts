import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';

const web = new URL('../', import.meta.url);

export default defineConfig({
  root: fileURLToPath(web),
  cacheDir: 'node_modules/.vite-character-review',
  plugins: [svelte()],
  server: { host: '127.0.0.1', port: 5187, strictPort: true },
  build: {
    outDir: 'review/dist',
    rolldownOptions: { input: fileURLToPath(new URL('./runtime/index.html', import.meta.url)) },
  },
});
