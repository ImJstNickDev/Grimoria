const { parse } = require('parse5');
const { parseStatusResponse, STATUS_PATH } = require('./protocol.mjs');

const INVALID_ADDRESS = 'Indica l’origine del server con http:// o https://, per esempio https://grimoria.example.';
const INVALID_STATUS = 'Il server non ha restituito uno stato Grimoria valido.';
const UNAVAILABLE = 'L’API risponde, ma la pagina web di Grimoria non è disponibile a questo indirizzo.';
const PAGE_REDIRECT = 'La pagina web reindirizza la richiesta. Usa l’indirizzo finale dell’istanza che espone direttamente il client Grimoria.';
const STATUS_REDIRECT = 'Il controllo di stato reindirizza la richiesta. Usa l’indirizzo finale dell’istanza che espone direttamente l’API.';
const JAVASCRIPT_TYPES = new Set(['text/javascript', 'application/javascript', 'text/ecmascript', 'application/ecmascript']);

function serverAddress(input) {
  const value = typeof input === 'string' ? input.trim() : '';
  if (!/^https?:\/\/[^/]+\/?$/i.test(value) || /[@\\?#\s\u0000-\u001f\u007f-\u009f]/u.test(value)) {
    throw new Error(INVALID_ADDRESS);
  }
  const server = URL.parse(value);
  if (!server) {
    throw new Error(INVALID_ADDRESS);
  }
  return server;
}

async function readRelease(response) {
  if (redirected(response)) {
    cancel(response);
    throw new Error(STATUS_REDIRECT);
  }

  let envelope;
  try {
    envelope = JSON.parse(await readText(response, 16 * 1024, INVALID_STATUS));
  } catch {
    // Proxy error pages and unreadable bodies still have useful HTTP status codes.
  }

  const parsed = parseStatusResponse(envelope);
  if (parsed.kind === 'unsupported-version') {
    const diagnostics = [];
    if (!response.ok) diagnostics.push(`HTTP ${response.status}`);
    if (typeof envelope.correlationId === 'string' && envelope.correlationId.trim()) {
      diagnostics.push(`ID richiesta ${envelope.correlationId}`);
    }
    const detail = diagnostics.length ? ` (${diagnostics.join(', ')})` : '';
    throw new Error(`Il protocollo ${parsed.version} non è supportato da questa versione di Studio${detail}.`);
  }
  if (!response.ok) {
    throw new Error(`Il server ha risposto con HTTP ${response.status} al controllo di stato.`);
  }
  if (parsed.kind !== 'ok') throw new Error(INVALID_STATUS);
  return parsed.value.release;
}

function moduleAddress(server, html) {
  let named = false;
  let base;
  let source;
  const document = parse(html, { scriptingEnabled: true });
  const stack = [document];
  while (stack.length) {
    const node = stack.pop();
    if (node.namespaceURI === 'http://www.w3.org/1999/xhtml') {
      const attr = name => node.attrs.find(attribute => attribute.name === name)?.value;
      if (node.tagName === 'meta' && attr('name') === 'application-name' && attr('content') === 'Grimoria') named = true;
      if (node.tagName === 'base' && base === undefined) base = attr('href');
      if (node.tagName === 'script' && source === undefined && attr('type')?.toLowerCase() === 'module') {
        source = attr('src');
      }
    }
    for (let index = (node.childNodes?.length ?? 0) - 1; index >= 0; index--) {
      stack.push(node.childNodes[index]);
    }
  }
  if (!named || !source?.trim()) throw new Error(UNAVAILABLE);
  const baseURL = URL.parse(base ?? '', server);
  const module = baseURL && URL.parse(source, baseURL);
  if (!module || module.protocol !== server.protocol || module.origin !== server.origin ||
      module.username || module.password) {
    throw new Error(UNAVAILABLE);
  }
  return module;
}

function mediaType(response) {
  return response.headers.get('content-type')?.split(';')[0].trim().toLowerCase();
}

async function readText(response, limit, message) {
  try {
    let count = 0;
    let text = '';
    const decoder = new TextDecoder('utf-8', { fatal: true });
    for await (const chunk of response.body) {
      count += chunk.byteLength;
      if (count > limit) throw new Error(message);
      text += decoder.decode(chunk, { stream: true });
    }
    return text + decoder.decode();
  } catch {
    throw new Error(message);
  }
}

async function get(request, url, accept, unavailable) {
  try {
    return await request(url, {
      redirect: 'manual',
      credentials: 'omit',
      cache: 'no-store',
      headers: { accept, 'cache-control': 'no-store' },
      signal: AbortSignal.timeout(8000),
    });
  } catch {
    throw new Error(unavailable);
  }
}

function cancel(response) {
  // Header-only checks must not leave the response body running.
  response.body?.cancel().catch(() => {});
}

function redirected(response) {
  return response.type === 'opaqueredirect' || (response.status >= 300 && response.status < 400);
}

async function verifyServer(server, request) {
  const status = await get(request, new URL(STATUS_PATH, server), 'application/json',
    `Impossibile raggiungere ${server}. Verifica l’indirizzo e la connessione.`);
  const release = await readRelease(status);

  const page = await get(request, server, 'text/html', UNAVAILABLE);
  if (!page.ok || mediaType(page) !== 'text/html') {
    cancel(page);
    throw new Error(redirected(page) ? PAGE_REDIRECT : UNAVAILABLE);
  }
  const html = await readText(page, 256 * 1024, UNAVAILABLE);
  const module = await get(request, moduleAddress(server, html), '*/*', UNAVAILABLE);
  cancel(module);
  if (!module.ok || !JAVASCRIPT_TYPES.has(mediaType(module))) {
    throw new Error(redirected(module) ? PAGE_REDIRECT : UNAVAILABLE);
  }
  return release;
}

module.exports = { serverAddress, verifyServer };
