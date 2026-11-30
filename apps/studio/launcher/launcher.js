const { invoke } = window.__TAURI__.core;
const form = document.querySelector('#server-form');
const address = document.querySelector('#address');
const button = document.querySelector('#connect');
const feedback = document.querySelector('#feedback');
const build = document.querySelector('#studio-build');

function showFeedback(state, message) {
  feedback.dataset.state = state;
  feedback.textContent = message;
}

form.addEventListener('submit', async event => {
  event.preventDefault();
  if (button.disabled) return;

  address.readOnly = true;
  button.disabled = true;
  showFeedback('pending', 'Verifica del server in corso…');
  try {
    const release = await invoke('connect', { address: address.value });
    showFeedback('success', `Server ${release.version} · revisione ${release.revision}`);
  } catch (error) {
    showFeedback('error', String(error));
    address.focus();
    address.select();
  } finally {
    address.readOnly = false;
    button.disabled = false;
  }
});

async function initialize() {
  try {
    const info = await invoke('studio_info');
    build.textContent = `Studio ${info.version} · revisione ${info.revision}`;
    address.value = info.server;
    button.disabled = false;
    if (info.configurationError) {
      showFeedback('error', info.configurationError);
    } else if (info.server) {
      form.requestSubmit();
    }
  } catch (error) {
    showFeedback('error', `Inizializzazione non riuscita. Riapri Studio. ${error}`);
  }
}

initialize();
