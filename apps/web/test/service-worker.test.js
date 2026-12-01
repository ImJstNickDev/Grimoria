import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { runInNewContext } from 'node:vm';

const origin = 'https://table.example';
const current = 'grimoria-shell-22222222222222222222';
const previous = 'grimoria-shell-11111111111111111111';
const staging = 'grimoria-pwa-stage-33333333333333333333';
const earlierStage = 'grimoria-pwa-stage-11111111111111111111-attempt';
const currentStage = 'grimoria-pwa-stage-22222222222222222222-attempt';
const laterDuplicate = 'grimoria-pwa-stage-22222222222222222222-later';
const worker = readFileSync(new URL('../service-worker.js', import.meta.url), 'utf8');

function fixture() {
  const listeners = new Map();
  const registration = { installing: {}, waiting: null };
  const activeWorker = { state: 'activating' };
  const caches = new Map([
    [current, new Map([['/', new Response('current document')], ['/icons/grimoria-192.png', new Response('current icon')]])],
    [previous, new Map([['/', new Response('old document')], ['/icons/grimoria-192.png', new Response('old icon')], ['/assets/old-asset.js', new Response('old asset')]])],
    [earlierStage, new Map([['/', new Response('superseded build')]])],
    [currentStage, new Map([['/', new Response('completed document')], ['/icons/grimoria-192.png', new Response('completed icon')]])],
    [staging, new Map()],
    [laterDuplicate, new Map()],
    ['unrelated', new Map()],
  ]);
  const clients = [{ id: 'tab-a', url: `${origin}/`, postMessage() {} }, { id: 'tab-b', url: `${origin}/index.html`, postMessage() {} }];
  const intercept = (path, mode, method = 'GET') => {
    let result;
    listeners.get('fetch')({
      request: { url: origin + path, method, mode },
      respondWith(value) { result = value; },
    });
    return result;
  };
  const message = (client, data) => {
    let done;
    listeners.get('message')?.({ source: client, data, waitUntil(promise) { done = promise; } });
    return done;
  };

  function lifecycle(type) {
    let done;
    listeners.get(type)({ waitUntil(promise) { done = promise; } });
    return done;
  }

  runInNewContext(worker, {
    __SHELL_CACHE_NAME__: current,
    __SHELL_ASSETS__: ['/', '/icons/grimoria-192.png'],
    __SHELL_INTEGRITY__: { '/': 'sha256-fixture', '/icons/grimoria-192.png': 'sha256-fixture' },
    self: {
      location: { origin },
      registration,
      serviceWorker: activeWorker,
      clients: { matchAll: async () => clients.slice(), claim: async () => {} },
      addEventListener(type, listener) { listeners.set(type, listener); },
    },
    caches: {
      keys: async () => [...caches.keys()],
      delete: async (name) => caches.delete(name),
      match: async (path, { cacheName }) => caches.get(cacheName)?.get(path)?.clone(),
      open: async (name) => {
        if (!caches.has(name)) caches.set(name, new Map());
        const entries = caches.get(name);
        return {
          keys: async () => [...entries.keys()],
          match: async (path) => entries.get(path)?.clone(),
          put: async (path, response) => entries.set(path, response.clone()),
        };
      },
    },
    fetch: async () => new Response('network'),
    URL,
  });

  return { intercept, message, clients, caches, lifecycle, registration, activeWorker };
}

test('loads the active document, keeps assets pinned to the old document and bypasses API data', async () => {
  const { intercept } = fixture();
  assert.equal(await (await intercept('/', 'navigate')).text(), 'current document');
  assert.equal(await (await intercept('/index.html', 'navigate')).text(), 'current document');
  assert.equal(await (await intercept(`/icons/grimoria-192.png?grimoria-shell=${previous}`, 'no-cors')).text(), 'old icon');
  assert.equal(await (await intercept('/assets/old-asset.js', 'cors')).text(), 'old asset');
  assert.equal(intercept(`/api/v1/campaigns?grimoria-shell=${previous}`, 'cors'), undefined);
  assert.equal(intercept('/api/v1/assets/projected', 'cors'), undefined);
  assert.equal(intercept('/api/v1/campaigns/test/catalog/entries/species.demo.example/thumbnail?releaseId=r&revision=1', 'cors'), undefined);
  assert.equal(intercept('/', 'cors', 'POST'), undefined);
});

test('reclaims the old shell after its last tab leaves without deleting a staged build or another app cache', async () => {
  const { caches, clients, message } = fixture();
  const report = (client, shell) => message(client, { type: 'GRIMORIA_SHELL_STATUS', shell });
  await report(clients[0], current);
  assert.ok(caches.has(previous), 'an unknown live tab may still be using the old shell');
  await report(clients[1], previous);
  assert.ok(caches.has(previous));
  clients.pop();
  await report(clients[0], current);
  assert.ok(!caches.has(previous));
  assert.ok(caches.has(current));
  assert.ok(caches.has(staging));
  assert.ok(caches.has('unrelated'));
});


test('reclaims superseded stages after rollback to an identical staged build', async () => {
  const { caches, lifecycle, registration } = fixture();
  caches.set(staging, new Map([['/', new Response('superseded document')], ['/icons/grimoria-192.png', new Response('superseded icon')]]));
  caches.set(laterDuplicate, new Map([['/', new Response('completed document')], ['/icons/grimoria-192.png', new Response('completed icon')]]));
  registration.installing = null;

  await lifecycle('activate');
  assert.equal(await caches.get(current).get('/').text(), 'completed document');
  assert.ok(caches.has(previous), 'an unknown live tab may still be using the old shell');
  assert.deepEqual([...caches.keys()].filter((name) => name.startsWith('grimoria-pwa-stage-')), []);
});

test('keeps stages during a concurrent install and reclaims them after it ends', async () => {
  const { caches, lifecycle, registration, activeWorker, clients, message } = fixture();
  await lifecycle('activate');
  assert.equal(await caches.get(current).get('/').text(), 'completed document');
  assert.ok(caches.has(staging), 'an installing worker can still own this stage');
  assert.ok(caches.has(laterDuplicate), 'a later rollback may be staging this same build');

  activeWorker.state = 'activated';
  const report = () => message(clients[0], { type: 'GRIMORIA_SHELL_STATUS', shell: current });
  await report();
  assert.ok(caches.has(laterDuplicate));
  registration.installing = null;
  await report();
  assert.deepEqual([...caches.keys()].filter((name) => name.startsWith('grimoria-pwa-stage-')), []);
});
