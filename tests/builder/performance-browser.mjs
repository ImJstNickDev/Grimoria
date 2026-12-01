import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';

// Browser time uses one monotonic clock from the dispatched event to the rendered update.
export function installBuilderProbe() {
  let active;
  let catalogInFlight = 0;
  let catalogFinished = 0;
  const responses = new WeakMap();
  const nativeFetch = window.fetch;
  const nativeJson = Response.prototype.json;

  window.fetch = function (input, init) {
    const url = new URL(input instanceof Request ? input.url : input, location.href);
    const method = init?.method ?? (input instanceof Request ? input.method : 'GET');
    const detail = url.pathname.includes('/catalog/entries/');
    let request;
    if (active?.started && !active.result) {
      if (detail) active.detailRequests++;
      if (url.pathname.endsWith('/evaluate') && method === 'POST') active.previewRequests++;
      if (method === active.method && url.pathname === active.path) {
        request = { sent: performance.now(), url: url.href };
        active.requests.push(request);
      }
    }

    let pending = nativeFetch.call(this, input, init);
    if (detail || url.pathname.endsWith('/builder/catalog')) {
      catalogInFlight++;
      pending = pending.finally(() => {
        catalogInFlight--;
        catalogFinished = performance.now();
      });
    }
    if (!request) return pending;
    return pending.then(response => {
      request.headers = performance.now();
      request.status = response.status;
      request.serverTiming = response.headers.get('server-timing');
      responses.set(response, request);
      return response;
    });
  };

  Response.prototype.json = function () {
    const request = responses.get(this);
    if (!request) return nativeJson.call(this);
    request.jsonStarted = performance.now();
    return nativeJson.call(this).then(data => {
      request.jsonDone = performance.now();
      return data;
    });
  };

  function predicate(selector, property, expected, target) {
    const elements = selector ? document.querySelectorAll(selector) : [target];
    if (property === 'text') return [...elements].some(element => element.textContent.trim().includes(expected));
    if (property === 'present') return Boolean(elements.length) === expected;
    return elements[0]?.[property] === expected;
  }

  function tick(probe) {
    if (active !== probe) return;
    const request = probe.requests.at(-1);
    const confirmedState = !probe.confirmation || predicate(...probe.confirmation, probe.target);
    if (probe.local == null && (predicate(...probe.feedback, probe.target) ||
        (probe.fallback && request?.jsonDone && confirmedState))) {
      probe.local = performance.now();
    }
    // Finishing the response alone does not mean Svelte has applied the report.
    const stillUpdating = [...document.querySelectorAll('.builder-workspace [role="status"]')]
      .some(element => element.textContent.trim() === 'Aggiornamento delle scelte…');
    if (probe.local != null && request?.jsonDone && !stillUpdating && confirmedState) {
      const transfer = performance.getEntriesByName(request.url, 'resource')
        .findLast(entry => entry.startTime >= request.sent - 1);
      const confirmed = performance.now();
      if (transfer) {
        const { started, detailRequests, previewRequests } = probe;
        probe.result = {
          feedbackMs: probe.local - started,
          dispatchMs: request.sent - started,
          headersMs: request.headers - request.sent,
          httpMs: transfer.responseEnd - request.sent,
          parseMs: Math.max(0, request.jsonDone - Math.max(transfer.responseEnd, request.jsonStarted)),
          applyMs: confirmed - request.jsonDone,
          confirmedMs: confirmed - started,
          responseBytes: transfer.decodedBodySize,
          status: request.status,
          serverTiming: request.serverTiming,
          matchingRequests: probe.requests.length,
          detailRequests,
          previewRequests,
        };
        return;
      }
    }
    requestAnimationFrame(() => tick(probe));
  }

  window.grimoriaBuilderProbe = {
    arm(target, { event, ...config }) {
      active?.listener.abort();
      const listener = new AbortController();
      const probe = { ...config, target, listener, requests: [], detailRequests: 0, previewRequests: 0 };
      active = probe;
      document.addEventListener(event, observed => {
        if (probe.started || !observed.composedPath().includes(target)) return;
        probe.started = performance.now();
        requestAnimationFrame(() => tick(probe));
      }, { capture: true, signal: listener.signal });
    },
    read: () => active?.result,
    catalogIdle: () => catalogInFlight === 0 && performance.now() - catalogFinished >= 250,
  };
}

export async function networkRtt(_context, page, rttMs) {
  if (!rttMs) return;
  await page.route(url =>
    /^\/api\/v1\/campaigns\/[^/]+\/builder\/drafts\/[^/]+(?:\/(?:evaluate|activate))?$/u.test(url.pathname)
    || (url.pathname === '/health/live' && url.searchParams.has('builder-rtt')), async route => {
    // Chrome's built-in latency can act as a floor for a slow response. Delay
    // both directions in the QA relay so RTT also applies to slow loopback fetch.
    await delay(rttMs / 2);
    const response = await route.fetch({ maxRedirects: 0 });
    try {
      await delay(rttMs / 2);
      await route.fulfill({ response });
    } finally {
      await response.dispose();
    }
  });
}

export function calibrateNetwork(page) {
  return page.evaluate(async () => {
    const read = async url => {
      const start = performance.now();
      const response = await fetch(url, { cache: 'no-store' });
      if (!response.ok) throw new Error('Controllo HTTP della rete fallito');
      await response.text();
      return performance.now() - start;
    };
    const probes = [];
    for (let index = 0; index < 3; index++) {
      const loopbackMs = await read('/health/live');
      const relayedMs = await read('/health/live?builder-rtt');
      probes.push({ loopbackMs, relayedMs, addedMs: relayedMs - loopbackMs });
    }
    return probes;
  });
}

export async function measure(page, target, { path, method = 'POST', status = 200, event = 'click',
  feedback, confirmation, fallback = false, run = () => target.tap() }) {
  await page.waitForFunction(() => window.grimoriaBuilderProbe.catalogIdle());
  // Resource Timing keeps a finite history. Each observation consumes only current transfers.
  await page.evaluate(() => performance.clearResourceTimings());
  await target.evaluate((element, config) => window.grimoriaBuilderProbe.arm(element, config), {
    path, method, event, feedback, confirmation, fallback,
  });
  await run();
  const handle = await page.waitForFunction(() => window.grimoriaBuilderProbe.read());
  const sample = await handle.jsonValue();
  await handle.dispose();
  assert.equal(sample.status, status);
  assert.equal(sample.matchingRequests, 1, 'Al gesto misurato deve corrispondere una sola richiesta');
  if (path.endsWith('/evaluate')) assert.equal(sample.previewRequests, 1);
  assert.ok(sample.feedbackMs >= 0);
  assert.ok(sample.confirmedMs >= sample.feedbackMs);
  assert.ok(sample.httpMs >= 0);
  return sample;
}
