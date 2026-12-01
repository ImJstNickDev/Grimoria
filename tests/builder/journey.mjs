import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { mkdir } from 'node:fs/promises';
import { join } from 'node:path';
import { activateDraft, api, campaignName, content, legacyProfile, password, readSheet, saveDraft, standardScores } from './support.mjs';

const origin = process.env.GRIMORIA_PUBLIC_ORIGIN;
const artifacts = process.env.GRIMORIA_BUILDER_ARTIFACTS;
const button = (parent, name) => parent.getByRole('button', { name, exact: typeof name === 'string' });
const heading = (page, name) => page.getByRole('heading', { name, exact: typeof name === 'string' });
const field = (parent, name) => parent.getByLabel(name, { exact: typeof name === 'string' })
  .and(parent.locator('input, select, textarea'));
const campaignNav = page => page.getByRole('navigation', { name: 'Navigazione campagna' });
const wizardNav = page => page.getByRole('navigation', { name: 'Navigazione della creazione guidata' });
const steps = [
  'Specie', 'Classe', 'Sottoclasse', 'Background', 'Punteggi di caratteristica', 'Privilegi di classe',
  'Competenze e lingue', 'Opzioni', 'Punti ferita', 'Incantesimi e trucchetti', 'Equipaggiamento e acquisti', 'Identità e profilo',
];
const actionModes = {
  touch: locator => locator.tap(),
  keyboard: async locator => {
    await locator.and(locator.page().locator('button:enabled:not([aria-disabled="true"])')).waitFor();
    await locator.press('Enter');
  },
  mouse: locator => locator.click(),
};
const choice = (page, name) => page.getByRole('radio', { name, exact: true });
const stepTitle = (page, name) => page.getByRole('heading', { name, exact: true, level: 2 });
const stepPosition = name => {
  const index = steps.indexOf(name);
  return `Passo ${index < 2 ? index + 1 : index} di 11`;
};

async function assertFocus(locator) {
  const element = await locator.elementHandle();
  await element.waitForElementState('visible');
  await locator.page().waitForFunction(el => el === document.activeElement, element);
  await element.dispose();
}

async function moveToStep(page, target, mode = 'mouse') {
  const destination = steps.indexOf(target);
  assert.ok(destination >= 0, target);
  const anyStage = page.getByRole('heading', {
    name: new RegExp(`^(?:${steps.join('|')})$`, 'u'), level: 2,
  });
  let current = steps.indexOf(await anyStage.innerText());
  const direction = Math.sign(destination - current);
  while (current !== destination) {
    const adjacent = current + direction;
    const allowable = adjacent === steps.indexOf('Sottoclasse') && destination !== adjacent
      ? [steps[adjacent], steps[adjacent + direction]]
      : [steps[adjacent]];
    await actionModes[mode](button(wizardNav(page), direction === 1 ? 'Avanti' : 'Indietro'));
    const nextTitle = await anyStage.innerText();
    assert.ok(allowable.includes(nextTitle), `${steps[current]} → ${nextTitle}, attesa ${allowable.join(' o ')}`);
    await page.getByText(stepPosition(nextTitle), { exact: true }).waitFor();
    await assertFocus(stepTitle(page, nextTitle));
    assert.equal(await stepTitle(page, steps[current]).isVisible(), false);
    current = steps.indexOf(nextTitle);
  }
}

async function selectCard(page, name, mode = 'mouse') {
  const radio = choice(page, name);
  await radio.and(page.locator('input:enabled:not([aria-disabled="true"])')).waitFor();
  if (mode === 'keyboard') await radio.press('Space');
  else {
    const label = page.locator('label').filter({ has: radio });
    await actionModes[mode](label);
  }
  assert.equal(await radio.isChecked(), true, name);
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
  await assertFocus(heading(page, 'Character Builder'));
  await stepTitle(page, 'Specie').waitFor();
  await page.getByText('Passo 1 di 11', { exact: true }).waitFor();
  assert.equal(await campaignNav(page).isVisible(), false);
  assert.equal(await heading(page, 'Personaggi').isVisible(), false);
  assert.equal(await button(wizardNav(page), 'Indietro').isDisabled(), true);
  assert.equal(await button(page, 'Attiva personaggio').isVisible(), false);
  return draft;
}

async function resumeWizard(page, draft, touch = false) {
  await characterPage(page, touch);
  await click(button(page, `Riprendi bozza ${draft.name || 'Creazione guidata'}`), touch);
  await heading(page, 'Character Builder').waitFor();
}

async function activateWizard(page, path, draft, name, mode = 'mouse') {
  const sheet = await action(page, 'POST', `${path}/builder/drafts/${draft.id}/activate`, 201,
    () => actionModes[mode](button(page, 'Attiva personaggio')));
  await heading(page, name).waitFor();
  assert.equal(sheet.status, 'active');
  return sheet;
}

async function openSpellPicker(page, groupName, mode = 'mouse', rank) {
  const section = rank ? page.getByRole('region', { name: rank, exact: true }) : page;
  const group = section.getByRole('group', { name: groupName, exact: true });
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

async function consultCompendium(page, mode, read) {
  const opener = button(page, 'Consulta il Compendium');
  await actionModes[mode](opener);
  const dialog = page.getByRole('dialog', { name: 'Compendium', exact: true });
  const search = field(dialog, 'Cerca nel Compendium');
  await search.waitFor();
  await read?.(dialog, search);
  await actionModes[mode](button(dialog, 'Torna al Character Builder'));
  await dialog.waitFor({ state: 'hidden' });
  await assertFocus(opener);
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
    await selectCard(page, 'Gente di sale');
    await moveToStep(page, 'Classe', 'keyboard');
    assert.equal(await choice(page, 'Guardiano della Riva Antica').count(), 0);
    await selectCard(page, 'Lanternaio della bruma', 'keyboard');
    await moveToStep(page, 'Background', 'keyboard');
    await selectCard(page, 'Cartografo dell’estuario', 'keyboard');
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
    await selectCard(page, 'Gente di sale', 'touch');
    await moveToStep(page, 'Classe', 'touch');
    const saved = await action(page, 'PUT', `${path}/builder/drafts/${created.id}`, 200,
      () => button(page, 'Salva bozza').tap());
    assert.equal(saved.name, '');
    assert.equal(saved.wizardStep, 'class');
    assert.deepEqual(saved.build.species, ref(content.saltfolk));
    assert.equal(saved.evaluation.complete, false);

    await resumeWizard(page, saved, true);
    await stepTitle(page, 'Classe').waitFor();
    await moveToStep(page, 'Specie', 'touch');
    assert.equal(await choice(page, 'Gente di sale').isChecked(), true);
    const unsavedStep = page.locator('.builder-workspace[data-pwa-update-blocked]');
    await unsavedStep.waitFor();
    await consultCompendium(page, 'touch');
    await stepTitle(page, 'Specie').waitFor();
    await unsavedStep.waitFor();
    const reloading = page.waitForEvent('dialog');
    const reload = page.reload({ waitUntil: 'commit', timeout: 1_500 }).catch(() => null);
    const reloadDialog = await reloading;
    assert.equal(reloadDialog.type(), 'beforeunload');
    await reloadDialog.dismiss();
    assert.equal(await reload, null);
    await unsavedStep.waitFor();
    assert.equal(await button(page, 'Esci').isVisible(), false);
    const savedStep = await action(page, 'PUT', `${path}/builder/drafts/${created.id}`, 200,
      () => button(page, 'Salva bozza').tap());
    assert.equal(savedStep.wizardStep, 'species');
    await unsavedStep.waitFor({ state: 'detached' });
    await inspectLayout(page, '08-specie-tablet-verticale');
    await moveToStep(page, 'Classe', 'touch');
    await selectCard(page, 'Scandagliatore dei canali', 'touch');
    await field(page, 'Livello del personaggio').selectOption('3');
    assert.equal(await field(page, 'Modifica la classe per livello').isVisible(), false);
    await actionModes.touch(button(wizardNav(page), 'Avanti'));
    await assertFocus(stepTitle(page, 'Background'));
    await page.getByText('Passo 3 di 11', { exact: true }).waitFor();
    await selectCard(page, 'Cartografo dell’estuario', 'touch');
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
    const abilitiesHeading = stepTitle(page, 'Punteggi di caratteristica');
    await abilitiesHeading.evaluate(element => element.scrollIntoView({ block: 'start', behavior: 'instant' }));
    assert.ok(await page.evaluate(() => window.scrollY > 0));
    for (const name of ['Indietro', 'Salva bozza', 'Avanti']) {
      const bounds = await button(wizardNav(page), name).boundingBox();
      assert.ok(bounds && bounds.y >= 0 && bounds.y + bounds.height <= 801, `${name}: visibile durante lo scorrimento a 360 × 800`);
    }
    await inspectLayout(page, '09-caratteristiche-mobile', {
      anchor: abilitiesHeading, viewportOnly: true,
    });
    await page.setViewportSize({ width: 820, height: 1180 });
    await chooseScores(page);
    await moveToStep(page, 'Punti ferita', 'touch');
    await page.getByRole('status').filter({ hasText: /PF massimi\s+21/u }).waitFor();
    await moveToStep(page, 'Incantesimi e trucchetti', 'touch');
    await page.getByText('Nessuna scelta di incantesimi per questa progressione.', { exact: true }).waitFor();
    await moveToStep(page, 'Identità e profilo', 'touch');
    const name = 'Ivo delle Rive';
    await field(page, 'Nome del personaggio').fill(name);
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
    await selectCard(page, 'Gente delle vele', 'touch');
    await page.getByRole('radio', { name: 'Sangue di foschia' }).tap();
    await inspectLayout(page, '10-lignaggio-tablet-verticale');
    await moveToStep(page, 'Classe', 'touch');
    await selectCard(page, 'Ricamatrice di inchiostro', 'touch');
    await moveToStep(page, 'Sottoclasse', 'touch');
    await selectCard(page, 'Legatrice delle margini', 'touch');
    await moveToStep(page, 'Background', 'touch');
    await selectCard(page, 'Cartografo dell’estuario', 'touch');
    await moveToStep(page, 'Punteggi di caratteristica', 'touch');
    await chooseScores(page);
    await moveToStep(page, 'Specie', 'touch');
    await selectCard(page, 'Gente di sale', 'touch');
    const lineage = page.getByRole('radio', { name: 'Sangue di foschia' });
    assert.equal(await lineage.isVisible(), false);
    await selectCard(page, 'Gente delle vele', 'touch');
    await lineage.waitFor();
    assert.equal(await lineage.isChecked(), false);
    await lineage.tap();
    await moveToStep(page, 'Punteggi di caratteristica', 'touch');
    assert.equal(await field(page, 'Base Saggezza').inputValue(), '15');
    await moveToStep(page, 'Incantesimi e trucchetti', 'touch');

    const spellRanks = page.getByRole('heading', { name: /^(Trucchetti|Incantesimi di 1° livello)$/u });
    assert.deepEqual(await spellRanks.allTextContents(), ['Trucchetti', 'Incantesimi di 1° livello']);

    await addSpell(page, 'Trucchetti da scegliere', 'Lume sul foglio', 'touch');
    const { picker: emptyPrepared } = await openSpellPicker(page, 'Da preparare', 'touch');
    await emptyPrepared.getByText('Nessun incantesimo idoneo in questo gruppo.', { exact: true }).waitFor();
    await button(emptyPrepared, 'Chiudi il Compendium').tap();

    const { picker: book, opener: bookOpener } = await openSpellPicker(page, 'Da aggiungere al libro', 'touch');
    await heading(book, 'Incantesimi di 1° livello').waitFor();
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
    const { picker: selectedPrepared } = await openSpellPicker(page, 'Da preparare', 'keyboard');
    await button(selectedPrepared, 'Aggiungi Piega delle correnti').waitFor();
    assert.equal(await button(selectedPrepared, 'Sigillo di carta').count(), 0);
    await actionModes.keyboard(button(selectedPrepared, 'Aggiungi Piega delle correnti'));
    await selectedPrepared.getByText('1 / 1 selezionati', { exact: true }).waitFor();
    await actionModes.keyboard(button(selectedPrepared, 'Chiudi il Compendium'));

    await consultCompendium(page, 'touch', async (dialog, search) => {
      await search.fill('Piega delle correnti');
      await button(dialog, /^Piega delle correnti/u).tap();
      await dialog.getByText(/Controtracciaturadellecorrentiintermediedelbassofondodellestuario/u).waitFor();
      await button(dialog, 'Torna ai risultati').tap();
    });
    await stepTitle(page, 'Incantesimi e trucchetti').waitFor();
    await page.getByRole('group', { name: 'Da preparare' }).getByText('Piega delle correnti', { exact: true }).waitFor();

    await moveToStep(page, 'Classe', 'touch');
    await field(page, 'Livello del personaggio').selectOption('3');
    await moveToStep(page, 'Incantesimi e trucchetti', 'touch');
    const firstRank = 'Incantesimi di 1° livello';
    const secondRank = 'Incantesimi di 2° livello';
    const { picker: pooledBook, opener: pooledOpener } = await openSpellPicker(page, 'Da aggiungere al libro', 'touch', secondRank);
    assert.deepEqual(await pooledBook.getByRole('heading', { level: 4 }).allTextContents(), [firstRank, secondRank]);
    assert.equal(await field(pooledBook, 'Gruppo di acquisizione').isVisible(), false);
    await inspectLayout(page, '12b-incantesimi-per-livello-tablet', { viewportOnly: true });
    const lowerPick = pooledBook.getByRole('listitem').filter({ has: button(page, 'Sigillo di carta') });
    await lowerPick.getByText('Livello di classe 3', { exact: true }).waitFor();
    await button(lowerPick, 'Aggiungi Sigillo di carta').tap();
    await pooledBook.getByText('2 / 2 selezionati', { exact: true }).waitFor();
    assert.equal(await button(pooledBook, 'Aggiungi Atlante della tempesta').isVisible(), false);
    await actionModes.keyboard(button(lowerPick, 'Rimuovi Sigillo di carta'));
    await button(pooledBook, 'Aggiungi Atlante della tempesta').tap();
    await pooledBook.getByText('2 / 2 selezionati', { exact: true }).waitFor();
    await button(pooledBook, 'Chiudi il Compendium').tap();
    await assertFocus(pooledOpener);
    await page.getByRole('region', { name: secondRank, exact: true }).getByText('Atlante della tempesta', { exact: true }).waitFor();
    await moveToStep(page, 'Classe', 'touch');
    await field(page, 'Livello del personaggio').selectOption('1');
    await moveToStep(page, 'Incantesimi e trucchetti', 'touch');
    assert.equal(await page.getByRole('region', { name: secondRank, exact: true }).count(), 0);
    await page.getByRole('group', { name: 'Da preparare' }).getByText('Piega delle correnti', { exact: true }).waitFor();

    await moveToStep(page, 'Equipaggiamento e acquisti', 'touch');
    await page.getByRole('radio', { name: 'Fondo per il viaggio' }).tap();
    await page.getByText('1 × Corredo di marea', { exact: true }).waitFor();
    const shopSearch = field(page, 'Cerca nel catalogo');
    await shopSearch.fill('Faro monumentale');
    await page.getByText(/40\.000 mo · Synthetic Bank/u).waitFor();
    await page.getByText('Prezzo originale: 4.000.000 mr', { exact: true }).waitFor();
    await shopSearch.fill('Perlina per la rete');
    await page.getByText(/0,2 mr · Synthetic Bank/u).waitFor();
    await page.getByText('Lotto da 5 per 1 mr', { exact: true }).waitFor();
    await button(page, 'Aggiungi Perlina per la rete').tap();
    assert.equal(await field(page, 'Quantità di Perlina per la rete').inputValue(), '5');
    await page.getByText(/1 mr in totale/u).waitFor();
    await button(page, 'Rimuovi Perlina per la rete').tap();
    await shopSearch.fill('Lente della carta segreta');
    await page.getByText('Nessun articolo acquistabile trovato.', { exact: true }).waitFor();
    await shopSearch.fill('Vetrino da mappa');
    const addGlass = button(page, 'Aggiungi Vetrino da mappa');
    await addGlass.tap();
    await addGlass.tap();
    const quantity = field(page, 'Quantità di Vetrino da mappa');
    assert.equal(await quantity.inputValue(), '2');
    await page.getByText(/6 mo in totale/u).waitFor();
    await inspectLayout(page, '13-carrello-tablet-orizzontale', { anchor: heading(page, 'Dotazione e fondi'), viewportOnly: true });
    await page.setViewportSize({ width: 360, height: 800 });
    await inspectLayout(page, '13-carrello-mobile', { anchor: heading(page, 'Carrello'), viewportOnly: true });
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
    const profileDraft = await editProfile(page, path, saved);
    const sheet = await activateWizard(page, path, profileDraft, name, 'touch');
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
    assert.ok(sheet.references.some(pin => pin.entryId === content.marginBinder));
    assert.deepEqual(sheet.build.profile, profileDraft.build.profile);
    const replay = await prepared.request(draftPath);
    assert.equal(replay.value.characterId, sheet.id);
    await activateDraft(prepared, path, replay.value, 409);
    assert.deepEqual((await readSheet(prepared, path, sheet.id)).state, sheet.state);

    const hiddenDetail = `${path}/catalog/entries/${content.secretSpell}`;
    await dm.request(hiddenDetail);
    await prepared.request(hiddenDetail, { status: 404 });
    await challenger.request(`${path}/characters/${sheet.id}/sheet`, { status: [403, 404] });
    const profile = page.getByRole('region', { name: 'Profilo del personaggio' });
    for (const value of ['Mappa del porto', '0 anni', '170,5 cm', '63,25 kg', 'Neutrale puro']) {
      await profile.getByText(value, { exact: true }).waitFor();
    }
    await inspectLayout(page, '15-scheda-acquisti-tablet-verticale');
    assert.deepEqual(errors, []);
  } catch (error) {
    await screenshot(page, 'errore-incantatore-preparato').catch(() => {});
    throw error;
  } finally {
    await page.close();
  }
}

async function editProfile(page, path, draft) {
  const age = field(page, 'Età');
  await age.fill('-1');
  await page.getByRole('alert').filter({ hasText: /numero intero di anni/u }).waitFor();
  assert.equal(await button(page, 'Salva bozza').isDisabled(), true);
  await age.fill('0');
  await field(page, 'Altezza').fill('170,5');
  await field(page, 'Peso').fill('63,25');
  for (const [label, expected] of [['Unità dell’altezza', 'cm'], ['Unità del peso', 'kg']]) {
    assert.equal(await field(page, label).inputValue(), expected);
  }
  await field(page, 'Allineamento').selectOption('neutral');
  const story = field(page, 'Storia personale');
  const title = 'Mappa del porto';
  const text = `${title}\n\nLa carta conserva la strada del ritorno.`;
  await story.fill(text);
  await story.press('Control+Home');
  await story.press('Shift+End');
  await button(page, 'Grassetto').press('Enter');
  assert.equal(await story.inputValue(), `**${title}**\n\nLa carta conserva la strada del ritorno.`);
  const selection = () => story.evaluate(el => [el.selectionStart, el.selectionEnd]);
  const toggle = button(page, 'Anteprima');
  const preview = page.getByRole('region', { name: 'Storia personale' });
  for (const [width, height] of [[360, 800], [820, 1180], [1180, 820]]) {
    await page.setViewportSize({ width, height });
    await toggle.scrollIntoViewIfNeeded();
    const before = await story.boundingBox();
    const scroll = await page.evaluate(() => window.scrollY);
    const selected = await selection();
    await toggle.press('Enter');
    await preview.locator('strong').filter({ hasText: title }).waitFor();
    assert.deepEqual(await preview.boundingBox(), before, `${width}: stesso spazio per editor e anteprima`);
    assert.equal(await page.evaluate(() => window.scrollY), scroll, `${width}: posizione nello scorrimento`);
    await inspectLayout(page, `profilo-anteprima-${width}`, { anchor: preview, viewportOnly: true });
    await toggle.press('Enter');
    await assertFocus(story);
    assert.deepEqual(await selection(), selected);
  }
  await page.setViewportSize({ width: 820, height: 1180 });
  const saved = await action(page, 'PUT', `${path}/builder/drafts/${draft.id}`, 200, () => button(page, 'Salva bozza').tap());
  assert.deepEqual(saved.build.profile, {
    age: { value: 0, unit: 'year' }, height: { value: 170.5, unit: 'cm' }, weight: { value: 63.25, unit: 'kg' },
    alignment: { code: 'neutral' }, backstory: `**${title}**\n\nLa carta conserva la strada del ritorno.`,
  });
  await resumeWizard(page, saved, true);
  await stepTitle(page, 'Identità e profilo').waitFor();
  assert.equal(await age.inputValue(), '0');
  assert.equal(await field(page, 'Altezza').inputValue(), '170,5');
  assert.equal(await field(page, 'Peso').inputValue(), '63,25');
  assert.equal(await field(page, 'Allineamento').inputValue(), 'neutral');
  return saved;
}

export async function resumeLegacyGuidedJourney({ path, oldBuilder, oldDraft, ref }) {
  const page = await oldBuilder.context.newPage();
  page.setDefaultTimeout(10_000);
  try {
    const { value: before } = await oldBuilder.request(`${path}/builder/drafts/${oldDraft.id}`);
    assert.equal(before.revision, oldDraft.revision);
    assert.equal(before.wizardStep, null);
    for (const key of Object.keys(oldDraft.build)) assert.deepEqual(before.build[key], oldDraft.build[key], key);
    await resumeWizard(page, oldDraft);
    await heading(page, 'Privilegi di classe').waitFor();
    await moveToStep(page, 'Classe', 'keyboard');
    assert.equal(await field(page, 'Distribuisci i livelli tra più classi').isChecked(), true);
    assert.equal(await field(page, 'Livello del personaggio').inputValue(), '7');
    await field(page, 'Modifica la classe per livello').selectOption('7');
    assert.equal(await choice(page, 'Scandagliatore dei canali').isChecked(), true);
    await field(page, 'Livello del personaggio').selectOption('8');
    await field(page, 'Modifica la classe per livello').selectOption('8');
    await selectCard(page, 'Scandagliatore dei canali', 'keyboard');
    await moveToStep(page, 'Competenze e lingue', 'keyboard');
    assert.equal(await page.getByRole('checkbox', { name: 'Segnali' }).isChecked(), true);
    await moveToStep(page, 'Privilegi di classe', 'keyboard');
    await page.getByRole('radio', { name: 'Segnale nella bruma' }).check();
    await moveToStep(page, 'Punti ferita', 'keyboard');
    await button(page, 'Tiro fisico al livello 8').press('Enter');
    const roll = field(page, /^Risultato del dado vita al livello 8/u);
    await assertFocus(roll);
    assert.equal(await roll.getAttribute('inputmode'), 'numeric');
    await roll.fill('9');
    await page.getByText('Inserisci un risultato da 1 a 8.', { exact: true }).waitFor();
    await button(page, 'Valore fisso al livello 8, 5').press('Enter');
    await button(page, 'Tiro fisico al livello 8').press('Enter');
    await roll.fill('7');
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

export async function publishedDraftJourney({ path, dm, challenger, publishedBuilder: actor, releasedDrafts }) {
  const { drafts, sheet: previousSheet } = releasedDrafts;
  const stepNames = {
    class: 'Classe', background: 'Background', hp: 'Punti ferita',
    equipment: 'Equipaggiamento e acquisti', profile: 'Identità e profilo', spells: 'Incantesimi e trucchetti',
  };
  for (const draft of drafts) {
    const page = await actor.context.newPage();
    page.setDefaultTimeout(10_000);
    try {
      const draftPath = `${path}/builder/drafts/${draft.id}`;
      await challenger.request(draftPath, { status: [403, 404] });
      const { value: before } = await actor.request(draftPath);
      assert.equal(before.revision, draft.revision);
      assert.equal(before.wizardStep, draft.wizardStep);
      for (const [key, value] of Object.entries(draft.build)) assert.deepEqual(before.build[key], value, key);
      await resumeWizard(page, draft);
      await stepTitle(page, stepNames[draft.wizardStep]).waitFor();
      await page.getByText(stepPosition(stepNames[draft.wizardStep]), { exact: true }).waitFor();
      if (draft.wizardStep === 'class') {
        assert.equal(await choice(page, 'Lettore delle secche').isChecked(), true);
        await moveToStep(page, 'Sottoclasse', 'keyboard');
        assert.equal(await choice(page, 'Custode del crepuscolo').isChecked(), true);
        await inspectLayout(page, 'bozza-v041-sottoclasse-desktop', { viewportOnly: true });
      } else if (draft.wizardStep === 'profile') {
        for (const legacyValue of [legacyProfile.age, legacyProfile.height, legacyProfile.weight]) {
          await page.getByText(legacyValue, { exact: true }).waitFor();
        }
        assert.equal(await field(page, 'Testo dell’allineamento').inputValue(), legacyProfile.alignment);
        await field(page, 'Aspetto').fill('Mantello asciugato al vento.');
        const saved = await action(page, 'PUT', draftPath, 200, () => button(page, 'Salva bozza').click());
        assert.deepEqual(saved.build.profile, { ...legacyProfile, appearance: 'Mantello asciugato al vento.' });
      } else if (draft.wizardStep === 'spells') {
        const book = page.getByRole('group', { name: 'Da aggiungere al libro' });
        await book.getByText('Piega delle correnti', { exact: true }).waitFor();
        const { picker } = await openSpellPicker(page, 'Da preparare', 'keyboard');
        await button(picker, 'Aggiungi Piega delle correnti').waitFor();
        assert.equal(await button(picker, 'Sigillo di carta').count(), 0);
      } else if (draft.wizardStep === 'background') {
        assert.equal(await choice(page, 'Traghettatore del vecchio estuario').isChecked(), true);
        await moveToStep(page, 'Punteggi di caratteristica', 'keyboard');
        for (const label of ['Forza', 'Destrezza', 'Costituzione', 'Intelligenza', 'Saggezza', 'Carisma']) {
          await originPip(page, label, '0').waitFor();
        }
      }
    } finally {
      await page.close();
    }
  }

  const active = await readSheet(actor, path, previousSheet.id);
  assert.deepEqual(active.build.profile, previousSheet.profile);
  assert.deepEqual(active.references, previousSheet.references);
  assert.deepEqual((await readSheet(dm, path, previousSheet.id)).build.profile, previousSheet.profile);
  await challenger.request(`${path}/characters/${previousSheet.id}/sheet`, { status: [403, 404] });
  const page = await actor.context.newPage();
  try {
    await characterPage(page);
    await openSheet(page, previousSheet.name);
    const profile = page.getByRole('region', { name: 'Profilo del personaggio' });
    for (const legacyValue of Object.values(legacyProfile)) await profile.getByText(legacyValue, { exact: true }).waitFor();
  } finally {
    await page.close();
  }
}

function originPip(page, ability, value) {
  const group = page.getByRole('group', { name: `Aumenti d’origine di ${ability}`, exact: true });
  return choice(group, value);
}

async function setOriginPip(page, ability, value, mode) {
  const radio = originPip(page, ability, value);
  await radio.and(page.locator('input:enabled')).waitFor();
  if (mode === 'keyboard') await radio.press('Space');
  else await radio.locator('xpath=parent::label').tap();
  assert.equal(await radio.isChecked(), true, `${ability} ${value}`);
}

async function compareCardDetail(page, name, text, step, side, verify) {
  const details = button(page, `Dettagli di ${name}`);
  const radio = choice(page, name);
  const wasSelected = await radio.isChecked();
  await details.press('Enter');
  const inspector = page.locator('[data-choice-inspector]');
  const description = inspector.getByText(text, { exact: false });
  const fullDescription = inspector.getByText('Descrizione completa', { exact: true });
  await description.or(fullDescription).filter({ visible: true }).waitFor();
  if (await fullDescription.isVisible()) await fullDescription.press('Enter');
  await description.waitFor();
  assert.equal(await radio.isChecked(), wasSelected, 'La consultazione deve mantenere la selezione');
  for (const [width, height] of [[820, 1180], [1180, 820], [360, 800]]) {
    await page.setViewportSize({ width, height });
    const close = button(page, `Chiudi dettagli di ${name}`);
    // The inspector changes DOM position through ResizeObserver when the viewport rotates.
    await page.waitForFunction(({ label, width, side }) => {
      const card = document.querySelector(`button[aria-label="${label}"]`)?.closest('.choice-card')?.getBoundingClientRect();
      const pane = document.querySelector('[data-choice-inspector]')?.getBoundingClientRect();
      if (!card || !pane) return false;
      if (width === 360) return pane.top >= card.bottom;
      return side === 'left' ? pane.right <= card.left : pane.left >= card.right;
    }, { label: `Chiudi dettagli di ${name}`, width, side });
    if (await fullDescription.isVisible()) {
      const expanded = await fullDescription.evaluate(el => el.closest('details').open);
      if (!expanded) await fullDescription.press('Enter');
    }
    await description.waitFor();
    await verify?.(inspector);
    assert.equal(await radio.isChecked(), wasSelected, `${name}: la consultazione conserva la selezione a ${width} px`);
    const target = await close.boundingBox();
    assert.ok(target && target.width >= 44 && target.height >= 44, `${name}: azione di almeno 44 px`);
    const suffix = width === 360 ? 'mobile' : width === 820 ? 'tablet-verticale' : 'tablet-orizzontale';
    await inspectLayout(page, `${step}-dettaglio-${suffix}`, { viewportOnly: true });
    await inspectLayout(page, `${step}-dettaglio-scorrimento-${suffix}`, { anchor: description, viewportOnly: true });
    const control = await button(wizardNav(page), 'Avanti').boundingBox();
    assert.ok(control && control.y >= 0 && control.y + control.height <= height + 1, `${name}: azioni accessibili dopo lo scorrimento`);
  }
  await button(page, `Chiudi dettagli di ${name}`).press('Enter');
  await description.waitFor({ state: 'hidden' });
  await assertFocus(details);
  await page.setViewportSize({ width: 820, height: 1180 });
}

async function backgroundDetailsBeforeSelection(page, actor, draftPath, draft) {
  const changes = [];
  const collectChange = request => {
    const requestPath = new URL(request.url()).pathname;
    if ((request.method() === 'PUT' && requestPath === `/api/v1${draftPath}`)
      || (request.method() === 'POST' && requestPath === `/api/v1${draftPath}/evaluate`)) {
      changes.push(request.method());
    }
  };
  await page.getByText('Aggiornamento delle scelte…', { exact: true }).waitFor({ state: 'hidden' });
  page.on('request', collectChange);
  try {
    for (const [name, description, screenshotName, abilities, equipment, proficiency] of [
      ['Fabbricante di boe', 'Intaglia il legno che emerge dalla marea', '20-background',
        'Forza, Destrezza, Saggezza', 'Rami, quantità e monete nella tappa Equipaggiamento e acquisti.', 'Sondaggi'],
      ['Custode dei pali', 'Vegli da una piccola capanna sul molo.', '20-background-classico',
        'Intelligenza, Carisma', 'Dettagli nella tappa Equipaggiamento e acquisti.'],
    ]) {
      assert.equal(await choice(page, name).isChecked(), false);
      await compareCardDetail(page, name, description, screenshotName, 'left', async inspector => {
        await heading(inspector, name).waitFor();
        const benefits = inspector.getByRole('list', { name: 'Concessioni dichiarate', exact: true });
        const increases = benefits.getByRole('listitem').filter({ has: heading(page, 'Aumenti di caratteristica') });
        await increases.getByText(abilities, { exact: true }).waitFor();
        const gear = benefits.getByRole('listitem').filter({ has: heading(page, 'Dotazione') });
        await gear.getByText(equipment, { exact: true }).waitFor();
        if (proficiency) {
          const proficiencies = benefits.getByRole('listitem').filter({ has: heading(page, 'Competenze e lingue') });
          await proficiencies.getByText(proficiency, { exact: true }).waitFor();
        }
      });
    }
    await moveToStep(page, 'Classe', 'keyboard');
    await moveToStep(page, 'Background', 'touch');
    const selected = page.getByRole('radio').and(page.locator('input:checked'));
    assert.equal(await selected.count(), 0);
    const { value: saved } = await actor.request(draftPath);
    assert.equal(saved.revision, draft.revision);
    assert.deepEqual(saved.build, draft.build);
    assert.deepEqual(changes, []);
  } finally {
    page.off('request', collectChange);
  }
}

export async function conditionalOriginsJourney({ path, estuaryBuilder: actor, ref }) {
  const page = await actor.context.newPage();
  page.setDefaultTimeout(10_000);
  try {
    await page.setViewportSize({ width: 820, height: 1180 });
    await characterPage(page, true);
    const created = await beginWizard(page, path, 'touch');
    const draftPath = `${path}/builder/drafts/${created.id}`;
    await selectCard(page, 'Gente di sale', 'touch');
    await choice(page, 'Gente di sale').press('ArrowDown');
    assert.equal(await choice(page, 'Gente di sale').isChecked(), false);
    await selectCard(page, 'Gente di sale', 'keyboard');
    await moveToStep(page, 'Classe', 'touch');
    await compareCardDetail(page, 'Lettore delle secche', 'Porta con sé le carte delle maree', '18-classe', 'right');
    await selectCard(page, 'Scandagliatore dei canali', 'touch');
    const level = field(page, 'Livello del personaggio');
    await level.selectOption('4');
    await field(page, 'Distribuisci i livelli tra più classi').check();
    await field(page, 'Modifica la classe per livello').selectOption('4');
    await selectCard(page, 'Lettore delle secche', 'touch');
    await actionModes.touch(button(wizardNav(page), 'Avanti'));
    await assertFocus(stepTitle(page, 'Background'));
    await moveToStep(page, 'Classe', 'touch');
    await field(page, 'Modifica la classe per livello').selectOption('3');
    await selectCard(page, 'Lettore delle secche', 'touch');
    await moveToStep(page, 'Sottoclasse', 'touch');
    await page.getByText('Passo 2 di 11', { exact: true }).waitFor();
    await compareCardDetail(page, 'Custode del crepuscolo', 'Il custode osserva le luci riflesse sull’acqua', '19-sottoclasse', 'right');
    await selectCard(page, 'Custode del crepuscolo', 'touch');
    const subclass = await action(page, 'PUT', draftPath, 200, () => button(page, 'Salva bozza').tap());
    assert.equal(subclass.wizardStep, 'subclass');
    assert.deepEqual(subclass.build.classes, [ref(content.sounder), ref(content.sounder), ref(content.estuaryReader), ref(content.estuaryReader)]);
    await resumeWizard(page, subclass, true);
    await stepTitle(page, 'Sottoclasse').waitFor();
    assert.equal(await choice(page, 'Custode del crepuscolo').isChecked(), true);
    await moveToStep(page, 'Classe', 'keyboard');
    await level.selectOption('3');
    await page.getByText(/Livello ridotto da 4 a 3/u).waitFor();
    await actionModes.keyboard(button(wizardNav(page), 'Avanti'));
    await assertFocus(stepTitle(page, 'Background'));
    assert.equal(await choice(page, 'Traghettatore del vecchio estuario').count(), 0);
    assert.equal(await choice(page, 'Cartografo di nebbia').count(), 0);
    const unavailableBackground = {
      revision: subclass.revision, targetLevel: subclass.targetLevel, name: subclass.name,
      build: { ...subclass.build, background: ref(content.oldOars) },
    };
    const { value: rejected } = await actor.request(`${draftPath}/evaluate`, { method: 'POST', body: unavailableBackground });
    assert.ok(rejected.evaluation.issues.some(issue => issue.code === 'guided_background_unavailable' && issue.path === '/background'));
    await actor.request(draftPath, { method: 'PUT', body: unavailableBackground, status: 422 });
    const { value: unmodified } = await actor.request(draftPath);
    assert.equal(unmodified.revision, subclass.revision);
    assert.deepEqual(unmodified.build, subclass.build);
    await backgroundDetailsBeforeSelection(page, actor, draftPath, subclass);
    await selectCard(page, 'Fabbricante di boe', 'touch');
    await moveToStep(page, 'Punteggi di caratteristica', 'touch');
    await chooseScores(page);
    await setOriginPip(page, 'Forza', '+1', 'touch');
    assert.equal(await originPip(page, 'Costituzione', '+1').count(), 0);
    const partial = await action(page, 'PUT', draftPath, 200, () => button(page, 'Salva bozza').tap());
    assert.deepEqual(partial.build.originAbilityAllocation, { source: ref(content.buoyMaker), increases: { str: 1 } });
    assert.equal(partial.evaluation.stats.values['ability.str'].value, 8);
    assert.equal(partial.evaluation.complete, false);
    await resumeWizard(page, partial, true);
    await stepTitle(page, 'Punteggi di caratteristica').waitFor();
    assert.equal(await originPip(page, 'Forza', '+1').isChecked(), true);
    for (const [width, height] of [[360, 800], [820, 1180], [1180, 820]]) {
      await page.setViewportSize({ width, height });
      await inspectLayout(page, `21-aumenti-parziali-${width}`, { viewportOnly: true });
    }
    await setOriginPip(page, 'Destrezza', '+2', 'keyboard');
    const split = await action(page, 'PUT', draftPath, 200, () => button(page, 'Salva bozza').tap());
    assert.deepEqual(split.build.abilities.scores, standardScores);
    assert.equal(split.evaluation.stats.values['ability.str'].value, 9);
    assert.equal(split.evaluation.stats.values['ability.dex'].value, 16);
    const dexterity = page.getByRole('row').filter({ has: field(page, 'Base Destrezza') });
    await dexterity.getByRole('cell', { name: '16', exact: true }).waitFor();
    await dexterity.getByRole('cell', { name: '+3', exact: true }).waitFor();
    assert.equal(await originPip(page, 'Saggezza', '+2').isDisabled(), true);
    await setOriginPip(page, 'Destrezza', '+1', 'touch');
    await setOriginPip(page, 'Saggezza', '+1', 'touch');
    const spread = await action(page, 'PUT', draftPath, 200, () => button(page, 'Salva bozza').tap());
    assert.equal(spread.evaluation.stats.values['ability.dex'].value, 15);
    assert.equal(spread.evaluation.stats.values['ability.wis'].value, 16);
    await moveToStep(page, 'Competenze e lingue', 'touch');
    const course = page.getByRole('group', { name: 'Addestramento dell’estuario', exact: true });
    const duplicate = course.getByRole('checkbox', { name: 'Sondaggi', exact: true });
    assert.equal(await duplicate.isDisabled(), true);
    await course.getByText('Competenza già acquisita.', { exact: true }).waitFor();
    await course.getByRole('checkbox', { name: 'Segnali', exact: true }).tap();
    const training = await action(page, 'PUT', draftPath, 200, () => button(page, 'Salva bozza').tap());
    const choiceGroup = training.evaluation.choices.find(group => group.label === 'Addestramento dell’estuario');
    assert.ok(choiceGroup);
    assert.equal(choiceGroup.options.find(option => option.id === 'read-soundings')?.issues[0]?.code, 'duplicate_proficiency');
    assert.deepEqual(training.evaluation.retainedChoices[choiceGroup.id], ['read-signals']);
    await moveToStep(page, 'Equipaggiamento e acquisti', 'touch');
    const gear = page.getByRole('group', { name: 'Dotazione del fabbricante', exact: true });
    const backgroundKit = gear.getByRole('checkbox', { name: 'Corredo per le boe', exact: true });
    await gear.getByText('1 × Corredo di marea', { exact: true }).waitFor();
    await backgroundKit.tap();
    const kit = await action(page, 'PUT', draftPath, 200, () => button(page, 'Salva bozza').tap());
    assert.equal(kit.evaluation.shop.budgetCopper, 200);
    const received = shop => shop.sources.find(row => row.source.entryId === content.buoyMaker);
    assert.deepEqual(received(kit.evaluation.shop).items.map(item => [item.entry.entryId, item.quantity]), [[content.tideKit, 1]]);
    await gear.getByRole('checkbox', { name: 'Fondo per il molo', exact: true }).tap();
    const money = await action(page, 'PUT', draftPath, 200, () => button(page, 'Salva bozza').tap());
    assert.equal(money.evaluation.shop.budgetCopper, 700);
    assert.deepEqual(received(money.evaluation.shop).items, []);
    await moveToStep(page, 'Background', 'keyboard');
    await selectCard(page, 'Cartografo dell’estuario', 'keyboard');
    await moveToStep(page, 'Punteggi di caratteristica', 'keyboard');
    const noIncreases = await action(page, 'PUT', draftPath, 200, () => button(page, 'Salva bozza').tap());
    assert.equal(await originPip(page, 'Forza', '+1').count(), 0);
    assert.equal(noIncreases.evaluation.stats.values['ability.str'].value, 8);
    assert.equal(noIncreases.evaluation.stats.values['ability.dex'].value, 14);
    const outdatedStep = await saveDraft(actor, path, noIncreases, { wizardStep: 'subclass' });
    await resumeWizard(page, outdatedStep, true);
    await stepTitle(page, 'Classe').waitFor();
    await page.getByRole('status').filter({ hasText: /sottoclasse non è più richiesta/iu }).waitFor();
    const { value: unchangedStep } = await actor.request(draftPath);
    assert.equal(unchangedStep.wizardStep, 'subclass');
    assert.equal(unchangedStep.revision, outdatedStep.revision);
  } catch (error) {
    await screenshot(page, 'errore-sottoclasse-origini').catch(() => {});
    throw error;
  } finally {
    await page.close();
  }
}

export async function thumbnailJourney({ path, dm, assetBuilder: actor, owner, ref, releases }) {
  const page = await actor.context.newPage();
  page.setDefaultTimeout(10_000);
  await page.route('**/*', route => {
    const local = route.request().url().startsWith(origin + '/');
    return local ? route.continue() : route.abort();
  });
  const lockPath = `${path}/catalog/lock`;
  const releaseIds = Object.values(releases);
  const fixtureRelease = releases['qa.bank'];
  const restrictedLock = releaseIds.filter(release => release !== fixtureRelease);
  const lock = (selected, expected) => dm.request(lockPath, {
    method: 'PUT', body: { ruleset: '2024', releaseIds: selected, expectedReleaseIds: expected },
  });
  const thumbnailURL = `${path}/catalog/entries/${content.torchfolk}/thumbnail?releaseId=${fixtureRelease}&revision=1`;
  const thumbnail = page.locator('label').filter({ has: choice(page, 'Gente delle fiaccole') }).locator('img');
  const placeholder = page.locator('label').filter({ has: choice(page, 'Gente di sale') }).locator('.species-placeholder');
  try {
    const { value: catalog } = await actor.request(`${path}/builder/catalog`);
    const catalogRow = catalog.entries.find(item => item.reference.entryId === content.torchfolk);
    assert.equal(catalogRow?.thumbnailUrl, `/api/v1${thumbnailURL}`);
    const { value: otherCampaign } = await owner('/campaigns', { method: 'POST', status: 201, body: { name: 'Argine riservato' } });
    const denied = await actor.context.request.get(`/api/v1${thumbnailURL.replace(path, `/campaigns/${otherCampaign.id}`)}`);
    assert.ok([403, 404].includes(denied.status()));
    await characterPage(page, true);
    const request = page.waitForResponse(response => response.url() === `${origin}/api/v1${thumbnailURL}`);
    const created = await beginWizard(page, path, 'touch');
    const response = await request;
    const speciesChoices = page.getByRole('group', { name: 'Specie', exact: true });
    const legend = speciesChoices.locator('legend');
    assert.equal(await legend.evaluate(el => getComputedStyle(el).clipPath), 'inset(50%)');
    assert.equal(await speciesChoices.getByText('Disponibile', { exact: true }).count(), 0);
    const illustratedChoice = choice(page, 'Gente delle fiaccole');
    await illustratedChoice.focus();
    assert.equal(await illustratedChoice.evaluate(el => el === document.activeElement), true);
    assert.equal(response.status(), 200);
    assert.equal(response.headers()['content-type'], 'image/webp');
    assert.match(response.headers()['cache-control'] ?? '', /no-store/u);
    assert.ok((await response.body()).length <= 24 * 1024);
    await thumbnail.waitFor();
    assert.equal(await thumbnail.getAttribute('alt'), '');
    assert.deepEqual(await thumbnail.evaluate(async el => {
      await el.decode();
      return [el.naturalWidth, el.naturalHeight];
    }), [320, 320]);
    assert.equal(await page.evaluate(async url => Boolean(await caches.match(url)), response.url()), false);
    assert.equal(await illustratedChoice.getAttribute('aria-labelledby') !== null, true);
    assert.match(await illustratedChoice.getAttribute('aria-describedby'), /-source$/u);
    await placeholder.waitFor();
    await button(page, 'Dettagli di Gente delle fiaccole').tap();
    const description = page.getByText(/Ogni viaggiatore accende una fiaccola/u);
    await description.waitFor();
    for (const [width, height] of [[820, 1180], [1180, 820], [360, 800]]) {
      await page.setViewportSize({ width, height });
      if (width > 360) {
        const captions = ['Gente delle fiaccole', 'Gente delle vele', 'Gente di sale'];
        const boxes = await Promise.all(captions.map(name => page.locator('label').filter({ has: choice(page, name) }).boundingBox()));
        assert.ok(boxes.every(box => box && Math.abs(box.y - boxes[0].y) <= 1), `${width}: dettaglio sotto la griglia delle specie`);
      }
      await description.waitFor();
      await inspectLayout(page, `17-specie-illustrata-${width}`, { viewportOnly: true });
    }

    await lock(restrictedLock, releaseIds);
    try {
      const unavailable = await actor.context.request.get(`/api/v1${thumbnailURL}`);
      assert.equal(unavailable.status(), 404);
      await choice(page, 'Gente delle fiaccole').waitFor({ state: 'detached' });
      assert.equal(await description.isVisible(), false);
    } finally {
      await lock(releaseIds, restrictedLock);
    }

    const rejectAsset = route => route.abort('failed');
    await page.route('**/thumbnail?**', rejectAsset);
    await resumeWizard(page, created, true);
    await stepTitle(page, 'Specie').waitFor();
    const missingImage = page.locator('label').filter({ has: choice(page, 'Gente delle fiaccole') }).locator('.species-placeholder');
    await missingImage.waitFor();
    assert.equal(await thumbnail.count(), 0);
    await selectCard(page, 'Gente delle fiaccole', 'touch');
    assert.equal(await illustratedChoice.isChecked(), true);
    await speciesChoices.locator('.choice-status').filter({ hasText: /Selezione attuale/u }).waitFor();
    assert.match(await illustratedChoice.getAttribute('aria-describedby'), /-status$/u);
    const saved = await action(page, 'PUT', `${path}/builder/drafts/${created.id}`, 200,
      () => button(page, 'Salva bozza').tap());
    assert.deepEqual(saved.build.species, ref(content.torchfolk));
  } catch (error) {
    await screenshot(page, 'errore-miniatura').catch(() => {});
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

export async function previewRaceJourney({ path, previewBuilder: challenger, dm, ref, releases }) {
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

    const saltName = 'Gente di sale';
    const veilName = 'Gente delle vele';
    const saltCard = choice(page, saltName);
    const veilCard = choice(page, veilName);
    const veilfolk = ref(content.veilfolk);
    const lineage = page.getByRole('radio', { name: 'Sangue di foschia' });
    await moveToStep(page, 'Identità e profilo');
    const name = field(page, 'Nome del personaggio');
    await name.fill('Bozza in attesa');
    await moveToStep(page, 'Specie');

    const first = holdPreview();
    await selectCard(page, veilName);
    assert.equal(await veilCard.isChecked(), true);
    assert.equal(await first.ready.promise, 200);
    const { value: unchanged } = await challenger.request(draftPath);
    assert.equal(unchanged.revision, draft.revision);
    assert.equal(unchanged.build.species, undefined);
    await moveToStep(page, 'Classe');
    assert.equal(await button(wizardNav(page), 'Avanti').isDisabled(), true);
    await moveToStep(page, 'Specie');

    const latest = await action(page, 'POST', evaluatePath, 200, () => selectCard(page, saltName));
    assert.ok(latest.evaluation.choices.every(choice => choice.source.entryId !== veilfolk.entryId));
    await releasePreview(first);
    assert.equal(await lineage.count(), 0);
    assert.equal(await saltCard.isChecked(), true);

    const beforeSave = holdPreview();
    await selectCard(page, veilName);
    assert.equal(await beforeSave.ready.promise, 200);
    const saved = await action(page, 'PUT', draftPath, 200, () => button(page, 'Salva bozza').click());
    assert.deepEqual(saved.build.species, veilfolk);
    assert.equal(saved.name, 'Bozza in attesa');
    await releasePreview(beforeSave);
    await lineage.waitFor();
    await page.getByText('Aggiornamento delle scelte…', { exact: true }).waitFor({ state: 'hidden' });
    assert.equal(await button(page, 'Salva bozza').isDisabled(), true);

    const concurrent = await saveDraft(challenger, path, saved, { name: 'Bozza modificata in un’altra sessione' });
    await action(page, 'POST', evaluatePath, 409, () => selectCard(page, saltName));
    const reload = button(page, 'Scarta modifiche e ricarica');
    await reload.waitFor();
    assert.equal(await saltCard.isChecked(), true);
    const restored = await action(page, 'GET', draftPath, 200, () => reload.click());
    assert.equal(restored.revision, concurrent.revision);
    assert.equal(await veilCard.isChecked(), true);

    await action(page, 'POST', evaluatePath, 200, () => selectCard(page, saltName));
    const oldCatalog = holdPreview();
    await selectCard(page, veilName);
    assert.equal(await oldCatalog.ready.promise, 200);
    const lockPath = `${path}/catalog/lock`;
    const { value: lock } = await dm.request(lockPath);
    const retired = new Set([releases['qa.atlas'], releases['qa.estuary']]);
    const reduced = lock.releaseIds.filter(id => !retired.has(id));
    const changeLock = (releaseIds, expectedReleaseIds) => dm.request(lockPath, {
      method: 'PUT', body: { ruleset: '2024', releaseIds, expectedReleaseIds },
    });
    try {
      await action(page, 'GET', draftPath, 200, () => changeLock(reduced, lock.releaseIds));
      await releasePreview(oldCatalog);
      assert.equal(await lineage.count(), 0);
    } finally {
      const { value: current } = await dm.request(lockPath);
      if (current.releaseIds.length !== lock.releaseIds.length) {
        await action(page, 'GET', draftPath, 200, () => changeLock(lock.releaseIds, current.releaseIds));
      }
    }

    await page.getByText('Aggiornamento delle scelte…', { exact: true }).waitFor({ state: 'hidden' });
    const beforeSwitch = holdPreview();
    await selectCard(page, saltName);
    assert.equal(await beforeSwitch.ready.promise, 200);
    const leave = button(page, 'Torna ai personaggi');
    const exit = page.getByRole('dialog', { name: 'Uscire dal Character Builder?' });
    await leave.click();
    await assertFocus(button(exit, 'Annulla'));
    await button(exit, 'Annulla').click();
    assert.equal(await saltCard.isChecked(), true);
    await leave.click();
    await button(exit, 'Scarta modifiche').click();
    const other = await beginWizard(page, path);
    assert.notEqual(other.id, draft.id);
    await releasePreview(beforeSwitch);
    assert.equal(await page.getByRole('radio', { checked: true }).count(), 0);
    await leave.click();
    await button(exit, 'Scarta nuova bozza').click();
    await button(page, `Riprendi bozza ${concurrent.name}`).click();
    await lineage.waitFor();

    await moveToStep(page, 'Classe');
    await selectCard(page, 'Ricamatrice di inchiostro');
    await moveToStep(page, 'Equipaggiamento e acquisti');
    const beforeProfile = holdPreview();
    await choice(page, 'Fondo per il viaggio').check();
    assert.equal(await beforeProfile.ready.promise, 200);
    await moveToStep(page, 'Identità e profilo');
    await name.fill('Profilo durante l’anteprima');
    assert.equal(await name.inputValue(), 'Profilo durante l’anteprima');
    assert.equal(await button(page, 'Attiva personaggio').isDisabled(), true);
    await releasePreview(beforeProfile);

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
    await selectCard(page, saltName);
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
    await saltCard.waitFor();
    assert.equal(await saltCard.isChecked(), true);

    const beforeRevoke = holdPreview();
    await selectCard(page, veilName);
    assert.equal(await beforeRevoke.ready.promise, 200);
    await dm.request(`${path}/members/${challenger.id}`, { method: 'DELETE', status: 204 });
    await heading(page, 'Character Builder').waitFor({ state: 'hidden' });
    await releasePreview(beforeRevoke);
    assert.equal(await page.locator('[data-builder-editor]').count(), 0);
  } finally {
    reconnect?.resolve();
    for (const hold of holds) hold.release.resolve();
    await page.close();
  }
}
