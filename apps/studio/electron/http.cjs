const { Readable } = require('node:stream');
const { net } = require('electron');

// Chromium keeps TLS and proxy behavior aligned with the client window.
// ClientRequest reports redirects before it cancels them.
function requestFrom(session) {
  return (url, { signal, ...options }) => new Promise((resolve, reject) => {
    const request = net.request({ url: url.href, session, ...options });
    let response;
    const abort = () => {
      if (response) response.destroy(signal.reason);
      else reject(signal.reason);
      request.abort();
    };

    request.once('close', () => signal.removeEventListener('abort', abort));
    request.once('error', error => {
      if (response) response.destroy(error);
      else reject(error);
    });
    request.once('redirect', status => resolve({ status, ok: false }));
    request.once('response', incoming => {
      response = incoming;
      const body = Readable.toWeb(incoming);
      incoming.once('close', () => {
        if (!incoming.readableEnded) request.abort();
      });
      const status = incoming.statusCode;
      const headers = new Headers();
      if (incoming.headers['content-type']) headers.set('content-type', incoming.headers['content-type']);
      resolve({ status, ok: status >= 200 && status < 300, headers, body });
    });
    signal.addEventListener('abort', abort, { once: true });
    request.end();
  });
}

module.exports = { requestFrom };
