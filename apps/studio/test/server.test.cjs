const assert = require('node:assert/strict');
const { test } = require('node:test');
const { serverAddress, verifyServer } = require('../electron/server.cjs');

const status = { protocolVersion: 1, correlationId: '0123', release: { version: '0.1.0', revision: 'abc' } };
const origin = new URL('http://127.0.0.1:8080/');
const html = (source = '/assets/index.js') =>
  '<meta name="application-name" content="Grimoria"><script type="module" src="' + source + '"></script>';
const fixtures = ({ envelope = status, statusCode = 200, statusBody, page = html(), moduleType = 'text/javascript', redirect } = {}) => {
  const request = async (url, options) => {
    assert.equal(url.origin, origin.origin);
    assert.equal(options.redirect, 'manual');
    assert.equal(options.credentials, 'omit');
    if (url.pathname === redirect) return new Response(null, { status: 302 });
    if (url.pathname === '/api/v1/status') {
      return statusBody === undefined
        ? Response.json(envelope, { status: statusCode })
        : new Response(statusBody, { status: statusCode });
    }
    if (url.pathname === '/') return new Response(page, { headers: { 'content-type': 'text/html' } });
    assert.equal(url.pathname, '/assets/index.js');
    return new Response('export {};', { headers: { 'content-type': moduleType } });
  };
  return verifyServer(origin, request);
};

test('accepts and normalizes only HTTP server origins', () => {
  assert.equal(serverAddress(' HTTPS://Grimoria.Example:443/ ').href, 'https://grimoria.example/');
  assert.equal(serverAddress('http://[::1]:8080').href, 'http://[::1]:8080/');
  for (const address of ['', 'grimoria.example', 'file:///etc/hosts', 'grimoria-studio://launcher',
    'http://user:pass@example.org', 'https://example.org/campaign', 'https://example.org/.',
    'https://example.org/?q=1', 'https://example.org/#a', 'http:example.org',
    'https:///example.org', 'https://@example.org', 'https://example.org\\']) {
    assert.throws(() => serverAddress(address), /Indica l’origine del server/, address);
  }
});

test('accepts API protocol 1 and the actual same-origin module', async () => {
  assert.deepEqual(await fixtures(), status.release);
  assert.deepEqual(await fixtures({ page: '<base href="/assets/">' + html('./index.js') }), status.release);
});

test('requires a valid protocol envelope', async () => {
  await assert.rejects(fixtures({ envelope: { protocolVersion: 2 } }), /Il protocollo 2 non è supportato/);
  for (const envelope of [{ ...status, error: null }, { ...status, correlationId: ' ' }, { ...status, release: {} }]) {
    await assert.rejects(fixtures({ envelope }), /stato Grimoria valido/);
  }
});

test('reports incompatible versions even when the status endpoint returns an HTTP error', async () => {
  await assert.rejects(fixtures({
    envelope: {
      protocolVersion: 2,
      correlationId: 'future-protocol-request',
      error: { code: 'upgrade_required', message: 'Upgrade required' },
    },
    statusCode: 426,
  }), /Il protocollo 2 non è supportato.*HTTP 426.*future-protocol-request/);
});

test('keeps the HTTP status when an error body cannot provide protocol diagnostics', async () => {
  await assert.rejects(fixtures({
    statusCode: 503,
    envelope: {
      protocolVersion: 1,
      correlationId: 'request',
      error: { code: 'service_unavailable', message: 'Unavailable' },
    },
  }), /HTTP 503/);
  await assert.rejects(fixtures({ statusCode: 502, statusBody: '<html></html>' }), /HTTP 502/);
  await assert.rejects(fixtures({
    statusCode: 426,
    envelope: { protocolVersion: 2, padding: 'x'.repeat(16 * 1024) },
  }), /ha risposto con HTTP 426/);
});

test('rejects default pages, inert HTML, cross-origin and invalid modules', async () => {
  for (const page of ['<title>It works!</title>', '<!--' + html() + '-->',
    '<template>' + html() + '</template>', html(''), html('https://elsewhere.example/index.js'),
    '<base href="https://elsewhere.example/">' + html()]) {
    await assert.rejects(fixtures({ page }), /pagina web di Grimoria non è disponibile/);
  }
  await assert.rejects(fixtures({ moduleType: 'text/html' }), /pagina web di Grimoria non è disponibile/);
});

test('requires direct success from status, page and module', async () => {
  await assert.rejects(fixtures({ redirect: '/api/v1/status' }), /controllo di stato reindirizza/);
  for (const redirect of ['/', '/assets/index.js']) {
    await assert.rejects(fixtures({ redirect }), /pagina web reindirizza/);
  }
});
