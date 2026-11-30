const label = document.querySelector('strong');
const target = new URLSearchParams(location.search).get('source') === 'obs' ? 'obs' : 'shell';
let revision = null;

async function update() {
  try {
    const scene = await fetch('/api/state').then((response) => response.json());
    if (scene.revision !== revision) {
      label.textContent = scene.label;
      document.body.dataset.active = String(scene.revision > 0);
      await fetch('/api/overlay', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ target, revision: scene.revision, userAgent: navigator.userAgent }),
      });
      revision = scene.revision;
    }
  } finally {
    setTimeout(() => { void update().catch(() => {}); }, 200);
  }
}

void update().catch(() => {});
