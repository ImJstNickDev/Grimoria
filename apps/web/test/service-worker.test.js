import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { runInNewContext } from 'node:vm';

test('reuses the cached public shell for both document URLs and lets API requests reach the server', async () => {
  const origin = 'http://localhost';
  const shell = new Response('cached shell');
  let handleFetch;
  const worker = readFileSync(new URL('../service-worker.js', import.meta.url), 'utf8');
  runInNewContext(worker, {
    __SHELL_CACHE_NAME__: 'grimoria-shell-fixture',
    __SHELL_ASSETS__: ['/'],
    self: {
      location: { origin },
      addEventListener(type, listener) {
        if (type === 'fetch') handleFetch = listener;
      },
    },
    caches: {
      open: async () => ({ match: async path => path === '/' ? shell : undefined }),
    },
    URL,
  });

  function intercept(path, mode) {
    let response;
    handleFetch({
      request: { url: origin + path, method: 'GET', mode },
      respondWith(value) { response = value; },
    });
    return response;
  }

  assert.equal(await intercept('/', 'navigate'), shell);
  assert.equal(await intercept('/index.html', 'navigate'), shell);
  assert.equal(intercept('/api/v1/status', 'cors'), undefined);
});
