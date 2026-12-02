import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { runInNewContext } from 'node:vm';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { createServer } from 'vite';

const documentUrl = new URL('../index.html', import.meta.url);

function openPage(storage) {
  const html = readFileSync(documentUrl, 'utf8');
  const head = html.match(/<head>([\s\S]+)<\/head>/)[1];
  const script = head.match(/<script src="(\/[^"]+)"\s*><\/script>/);
  assert.ok(script, 'The theme needs a synchronous, same-origin head script');
  assert.ok(script.index < head.indexOf('rel="stylesheet"'), 'Resolve the theme before loading styles');

  const root = { dataset: { theme: 'dark' } };
  const meta = { content: '#17151b' };
  const window = new EventTarget();
  const source = readFileSync(new URL(`public${script[1]}`, documentUrl), 'utf8');
  runInNewContext(source, {
    document: { documentElement: root, querySelector: () => meta },
    window, localStorage: storage, Event,
  });
  return { root, meta, window };
}

test('applies the stored theme and browser theme color before mounting the app', () => {
  const { root, meta } = openPage({ getItem: () => 'light' });
  assert.equal(root.dataset.theme, 'light');
  assert.equal(meta.content, '#f7f0e2');
});

test('uses Shadowfell when the saved theme is unknown', () => {
  const { root, meta } = openPage({ getItem: () => 'system' });
  assert.equal(root.dataset.theme, 'dark');
  assert.equal(meta.content, '#17151b');
});

test('keeps theme selection usable when storage is denied', () => {
  const denied = () => { throw new Error('Storage disabled'); };
  const { root, window } = openPage({ getItem: denied, setItem: denied });
  assert.equal(root.dataset.theme, 'dark');
  window.grimoriaAppearance.setTheme('light');
  assert.equal(root.dataset.theme, 'light');
});

test('persists theme changes across pages in the same profile', () => {
  const store = new Map();
  const localStorage = { getItem: key => store.get(key), setItem: (key, value) => store.set(key, value) };
  openPage(localStorage).window.grimoriaAppearance.setTheme('light');
  assert.equal(openPage(localStorage).root.dataset.theme, 'light');
});

test('renders a labelled theme selector without browser globals', async () => {
  const vite = await createServer({
    root: fileURLToPath(new URL('../', import.meta.url)),
    configFile: false,
    plugins: [svelte()],
    server: { middlewareMode: true, ws: false, watch: null },
  });
  try {
    const [{ default: ThemeChoice }, { render }] = await Promise.all([
      vite.ssrLoadModule('/src/settings/ThemeChoice.svelte'),
      vite.ssrLoadModule('svelte/server'),
    ]);
    const { body } = render(ThemeChoice);
    assert.match(body, /<label for="([^"]+)"[^>]*>Tema<\/label>\s*<select id="\1"(?:\s|>)/);
    assert.match(body, /<option\b(?=[^>]*\bvalue="dark")(?=[^>]*\sselected(?:\s|=|>))[^>]*>Shadowfell<\/option>/);
    assert.match(body, /<option\b(?=[^>]*\bvalue="light")(?![^>]*\sselected(?:\s|=|>))[^>]*>Celestia<\/option>/);
  } finally {
    await vite.close();
  }
});
