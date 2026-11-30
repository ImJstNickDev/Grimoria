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

  const ipc = typeof window.grimoriaStudio;
  const node = [typeof window.require, typeof window.process, typeof window.Buffer];
  const popupDenied = window.open('/popup') === null;

  await fetch('/smoke-webview', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ version, revision, ipc, node, popupDenied }),
  });
})();
