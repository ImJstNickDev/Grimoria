// The fixture injects this script into the built shared client, so the real UI
// still performs the status request and renders the response itself.
(async () => {
  const deadline = Date.now() + 20000;
  let version;
  let revision;
  while (Date.now() < deadline) {
    version = document.querySelector('#server-version')?.textContent.trim();
    revision = document.querySelector('#server-revision')?.textContent.trim();
    if (version && revision) break;
    await new Promise(resolve => setTimeout(resolve, 100));
  }

  let ipc = 'unavailable';
  if (window.__TAURI__?.core?.invoke) {
    try {
      await Promise.race([
        window.__TAURI__.core.invoke('studio_info'),
        new Promise((_, reject) => setTimeout(() => reject(new Error('timeout')), 4000)),
      ]);
      ipc = 'allowed';
    } catch (error) {
      ipc = /not allowed|denied|forbidden/i.test(String(error)) ? 'denied' : String(error);
    }
  }

  await fetch('/smoke-webview', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ version, revision, ipc }),
  });
})();
