import assert from 'node:assert/strict';
import test from 'node:test';
import { checkServer } from '../src/status-client.ts';

const status = {
  protocolVersion: 1,
  correlationId: '00000000-0000-4000-8000-000000000001',
  release: { version: '0.1.0', revision: '0123456789abcdef0123456789abcdef01234567' },
};

test('reads the public release from the same-origin API without using an HTTP cache', async () => {
  const result = await checkServer(async (url, options) => {
    assert.equal(url, '/api/v1/status');
    assert.equal(options.cache, 'no-store');
    return Response.json(status);
  });
  assert.deepEqual(result, { kind: 'ready', status });
});

test('exposes an HTTP failure and its correlation ID without showing backend error prose', async () => {
  const result = await checkServer(async () => Response.json({
    protocolVersion: 1,
    correlationId: status.correlationId,
    error: { code: 'service_unavailable', message: 'Database timeout' },
  }, { status: 503 }));
  assert.deepEqual(result, {
    kind: 'http-error', statusCode: 503, correlationId: status.correlationId,
  });
});

test('rejects an error envelope returned with a successful HTTP status', async () => {
  const result = await checkServer(async () => Response.json({
    protocolVersion: 1,
    correlationId: status.correlationId,
    error: { code: 'service_unavailable', message: 'Database timeout' },
  }));
  assert.deepEqual(result, { kind: 'invalid-response' });
});

test('reports an incompatible protocol before relying on its release data', async () => {
  const result = await checkServer(async () => Response.json({ protocolVersion: 2 }));
  assert.deepEqual(result, { kind: 'unsupported-version', version: 2 });
});

test('preserves incompatibility and diagnostics from an HTTP error envelope', async () => {
  const result = await checkServer(async () => Response.json({
    protocolVersion: 2,
    correlationId: 'future-protocol-request',
    error: { code: 'upgrade_required', message: 'Upgrade required' },
  }, { status: 426 }));
  assert.deepEqual(result, {
    kind: 'unsupported-version',
    version: 2,
    statusCode: 426,
    correlationId: 'future-protocol-request',
  });
});

test('detects an opaque browser redirect without following it', async () => {
  const opaqueRedirect = Object.defineProperty(Response.error(), 'type', { value: 'opaqueredirect' });
  assert.deepEqual(await checkServer(async (_url, { redirect }) => {
    assert.equal(redirect, 'manual');
    return opaqueRedirect;
  }), { kind: 'redirect' });
});

test('detects a direct redirect response from the transport', async () => {
  for (const code of [302, 307]) {
    const result = await checkServer(async () => Response.redirect('http://127.0.0.1/login', code));
    assert.deepEqual(result, { kind: 'redirect' });
  }
});

test('distinguishes an HTTP error page from a malformed success response', async () => {
  assert.deepEqual(
    await checkServer(async () => new Response('<html></html>', { status: 502 })),
    { kind: 'http-error', statusCode: 502 },
  );
  assert.deepEqual(
    await checkServer(async () => new Response('<html></html>')),
    { kind: 'invalid-response' },
  );
});

test('reports a lost connection and allows a later fresh check to recover', async () => {
  assert.deepEqual(
    await checkServer(async () => { throw new TypeError('Failed to fetch'); }),
    { kind: 'unreachable' },
  );
  assert.deepEqual(
    await checkServer(async () => Response.json(status)),
    { kind: 'ready', status },
  );
});

test('aborts an unresponsive request at the deadline', async () => {
  const result = await checkServer(async (_url, { signal }) => {
    await new Promise((resolve, reject) => {
      signal.addEventListener('abort', () => reject(signal.reason), { once: true });
    });
  }, 10);
  assert.deepEqual(result, { kind: 'timeout' });
});

test('cancels the request when its caller stops the check', async () => {
  const caller = new AbortController();
  let transportSignal;
  const result = checkServer(async (_url, { signal }) => {
    transportSignal = signal;
    caller.abort();
    throw signal.reason;
  }, 100, caller.signal);
  assert.deepEqual(await result, { kind: 'unreachable' });
  assert.equal(transportSignal.aborted, true);
});
