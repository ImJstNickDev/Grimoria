// Executed by the local Studio smoke driver without changing the web build.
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

  while (navigator.serviceWorker && !navigator.serviceWorker.controller && Date.now() < deadline) {
    await new Promise(resolve => setTimeout(resolve, 50));
  }
  const serviceWorkerActive = Boolean(navigator.serviceWorker?.controller);
  const ipc = typeof window.grimoriaStudio;
  const node = [typeof window.require, typeof window.process, typeof window.Buffer];
  const popupDenied = window.open('/popup') === null;
  const colorScheme = getComputedStyle(document.documentElement).colorScheme;

  const install = Boolean(document.querySelector('button.install'));
  const installHelpVisible = Boolean(document.querySelector('#install-help:not([hidden])'));
  const offlinePromise = document.body.textContent.includes('Puoi riaprire questa schermata anche senza connessione.');
  const userAgent = navigator.userAgent;

  await fetch('/smoke-webview', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({
      version, revision, ipc, node, popupDenied, colorScheme, install, installHelpVisible, offlinePromise, serviceWorkerActive, userAgent,
    }),
  });
})();
