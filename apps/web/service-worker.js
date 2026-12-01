const cacheName = __SHELL_CACHE_NAME__;
const assets = __SHELL_ASSETS__;
const integrity = __SHELL_INTEGRITY__;
const stagingName = cacheName.replace('grimoria-shell-', 'grimoria-pwa-stage-');
const shellPattern = /^grimoria-shell-[a-f0-9]{20}$/;
const assetPaths = new Set(assets);
const clientShells = new Map();
let collecting;
let collectAgain = false;

self.addEventListener('install', (event) => {
  event.waitUntil((async () => {
    const staging = await caches.open(stagingName);
    try {
      await staging.addAll(assets.map((path) => new Request(path, {
        cache: 'reload', credentials: 'omit', redirect: 'error', integrity: integrity[path],
      })));
    } catch (error) {
      await caches.delete(stagingName);
      throw error;
    }
  })());
});

self.addEventListener('activate', (event) => {
  event.waitUntil((async () => {
    const staging = await caches.open(stagingName);
    const cache = await caches.open(cacheName);
    await Promise.all((await staging.keys()).map(async (request) => {
      await cache.put(request, await staging.match(request));
    }));
    await caches.delete(stagingName);
    await self.clients.claim();
    await collectShellCaches();
  })());
});

self.addEventListener('message', (event) => {
  const { data, source } = event;
  if (data?.type === 'GRIMORIA_APPLY_UPDATE' && self.registration.waiting) {
    event.waitUntil(self.skipWaiting());
    return;
  }
  if (data?.type !== 'GRIMORIA_SHELL_STATUS' || !source?.id) return;

  if (shellPattern.test(data.shell)) clientShells.set(source.id, data.shell);
  source.postMessage({ type: 'GRIMORIA_SHELL_STATUS', shell: cacheName });
  event.waitUntil(collectShellCaches());
});

function collectShellCaches() {
  // Reports can arrive during an asynchronous sweep. Recheck with the latest set.
  collectAgain = true;
  collecting ??= (async () => {
    while (collectAgain) {
      collectAgain = false;
      const windows = (await self.clients.matchAll({ type: 'window', includeUncontrolled: true }))
        .filter((client) => ['/', '/index.html'].includes(new URL(client.url).pathname));
      const inUse = new Set([cacheName]);
      const liveIds = new Set(windows.map((client) => client.id));
      for (const id of clientShells.keys()) {
        if (!liveIds.has(id)) clientShells.delete(id);
      }

      const unknown = windows.filter(({ id }) => !clientShells.has(id));
      if (unknown.length) {
        for (const client of unknown) client.postMessage({ type: 'GRIMORIA_REPORT_SHELL' });
        continue;
      }
      for (const client of windows) inUse.add(clientShells.get(client.id));

      const keys = await caches.keys();
      await Promise.all(keys
        .filter((key) => shellPattern.test(key) && !inUse.has(key))
        .map((key) => caches.delete(key)));
    }
  })().finally(() => { collecting = undefined; });
  return collecting;
}

self.addEventListener('fetch', (event) => {
  const request = event.request;
  const url = new URL(request.url);
  if (request.method !== 'GET' || url.origin !== self.location.origin) return;

  const path = request.mode === 'navigate' && url.pathname === '/index.html' ? '/' : url.pathname;
  const bundledAsset = path.startsWith('/assets/');
  if (!assetPaths.has(path) && !bundledAsset) return;

  event.respondWith((async () => {
    const pinned = url.searchParams.get('grimoria-shell');
    const selected = path !== '/' && shellPattern.test(pinned) ? pinned : cacheName;
    const response = await caches.match(path, { cacheName: selected });
    if (response) return response;

    // Bundle filenames are content-addressed. Old tabs can still load a lazy chunk or a font
    // after the active worker changes. Only the precached shells are searched.
    if (bundledAsset) {
      for (const name of await caches.keys()) {
        if (name === selected || !shellPattern.test(name)) continue;
        const previous = await caches.match(path, { cacheName: name });
        if (previous) return previous;
      }
    }
    return fetch(request);
  })());
});
