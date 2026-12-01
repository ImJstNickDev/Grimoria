import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { mkdir } from 'node:fs/promises';
import { join } from 'node:path';
import { activateDraft, api, campaignName, content, password, readSheet, saveDraft, standardScores } from './support.mjs';

const origin = process.env.GRIMORIA_PUBLIC_ORIGIN;
const artifacts = process.env.GRIMORIA_BUILDER_ARTIFACTS;
const button = (parent, name) => parent.getByRole('button', { name, exact: typeof name === 'string' });
const heading = (page, name) => page.getByRole('heading', { name, exact: typeof name === 'string' });
const field = (parent, name) => parent.getByLabel(name, { exact: typeof name === 'string' })
  .and(parent.locator('input, select, textarea'));
const campaignNav = page => page.getByRole('navigation', { name: 'Navigazione campagna' });
const wizardNav = page => page.getByRole('navigation', { name: 'Navigazione della creazione guidata' });
const steps = [
  'Specie', 'Classe e livello', 'Background', 'Punteggi di caratteristica', 'Privilegi di classe',
  'Competenze e lingue', 'Opzioni', 'Punti ferita', 'Incantesimi e trucchetti', 'Equipaggiamento e acquisti', 'Identità e profilo',
];
const entryKey = ({ packId, packVersion, entryId, revision }) => `${packId}/${packVersion}/${entryId}/${revision}`;
const actionModes = {
  touch: locator => locator.tap(),
  keyboard: async locator => {
    await locator.and(locator.page().locator('button:enabled:not([aria-disabled="true"])')).waitFor();
    await locator.press('Enter');
  },
  mouse: locator => locator.click(),
};

async function assertFocus(locator) {
  const element = await locator.elementHandle();
  await element.waitForElementState('visible');
  await locator.page().waitForFunction(el => el === document.activeElement, element);
  await element.dispose();
}

async function moveToStep(page, target, mode = 'mouse') {
  const destination = steps.indexOf(target) + 1;
  assert.ok(destination, target);
  const marker = page.getByText(/^Passo \d+ di 11$/u);
  const current = Number((await marker.innerText()).match(/\d+/u)?.[0]);
  assert.ok(current >= 1 && current <= steps.length);
  const direction = Math.sign(destination - current);
  for (let cursor = current; cursor !== destination; cursor += direction) {
    const name = direction === 1 ? 'Avanti' : 'Indietro';
    await actionModes[mode](button(wizardNav(page), name));
    const next = cursor + direction;
    await page.getByText(`Passo ${next} di 11`, { exact: true }).waitFor();
    await assertFocus(heading(page, steps[next - 1]));
    assert.equal(await heading(page, steps[cursor - 1]).isVisible(), false);
  }
}

async function click(locator, touch = false) {
  if (touch) await locator.tap();
  else await locator.click();
}

async function characterPage(page, touch = false) {
  await page.goto('/');
  await click(button(page, new RegExp(campaignName, 'u')), touch);
  await click(button(campaignNav(page), 'Personaggi'), touch);
  await heading(page, 'Personaggi').waitFor();
}

async function openSheet(page, name, touch = false) {
  const row = page.getByRole('listitem').filter({ has: page.getByText(name, { exact: true }) });
  await click(button(row, /Apri scheda/u), touch);
  await heading(page, name).waitFor();
}

async function action(page, method, pathname, status, run) {
  const [response] = await Promise.all([
    page.waitForResponse(response => response.request().method() === method && new URL(response.url()).pathname === `/api/v1${pathname}`),
    run(),
  ]);
  assert.equal(response.status(), status, `${method} ${pathname}: ${await response.text()}`);
  return response.json();
}

async function screenshot(page, label, { anchor, viewportOnly = false } = {}) {
  if (!artifacts) return;
  await mkdir(artifacts, { recursive: true });
  if (anchor) await anchor.evaluate(el => el.scrollIntoView({ block: 'start', behavior: 'instant' }));
  else await page.evaluate(() => window.scrollTo(0, 0));
  await page.screenshot({ path: join(artifacts, `${label}.png`), fullPage: !viewportOnly, animations: 'disabled' });
}

async function inspectLayout(page, label, capture) {
  await page.getByText('Aggiornamento delle scelte…', { exact: true }).waitFor({ state: 'hidden' });
  await page.evaluate(() => document.fonts.ready);
  const geometry = await page.evaluate(() => ({
    viewport: document.documentElement.clientWidth,
    content: document.documentElement.scrollWidth,
    overflowingDialogs: [...document.querySelectorAll('dialog[open]')]
      .filter(el => el.scrollWidth > el.clientWidth + 1)
      .map(el => el.getAttribute('aria-labelledby')),
    controls: [...document.querySelectorAll('main button, main select, main input, main textarea, main dialog[open]')]
      .filter(el => el.getClientRects().length && !el.closest('nav.campaign-navigation'))
      .flatMap(el => {
        const { left, right } = el.getBoundingClientRect();
        return left < -1 || right > document.documentElement.clientWidth + 1
          ? [{ label: el.textContent.trim() || el.id || el.tagName, left, right }] : [];
      }),
  }));
  await screenshot(page, label, capture);
  assert.equal(geometry.viewport, page.viewportSize()?.width, `${label}: larghezza effettiva`);
  assert.ok(geometry.content <= geometry.viewport + 1, `${label}: ${JSON.stringify(geometry)}`);
  assert.deepEqual(geometry.overflowingDialogs, [], `${label}: testo oltre il bordo della finestra`);
  assert.deepEqual(geometry.controls, [], `${label}: controlli fuori schermo`);
}

async function inspectAbilityColumns(page, label) {
  const table = page.getByRole('table', { name: 'Punteggi per caratteristica' });
  const headers = table.getByRole('columnheader');
  assert.deepEqual(await headers.allTextContents(), ['Caratteristica', 'Base', 'Aumenti', 'Totale', 'Modificatore']);
  const geometry = await table.getByRole('row').evaluateAll(rows => rows.map(row =>
    [...row.children].map(cell => {
      const { left, right, width } = cell.getBoundingClientRect();
      return { left, right, width };
    })));
  assert.equal(geometry.length, 7, `${label}: intestazione e sei caratteristiche`);
  for (const row of geometry) {
    assert.equal(row.length, 5, `${label}: cinque colonne`);
    for (const [index, cell] of row.entries()) {
      assert.ok(cell.width >= 48, `${label}: spazio per etichette e campi`);
      assert.ok(Math.abs(cell.left - geometry[0][index].left) < 1, `${label}: allineamento delle colonne`);
      if (index > 0) assert.ok(row[index - 1].right <= cell.left + 1, `${label}: celle sovrapposte`);
    }
  }
  await inspectLayout(page, label, { anchor: heading(page, 'Punteggi di caratteristica'), viewportOnly: true });
}

async function chooseScores(page, { pointBuy = false } = {}) {
  const method = field(page, 'Metodo per i punteggi');
  if (pointBuy) {
    await method.selectOption('point-buy');
    for (let score = 8; score < 15; score += 1) await button(page, 'Aumenta Forza').click();
    await page.getByText(/9\s+\/\s+27\s+punti spesi/u).waitFor();
  }
  await method.selectOption('standard-array');
  const labels = { str: 'Forza', dex: 'Destrezza', con: 'Costituzione', int: 'Intelligenza', wis: 'Saggezza', cha: 'Carisma' };
  for (const [ability, score] of Object.entries(standardScores)) {
    await field(page, `Base ${labels[ability]}`).selectOption(String(score));
  }
}

async function beginWizard(page, path, mode = 'mouse') {
  const draft = await action(page, 'POST', `${path}/builder/drafts`, 201,
    () => actionModes[mode](button(page, 'Creazione guidata')));
  await heading(page, 'Creazione guidata').waitFor();
  await heading(page, 'Specie').waitFor();
  await page.getByText('Passo 1 di 11', { exact: true }).waitFor();
  assert.equal(await button(wizardNav(page), 'Indietro').isDisabled(), true);
  assert.equal(await button(page, 'Attiva personaggio').isVisible(), false);
  return draft;
}

async function resumeWizard(page, draft, touch = false) {
  await characterPage(page, touch);
  await click(button(page, `Riprendi bozza ${draft.name || 'Creazione guidata'}`), touch);
  await heading(page, 'Creazione guidata').waitFor();
}

async function activateWizard(page, path, draft, name, mode = 'mouse') {
  const sheet = await action(page, 'POST', `${path}/builder/drafts/${draft.id}/activate`, 201,
    () => actionModes[mode](button(page, 'Attiva personaggio')));
  await heading(page, name).waitFor();
  assert.equal(sheet.status, 'active');
  return sheet;
}

async function openSpellPicker(page, groupName, mode = 'mouse') {
  const group = page.getByRole('group', { name: groupName, exact: true });
  const opener = button(group, 'Apri il Compendium');
  await actionModes[mode](opener);
  const picker = page.getByRole('dialog', { name: `Compendium · ${groupName}` });
  await picker.waitFor();
  return { group, opener, picker };
}

async function addSpell(page, groupName, spell, mode = 'mouse') {
  const { group, opener, picker } = await openSpellPicker(page, groupName, mode);
  await actionModes[mode](button(picker, `Aggiungi ${spell}`));
  await picker.getByText('1 / 1 selezionati', { exact: true }).waitFor();
  await actionModes[mode](button(picker, 'Chiudi il Compendium'));
  await picker.waitFor({ state: 'hidden' });
  await assertFocus(opener);
  await group.getByRole('listitem').getByText(spell, { exact: true }).waitFor();
}

export async function guidedJourney({ path, dm, player, ref, releases }) {
  const page = await player.context.newPage();
  const dmPage = await dm.context.newPage();
  const errors = [];
  for (const opened of [page, dmPage]) {
    opened.setDefaultTimeout(10_000);
    opened.on('pageerror', error => errors.push(error.message));
  }
  try {
    await characterPage(page);
    const created = await beginWizard(page, path);
    const name = 'Edda del Porto';
    await field(page, 'Specie').selectOption(entryKey(ref(content.saltfolk)));
    await moveToStep(page, 'Classe e livello', 'keyboard');
    const classes = field(page, 'Classe iniziale');
    assert.equal(await classes.locator('option').filter({ hasText: 'Guardiano della Riva Antica' }).count(), 0);
    await classes.selectOption(entryKey(ref(content.lamplighter)));
    await moveToStep(page, 'Background', 'keyboard');
    await field(page, 'Background').selectOption(entryKey(ref(content.chartmaker)));
    await moveToStep(page, 'Punteggi di caratteristica', 'keyboard');
    await chooseScores(page, { pointBuy: true });
    await moveToStep(page, 'Competenze e lingue', 'keyboard');
    await page.getByRole('checkbox', { name: 'Sondaggi' }).check();
    await page.getByRole('checkbox', { name: 'Segnali' }).check();
    assert.equal(await page.getByRole('checkbox', { name: 'Nodi' }).isDisabled(), true);
    await moveToStep(page, 'Incantesimi e trucchetti', 'keyboard');
    await addSpell(page, 'Luci di segnalazione', 'Stoppino tiepido', 'keyboard');
    await moveToStep(page, 'Equipaggiamento e acquisti', 'keyboard');
    await page.getByText('1 × Corredo di marea', { exact: true }).waitFor();
    await moveToStep(page, 'Identità e profilo', 'keyboard');
    await field(page, 'Nome del personaggio').fill(name);
    const saved = await action(page, 'PUT', `${path}/builder/drafts/${created.id}`, 200,
      () => button(page, 'Salva bozza').click());
    assert.equal(saved.evaluation.complete, true, JSON.stringify(saved.evaluation.issues));
    assert.deepEqual(saved.build.abilities, { method: 'standard-array', scores: standardScores });
    assert.equal(saved.evaluation.stats.values['armor.class'].value, 12);
    assert.equal(saved.evaluation.stats.values['movement.walk'].value, 30);
    const embers = saved.evaluation.stats.resources.find(resource => resource.entry?.entryId === content.embers);
    assert.equal(embers?.maximum, 2);
    await inspectLayout(page, '01-profilo-incantatore-desktop');

    // The production UI must recover the saved choices from a new document.
    await resumeWizard(page, saved);
    await heading(page, 'Identità e profilo').waitFor();
    assert.equal(await field(page, 'Nome del personaggio').inputValue(), name);
    await moveToStep(page, 'Punteggi di caratteristica', 'keyboard');
    assert.equal(await field(page, 'Base Saggezza').inputValue(), '15');
    await moveToStep(page, 'Competenze e lingue', 'keyboard');
    assert.equal(await page.getByRole('checkbox', { name: 'Sondaggi' }).isChecked(), true);
    assert.equal(await page.getByRole('checkbox', { name: 'Segnali' }).isChecked(), true);
    await moveToStep(page, 'Incantesimi e trucchetti', 'keyboard');
    await page.getByRole('listitem').getByText('Stoppino tiepido', { exact: true }).waitFor();
    await moveToStep(page, 'Identità e profilo', 'keyboard');
    const sheet = await activateWizard(page, path, saved, name, 'keyboard');
    assert.equal(sheet.state.level, 1);
    assert.deepEqual(sheet.state.hitPoints, { current: 9, maximum: 9, temporary: 0 });
    assert.deepEqual(sheet.state.items.map(item => [item.reference?.entryId, item.quantity]), [[content.tideKit, 1]]);
    const { value: finalized } = await player.request(`${path}/builder/drafts/${created.id}`);
    assert.equal(finalized.characterId, sheet.id);
    const classPin = sheet.references.find(entry => entry.entryId === content.lamplighter);
    assert.equal(classPin?.releaseId, releases['qa.supplement']);
    assert.equal(classPin.revision, 1);
    const character = `${path}/characters/${sheet.id}`;
    await page.getByText(/sarà disponibile quando Il Dungeon Master/u).waitFor();
    await player.request(`${character}/advancement/complete`, {
      method: 'POST', status: 409, body: {
        revision: sheet.revision, advancementId: randomUUID(),
        build: { ...sheet.build, classes: [ref(content.lamplighter), ref(content.lamplighter)] },
      },
    });
    assert.equal((await readSheet(player, path, sheet.id)).state.level, 1);

    await characterPage(dmPage);
    await openSheet(dmPage, name);
    const unlocked = await action(dmPage, 'POST', `${character}/advancement/unlock`, 200,
      () => button(dmPage, 'Sblocca il prossimo livello').click());
    assert.equal(unlocked.lifecycle.advancement?.toLevel, 2);
    assert.equal(unlocked.state.level, 1);
    await dmPage.getByText('Livello 2 sbloccato.', { exact: true }).waitFor();
    await inspectLayout(dmPage, '02-sblocco-desktop');
    const advanced = await finishAdvancement(page, character, unlocked);
    assert.equal(advanced.id, sheet.id);
    assert.equal(advanced.state.level, 2);
    assert.deepEqual(advanced.state.hitPoints, { current: 9, maximum: 15, temporary: 0 });
    assert.deepEqual(advanced.state.items, sheet.state.items);
    assert.ok(advanced.references.some(entry => entry.entryId === content.fogSignal && entry.releaseId === releases['qa.supplement']));
    assert.ok(advanced.references.some(entry => entry.entryId === content.safeCrossing));
    assert.deepEqual(advanced.evaluation.appliedReplacements.map(({ removed, acquired }) => [removed.entryId, acquired.entryId]),
      [[content.warmWick, content.tideMark]]);
    assert.ok(Object.values(advanced.build.choices).some(options => options.includes('soundings') && options.includes('signals')));
    assert.equal(advanced.evaluation.stats.resources.find(resource => resource.entry?.entryId === content.embers)?.maximum, 3);
    assert.deepEqual((await readSheet(player, path, sheet.id)).history.map(event => event.actorId), [player.id, dm.id, player.id]);
    await page.getByText(/Attivo.*Livello 2/u).waitFor();
    await page.getByText('Storia della scheda', { exact: true }).press('Enter');
    await page.getByText('Avanzamento completato', { exact: true }).waitFor();
    await button(page, 'Consulta Segnale nella bruma, revisione 1').press('Enter');
    await page.getByText('Mostra un anello di luce ambrata sopra il palmo.', { exact: true }).waitFor();
    await inspectLayout(page, '04-scheda-avanzata-desktop');
    assert.deepEqual(errors, []);
  } catch (error) {
    await Promise.allSettled([screenshot(page, 'errore-giocatore'), screenshot(dmPage, 'errore-dungeon-master')]);
    throw error;
  } finally {
    await Promise.all([page.close(), dmPage.close()]);
  }
}

export async function simpleGuidedJourney({ path, simple, ref }) {
  const page = await simple.context.newPage();
  page.setDefaultTimeout(10_000);
  try {
    await characterPage(page, true);
    const created = await beginWizard(page, path, 'touch');
    await field(page, 'Specie').selectOption(entryKey(ref(content.saltfolk)));
    await moveToStep(page, 'Classe e livello', 'touch');
    const saved = await action(page, 'PUT', `${path}/builder/drafts/${created.id}`, 200,
      () => button(page, 'Salva bozza').tap());
    assert.equal(saved.name, '');
    assert.equal(saved.wizardStep, 'class');
    assert.deepEqual(saved.build.species, ref(content.saltfolk));
    assert.equal(saved.evaluation.complete, false);

    await resumeWizard(page, saved, true);
    await heading(page, 'Classe e livello').waitFor();
    await moveToStep(page, 'Specie', 'touch');
    assert.equal(await field(page, 'Specie').inputValue(), entryKey(ref(content.saltfolk)));
    const unsavedStep = page.locator('.builder-workspace[data-pwa-update-blocked]');
    await unsavedStep.waitFor();
    await button(campaignNav(page), 'Compendium').tap();
    await field(page, 'Cerca nel Compendium').waitFor();
    await button(campaignNav(page), 'Personaggi').tap();
    await heading(page, 'Specie').waitFor();
    await unsavedStep.waitFor();
    const reloading = page.waitForEvent('dialog');
    const reload = page.reload({ waitUntil: 'commit', timeout: 1_500 }).catch(() => null);
    const reloadDialog = await reloading;
    assert.equal(reloadDialog.type(), 'beforeunload');
    await reloadDialog.dismiss();
    assert.equal(await reload, null);
    await unsavedStep.waitFor();
    const signingOut = page.waitForEvent('dialog');
    const signOut = button(page, 'Esci').tap();
    const signOutDialog = await signingOut;
    assert.equal(signOutDialog.type(), 'confirm');
    await signOutDialog.dismiss();
    await signOut;
    const savedStep = await action(page, 'PUT', `${path}/builder/drafts/${created.id}`, 200,
      () => button(page, 'Salva bozza').tap());
    assert.equal(savedStep.wizardStep, 'species');
    await unsavedStep.waitFor({ state: 'detached' });
    await inspectLayout(page, '08-specie-tablet-verticale');
    await moveToStep(page, 'Classe e livello', 'touch');
    await field(page, 'Classe iniziale').selectOption(entryKey(ref(content.sounder)));
    await field(page, 'Livello del personaggio').selectOption('3');
    assert.equal(await field(page, 'Classe al livello 2').isVisible(), false);
    await moveToStep(page, 'Background', 'touch');
    await field(page, 'Background').selectOption(entryKey(ref(content.chartmaker)));
    await moveToStep(page, 'Punteggi di caratteristica', 'touch');
    await chooseScores(page);
    await inspectAbilityColumns(page, '09-caratteristiche-tablet-verticale');
    await page.setViewportSize({ width: 1180, height: 820 });
    await inspectAbilityColumns(page, '09-caratteristiche-tablet-orizzontale');
    await page.setViewportSize({ width: 360, height: 800 });
    await field(page, 'Metodo per i punteggi').selectOption('point-buy');
    const increase = button(page, 'Aumenta Forza');
    const decrease = button(page, 'Diminuisci Forza');
    for (const control of [increase, decrease]) {
      const { width, height } = await control.boundingBox();
      assert.ok(width >= 44 && height >= 44, 'Controllo touch di almeno 44 px');
    }
    await increase.tap();
    await page.getByText(/1\s+\/\s+27\s+punti spesi/u).waitFor();
    await inspectLayout(page, '09-caratteristiche-mobile', {
      anchor: heading(page, 'Punteggi di caratteristica'), viewportOnly: true,
    });
    await page.setViewportSize({ width: 820, height: 1180 });
    await chooseScores(page);
    await moveToStep(page, 'Punti ferita', 'touch');
    await page.getByRole('status').filter({ hasText: /PF massimi\s+21/u }).waitFor();
    await moveToStep(page, 'Incantesimi e trucchetti', 'touch');
    await page.getByText('Nessuna scelta di incantesimi per questa progressione.', { exact: true }).waitFor();
    await moveToStep(page, 'Identità e profilo', 'touch');
    const name = 'Ivo delle Rive';
    const evaluatePath = `/api/v1${path}/builder/drafts/${created.id}/evaluate`;
    const previews = [];
    await page.route(url => url.pathname === evaluatePath, route => {
      previews.push(route.request().postDataJSON());
      return route.continue();
    });
    const nameField = field(page, 'Nome del personaggio');
    const story = field(page, 'Storia personale');
    await nameField.fill('x'.repeat(101));
    assert.equal(await button(page, 'Salva bozza').isDisabled(), true);
    await nameField.fill('');
    await nameField.pressSequentially(name);
    await story.evaluate(element => {
      element.value = 'Testo\u007f';
      element.dispatchEvent(new Event('input', { bubbles: true }));
    });
    await page.getByRole('alert').filter({ hasText: /caratteri di controllo/u }).waitFor();
    assert.equal(await button(page, 'Salva bozza').isDisabled(), true);
    assert.equal(await button(page, 'Attiva personaggio').isDisabled(), true);
    await story.fill('');
    await story.pressSequentially('Il profilo e locale.');
    // Let the old per-input debounce expire to detect an unexpected network call.
    await page.waitForTimeout(300);
    assert.deepEqual(previews, [], 'Nome e profilo locali non inviano anteprime');
    assert.equal(await button(page, 'Attiva personaggio').isEnabled(), true);
    const sheet = await activateWizard(page, path, saved, name, 'touch');
    assert.deepEqual(sheet.build.classes, Array(3).fill(ref(content.sounder)));
    assert.deepEqual(sheet.state.hitPoints, { current: 21, maximum: 21, temporary: 0 });
    assert.deepEqual(sheet.state.items.map(item => [item.reference?.entryId, item.quantity]), [[content.tideKit, 1]]);
  } catch (error) {
    await screenshot(page, 'errore-classe-singola').catch(() => {});
    throw error;
  } finally {
    await page.close();
  }
}

export async function preparedGuidedJourney({ path, prepared, challenger, dm, ref, releases }) {
  const page = await prepared.context.newPage();
  page.setDefaultTimeout(10_000);
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  try {
    await characterPage(page, true);
    assert.equal(await page.getByText('Leda dei Due Ponti', { exact: true }).isVisible(), false);
    const created = await beginWizard(page, path, 'touch');
    const draftPath = `${path}/builder/drafts/${created.id}`;
    await challenger.request(draftPath, { status: [403, 404] });
    await field(page, 'Specie').selectOption(entryKey(ref(content.veilfolk)));
    await page.getByRole('radio', { name: 'Sangue di foschia' }).tap();
    await inspectLayout(page, '10-lignaggio-tablet-verticale');
    await moveToStep(page, 'Classe e livello', 'touch');
    await field(page, 'Classe iniziale').selectOption(entryKey(ref(content.inkstitcher)));
    await moveToStep(page, 'Background', 'touch');
    await field(page, 'Background').selectOption(entryKey(ref(content.chartmaker)));
    await moveToStep(page, 'Punteggi di caratteristica', 'touch');
    await chooseScores(page);
    await moveToStep(page, 'Specie', 'touch');
    await field(page, 'Specie').selectOption(entryKey(ref(content.saltfolk)));
    await heading(page, 'Gente di sale').waitFor();
    const lineage = page.getByRole('radio', { name: 'Sangue di foschia' });
    assert.equal(await lineage.isVisible(), false);
    await field(page, 'Specie').selectOption(entryKey(ref(content.veilfolk)));
    await lineage.waitFor();
    assert.equal(await lineage.isChecked(), false);
    await lineage.tap();
    await moveToStep(page, 'Punteggi di caratteristica', 'touch');
    assert.equal(await field(page, 'Base Saggezza').inputValue(), '15');
    await moveToStep(page, 'Incantesimi e trucchetti', 'touch');

    await addSpell(page, 'Trucchetti', 'Lume sul foglio', 'touch');
    const { picker: emptyPrepared } = await openSpellPicker(page, 'Incantesimi preparati', 'touch');
    await emptyPrepared.getByText('Nessun incantesimo idoneo in questo gruppo.', { exact: true }).waitFor();
    await button(emptyPrepared, 'Chiudi il Compendium').tap();

    const { picker: book, opener: bookOpener } = await openSpellPicker(page, 'Libro degli incantesimi', 'touch');
    const search = field(book, 'Cerca');
    await assertFocus(search);
    await button(book, 'Sigillo di carta').waitFor();
    for (const excluded of ['Atlante della tempesta', 'Mappa senza spiaggia', 'Formula del fondale cieco']) {
      assert.equal(await book.getByText(excluded, { exact: true }).count(), 0, excluded);
    }
    await search.fill('correnti');
    assert.equal(await button(book, 'Sigillo di carta').isVisible(), false);
    const spellDetails = button(book, 'Piega delle correnti');
    await actionModes.keyboard(spellDetails);
    const detail = page.getByRole('dialog', { name: 'Piega delle correnti' });
    await detail.getByText(/Controtracciaturadellecorrentiintermediedelbassofondodellestuario/u).waitFor();
    await inspectLayout(page, '11-incantesimo-tablet-verticale', { viewportOnly: true });
    await page.setViewportSize({ width: 1180, height: 820 });
    await inspectLayout(page, '12-incantesimo-tablet-orizzontale', { viewportOnly: true });
    await page.keyboard.press('Escape');
    await detail.waitFor({ state: 'hidden' });
    assert.equal(await search.inputValue(), 'correnti');
    await assertFocus(spellDetails);
    await actionModes.keyboard(button(book, 'Aggiungi Piega delle correnti'));
    await book.getByText('1 / 1 selezionati', { exact: true }).waitFor();
    await search.fill('sigillo');
    await button(book, 'Sigillo di carta').waitFor();
    await book.getByText('1 / 1 selezionati', { exact: true }).waitFor();
    assert.equal(await button(book, 'Aggiungi Sigillo di carta').isVisible(), false);
    await actionModes.keyboard(button(book, 'Chiudi il Compendium'));
    await book.waitFor({ state: 'hidden' });
    await assertFocus(bookOpener);
    const { picker: selectedPrepared } = await openSpellPicker(page, 'Incantesimi preparati', 'keyboard');
    await button(selectedPrepared, 'Aggiungi Piega delle correnti').waitFor();
    assert.equal(await button(selectedPrepared, 'Sigillo di carta').count(), 0);
    await actionModes.keyboard(button(selectedPrepared, 'Aggiungi Piega delle correnti'));
    await selectedPrepared.getByText('1 / 1 selezionati', { exact: true }).waitFor();
    await actionModes.keyboard(button(selectedPrepared, 'Chiudi il Compendium'));

    // A global Compendium visit must also preserve the unsaved draft and current step.
    await button(campaignNav(page), 'Compendium').tap();
    const catalogSearch = field(page, 'Cerca nel Compendium');
    await catalogSearch.fill('Piega delle correnti');
    await button(page, /^Piega delle correnti/u).tap();
    await page.getByText(/Controtracciaturadellecorrentiintermediedelbassofondodellestuario/u).waitFor();
    await button(page, 'Torna ai risultati').tap();
    await button(campaignNav(page), 'Personaggi').tap();
    await heading(page, 'Incantesimi e trucchetti').waitFor();
    await page.getByRole('group', { name: 'Incantesimi preparati' }).getByText('Piega delle correnti', { exact: true }).waitFor();

    await moveToStep(page, 'Equipaggiamento e acquisti', 'touch');
    await page.getByRole('radio', { name: 'Fondo per il viaggio' }).tap();
    await page.getByText('1 × Corredo di marea', { exact: true }).waitFor();
    const shopSearch = field(page, 'Cerca nel catalogo');
    await shopSearch.fill('Lente della carta segreta');
    await page.getByText('Nessun articolo acquistabile trovato.', { exact: true }).waitFor();
    await shopSearch.fill('Vetrino da mappa');
    const addGlass = button(page, 'Aggiungi Vetrino da mappa');
    const purchases = [];
    await page.route(url => url.pathname === `/api/v1${draftPath}/evaluate`, route => {
      purchases.push(route.request().postDataJSON().build.purchases);
      return route.continue();
    });
    await addGlass.evaluate(async button => {
      button.click();
      await new Promise(resolve => requestAnimationFrame(resolve));
      if (button.disabled) throw new Error('Il carrello deve accettare una nuova quantità durante il ricalcolo');
      button.click();
    });
    const quantity = field(page, 'Quantità di Vetrino da mappa');
    assert.equal(await quantity.inputValue(), '2');
    await page.getByText(/6 mo in totale/u).waitFor();
    assert.deepEqual(purchases, [[{ entry: ref(content.mapGlass), quantity: 2 }]]);
    await inspectLayout(page, '13-carrello-tablet-orizzontale', { anchor: heading(page, 'Dotazione e fondi'), viewportOnly: true });
    await page.setViewportSize({ width: 820, height: 1180 });
    await inspectLayout(page, '14-carrello-tablet-verticale', { anchor: heading(page, 'Dotazione e fondi'), viewportOnly: true });
    const saved = await action(page, 'PUT', draftPath, 200, () => button(page, 'Salva bozza').tap());
    assert.deepEqual(saved.build.purchases, [{ entry: ref(content.mapGlass), quantity: 2 }]);
    assert.equal(saved.wizardStep, 'equipment');
    assert.deepEqual(saved.evaluation.issues.map(issue => issue.code), ['missing_name']);
    const preparation = saved.evaluation.choices.find(choice => choice.label === 'Incantesimi preparati');
    const excluded = preparation?.options.find(option => option.entry?.entryId === content.unbookedSpell);
    assert.equal(excluded?.available, false);
    const name = 'Nerea delle Correnti';
    const { value: rejected } = await prepared.request(`${draftPath}/evaluate`, {
      method: 'POST',
      body: {
        revision: saved.revision, targetLevel: saved.targetLevel, name,
        build: { ...saved.build, choices: { ...saved.build.choices, [preparation.id]: [excluded.id] } },
      },
    });
    assert.equal(rejected.evaluation.complete, false);
    assert.ok(rejected.evaluation.issues.some(issue => issue.code === 'prerequisite' && issue.path === preparation.id),
      JSON.stringify(rejected.evaluation.issues));
    await resumeWizard(page, saved, true);
    await heading(page, 'Equipaggiamento e acquisti').waitFor();
    assert.equal(await quantity.inputValue(), '2');
    await page.getByRole('radio', { name: 'Scorta pronta' }).tap();
    await page.getByRole('alert').filter({ hasText: /fondi|budget|saldo/u }).waitFor();
    assert.equal(await quantity.inputValue(), '2');
    await page.getByRole('radio', { name: 'Fondo per il viaggio' }).tap();
    await page.getByText(/6 mo in totale/u).waitFor();
    await moveToStep(page, 'Identità e profilo', 'keyboard');
    await field(page, 'Nome del personaggio').fill(name);
    await field(page, 'Storia personale').fill('**Mappa del porto**\n\nLa carta conserva la strada del ritorno.');
    await button(page, 'Anteprima').press('Enter');
    const preview = page.getByRole('region', { name: 'Storia personale' });
    await preview.getByText('Mappa del porto', { exact: true }).waitFor();
    const sheet = await activateWizard(page, path, saved, name, 'touch');
    assert.equal(sheet.state.level, 1);
    assert.deepEqual(sheet.state.hitPoints, { current: 7, maximum: 7, temporary: 0 });
    assert.deepEqual(sheet.state.coins, { cp: 0, sp: 0, ep: 0, gp: 6, pp: 0 });
    assert.deepEqual(sheet.state.items.map(item => [item.reference?.entryId, item.quantity]).sort(),
      [[content.mapGlass, 2], [content.tideKit, 1]].sort());
    assert.equal(sheet.evaluation.stats.values['movement.walk']?.value, 30);
    for (const entryId of [content.inkstitcher, content.mist, content.fold, content.pageLight, content.mapGlass]) {
      assert.ok(sheet.references.some(pin => pin.entryId === entryId && pin.releaseId === releases['qa.atlas'] && pin.revision === 1), entryId);
    }
    assert.equal(sheet.references.filter(pin => pin.entryId === content.fold).length, 1);
    assert.ok(sheet.references.every(pin => ![content.secretSpell, content.secretGlass].includes(pin.entryId)));
    const replay = await prepared.request(draftPath);
    assert.equal(replay.value.characterId, sheet.id);
    await activateDraft(prepared, path, replay.value, 409);
    assert.deepEqual((await readSheet(prepared, path, sheet.id)).state, sheet.state);

    const hiddenDetail = `${path}/catalog/entries/${content.secretSpell}`;
    await dm.request(hiddenDetail);
    await prepared.request(hiddenDetail, { status: 404 });
    await challenger.request(`${path}/characters/${sheet.id}/sheet`, { status: [403, 404] });
    await page.getByRole('region', { name: 'Profilo del personaggio' }).getByText('Mappa del porto', { exact: true }).waitFor();
    await inspectLayout(page, '15-scheda-acquisti-tablet-verticale');
    assert.deepEqual(errors, []);
  } catch (error) {
    await screenshot(page, 'errore-incantatore-preparato').catch(() => {});
    throw error;
  } finally {
    await page.close();
  }
}

export async function resumeLegacyGuidedJourney({ path, oldBuilder, oldDraft, ref }) {
  const page = await oldBuilder.context.newPage();
  page.setDefaultTimeout(10_000);
  try {
    const { value: before } = await oldBuilder.request(`${path}/builder/drafts/${oldDraft.id}`);
    assert.equal(before.revision, oldDraft.revision);
    for (const key of Object.keys(oldDraft.build)) assert.deepEqual(before.build[key], oldDraft.build[key], key);
    await resumeWizard(page, oldDraft);
    await heading(page, 'Privilegi di classe').waitFor();
    await moveToStep(page, 'Classe e livello', 'keyboard');
    assert.equal(await field(page, 'Distribuisci i livelli tra più classi').isChecked(), true);
    assert.equal(await field(page, 'Livello del personaggio').inputValue(), '7');
    assert.equal(await field(page, 'Classe al livello 7').inputValue(), entryKey(ref(content.sounder)));
    await field(page, 'Livello del personaggio').selectOption('8');
    await field(page, 'Classe al livello 8').selectOption(entryKey(ref(content.sounder)));
    await moveToStep(page, 'Competenze e lingue', 'keyboard');
    assert.equal(await page.getByRole('checkbox', { name: 'Segnali' }).isChecked(), true);
    await moveToStep(page, 'Privilegi di classe', 'keyboard');
    await page.getByRole('radio', { name: 'Segnale nella bruma' }).check();
    await moveToStep(page, 'Punti ferita', 'keyboard');
    await field(page, 'Metodo al livello 8').selectOption('physical');
    await field(page, 'Risultato del dado vita al livello 8').fill('7');
    await page.getByRole('status').filter({ hasText: /PF massimi\s+53/u }).waitFor();
    await inspectLayout(page, '16-multiclasse-punti-ferita');
    await moveToStep(page, 'Incantesimi e trucchetti', 'keyboard');
    await page.getByRole('group', { name: 'Luci di segnalazione' }).getByText('Stoppino tiepido', { exact: true }).waitFor();
    await moveToStep(page, 'Identità e profilo', 'keyboard');
    assert.equal(await field(page, 'Nome del personaggio').inputValue(), oldDraft.name);
    const sheet = await activateWizard(page, path, oldDraft, oldDraft.name, 'keyboard');
    assert.equal(sheet.state.level, 8);
    assert.deepEqual(sheet.build.classes.map(entry => entry.entryId), [...Array(6).fill(content.lamplighter), content.sounder, content.sounder]);
    assert.equal(sheet.state.hitPoints.maximum, 53);
    assert.deepEqual(sheet.state.items.map(item => [item.reference?.entryId, item.quantity]), [[content.copperBox, 1]]);
  } catch (error) {
    await screenshot(page, 'errore-bozza-v040').catch(() => {});
    throw error;
  } finally {
    await page.close();
  }
}

export async function confirmLegacySheet({ transcriber, path, legacy }, draft) {
  const page = await transcriber.context.newPage();
  try {
    page.setDefaultTimeout(10_000);
    await characterPage(page);
    await button(page, `Riprendi bozza di ${legacy.name}`).click();
    await heading(page, 'Trascrizione').waitFor();
    assert.equal(await field(page, 'Nome del personaggio').inputValue(), legacy.name);
    const inventory = page.getByRole('group', { name: 'Oggetti posseduti' });
    const alias = field(inventory, 'Nome personale (facoltativo)');
    assert.equal(await alias.inputValue(), '');
    await button(inventory, 'Cambia voce del Compendium').click();
    await field(inventory, 'Nome o manuale').fill('Corredo di marea');
    await button(inventory, /^Corredo di marea ·/u).click();
    assert.equal(await alias.inputValue(), '');
    await inspectLayout(page, '05-bozza-trascritta-desktop');
    const sheet = await action(page, 'POST', `${path}/builder/drafts/${draft.id}/activate`, 201,
      () => button(page, 'Conferma scheda').click());
    await heading(page, legacy.name).waitFor();
    await characterPage(page);
    await openSheet(page, legacy.name);
    await page.getByText('Fibbia delle secche', { exact: true }).waitFor();
    await page.getByRole('region', { name: 'Stato della scheda' }).getByText('Corredo di marea', { exact: true }).waitFor();
    await inspectLayout(page, '06-scheda-trascritta-desktop');
    return sheet;
  } catch (error) {
    await screenshot(page, 'errore-trascrizione').catch(() => {});
    throw error;
  } finally {
    await page.close();
  }
}

export async function publishDefinition(dm, characterName, itemName, definitionPath) {
  const page = await dm.context.newPage();
  try {
    page.setDefaultTimeout(10_000);
    await characterPage(page);
    await openSheet(page, characterName);
    const definition = await action(page, 'POST', definitionPath, 200,
      () => button(page, `Salva nel Compendium: ${itemName}`).click());
    await page.getByText(/^Definizione salvata\./u).waitFor();
    await inspectLayout(page, '07-definizione-dungeon-master-desktop');
    return definition;
  } catch (error) {
    await screenshot(page, 'errore-definizione').catch(() => {});
    throw error;
  } finally {
    await page.close();
  }
}

async function finishAdvancement(page, character, unlocked) {
  await button(page, 'Completa il livello 2').click();
  await field(page, 'Classe del prossimo livello').selectOption({ label: 'Lanternaio della bruma · Synthetic 5e Supplement' });
  await page.getByRole('checkbox', { name: 'Segnale nella bruma' }).check();
  await field(page, 'Voce attuale').selectOption({ label: 'Stoppino tiepido · livello 1' });
  await field(page, 'Voce sostitutiva').selectOption({ label: 'Segno di marea' });
  await page.getByText('Sostituzioni', { exact: true }).waitFor();
  await page.getByText('Nuove acquisizioni', { exact: true }).waitFor();
  await inspectLayout(page, '03-avanzamento-desktop');
  const advanced = await action(page, 'POST', `${character}/advancement/complete`, 200,
    () => button(page, 'Conferma il livello 2').click());
  assert.equal(advanced.revision, unlocked.revision + 1);
  return advanced;
}

export async function responsiveSheets(browser, { player, transcriber, legacy }) {
  const sizes = [
    { width: 820, height: 1180, label: 'tablet' },
    { width: 360, height: 800, label: 'mobile' },
  ];
  for (const { width, height, label } of sizes) {
    for (const [actor, name, kind] of [[player, 'Edda del Porto', 'guidata'], [transcriber, legacy.name, 'trascritta']]) {
      const context = await browser.newContext({ baseURL: origin, viewport: { width, height }, hasTouch: true, isMobile: true });
      try {
        await api(context)('/auth/login', { method: 'POST', body: { username: actor.username, password } });
        const page = await context.newPage();
        page.setDefaultTimeout(10_000);
        await characterPage(page, true);
        await openSheet(page, name, true);
        if (kind === 'trascritta') await page.getByText('Fibbia delle secche', { exact: true }).waitFor();
        await inspectLayout(page, `06-scheda-${kind}-${label}`);
      } finally {
        await context.close();
      }
    }
  }
}

export async function previewRaceJourney({ path, challenger, dm, ref, releases }) {
  const page = await challenger.context.newPage();
  page.setDefaultTimeout(10_000);
  const holds = [];
  const queued = [];
  let reconnect;
  const holdPreview = () => {
    const hold = { ready: Promise.withResolvers(), release: Promise.withResolvers(), delivered: Promise.withResolvers() };
    queued.push(hold);
    holds.push(hold);
    return hold;
  };
  // Exercise late delivery even for a transport that ignores cancellation.
  await page.addInitScript(() => {
    const nativeFetch = window.fetch.bind(window);
    window.fetch = (input, init) => nativeFetch(input, typeof input === 'string' && input.endsWith('/evaluate')
      ? { ...init, signal: undefined } : init);
    const nativeWebSocket = window.WebSocket;
    window.WebSocket = class extends nativeWebSocket {
      send(packet) {
        super.send(packet);
        if (packet === '5' && new URL(this.url).pathname === '/socket.io/') window.builderTestSocket = this;
      }
    };
  });
  await page.route(url => url.pathname === '/socket.io/', async route => {
    if (reconnect && !new URL(route.request().url()).searchParams.has('sid')) await reconnect.promise;
    await route.continue().catch(() => {});
  });
  try {
    await characterPage(page);
    const draft = await beginWizard(page, path);
    const draftPath = `${path}/builder/drafts/${draft.id}`;
    const evaluatePath = `${draftPath}/evaluate`;
    await page.route(url => url.pathname === `/api/v1${evaluatePath}`, async route => {
      const hold = queued.shift();
      if (!hold) return route.continue();
      const response = await route.fetch();
      hold.ready.resolve(response.status());
      await hold.release.promise;
      try {
        await route.fulfill({ response });
      } finally {
        hold.delivered.resolve();
      }
    });
    async function releasePreview(hold) {
      hold.release.resolve();
      await hold.delivered.promise;
      await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
    }

    const species = field(page, 'Specie');
    const saltfolk = ref(content.saltfolk);
    const veilfolk = ref(content.veilfolk);
    const lineage = page.getByRole('radio', { name: 'Sangue di foschia' });
    const first = holdPreview();
    await species.selectOption(entryKey(veilfolk));
    assert.equal(await species.inputValue(), entryKey(veilfolk));
    assert.equal(await first.ready.promise, 200);
    const { value: unchanged } = await challenger.request(draftPath);
    assert.equal(unchanged.revision, draft.revision);
    assert.equal(unchanged.build.species, undefined);
    await moveToStep(page, 'Identità e profilo');
    const name = field(page, 'Nome del personaggio');
    await name.fill('Bozza in attesa');
    assert.equal(await name.inputValue(), 'Bozza in attesa');
    assert.equal(await button(page, 'Attiva personaggio').isDisabled(), true);
    await moveToStep(page, 'Specie');

    const latest = await action(page, 'POST', evaluatePath, 200, () => species.selectOption(entryKey(saltfolk)));
    assert.ok(latest.evaluation.choices.every(choice => choice.source.entryId !== veilfolk.entryId));
    await releasePreview(first);
    assert.equal(await lineage.count(), 0);
    assert.equal(await species.inputValue(), entryKey(saltfolk));

    const beforeSave = holdPreview();
    await species.selectOption(entryKey(veilfolk));
    assert.equal(await beforeSave.ready.promise, 200);
    const saved = await action(page, 'PUT', draftPath, 200, () => button(page, 'Salva bozza').click());
    assert.deepEqual(saved.build.species, veilfolk);
    await releasePreview(beforeSave);
    await lineage.waitFor();
    await page.getByText('Aggiornamento delle scelte…', { exact: true }).waitFor({ state: 'hidden' });
    assert.equal(await button(page, 'Salva bozza').isDisabled(), true);

    const concurrent = await saveDraft(challenger, path, saved, { name: 'Bozza modificata in un’altra sessione' });
    await action(page, 'POST', evaluatePath, 409, () => species.selectOption(entryKey(saltfolk)));
    const reload = button(page, 'Scarta modifiche e ricarica');
    await reload.waitFor();
    assert.equal(await species.inputValue(), entryKey(saltfolk));
    const restored = await action(page, 'GET', draftPath, 200, () => reload.click());
    assert.equal(restored.revision, concurrent.revision);
    assert.equal(await species.inputValue(), entryKey(veilfolk));

    await action(page, 'POST', evaluatePath, 200, () => species.selectOption(entryKey(saltfolk)));
    const oldCatalog = holdPreview();
    await species.selectOption(entryKey(veilfolk));
    assert.equal(await oldCatalog.ready.promise, 200);
    const lockPath = `${path}/catalog/lock`;
    const { value: lock } = await dm.request(lockPath);
    const reduced = lock.releaseIds.filter(id => id !== releases['qa.atlas']);
    const changeLock = (releaseIds, expectedReleaseIds) => dm.request(lockPath, {
      method: 'PUT', body: { ruleset: '2024', releaseIds, expectedReleaseIds },
    });
    try {
      await action(page, 'GET', draftPath, 200, () => changeLock(reduced, lock.releaseIds));
      await releasePreview(oldCatalog);
      assert.equal(await lineage.count(), 0);
    } finally {
      await action(page, 'GET', draftPath, 200, () => changeLock(lock.releaseIds, reduced));
    }

    await page.getByText('Aggiornamento delle scelte…', { exact: true }).waitFor({ state: 'hidden' });
    const beforeSwitch = holdPreview();
    await species.selectOption(entryKey(saltfolk));
    assert.equal(await beforeSwitch.ready.promise, 200);
    const leave = button(page, 'Tutti i personaggi');
    page.once('dialog', dialog => dialog.dismiss());
    await leave.click();
    assert.equal(await species.inputValue(), entryKey(saltfolk));
    page.once('dialog', dialog => dialog.accept());
    await leave.click();
    const other = await beginWizard(page, path);
    assert.notEqual(other.id, draft.id);
    await releasePreview(beforeSwitch);
    assert.equal(await species.inputValue(), '');
    await leave.click();
    await button(page, `Riprendi bozza ${concurrent.name}`).click();
    await lineage.waitFor();

    const revealPath = `${path}/catalog/entries/${content.secretGlass}/revelations/${challenger.id}?releaseId=${releases['qa.atlas']}`;
    const secretName = 'Lente della carta segreta';
    const secretDetail = page.getByText('Mostra una seconda carta.', { exact: true });
    await action(page, 'GET', draftPath, 200, () => dm.request(revealPath, { method: 'PUT', body: {}, status: 204 }));
    await moveToStep(page, 'Equipaggiamento e acquisti');
    await field(page, 'Cerca nel catalogo').fill(secretName);
    await button(page, `Dettagli di ${secretName}`).click();
    await secretDetail.waitFor();
    const beforeConceal = holdPreview();
    await button(page, `Aggiungi ${secretName}`).click();
    assert.equal(await beforeConceal.ready.promise, 200);
    await action(page, 'GET', draftPath, 200, () => dm.request(revealPath, { method: 'DELETE', status: 204 }));
    await releasePreview(beforeConceal);
    assert.equal(await secretDetail.count(), 0);
    assert.equal(await page.getByText(secretName, { exact: true }).count(), 0);

    await moveToStep(page, 'Specie');
    await page.waitForFunction(() => window.builderTestSocket?.readyState === WebSocket.OPEN);
    const beforeReconnect = holdPreview();
    await species.selectOption(entryKey(saltfolk));
    assert.equal(await beforeReconnect.ready.promise, 200);
    reconnect = Promise.withResolvers();
    try {
      await page.evaluate(() => window.builderTestSocket.close());
      await page.locator('[data-builder-editor]').waitFor({ state: 'detached' });
      await releasePreview(beforeReconnect);
      assert.equal(await page.locator('[data-builder-editor]').count(), 0);
    } finally {
      reconnect.resolve();
      reconnect = undefined;
    }
    await species.waitFor();
    assert.equal(await species.inputValue(), entryKey(saltfolk));

    const beforeRevoke = holdPreview();
    await species.selectOption(entryKey(veilfolk));
    assert.equal(await beforeRevoke.ready.promise, 200);
    await dm.request(`${path}/members/${challenger.id}`, { method: 'DELETE', status: 204 });
    await heading(page, 'Creazione guidata').waitFor({ state: 'hidden' });
    await releasePreview(beforeRevoke);
    assert.equal(await page.locator('[data-builder-editor]').count(), 0);
  } finally {
    reconnect?.resolve();
    for (const hold of holds) hold.release.resolve();
    await page.close();
  }
}
