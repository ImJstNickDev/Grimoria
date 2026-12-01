import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { api, password } from './support.mjs';

const version = '1.0.43';

async function versionedJson(file) {
  const pack = JSON.parse(await readFile(new URL(`./fixtures/${file}.json`, import.meta.url), 'utf8'));
  pack.manifest.version = version;
  return { name: `${file}.json`, mimeType: 'application/json', buffer: Buffer.from(JSON.stringify(pack)) };
}

async function syntheticPacks() {
  const [handbooks, homebrew, archive] = await Promise.all([
    versionedJson('handbooks'),
    versionedJson('homebrew'),
    readFile(new URL('./fixtures/batch-bank.zip', import.meta.url)),
  ]);
  assert.ok(archive.length > 0);
  return { handbooks, homebrew, bank: { name: 'bank.zip', mimeType: 'application/zip', buffer: archive } };
}

async function dropFiles(page, files) {
  const transfer = await page.evaluateHandle(descriptors => {
    const data = new DataTransfer();
    for (const { name, mimeType, encoded } of descriptors) {
      const bytes = Uint8Array.from(atob(encoded), character => character.charCodeAt(0));
      data.items.add(new File([bytes], name, { type: mimeType }));
    }
    return data;
  }, files.map(({ name, mimeType, buffer }) => ({ name, mimeType, encoded: buffer.toString('base64') })));
  try {
    await page.locator('[data-pack-drop]').dispatchEvent('drop', { dataTransfer: transfer });
  } finally {
    await transfer.dispose();
  }
}

async function observeProgress(page) {
  const progress = await page.evaluateHandle(() => {
    const samples = [];
    function sample() {
      const bars = [...document.querySelectorAll('progress')].map(bar => ({
        name: bar.getAttribute('aria-label') ?? bar.labels?.[0]?.textContent.trim(),
        fraction: bar.hasAttribute('value') ? bar.value / bar.max : null,
      }));
      samples.push(bars);
    }
    const observer = new MutationObserver(sample);
    observer.observe(document.querySelector('main') ?? document.body, {
      attributes: true, attributeFilter: ['value', 'max'], childList: true, subtree: true,
    });
    return { observer, samples };
  });
  return async () => {
    try {
      return await progress.evaluate(({ observer, samples }) => {
        observer.disconnect();
        return samples.flat();
      });
    } finally {
      await progress.dispose();
    }
  };
}

const batchRequest = /\/admin\/catalog\/batches\/([0-9a-f-]+)\/(files\/\d+|start|progress)$/;
const activationRequest = /\/admin\/catalog\/batches\/[0-9a-f-]+\/(start|progress)$/;

async function interruptActivation(page) {
  const requests = [];
  const navigations = [];
  let lostStartStatus;
  let interruptedProgress = false;

  function recordRequest(request) {
    const match = new URL(request.url()).pathname.match(batchRequest);
    if (match) requests.push({ id: match[1], operation: match[2], method: request.method() });
  }

  function recordNavigation(frame) {
    if (frame === page.mainFrame()) navigations.push(frame.url());
  }

  async function interrupt(route) {
    const request = route.request();
    const operation = new URL(request.url()).pathname.split('/').at(-1);
    if (operation === 'start' && request.method() === 'POST' && lostStartStatus === undefined) {
      // The server does real work. Only the browser-facing response is lost.
      const response = await route.fetch({ maxRedirects: 0 });
      lostStartStatus = response.status();
      await response.dispose();
      await route.abort('connectionreset');
    } else if (operation === 'progress' && lostStartStatus === 202 && !interruptedProgress) {
      interruptedProgress = true;
      await route.abort('timedout');
    } else {
      await route.continue();
    }
  }

  page.on('request', recordRequest);
  page.on('framenavigated', recordNavigation);
  await page.route(activationRequest, interrupt);
  return async () => {
    await page.unroute(activationRequest, interrupt);
    page.off('request', recordRequest);
    page.off('framenavigated', recordNavigation);
    assert.equal(lostStartStatus, 202, 'Il server ha accettato il lavoro prima che il browser perdesse la risposta');
    assert.equal(interruptedProgress, true, 'Anche un tentativo di lettura dello stato è stato interrotto');
    assert.deepEqual(navigations, [], 'L’importer recupera l’esito nella pagina corrente');
    const start = requests.find(request => request.operation === 'start' && request.method === 'POST');
    assert.ok(start);
    assert.deepEqual(new Set(requests.map(request => request.id)), new Set([start.id]), 'Upload, avvio e recupero usano lo stesso UUID');
    assert.deepEqual(requests.filter(request => request.operation.startsWith('files/')).map(request => request.operation),
      ['files/0', 'files/1'], 'Il recupero non trasmette di nuovo gli archivi già ricevuti');
    assert.ok(requests.filter(request => request.operation === 'progress' && request.method === 'GET').length >= 2,
      'Il client riprende la lettura dopo l’interruzione');
  };
}

export async function catalogBatchJourney({ owner, dm }) {
  // The main Builder suite provisions the sole instance Owner before starting this journey.
  const context = await dm.context.browser().newContext({
    baseURL: process.env.GRIMORIA_PUBLIC_ORIGIN,
    viewport: { width: 1440, height: 900 },
  });
  try {
    const ownerLogin = api(context);
    await ownerLogin('/auth/login', { method: 'POST', body: { username: 'owner-synthetic', password } });
    const page = await context.newPage();
    await page.goto('/');
    await page.getByRole('navigation', { name: 'Area di lavoro' }).getByRole('button', { name: 'Manuali', exact: true })
      .click();
    await page.getByRole('heading', { name: 'Manuali', exact: true }).waitFor();

    const picker = page.getByLabel('File JSON o ZIP');
    const activate = page.getByRole('button', { name: 'Importa e attiva', exact: true });
    const installed = page.getByRole('region', { name: 'Release installate' });
    const { handbooks, homebrew, bank } = await syntheticPacks();
    assert.equal(await page.locator('input[type="file"]').evaluate(input => input.multiple), true,
      'L’importer accetta la selezione di più manuali');
    const list = async () => (await owner('/admin/catalog/releases')).value.releases;
    const before = await list();
    const versioned = (releases, packId) => releases.filter(pack => pack.packId === packId && pack.version === version);
    assert.ok(before.some(pack => pack.packId === 'qa.handbooks' && pack.version === '1.0.0'));
    assert.deepEqual(versioned(before, 'qa.handbooks'), []);

    // The ZIP requires the new handbooks release. The other JSON is valid on its own.
    await dropFiles(page, [homebrew, bank]);
    await activate.click();
    await page.getByRole('heading', { name: 'Importazione da correggere' }).waitFor();
    const chosenFiles = page.getByRole('list', { name: 'File selezionati' });
    const dependentFile = chosenFiles.getByRole('listitem').filter({ hasText: 'bank.zip' }).first();
    await dependentFile.getByText(/qa\.handbooks@1\.0\.43/).first().waitFor();
    assert.deepEqual(await list(), before, 'Un gruppo con dipendenze mancanti lascia il catalogo invariato');

    // The file order is intentionally the reverse of the dependency order.
    await page.getByRole('button', { name: /^Rimuovi homebrew\.json/ }).click();
    await page.getByRole('button', { name: /^Rimuovi bank\.zip/ }).click();
    await picker.setInputFiles([bank, handbooks]);
    assert.deepEqual(await chosenFiles.locator(':scope > li strong').allTextContents(), ['bank.zip', 'handbooks.json']);
    const readProgress = await observeProgress(page);
    const checkRecovery = await interruptActivation(page);
    let observations;
    try {
      await activate.click();
      await page.getByRole('heading', { name: 'Importazione completata' }).waitFor();
    } finally {
      observations = await readProgress();
    }
    await checkRecovery();
    for (const name of ['Upload dei file', 'Attivazione delle release']) {
      const phase = observations.filter(bar => bar.name === name);
      assert.ok(phase.some(bar => bar.fraction !== null && bar.fraction < 1), `La barra «${name}» compare durante l’importazione`);
      assert.ok(phase.some(bar => bar.fraction === 1), `La barra «${name}» arriva a completamento`);
    }
    await installed.getByText('Synthetic Bank · 1.0.43', { exact: true }).waitFor();
    await installed.getByText('Synthetic Handbooks · 1.0.43', { exact: true }).waitFor();
    const activated = await list();
    assert.equal(activated.length, before.length + 2);
    assert.equal(versioned(activated, 'qa.bank').length, 1);
    assert.equal(versioned(activated, 'qa.handbooks').length, 1);
    assert.ok(versioned(activated, 'qa.handbooks')[0].referenceCount > 0, 'Il server ha registrato la dipendenza');

    await picker.setInputFiles(homebrew);
    await activate.click();
    await page.getByRole('heading', { name: 'Importazione completata' }).waitFor();
    await installed.getByText('Tales from the Copper Pier · 1.0.43', { exact: true }).waitFor();
    const withSingleFile = await list();
    assert.equal(withSingleFile.length, activated.length + 1);
    assert.equal(versioned(withSingleFile, 'qa.homebrew').length, 1);

    await picker.setInputFiles(homebrew);
    await activate.click();
    await page.getByText('Già installata', { exact: true }).waitFor();
    assert.deepEqual(await list(), withSingleFile, 'Una seconda importazione conserva la release e il suo identificativo');
  } finally {
    await context.close();
  }
}
