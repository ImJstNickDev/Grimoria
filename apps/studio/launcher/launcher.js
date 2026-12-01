const studio = window.grimoriaStudio;
const form = document.querySelector('#server-form');
const address = document.querySelector('#address');
const button = document.querySelector('#connect');
const cancel = document.querySelector('#cancel');
const feedback = document.querySelector('#feedback');
const build = document.querySelector('#studio-build');
let submission = 0;

function showFeedback(state, message) {
  feedback.dataset.state = state;
  feedback.textContent = message;
  feedback.tabIndex = message && state !== 'pending' ? 0 : -1;
}

form.addEventListener('submit', async event => {
  event.preventDefault();
  if (button.disabled) return;

  const current = ++submission;
  address.readOnly = true;
  button.disabled = true;
  showFeedback('pending', 'Verifica del server in corso…');
  try {
    const release = await studio.connect(address.value);
    if (current === submission) showFeedback('success', `Server ${release.version} · revisione ${release.revision}`);
  } catch (error) {
    if (current === submission) {
      showFeedback('error', error.message ?? String(error));
      address.focus();
      address.select();
    }
  } finally {
    if (current === submission) {
      address.readOnly = false;
      button.disabled = false;
    }
  }
});

studio.onEdit(server => {
  submission++;
  address.value = server;
  address.readOnly = false;
  button.disabled = false;
  cancel.hidden = false;
  showFeedback('', '');
  address.focus();
  address.select();
});

async function returnToClient() {
  const current = ++submission;
  try {
    await studio.cancel();
  } catch (error) {
    if (current === submission) showFeedback('error', error.message ?? String(error));
  }
}

cancel.addEventListener('click', returnToClient);
document.addEventListener('keydown', event => {
  if (event.key === 'Escape' && !cancel.hidden) {
    event.preventDefault();
    void returnToClient();
  }
});

async function initialize() {
  try {
    const info = await studio.info();
    build.textContent = `Studio ${info.version} · revisione ${info.revision}`;
    address.value = info.server;
    button.disabled = false;
    if (info.configurationError) {
      showFeedback('error', info.configurationError);
    } else if (info.server) {
      form.requestSubmit();
    } else {
      address.focus();
    }
  } catch (error) {
    showFeedback('error', `Inizializzazione non riuscita. Riapri Studio. ${error}`);
  }
}

initialize();
