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
