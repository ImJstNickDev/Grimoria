// Injected only when Studio is launched with the local smoke option.
window.addEventListener('load', async () => {
  const { invoke } = window.__TAURI__.core;
  const { server, unavailable, redirected } = window.__GRIMORIA_SMOKE__;
  const form = document.querySelector('#server-form');
  const address = document.querySelector('#address');
  const feedback = document.querySelector('#feedback');

  async function submit(value, expected) {
    address.value = value;
    form.requestSubmit();
    const deadline = Date.now() + 12000;
    while (feedback.dataset.state === 'pending' && Date.now() < deadline) {
      await new Promise(resolve => setTimeout(resolve, 50));
    }
    if (feedback.dataset.state !== expected || !feedback.textContent.trim()) {
      throw new Error(`Atteso ${expected}, ottenuto ${feedback.dataset.state}: ${feedback.textContent}`);
    }
    return feedback.textContent.trim();
  }

  try {
    const deadline = Date.now() + 12000;
    while (document.querySelector('#connect').disabled && Date.now() < deadline) {
      await new Promise(resolve => setTimeout(resolve, 50));
    }
    const build = document.querySelector('#studio-build').textContent.trim();
    if (address.value === server) {
      if (feedback.dataset.state !== 'success') {
        throw new Error(`Connessione automatica non riuscita: ${feedback.textContent}`);
      }
      await invoke('finish_smoke', { result: { restored: feedback.textContent.trim(), build } });
      return;
    }
    const invalidAddress = await submit('file:///not-a-server', 'error');
    const unreachableServer = await submit('http://127.0.0.1:0', 'error');
    const redirect = await submit(redirected, 'error');
    const connected = await submit(server, 'success');
    const unavailableClient = await submit(unavailable, 'error');
    await invoke('finish_smoke', {
      result: { invalidAddress, unreachableServer, redirect, connected, unavailableClient, build },
    });
  } catch (error) {
    await invoke('finish_smoke', { result: { error: String(error) } });
  }
}, { once: true });
