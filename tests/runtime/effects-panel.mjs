import assert from 'node:assert/strict';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { createServer } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { reductionRangeJourney } from './effects-reduction-range.mjs';

const { chromium } = await import(process.env.GRIMORIA_PLAYWRIGHT
  ? pathToFileURL(process.env.GRIMORIA_PLAYWRIGHT).href : '../builder/node_modules/playwright-core/index.mjs');

const root = fileURLToPath(new URL('../../apps/web/', import.meta.url));
const range = process.argv.includes('--physical-reduction-range');
const cacheDir = range ? await mkdtemp(join(tmpdir(), 'grimoria-effects-panel-')) : undefined;
const harness = {
  name: 'effects-panel-test',
  configureServer(server) {
    server.middlewares.use('/panel', (_req, res) => {
      res.setHeader('content-type', 'text/html');
      res.end(`<!doctype html><html lang="it"><head><meta name="viewport" content="width=device-width, initial-scale=1">
        <link rel="stylesheet" href="/design-tokens.css"></head><body><button data-effects-trigger>Effetti attivi</button>
        <main></main><script type="module" src="/effects-panel-test.js"></script></body></html>`);
    });
  },
  resolveId(id) { if (id === '/effects-panel-test.js') return id; },
  load(id) {
    if (id !== '/effects-panel-test.js') return;
    return `
      import {mount, unmount} from 'svelte';
      import SheetEffects from '/src/game/runtime/SheetEffects.svelte';
      ${range ? `
        import '@fontsource-variable/dm-sans/wght.css';
        import '@fontsource-variable/dm-sans/wght-italic.css';
        import '@fontsource/marcellus/400.css';
        import '/src/newsreader.css';
        import '/src/app.css';
        document.documentElement.dataset.theme = localStorage.getItem('grimoria.theme') ?? 'dark';
      ` : ''}
      const trigger = document.querySelector('button');
      trigger.onclick = () => {
        trigger.focus();
        const app = mount(SheetEffects, {target: document.querySelector('main'), props: {
          campaignId: 'campaign', characterId: 'character', revision: 1, open: true, onUpdate() {},
          onclose() { unmount(app); },
        }});
      };
      trigger.dataset.ready = 'true';
    `;
  },
};
const vite = await createServer({root, configFile: false, plugins: [harness, svelte()],
  ...(range ? {cacheDir, optimizeDeps: {noDiscovery: true, include: []}} : {}),
  server: {port: 0, host: '127.0.0.1'}, logLevel: 'error'});
async function effectsFixture(page, profile) {
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  const owner = {id: 'independent', name: 'Velo', description: 'Effetto narrativo', source: null,
    reference: null, qualified: false, concentration: false, modifiers: [], declaredModifiers: []};
  const reference = {packId: 'fixture', packVersion: '1.0',
    entryId: profile ? 'effect.fixture.physical-reduction' : 'spell.fixture', revision: 2};
  const name = profile ? 'Riduzione di prova' : 'Guardia';
  const kind = profile ? 'effect' : 'spell';
  const view = {revision: 1, sessionId: null, membershipEpoch: 'epoch', canManage: true, effects: [owner]};
  const posts = [];
  const fixture = {view, posts, errors, reference, uncertain: false};
  const receipts = new Map();
  await page.route('**/builder/catalog?**', route => route.fulfill({json: {
    entries: !profile || new URL(route.request().url()).searchParams.get('kind') === kind
      ? [{reference, name, sourceName: 'Manuale del tavolo', kind}] : [], nextOffset: null,
  }}));
  await page.route(`**/catalog/entries/${reference.entryId}?**`, route => {
    assert.equal(new URL(route.request().url()).searchParams.get('revision'), '2');
    return route.fulfill({json: {name, id: reference.entryId, packId: reference.packId,
      version: reference.packVersion, revision: 2, language: 'it', description: 'Testo della fonte versionata.',
      data: profile ? {restReduction: profile} : {}}});
  });
  await page.route('**/characters/character/effects', async route => {
    if (route.request().method() === 'GET') return route.fulfill({json: view});
    const body = route.request().postDataJSON();
    posts.push(body);
    if (receipts.has(body.commandId)) return route.fulfill({json: receipts.get(body.commandId)});
    if (body.expectedRevision !== view.revision) {
      return route.fulfill({status: 409, json: {error: {code: 'revision_conflict'}}});
    }
    const op = body.operation;
    if (op.kind === 'end') view.effects = view.effects.filter(e => e.id !== op.effectId);
    else {
      const qualified = !!op.effect.reference;
      const declaredModifiers = op.effect.modifiers.map(modifier => profile && modifier.kind === 'restReduction'
        ? {...modifier, profile} : modifier);
      const modifiers = qualified && !profile ? [...declaredModifiers, {kind: 'armorClass', amount: 5}] : declaredModifiers;
      const row = {...owner, ...op.effect, id: op.effectId ?? (qualified ? 'guard' : 'custom-' + view.revision),
        qualified, source: qualified ? 'Manuale del tavolo · 1.0' : null, declaredModifiers, modifiers};
      view.effects = [...view.effects.filter(e => e.id !== row.id), row];
    }
    view.revision++;
    const receipt = {revision: view.revision, eventId: 'event', commandId: body.commandId};
    receipts.set(body.commandId, receipt);
    if (fixture.uncertain) {
      fixture.uncertain = false;
      return route.abort('connectionreset');
    }
    await route.fulfill({json: receipt});
  });
  return fixture;
}

async function existingJourney(browser, baseURL) {
  const page = await browser.newPage({viewport: {width: 1024, height: 768}});
  page.setDefaultTimeout(9000);
  const fixture = await effectsFixture(page);
  const {view, posts, errors, reference} = fixture;
  const button = name => page.getByRole('button', {name, exact: true});
  await page.goto(baseURL + 'panel');
  const trigger = page.locator('[data-effects-trigger][data-ready]');
  await trigger.click();
  await button('Applica effetto').click();
  await page.getByRole('combobox', {name: 'Fonte', exact: true}).selectOption('catalog');
  await page.getByRole('button', {name: /Guardia Manuale/}).click();
  await page.getByLabel('Concentrazione').check();
  await button('Aggiungi modificatore').click();
  await page.getByRole('combobox', {name: 'Tipo di modificatore', exact: true}).selectOption('initiative');
  await page.getByLabel('Variazione', {exact: true}).fill('2');
  await button('Inserisci modificatore').click();
  fixture.uncertain = true;
  await button('Conferma applicazione').click();
  await page.getByRole('alert').waitFor();
  await button('Conferma applicazione').click();
  await page.getByRole('heading', {name: 'Concentrazione'}).waitFor();
  assert.equal(posts[0].commandId, posts[1].commandId);
  assert.deepEqual(posts[1].operation.effect.reference, reference);
  assert.deepEqual(await page.locator('summary .effect-name').allTextContents(), ['Guardia', 'Velo']);
  const guard = page.locator('[data-effect-id="guard"]');
  await guard.locator('summary').click();
  await guard.getByRole('button', {name: 'Consulta fonte'}).click();
  await guard.getByText('Testo della fonte versionata.').waitFor();
  await guard.getByRole('button', {name: 'Chiudi fonte'}).click();
  await guard.getByText('Classe Armatura +5').waitFor();
  await guard.getByText('Iniziativa +2').waitFor();
  await guard.getByRole('button', {name: 'Correggi effetto'}).click();
  await page.getByLabel('Nome dell’effetto').fill('Guardia corretta');
  await button('Salva correzione').click();
  await guard.locator('summary').filter({hasText: 'Guardia corretta'}).click();
  assert.deepEqual(posts.at(-1).operation.effect.modifiers, [{kind: 'initiative', amount: 2}]);
  await guard.getByRole('button', {name: 'Termina effetto'}).click();
  view.revision++;
  await button('Conferma termine').click();
  await page.getByRole('alert').filter({hasText: 'La scheda è cambiata'}).waitFor();
  await guard.locator('summary').click();
  await guard.getByRole('button', {name: 'Termina effetto'}).click();
  await button('Conferma termine').click();
  await guard.waitFor({state: 'detached'});
  assert.deepEqual(view.effects.map(e => e.id), ['independent']);
  await button('Applica effetto').click();
  await page.getByLabel('Nome dell’effetto').fill('Benedizione');
  fixture.uncertain = true;
  await button('Conferma applicazione').click();
  await page.getByRole('alert').filter({hasText: 'Esito non confermato'}).waitFor();
  const abandoned = posts.at(-1);
  await button('Annulla').click();
  await button('Applica effetto').click();
  await page.getByLabel('Nome dell’effetto').fill('Benedizione');
  await button('Conferma applicazione').click();
  await button('Applica effetto').waitFor();
  assert.deepEqual(posts.at(-1).operation, abandoned.operation);
  assert.notEqual(posts.at(-1).commandId, abandoned.commandId);
  assert.equal(view.effects.filter(e => e.name === 'Benedizione').length, 2);
  await page.keyboard.press('Escape');
  await page.getByRole('dialog').waitFor({state: 'detached'});
  assert.ok(await trigger.evaluate(el => document.activeElement === el));
  view.canManage = false;
  view.effects[1] = {...view.effects[1], qualified: true, qualifiedContributionSuppressed: true, modifiers: []};
  await trigger.click();
  await page.locator('[data-effect-id=independent] summary').click();
  await page.locator('[data-effect-id=independent]').getByText('Risoluzione al tavolo').waitFor();
  const copy = page.locator('[data-effect-id]').nth(1);
  await copy.locator('summary').click();
  await copy.getByText('Il modificatore della fonte è già applicato da un altro effetto.').waitFor();
  assert.equal(await button('Correggi effetto').count(), 0);
  assert.equal(await button('Applica effetto').count(), 0);
  await page.mouse.move(20, 200);
  await page.mouse.down();
  await page.mouse.move(20, 270, {steps: 6});
  await page.mouse.up();
  assert.ok(await page.getByRole('dialog').isVisible());
  await page.mouse.click(20, 200);
  await page.getByRole('dialog').waitFor({state: 'detached'});
  view.effects[0] = {...view.effects[0], duration: {status:'counting', roundsRemaining:1, anchor:'turnEnd'}};
  view.effects[1] = {...view.effects[1], duration: {status:'suspended', roundsRemaining:3, anchor:'activatorReturn'}};
  await trigger.click();
  const imminent = page.locator('[data-effect-id=independent] .effect-state');
  assert.equal(await imminent.textContent(), 'Ultimo round');
  assert.equal(await imminent.evaluate(el => el.classList.contains('expiring')), true);
  assert.equal(await page.locator('[data-effect-id]').nth(1).locator('.effect-state').textContent(), 'Attivo');
  await page.keyboard.press('Escape');
  await page.getByRole('dialog').waitFor({state: 'detached'});
  assert.deepEqual(errors, []);
  console.log('Effetti · applicazione con fonte, retry idempotente, correzione, conflitto, termine indipendente, ultimo round, sospensione, player, gesture e focus verificati in Chromium.');
}

let browser;
try {
  await vite.listen();
  browser = await chromium.launch({executablePath: process.env.GRIMORIA_QA_CHROMIUM});
  const baseURL = vite.resolvedUrls.local[0];
  if (range) await reductionRangeJourney(browser, baseURL, effectsFixture);
  else await existingJourney(browser, baseURL);
} finally {
  await browser?.close();
  await vite.close();
  if (cacheDir) await rm(cacheDir, {recursive: true, force: true});
}
