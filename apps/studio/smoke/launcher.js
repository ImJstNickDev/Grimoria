// Injected only when Studio is launched with the local smoke option.
async ({ server, unavailable, redirected, broken, layout, expected, control }, phase) => {
  const form = document.querySelector('#server-form');
  const address = document.querySelector('#address');
  const connect = document.querySelector('#connect');
  const cancel = document.querySelector('#cancel');
  const feedback = document.querySelector('#feedback');
  const theme = document.querySelector('#theme');

  async function waitFor(test, error) {
    const deadline = Date.now() + 12000;
    while (!test()) {
      if (Date.now() >= deadline) throw new Error(error);
      await new Promise(resolve => setTimeout(resolve, 50));
    }
  }

  async function submit(value, expected) {
    address.value = value;
    form.requestSubmit();
    await waitFor(() => feedback.dataset.state !== 'pending', 'Verifica del server scaduta.');
    if (feedback.dataset.state !== expected || !feedback.textContent.trim()) {
      throw new Error(`Atteso ${expected}, ottenuto ${feedback.dataset.state}: ${feedback.textContent}`);
    }
    return feedback.textContent.trim();
  }

  function appearance() {
    const root = document.documentElement;
    const style = getComputedStyle(root);
    const background = style.getPropertyValue('--bg').trim();
    if (root.dataset.density !== 'compact' || theme.value !== root.dataset.theme ||
        style.colorScheme !== root.dataset.theme || !background) {
      throw new Error('Il launcher non ha applicato l’aspetto locale.');
    }
    return { theme: theme.value, background };
  }

  if (phase === 'appearance') {
    const initial = appearance();
    if (initial.theme !== 'dark') throw new Error('Il lancio a freddo deve mostrare Shadowfell.');
    theme.value = 'light';
    theme.dispatchEvent(new Event('change', { bubbles: true }));
    const chosen = appearance();
    if (chosen.theme !== 'light' || chosen.background === initial.background) {
      throw new Error('La selezione di Celestia non ha cambiato l’aspetto locale.');
    }
    return;
  }

  if (phase === 'zoom-setup') {
    await waitFor(() => !connect.disabled, 'Connessione non inizializzata.');
    for (const [element, family, weight] of [
      [document.querySelector('h1'), 'Marcellus', 400],
      [address, 'DM Sans Variable', 400],
      [connect, 'DM Sans Variable', 600],
    ]) {
      const style = getComputedStyle(element);
      const faces = await document.fonts.load(`${weight} 1rem "${family}"`, 'Grimoria · È già qui');
      if (style.fontFamily.split(',')[0].replaceAll('"', '') !== family || faces.length !== 1) {
        throw new Error(`Carattere locale del launcher non applicato: ${family} ${weight}.`);
      }
    }
    await submit('file:///not-a-server', 'error');
    address.focus();
    address.setSelectionRange(1, 5);
    return { ratio: devicePixelRatio, address: address.value };
  }

  if (phase === 'zoom-applied' || phase === 'zoom-check') {
    await waitFor(() => Math.abs(devicePixelRatio / layout.ratio - expected) < .001, 'Zoom non applicato al renderer.');
    if (phase === 'zoom-applied') return;
    if (document.activeElement !== address || address.value !== layout.address ||
        address.selectionStart !== 1 || address.selectionEnd !== 5) {
      throw new Error('Lo zoom ha cambiato il focus o il testo dell’indirizzo.');
    }
    if (document.documentElement.scrollWidth > document.documentElement.clientWidth) {
      throw new Error('Il launcher ingrandito richiede scorrimento orizzontale.');
    }
    return;
  }

  if (phase === 'zoom-focus') {
    const target = document.getElementById(control);
    await waitFor(() => document.activeElement === target, `Focus da tastiera non ricevuto: ${control}.`);
    await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    const bounds = target.getBoundingClientRect();
    if (bounds.top < -1 || bounds.bottom > innerHeight + 1) {
      throw new Error(`Controllo fuori dalla finestra ingrandita: ${control} (${bounds.top}–${bounds.bottom} su ${innerHeight}).`);
    }
    if (control === 'address') address.setSelectionRange(1, 5);
    return;
  }

  if (phase === 'initial') {
    await waitFor(() => !connect.disabled, 'Connessione non inizializzata.');
    const build = document.querySelector('#studio-build').textContent.trim();
    if (address.value === server) {
      if (feedback.dataset.state !== 'success') {
        throw new Error(`Connessione automatica non riuscita: ${feedback.textContent}`);
      }
      return { restored: feedback.textContent.trim(), build, theme: appearance().theme };
    }
    const invalidAddress = await submit('file:///not-a-server', 'error');
    const unreachableServer = await submit('http://127.0.0.1:0', 'error');
    const redirect = await submit(redirected, 'error');
    const connected = await submit(server, 'success');
    return { invalidAddress, unreachableServer, redirect, connected, build, theme: appearance().theme };
  }

  if (phase === 'cancel') {
    address.value = broken;
    form.requestSubmit();
    if (feedback.dataset.state !== 'pending') throw new Error('Verifica da annullare non avviata.');
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', cancelable: true }));
    return;
  }

  await waitFor(() => !cancel.hidden && address.value === server && !connect.disabled, 'Indirizzo valido non proposto.');
  if (phase === 'replace') {
    return { reconnected: await submit(server, 'success') };
  }
  const unavailableClient = await submit(unavailable, 'error');
  const brokenClient = await submit(broken, 'error');
  return { unavailableClient, brokenClient };
}
