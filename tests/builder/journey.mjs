import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { mkdir, readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { referenceKey } from '../../apps/web/src/builder/references.ts';
import {
  activateDraft, api, campaignName, content, createDraft, legacyProfile, password, readSheet, saveDraft, seedV042Draft, standardScores,
} from './support.mjs';

const origin = process.env.GRIMORIA_PUBLIC_ORIGIN;
const artifacts = process.env.GRIMORIA_BUILDER_ARTIFACTS;
const button = (parent, name) => parent.getByRole('button', { name, exact: typeof name === 'string' });
const heading = (page, name) => page.getByRole('heading', { name, exact: typeof name === 'string' });
const field = (parent, name) => parent.getByLabel(name, { exact: typeof name === 'string' })
  .and(parent.locator('input, select, textarea'));
const campaignNav = page => page.getByRole('navigation', { name: 'Navigazione campagna' });
const wizardNav = page => page.getByRole('navigation', { name: 'Navigazione della creazione guidata' });
const lineageStep = 'Lignaggio';
const steps = [
  'Specie', lineageStep, 'Livello', 'Classe', 'Sottoclasse', 'Background', 'Punteggi di caratteristica', 'Privilegi di classe',
  'Competenze e lingue', 'Opzioni', 'Punti ferita', 'Incantesimi e trucchetti', 'Equipaggiamento e acquisti', 'Identità e profilo',
];
const optionalSteps = [lineageStep, 'Sottoclasse'];
const actionModes = {
  touch: locator => locator.tap(),
  keyboard: async locator => {
    await locator.and(locator.page().locator('button:enabled:not([aria-disabled="true"])')).waitFor();
    await locator.press('Enter');
  },
  mouse: locator => locator.click(),
};
const choice = (page, name) => page.getByRole('radio', { name, exact: true });
const levelPicker = page => page.getByRole('slider', { name: 'Livello del personaggio', exact: true });
const stepTitle = (page, name) => page.getByRole('heading', { name, exact: true, level: 2 });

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
    const allowable = optionalSteps.includes(steps[adjacent]) && destination !== adjacent
      ? [steps[adjacent], steps[adjacent + direction]]
      : [steps[adjacent]];
    const navigation = button(wizardNav(page), direction === 1 ? 'Avanti' : 'Indietro');
    await navigation.and(page.locator('button:enabled:not([aria-disabled="true"])')).waitFor();
    await actionModes[mode](navigation);
    const nextTitle = await anyStage.innerText();
    assert.ok(allowable.includes(nextTitle), `${steps[current]} → ${nextTitle}, attesa ${allowable.join(' o ')}`);
    await assertFocus(stepTitle(page, nextTitle));
    assert.equal(await stepTitle(page, steps[current]).isVisible(), false);
    current = steps.indexOf(nextTitle);
  }
}

async function activateLabeledChoice(control, mode = 'mouse') {
  const page = control.page();
  await control.and(page.locator('input:enabled:not([aria-disabled="true"])')).waitFor({ state: 'attached' });
  if (mode === 'keyboard') await control.press('Space');
  else await actionModes[mode](control.locator('xpath=ancestor::label[1]'));
}

async function selectCard(page, name, mode = 'mouse') {
  const radio = choice(page, name);
  await activateLabeledChoice(radio, mode);
  assert.equal(await radio.isChecked(), true, name);
}

async function assertCardSelection(control, selectedText, selected) {
  assert.equal(await control.isChecked(), selected);
  const clip = await control.evaluate(input => getComputedStyle(input).clipPath);
  assert.equal(clip, 'inset(50%)', 'Il controllo semantico non mostra un indicatore grafico');
  const card = control.locator('xpath=ancestor::div[contains(@class, "step-option") or contains(@class, "choice-card")][1]');
  const status = card.getByText(selectedText, { exact: true });
  if (selected) await status.waitFor();
  else assert.equal(await status.count(), 0);
}

async function chooseLevel(page, level, mode = 'mouse') {
  const slider = levelPicker(page);
  const current = Number(await slider.inputValue());
  const increase = level > current;
  for (let remaining = Math.abs(level - current); remaining > 0; remaining -= 1) {
    if (mode === 'keyboard') await slider.press(increase ? 'ArrowRight' : 'ArrowLeft');
    else await actionModes[mode](button(page, increase ? 'Aumenta il livello' : 'Diminuisci il livello'));
  }
  assert.equal(await slider.inputValue(), String(level), `Livello ${level}`);
}

async function click(locator, touch = false) {
  if (touch) await locator.tap();
  else await locator.click();
}

async function characterPage(page, touch = false) {
  await page.goto('/');
  await click(button(page, new RegExp(campaignName, 'u')), touch);
  await click(button(campaignNav(page), /^(?:Scheda|Personaggi)$/u), touch);
  await heading(page, /^(?:Scheda|Personaggi)$/u).waitFor();
}

const sheetTabs = page => page.getByRole('tablist', { name: 'Sezioni della scheda' });
const sheetTab = (page, name) => sheetTabs(page).getByRole('tab', { name, exact: true });

async function openSheet(page, name, touch = false) {
  const row = page.getByRole('listitem').filter({ has: page.getByText(name, { exact: true }) });
  const control = button(row, /Apri scheda/u);
  const title = heading(page, name);
  await control.or(title).waitFor();
  if (await control.isVisible()) await click(control, touch);
  await title.waitFor();
}

async function action(page, method, pathname, status, run, { readBody = true } = {}) {
  const response = page.waitForResponse(result =>
    result.request().method() === method && new URL(result.url()).pathname === `/api/v1${pathname}`,
  ).then(async result => {
    if (result.status() !== status) {
      const body = await result.text().catch(() => '');
      assert.equal(result.status(), status, `${method} ${pathname}: ${body}`);
    }
    return readBody ? result.json() : undefined;
  });
  const [value] = await Promise.all([response, run()]);
  return value;
}

async function screenshot(page, label, { anchor, viewportOnly = false, preserveScroll = false } = {}) {
  if (!artifacts) return;
  await mkdir(artifacts, { recursive: true });
  if (anchor) await anchor.evaluate(el => el.scrollIntoView({ block: 'start', behavior: 'instant' }));
  else if (!preserveScroll) await page.evaluate(() => window.scrollTo(0, 0));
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
        // Confined horizontal rails may clip individual tabs, but the rail must fit the viewport.
        const rail = el.closest('[data-wizard-steps], .sheet-tabs[role="tablist"]');
        const bounds = rail && ['auto', 'scroll'].includes(getComputedStyle(rail).overflowX) ? rail : el;
        const { left, right } = bounds.getBoundingClientRect();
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
  await page.getByText('Passo 1 di 12', { exact: true }).waitFor();
  assert.equal(await campaignNav(page).isVisible(), false);
  assert.equal(await heading(page, /^(?:Scheda|Personaggi)$/u).isVisible(), false);
  assert.equal(await button(wizardNav(page), 'Indietro').isDisabled(), true);
  assert.equal(await button(page, 'Attiva personaggio').isVisible(), false);
  return draft;
}

async function resumeWizard(page, draft, touch = false) {
  await characterPage(page, touch);
  const resume = button(page, `Riprendi bozza ${draft.name || 'Creazione guidata'}`);
  const roster = button(page, 'Tutti i personaggi');
  await resume.or(roster).waitFor();
  if (await roster.isVisible()) await click(roster, touch);
  await click(resume, touch);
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

async function reopenBeforeClose(dialog, opener) {
  const openingButton = await opener.elementHandle();
  try {
    // Close and reopen in the same browser task, before the queued native close.
    const reopenedAtClose = await dialog.evaluate((modal, button) => {
      const closed = new Promise(resolve => modal.addEventListener('close', event => {
        resolve(event.isTrusted && modal.open);
      }, { once: true }));
      modal.close();
      button.focus();
      button.click();
      return closed;
    }, openingButton);
    assert.equal(reopenedAtClose, true);
  } finally {
    await openingButton.dispose();
  }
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

function kitSource(page, name) {
  return page.getByRole('region', { name, exact: true });
}

const kitToggle = source => source.locator('.kit-heading').getByRole('button');

async function assertCollapsedKit(source, label, status) {
  await source.locator('.kit-heading').getByText(label, { exact: true }).waitFor();
  if (status) await source.locator('.kit-heading').getByText(status, { exact: true }).waitFor();
  const toggle = kitToggle(source);
  assert.equal(await toggle.getAttribute('aria-expanded'), 'false');
  const panelId = await toggle.getAttribute('aria-controls');
  await toggle.page().waitForFunction(id => {
    const panel = document.getElementById(id);
    return panel?.inert && panel.clientHeight === 0;
  }, panelId);
}

async function selectKitWithDelayedResponse(page, draftPath, source, name) {
  const evaluatePath = `/api/v1${draftPath}/evaluate`;
  const routeMatches = url => url.pathname === evaluatePath;
  const pending = Promise.withResolvers();
  const deliver = Promise.withResolvers();
  const handler = async route => {
    try {
      const response = await route.fetch();
      pending.resolve(response.status());
      await deliver.promise;
      await route.fulfill({ response });
    } catch (error) {
      pending.reject(error);
      throw error;
    }
  };
  await page.getByText('Aggiornamento delle scelte…', { exact: true }).waitFor({ state: 'hidden' });
  await page.route(routeMatches, handler, { times: 1 });
  const review = await source.evaluateHandle(el => {
    let seen = false;
    const observer = new MutationObserver(() => {
      seen ||= [...el.querySelectorAll('small, .kit-summary p')].some(label => label.textContent.trim() === 'Da rivedere');
    });
    observer.observe(el, { subtree: true, childList: true, characterData: true });
    return { flashed: () => seen, observer };
  });
  try {
    await selectCard(source, name, 'touch');
    assert.equal(await pending.promise, 200);
    await source.getByText('Selezionata', { exact: true }).waitFor();
    assert.equal(await source.getByText('Da rivedere', { exact: true }).count(), 0);
    assert.equal(await kitToggle(source).getAttribute('aria-expanded'), 'true');
    await screenshot(page, 'equipaggiamento-scelta-in-attesa', { anchor: source, viewportOnly: true });
    await kitToggle(source).tap();
    await assertCollapsedKit(source, name, 'In verifica');
    await kitToggle(source).tap();
  } finally {
    deliver.resolve();
  }
  await page.getByText('Aggiornamento delle scelte…', { exact: true }).waitFor({ state: 'hidden' });
  assert.equal(await kitToggle(source).getAttribute('aria-expanded'), 'true');
  assert.equal(await review.evaluate(probe => {
    probe.observer.disconnect();
    return probe.flashed();
  }), false, 'Nessun lampeggio di revisione per una scelta valida');
  await review.dispose();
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
    const soundings = page.getByRole('checkbox', { name: 'Sondaggi', exact: true });
    const signals = page.getByRole('checkbox', { name: 'Segnali', exact: true });
    const ropework = page.getByRole('checkbox', { name: 'Nodi', exact: true });
    await activateLabeledChoice(soundings, 'keyboard');
    await activateLabeledChoice(signals, 'keyboard');
    assert.equal(await ropework.locator('xpath=ancestor::label[1]').isVisible(), true, 'Nodi resta visibile a gruppo completo');
    assert.equal(await ropework.isDisabled(), true);
    await activateLabeledChoice(signals, 'keyboard');
    await activateLabeledChoice(ropework, 'keyboard');
    await assertCardSelection(ropework, 'Selezionata', true);
    await activateLabeledChoice(ropework, 'keyboard');
    await activateLabeledChoice(signals, 'keyboard');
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
    assert.equal(await soundings.isChecked(), true);
    assert.equal(await signals.isChecked(), true);
    assert.equal(await ropework.locator('xpath=ancestor::label[1]').isVisible(), true);
    assert.equal(await ropework.isDisabled(), true);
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
    await page.locator('.game-sheet').evaluate(element => element.scrollIntoView({ block: 'start' }));
    await page.getByText('Livello 2', { exact: true }).waitFor();
    await page.getByText('Storia della scheda', { exact: true }).press('Enter');
    await page.getByText('Avanzamento completato', { exact: true }).waitFor();
    await sheetTab(page, 'Magia').click();
    const spellPin = advanced.references.find(pin => pin.entryId === content.fogSignal);
    const spellControl = button(page, /^Segnale nella bruma/u);
    const exactRevision = page.waitForRequest(request => {
      const url = new URL(request.url());
      return url.pathname === `/api/v1${path}/catalog/entries/${spellPin.entryId}`
        && url.searchParams.get('releaseId') === spellPin.releaseId
        && url.searchParams.get('revision') === String(spellPin.revision);
    });
    await spellControl.press('Enter');
    await exactRevision;
    const spellDetails = page.getByRole('dialog', { name: 'Segnale nella bruma', exact: true });
    await spellDetails.getByText('Mostra un anello di luce ambrata sopra il palmo.', { exact: true }).waitFor();
    await inspectLayout(page, '04-scheda-avanzata-desktop');
    await page.keyboard.press('Escape');
    await spellDetails.waitFor({ state: 'hidden' });
    await assertFocus(spellControl);
    assert.deepEqual(errors, []);
  } catch (error) {
    await Promise.allSettled([screenshot(page, 'errore-giocatore'), screenshot(dmPage, 'errore-dungeon-master')]);
    throw error;
  } finally {
    await Promise.all([page.close(), dmPage.close()]);
  }
}

export async function legacyPrintingJourney({ path, owner, dm, exitBuilder: player, ref }) {
  const packId = 'qa.asi-printings';
  const packVersion = '1.0.0';
  const career = 'shore-career';
  const past = 'shore-feats-2014';
  const present = 'shore-feats-2024';
  const printing = (kind, source, slug, name, revision, data, relations = []) => {
    const text = { name, description: 'Voce sintetica della vedetta del porto.' };
    return { id: `${kind}.${source}.${slug}`, kind, source, revision, visibility: 'public',
      translations: { it: text, en: text }, data, relations };
  };
  const newer = printing('feat', present, 'tide-sight', 'Vista di marea 2024', 1, {});
  const older = printing('feat', past, 'tide-sight', 'Vista di marea 2014', 2, {},
    [{ kind: 'equivalentTo', target: newer.id }]);
  const careerName = 'Vedetta di banchina';
  const classEntry = printing('class', career, 'watcher', careerName, 1, { hitDie: 'd10', levels: [
    { level: 1 }, { level: 2 }, { level: 3 }, { level: 4,
      choices: [{ id: 'asi', min: 1, max: 1, options: [{ id: 'increase', grants: [{
        kind: 'modifier', modifier: { stat: 'ability.dex', operation: 'add', value: 2 },
      }] }] }],
      featChoices: [{ id: 'legacy-feat', count: 1, alternativeTo: 'asi', requiresPolicy: 'legacyAsiFeats',
        entries: [{ target: older.id }, { target: newer.id }] }],
    },
  ] });
  const { value: installed } = await owner('/admin/catalog/install', { method: 'POST', body: {
    manifest: { schemaVersion: 1, id: packId, version: packVersion, name: 'Stampe sintetiche del porto',
      languages: ['it', 'en'], dependencies: [], sources: [
        { id: career, name: 'Classi del porto', edition: '2014', family: 'classic-classes' },
        { id: past, name: 'Stampa del porto 2014', edition: '2014', family: 'phb' },
        { id: present, name: 'Stampa del porto 2024', edition: '2024', family: 'phb' },
      ] }, entries: [classEntry, older, newer],
  } });
  assert.equal(installed.status, 'installed', JSON.stringify(installed));
  const lockPath = `${path}/catalog/lock`;
  const { value: beforeLock } = await dm.request(lockPath);
  await dm.request(lockPath, { method: 'PUT', body: {
    ruleset: '2024', expectedReleaseIds: beforeLock.releaseIds, releaseIds: [...beforeLock.releaseIds, installed.releaseId],
  } });
  const policyPath = `${path}/game/policy`;
  const { value: policy } = await dm.request(policyPath);
  const setPolicy = async legacyAsiFeats => {
    const { value } = await dm.request(policyPath);
    await dm.request(policyPath, { method: 'PUT', body: { protocolVersion: 1, commandId: randomUUID(),
      expectedRevision: value.revision, expectedMembershipEpoch: value.membershipEpoch,
      outsideSession: value.outsideSession, actions: value.actions, legacyAsiFeats,
    } });
  };
  const entryRef = entry => ({ packId, packVersion, entryId: entry.id, revision: entry.revision });
  const oldRef = entryRef(older);
  const classRef = entryRef(classEntry);
  const disclose = 'Deroghe di stampa dei talenti 2014';
  const groupName = 'Aumento di caratteristica o talento';
  const oldName = older.translations.it.name;
  const modernName = newer.translations.it.name;
  const playerPage = await player.context.newPage();
  const dmPage = await dm.context.newPage();
  const errors = [];
  for (const page of [playerPage, dmPage]) {
    page.setDefaultTimeout(7_500);
    page.on('pageerror', error => errors.push(error.message));
  }

  const seededDraft = async (targetLevel, name) => saveDraft(player, path,
    await createDraft(player, path, { mode: 'guided' }), { name, targetLevel, wizardStep: 'features', build: {
      species: ref(content.saltfolk), background: ref(content.foldsmith), classes: Array(targetLevel).fill(classRef),
      abilities: { method: 'standard-array', scores: standardScores }, choices: {},
    } });
  async function checkChoices(role, oldVisible) {
    const group = playerPage.getByRole('group', { name: groupName, exact: true });
    const modern = group.getByRole(role, { name: modernName, exact: true, disabled: false });
    const legacy = group.getByRole(role, { name: oldName, exact: true });
    await modern.waitFor();
    if (oldVisible) {
      await group.getByRole(role, { name: oldName, exact: true, disabled: false }).waitFor();
    } else assert.equal(await legacy.count(), 0);
    assert.equal(await playerPage.getByText(disclose, { exact: true }).count(), 0);
  }
  async function openPrintings(endpoint, window) {
    const summary = dmPage.getByText(disclose, { exact: true });
    const page = await action(dmPage, 'GET', endpoint, 200, () => summary.click());
    assert.equal(page.advancementId, window);
    return { panel: summary.locator('xpath=..'), page };
  }
  async function change(endpoint, page, operation, trigger) {
    const sent = dmPage.waitForRequest(request => request.method() === 'POST' &&
      new URL(request.url()).pathname === `/api/v1${endpoint}`);
    const projection = endpoint.endsWith('/advancement/legacy-feat-printings')
      ? endpoint.replace('/advancement/legacy-feat-printings', '/sheet')
      : endpoint.replace('/legacy-feat-printings', '');
    const refreshed = dmPage.waitForResponse(response => response.status() === 200
      && response.request().method() === 'GET'
      && new URL(response.url()).pathname === `/api/v1${projection}`);
    const [updated] = await Promise.all([
      action(dmPage, 'POST', endpoint, 200, () => trigger.click()),
      refreshed,
    ]);
    assert.deepEqual((await sent).postDataJSON(), { revision: page.revision, expectedMembershipEpoch: page.membershipEpoch,
      advancementId: page.advancementId, operation });
    const { value: current } = await dm.request(projection);
    assert.equal(current.revision, updated.revision);
    return updated;
  }
  async function observeDecision(panel, expected) {
    const { reason, revoked } = expected.decisions[0];
    const row = panel.getByRole('list', { name: 'Deroghe di stampa registrate' }).getByRole('listitem');
    await row.getByText(reason, { exact: true }).waitFor();
    if (revoked) await row.getByText('Revocata', { exact: true }).waitFor();
    else await button(row, 'Revoca').waitFor();
    assert.equal(await panel.evaluate(details => details.open), true);
  }
  async function readBack(context, expected) {
    assert.deepEqual(context.page.decisions, expected.decisions);
    await observeDecision(context.panel, expected);
    return context;
  }
  async function authorize(endpoint, context, reason) {
    const { panel, page } = context;
    assert.deepEqual(page.printings.map(entry => entry.reference), [oldRef]);
    assert.equal(page.printings[0].releaseId, installed.releaseId);
    const selector = field(panel, 'Revisione del talento');
    const authorize = button(panel, 'Autorizza revisione');
    await selector.selectOption({ label: `${oldName} · 2014 · ${packId} ${packVersion} r${older.revision}` });
    assert.equal(await authorize.isDisabled(), true);
    await field(panel, 'Motivazione').fill(`  ${reason}  `);
    const granted = await change(endpoint, page, { kind: 'authorize', reference: oldRef, reason }, authorize);
    assert.equal(granted.decisions.length, 1, JSON.stringify(granted));
    assert.equal(granted.decisions[0].reason, reason);
    assert.equal(granted.decisions[0].revoked, false);
    assert.equal(granted.decisions[0].actorId, dm.id);
    assert.deepEqual(granted.decisions[0].reference, oldRef);
    await observeDecision(panel, granted);
    return granted;
  }
  async function revoke(endpoint, panel, current) {
    const id = current.decisions[0].id;
    const revoked = await change(endpoint, current, { kind: 'revoke', id }, button(panel, 'Revoca'));
    assert.equal(revoked.decisions[0].id, id);
    assert.equal(revoked.decisions[0].revoked, true);
    await observeDecision(panel, revoked);
    return revoked;
  }

  try {
    await setPolicy(true);
    const draft = await seededDraft(4, 'Bozza delle due stampe');
    const draftEndpoint = `${path}/builder/drafts/${draft.id}/legacy-feat-printings`;
    const inspectDraft = async oldVisible => {
      await resumeWizard(playerPage, draft);
      await stepTitle(playerPage, 'Privilegi di classe').waitFor();
      await checkChoices('radio', oldVisible);
    };
    const openDraft = async () => {
      await characterPage(dmPage);
      await button(dmPage, `Apri bozza ${draft.name}`).click();
      await stepTitle(dmPage, 'Privilegi di classe').waitFor();
      return openPrintings(draftEndpoint, null);
    };
    await inspectDraft(false);
    const draftDecision = await authorize(draftEndpoint, await openDraft(), 'Stampa dichiarata per questa bozza');
    await readBack(await openDraft(), draftDecision);
    await player.request(draftEndpoint, { status: 403 });
    await inspectDraft(true);

    const ready = await seededDraft(3, 'Vedetta delle due stampe');
    assert.equal(ready.evaluation.complete, true, JSON.stringify(ready.evaluation.issues));
    const { value: sheet } = await activateDraft(player, path, ready);
    const advancementPath = `${path}/characters/${sheet.id}/advancement`;
    const advancementEndpoint = `${advancementPath}/legacy-feat-printings`;
    await characterPage(dmPage);
    await openSheet(dmPage, sheet.name);
    const unlocked = await action(dmPage, 'POST', `${advancementPath}/unlock`, 200,
      () => button(dmPage, 'Sblocca il prossimo livello').click());
    assert.equal(unlocked.lifecycle.advancement.toLevel, 4);
    const inspectAdvancement = async oldVisible => {
      await characterPage(playerPage);
      await openSheet(playerPage, sheet.name);
      await button(playerPage, 'Completa il livello 4').click();
      await field(playerPage, 'Classe del prossimo livello').selectOption({ value: referenceKey(classRef) });
      await checkChoices('checkbox', oldVisible);
      await button(playerPage, 'Chiudi avanzamento').click();
    };
    const openAdvancement = async () => {
      await characterPage(dmPage);
      await openSheet(dmPage, sheet.name);
      return openPrintings(advancementEndpoint, unlocked.lifecycle.advancement.id);
    };
    await inspectAdvancement(false);
    const advancement = await openPrintings(advancementEndpoint, unlocked.lifecycle.advancement.id);
    assert.deepEqual(advancement.page.decisions, []);
    const advancementDecision = await authorize(advancementEndpoint, advancement, 'Stampa dichiarata per questo avanzamento');
    assert.notEqual(advancementDecision.decisions[0].id, draftDecision.decisions[0].id);
    const reopenedAdvancement = await readBack(await openAdvancement(), advancementDecision);
    await player.request(advancementEndpoint, { status: 403 });
    await inspectAdvancement(true);
    const advancementRevoked = await revoke(advancementEndpoint, reopenedAdvancement.panel, reopenedAdvancement.page);
    await readBack(await openAdvancement(), advancementRevoked);
    await inspectAdvancement(false);

    const reopenedDraft = await readBack(await openDraft(), draftDecision);
    const draftRevoked = await revoke(draftEndpoint, reopenedDraft.panel, reopenedDraft.page);
    await readBack(await openDraft(), draftRevoked);
    await inspectDraft(false);
    assert.deepEqual(errors, [], 'Client exceptions');
  } finally {
    await playerPage.close();
    await dmPage.close();
    if (!policy.legacyAsiFeats) await setPolicy(false);
  }
}

export async function simpleGuidedJourney({ path, simple, ref }) {
  const page = await simple.context.newPage();
  page.setDefaultTimeout(10_000);
  try {
    await characterPage(page, true);
    const created = await beginWizard(page, path, 'touch');
    await selectCard(page, 'Gente di sale', 'touch');
    await moveToStep(page, 'Livello', 'touch');
    await page.getByText('Passo 2 di 12', { exact: true }).waitFor();
    const level = levelPicker(page);
    assert.equal(await level.inputValue(), '1');
    assert.deepEqual(await level.evaluate(input => [input.type, input.min, input.max, input.step]),
      ['range', '1', '20', '1']);
    await page.setViewportSize({ width: 360, height: 800 });
    await inspectLayout(page, '08a-livello-1-telefono', { anchor: stepTitle(page, 'Livello'), viewportOnly: true });
    const slider = await level.boundingBox();
    assert.ok(slider.width >= 170, 'Lo slider offre spazio su telefono anche ai livelli intermedi');
    await level.tap({ position: { x: slider.width - 2, y: slider.height / 2 } });
    assert.equal(await level.inputValue(), '20');
    await page.setViewportSize({ width: 1180, height: 820 });
    await inspectLayout(page, '08b-livello-20-tablet-orizzontale', { anchor: stepTitle(page, 'Livello'), viewportOnly: true });
    await level.press('Home');
    assert.equal(await level.inputValue(), '1');
    await page.setViewportSize({ width: 820, height: 1180 });
    await chooseLevel(page, 3, 'touch');
    const saved = await action(page, 'PUT', `${path}/builder/drafts/${created.id}`, 200,
      () => button(page, 'Salva bozza').tap());
    assert.equal(saved.name, '');
    assert.equal(saved.wizardStep, 'level');
    assert.equal(saved.targetLevel, 3);
    assert.deepEqual(saved.build.species, ref(content.saltfolk));
    assert.deepEqual(saved.build.classes, []);
    assert.equal(saved.evaluation.complete, false);

    await resumeWizard(page, saved, true);
    await stepTitle(page, 'Livello').waitFor();
    assert.equal(await level.inputValue(), '3');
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
    assert.equal(await levelPicker(page).count(), 0);
    assert.equal(await field(page, 'Modifica la classe per livello').isVisible(), false);
    await moveToStep(page, 'Background', 'touch');
    await page.getByText('Passo 4 di 12', { exact: true }).waitFor();
    assert.equal(await page.locator('[data-wizard-steps] [data-step="subclass"]').count(), 0);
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
    assert.equal(await choice(page, 'Sangue di foschia').count(), 0);
    await moveToStep(page, lineageStep, 'touch');
    await page.getByText('Passo 2 di 13', { exact: true }).waitFor();
    await compareCardDetail(page, 'Sangue di foschia', 'La foschia segue ogni passo.', '10-lignaggio-dettagli');
    await selectCard(page, 'Sangue di foschia', 'touch');
    await inspectLayout(page, '10-lignaggio-tablet-verticale');
    const savedLineage = await action(page, 'PUT', draftPath, 200, () => button(page, 'Salva bozza').tap());
    assert.equal(savedLineage.wizardStep, 'lineage');
    const lineageGroup = savedLineage.evaluation.choices.find(group => group.lineage);
    assert.deepEqual(savedLineage.build.choices[lineageGroup.id], ['mist']);
    await resumeWizard(page, savedLineage, true);
    await stepTitle(page, lineageStep).waitFor();
    assert.equal(await choice(page, 'Sangue di foschia').isChecked(), true);
    await moveToStep(page, 'Classe', 'touch');
    await selectCard(page, 'Ricamatrice di inchiostro', 'touch');
    await moveToStep(page, 'Sottoclasse', 'touch');
    await page.getByText('Passo 5 di 14', { exact: true }).waitFor();
    await selectCard(page, 'Legatrice delle margini', 'touch');
    await moveToStep(page, 'Background', 'touch');
    await selectCard(page, 'Cartografo dell’estuario', 'touch');
    await moveToStep(page, 'Punteggi di caratteristica', 'touch');
    await chooseScores(page);
    await moveToStep(page, 'Specie', 'touch');
    await selectCard(page, 'Gente di sale', 'touch');
    await moveToStep(page, 'Livello', 'touch');
    await page.getByText('Passo 2 di 13', { exact: true }).waitFor();
    const saltDraft = await action(page, 'PUT', draftPath, 200, () => button(page, 'Salva bozza').tap());
    const staleLineage = await saveDraft(prepared, path, saltDraft, { wizardStep: 'lineage' });
    await resumeWizard(page, staleLineage, true);
    await stepTitle(page, 'Specie').waitFor();
    await page.getByRole('status').filter({ hasText: 'La specie attuale non richiede la scelta di un lignaggio.' }).waitFor();
    const { value: unchangedLineage } = await prepared.request(draftPath);
    assert.deepEqual([unchangedLineage.wizardStep, unchangedLineage.revision], ['lineage', staleLineage.revision]);
    await selectCard(page, 'Gente delle vele', 'touch');
    await moveToStep(page, lineageStep, 'touch');
    const lineage = choice(page, 'Sangue di foschia');
    assert.equal(await lineage.isChecked(), false);
    await selectCard(page, 'Sangue di foschia', 'touch');
    await moveToStep(page, 'Punteggi di caratteristica', 'touch');
    assert.equal(await field(page, 'Base Saggezza').inputValue(), '15');
    await moveToStep(page, 'Incantesimi e trucchetti', 'touch');

    const spellRanks = page.getByRole('heading', { name: /^(Trucchetti|Incantesimi di 1° livello)$/u });
    assert.deepEqual(await spellRanks.allTextContents(), ['Trucchetti', 'Incantesimi di 1° livello']);
    const castingSlots = page.getByRole('region', { name: 'Slot per cerchia', exact: true });
    await castingSlots.getByRole('term').waitFor();
    assert.match(await castingSlots.getByRole('term').innerText(), /1ª\s+cerchia/u);
    assert.equal(await page.getByText(/lanciare un incantesimo.*slot.*superiore/iu).count(), 0);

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
    await reopenBeforeClose(detail, spellDetails);
    await detail.getByText(/Controtracciaturadellecorrentiintermediedelbassofondodellestuario/u).waitFor();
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
    await openSpellPicker(page, 'Da aggiungere al libro', 'keyboard');
    const preparedOpener = button(page.getByRole('group', { name: 'Da preparare', exact: true }), 'Apri il Compendium');
    await reopenBeforeClose(book, preparedOpener);
    const selectedPrepared = page.getByRole('dialog', { name: 'Compendium · Da preparare', exact: true });
    await button(selectedPrepared, 'Aggiungi Piega delle correnti').waitFor();
    assert.equal(await button(selectedPrepared, 'Sigillo di carta').count(), 0);
    await actionModes.keyboard(button(selectedPrepared, 'Aggiungi Piega delle correnti'));
    await selectedPrepared.getByText('1 / 1 selezionati', { exact: true }).waitFor();
    await actionModes.keyboard(button(selectedPrepared, 'Chiudi il Compendium'));
    await assertFocus(preparedOpener);

    await consultCompendium(page, 'touch', async (dialog, search) => {
      await search.fill('Piega delle correnti');
      await button(dialog, /^Piega delle correnti/u).tap();
      await dialog.getByText(/Controtracciaturadellecorrentiintermediedelbassofondodellestuario/u).waitFor();
      await button(dialog, 'Torna ai risultati').tap();
    });
    await stepTitle(page, 'Incantesimi e trucchetti').waitFor();
    await page.getByRole('group', { name: 'Da preparare' }).getByText('Piega delle correnti', { exact: true }).waitFor();

    await moveToStep(page, 'Livello', 'touch');
    await chooseLevel(page, 3, 'touch');
    await moveToStep(page, 'Classe', 'touch');
    const assignLevels = button(page, 'Assegna i livelli rimanenti a Ricamatrice di inchiostro');
    await assignLevels.waitFor();
    await assignLevels.tap();
    await moveToStep(page, 'Incantesimi e trucchetti', 'touch');
    await castingSlots.getByRole('term').nth(1).waitFor();
    assert.deepEqual((await castingSlots.getByRole('term').allTextContents()).map(text => text.trim().replace(/\s+/gu, ' ')),
      ['1ª cerchia', '2ª cerchia']);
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
    await moveToStep(page, 'Livello', 'touch');
    await chooseLevel(page, 1, 'touch');
    await moveToStep(page, 'Incantesimi e trucchetti', 'touch');
    assert.equal(await page.getByRole('region', { name: secondRank, exact: true }).count(), 0);
    await page.getByRole('group', { name: 'Da preparare' }).getByText('Piega delle correnti', { exact: true }).waitFor();

    await moveToStep(page, 'Equipaggiamento e acquisti', 'touch');
    const classKit = kitSource(page, 'Ricamatrice di inchiostro');
    const backgroundKit = kitSource(page, 'Cartografo dell’estuario');
    const classKitToggle = kitToggle(classKit);
    const backgroundKitToggle = kitToggle(backgroundKit);
    await classKitToggle.waitFor();
    assert.equal(await classKitToggle.getAttribute('aria-expanded'), 'true');
    assert.equal(await backgroundKitToggle.getAttribute('aria-expanded'), 'true');
    await classKitToggle.tap();
    await assertCollapsedKit(classKit, 'Nessuna scelta');
    await choice(classKit, 'Fondo per il viaggio').waitFor({ state: 'hidden' });
    assert.equal(await backgroundKitToggle.getAttribute('aria-expanded'), 'true');
    await classKitToggle.tap();
    await selectKitWithDelayedResponse(page, draftPath, classKit, 'Fondo per il viaggio');
    await classKitToggle.tap();
    await assertCollapsedKit(classKit, 'Fondo per il viaggio');
    assert.equal(await backgroundKitToggle.getAttribute('aria-expanded'), 'true');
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
    await page.getByText('Nessun acquisto selezionato.', { exact: true }).waitFor();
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
    const remove = button(page, 'Rimuovi Vetrino da mappa');
    await remove.scrollIntoViewIfNeeded();
    const [removeBox, quantityBox] = await Promise.all([remove.boundingBox(), quantity.boundingBox()]);
    assert.ok(removeBox.width >= 44 && removeBox.height >= 44, 'Controllo Rimuovi utilizzabile al tocco');
    assert.ok(Math.abs((removeBox.y + removeBox.height / 2) - (quantityBox.y + quantityBox.height / 2)) <= 2,
      'Rimuovi e quantità allineati');
    await quantity.fill('3');
    await quantity.press('Tab');
    await assertFocus(remove);
    await page.getByText(/9 mo in totale/u).waitFor();
    await quantity.fill('2');
    await quantity.press('Tab');
    await page.getByText(/6 mo in totale/u).waitFor();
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
    assert.equal(await classKitToggle.getAttribute('aria-expanded'), 'true');
    assert.equal(await choice(classKit, 'Fondo per il viaggio').isChecked(), true);
    assert.equal(await quantity.inputValue(), '2');
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await selectCard(classKit, 'Scorta pronta', 'touch');
    await page.getByRole('alert').filter({ hasText: /fondi|budget|saldo/u }).waitFor();
    assert.equal(await quantity.inputValue(), '2');
    assert.equal(await classKitToggle.getAttribute('aria-expanded'), 'true');
    await actionModes.keyboard(classKitToggle);
    await assertCollapsedKit(classKit, 'Scorta pronta');
    await assertFocus(classKitToggle);
    await actionModes.keyboard(classKitToggle);
    assert.equal(await choice(classKit, 'Scorta pronta').isChecked(), true);
    await selectCard(classKit, 'Fondo per il viaggio', 'touch');
    await page.getByText(/6 mo in totale/u).waitFor();
    assert.equal(await classKitToggle.getAttribute('aria-expanded'), 'true');
    await page.emulateMedia({ reducedMotion: 'no-preference' });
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
    await sheetTab(page, 'Profilo').tap();
    const profile = page.getByRole('region', { name: 'Profilo', exact: true });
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
  const ageUnit = page.getByRole('group', { name: 'Identità e profilo', exact: true })
    .getByText('anni', { exact: true });
  assert.equal(await ageUnit.isVisible(), false, 'Il campo Età mostra solo il valore numerico');
  const describedBy = await age.evaluate(input => input.ariaDescribedByElements?.map(element => element.textContent.trim()));
  assert.deepEqual(describedBy, ['anni'], 'Il lettore di schermo riceve l’unità del campo Età');
  const neighbours = [age, field(page, 'Altezza'), field(page, 'Peso')];
  const geometry = () => Promise.all(neighbours.map(el => el.evaluate(input => {
    const { x, y, width, height } = input.getBoundingClientRect();
    return [x + window.scrollX, y + window.scrollY, width, height];
  })));
  const borderColor = () => age.evaluate(el => getComputedStyle(el).borderTopColor);
  const normalBorder = await borderColor();
  const before = await geometry();
  for (const invalid of ['anni', '-1', '12,5']) {
    await age.fill(invalid);
    await page.waitForFunction(() => document.activeElement?.getAttribute('aria-invalid') === 'true');
    const problem = page.getByRole('tooltip').filter({ hasText: /numero intero di anni/u });
    await problem.waitFor();
    const id = await problem.getAttribute('id');
    assert.ok(id && (await age.getAttribute('aria-describedby'))?.split(' ').includes(id));
    assert.equal(await button(page, 'Salva bozza').isDisabled(), true);
    assert.deepEqual(await geometry(), before, 'Età: geometria invariata con un valore non valido');
    assert.notEqual(await borderColor(), normalBorder, 'Il bordo evidenzia il singolo campo');
  }
  await inspectLayout(page, 'profilo-errore-eta-tablet', { anchor: age, viewportOnly: true });
  await age.fill('');
  assert.notEqual(await age.getAttribute('aria-invalid'), 'true');
  assert.deepEqual(await geometry(), before, 'Età: geometria invariata dopo la correzione');
  await page.setViewportSize({ width: 360, height: 800 });
  const mobile = await geometry();
  await age.fill('anni');
  await age.press('Tab');
  await age.tap();
  await page.getByRole('tooltip').filter({ hasText: /numero intero di anni/u }).waitFor();
  assert.deepEqual(await geometry(), mobile, 'Età: geometria invariata su telefono');
  await inspectLayout(page, 'profilo-errore-eta-mobile', { anchor: age, viewportOnly: true });
  await page.setViewportSize({ width: 820, height: 1180 });
  await age.fill('0');
  await inspectLayout(page, 'profilo-eta-tablet', { anchor: age, viewportOnly: true });
  await field(page, 'Altezza').fill('170,5');
  await field(page, 'Peso').fill('63,25');
  for (const [label, expected] of [['Unità dell’altezza', 'cm'], ['Unità del peso', 'kg']]) {
    assert.equal(await field(page, label).inputValue(), expected);
  }
  await field(page, 'Allineamento').selectOption('neutral');
  const story = page.getByRole('textbox', { name: 'Backstory', exact: true })
    .and(page.locator('[contenteditable="true"]'));
  const title = 'Mappa del porto';
  const passage = 'La carta conserva la strada del ritorno. Καλημέρα, 海。';
  const unsafe = '[link](javascript:alert(1))';
  const text = `${title}\n\n${passage}\n\n${unsafe}`;
  const formatted = `**${title}**${text.slice(title.length)}`;
  await story.waitFor();
  await story.fill(text);
  await story.press('Control+Home');
  await story.press('Shift+End');
  await button(page, 'Grassetto').press('Enter');
  const markdown = () => story.evaluate(el => [...el.children].map(line => line.textContent).join('\n'));
  assert.equal(await markdown(), formatted);
  const selection = () => story.evaluate(el => {
    const range = window.getSelection();
    return el.contains(range?.anchorNode) && el.contains(range?.focusNode)
      ? [range.anchorOffset, range.focusOffset, range.toString()] : null;
  });
  const toggle = button(page, 'Anteprima');
  const preview = page.getByRole('region', { name: 'Backstory' });
  for (const [width, height] of [[360, 800], [820, 1180], [1180, 820]]) {
    await page.setViewportSize({ width, height });
    await toggle.scrollIntoViewIfNeeded();
    const before = await page.locator('.story-code').boundingBox();
    const scroll = await page.evaluate(() => window.scrollY);
    const selected = await selection();
    await actionModes[width === 360 ? 'touch' : 'keyboard'](toggle);
    await preview.locator('strong').filter({ hasText: title }).waitFor();
    await preview.getByText(passage, { exact: true }).waitFor();
    assert.equal(await preview.locator('a[href^="javascript:"]').count(), 0);
    assert.deepEqual(await preview.boundingBox(), before, `${width}: stesso spazio per editor e anteprima`);
    assert.equal(await page.evaluate(() => window.scrollY), scroll, `${width}: posizione nello scorrimento`);
    await inspectLayout(page, `profilo-anteprima-${width}`, { anchor: preview, viewportOnly: true });
    await actionModes[width === 360 ? 'touch' : 'keyboard'](toggle);
    await assertFocus(story);
    assert.deepEqual(await selection(), selected);
  }
  await page.setViewportSize({ width: 820, height: 1180 });
  const saved = await action(page, 'PUT', `${path}/builder/drafts/${draft.id}`, 200, () => button(page, 'Salva bozza').tap());
  assert.deepEqual(saved.build.profile, {
    age: { value: 0, unit: 'year' }, height: { value: 170.5, unit: 'cm' }, weight: { value: 63.25, unit: 'kg' },
    alignment: { code: 'neutral' }, backstory: formatted,
  });
  await resumeWizard(page, saved, true);
  await stepTitle(page, 'Identità e profilo').waitFor();
  assert.equal(await age.inputValue(), '0');
  assert.equal(await field(page, 'Altezza').inputValue(), '170,5');
  assert.equal(await field(page, 'Peso').inputValue(), '63,25');
  assert.equal(await field(page, 'Allineamento').inputValue(), 'neutral');
  await story.waitFor();
  assert.equal(await markdown(), formatted);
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
    await moveToStep(page, 'Livello', 'keyboard');
    assert.equal(await levelPicker(page).inputValue(), '7');
    await moveToStep(page, 'Classe', 'keyboard');
    assert.equal(await field(page, 'Distribuisci i livelli tra più classi').isChecked(), true);
    await field(page, 'Modifica la classe per livello').selectOption('7');
    assert.equal(await choice(page, 'Scandagliatore dei canali').isChecked(), true);
    await moveToStep(page, 'Livello', 'keyboard');
    await chooseLevel(page, 8, 'keyboard');
    await moveToStep(page, 'Classe', 'keyboard');
    await page.getByText('7 / 8 livelli assegnati', { exact: true }).waitFor();
    await field(page, 'Modifica la classe per livello').selectOption('7');
    assert.equal(await choice(page, 'Scandagliatore dei canali').isChecked(), true);
    await field(page, 'Modifica la classe per livello').selectOption('8');
    await selectCard(page, 'Scandagliatore dei canali', 'keyboard');
    await moveToStep(page, 'Competenze e lingue', 'keyboard');
    assert.equal(await page.getByRole('checkbox', { name: 'Segnali' }).isChecked(), true);
    await moveToStep(page, 'Privilegi di classe', 'keyboard');
    await selectCard(page, 'Segnale nella bruma', 'keyboard');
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
    await moveToStep(page, 'Livello', 'keyboard');
    const slider = levelPicker(page);
    await slider.scrollIntoViewIfNeeded();
    const { x, y, width, height } = await slider.boundingBox();
    const midpoint = y + height / 2;
    await page.mouse.move(x + 2, midpoint);
    await page.mouse.down();
    try {
      assert.equal(await slider.inputValue(), '1');
      await page.mouse.move(x + width * 7 / 19, midpoint);
      assert.equal(await slider.inputValue(), '8');
    } finally {
      await page.mouse.up();
    }
    assert.equal(await slider.inputValue(), '8');
    assert.equal(await page.getByText(/Hai rimosso parte della progressione/u).count(), 0);
    await moveToStep(page, 'Classe', 'keyboard');
    await page.getByText('8 / 8 livelli assegnati', { exact: true }).waitFor();
    await field(page, 'Modifica la classe per livello').selectOption('8');
    assert.equal(await choice(page, 'Scandagliatore dei canali').isChecked(), true);
    await moveToStep(page, 'Punti ferita', 'keyboard');
    assert.equal(await roll.inputValue(), '7');
    await page.getByRole('status').filter({ hasText: /PF massimi\s+53/u }).waitFor();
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
      const currentStep = stepNames[draft.wizardStep];
      await stepTitle(page, currentStep).waitFor();
      const pathWithSubclass = steps.filter(name => name !== lineageStep);
      await page.getByText(`Passo ${pathWithSubclass.indexOf(currentStep) + 1} di 13`, { exact: true }).waitFor();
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
          assert.equal(await originToken(page, 'A', label).getAttribute('aria-pressed'), 'false');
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
    await sheetTab(page, 'Profilo').click();
    const profile = page.getByRole('region', { name: 'Profilo', exact: true });
    for (const legacyValue of Object.values(legacyProfile)) await profile.getByText(legacyValue, { exact: true }).waitFor();
  } finally {
    await page.close();
  }
}

function originToken(page, token, ability) {
  return button(page, `Gettone ${token} (+1) — ${ability}`);
}

async function toggleOriginToken(page, token, ability, mode, pressed = true) {
  const control = originToken(page, token, ability);
  assert.equal((await control.textContent()).trim(), '✦');
  await actionModes[mode](control);
  assert.equal(await control.getAttribute('aria-pressed'), String(pressed), `${token} ${ability}`);
}

export async function v042DraftJourney(environment) {
  const { path, publishedBuilder: actor } = environment;
  const draft = environment.v042Draft ?? await seedV042Draft(environment);
  const page = await actor.context.newPage();
  page.setDefaultTimeout(10_000);
  try {
    await resumeWizard(page, draft);
    await stepTitle(page, 'Punteggi di caratteristica').waitFor();
    assert.equal(await originToken(page, 'A', 'Saggezza').getAttribute('aria-pressed'), 'true');
    await toggleOriginToken(page, 'A', 'Forza', 'keyboard');
    await toggleOriginToken(page, 'C', 'Saggezza', 'keyboard');
    await moveToStep(page, 'Identità e profilo', 'keyboard');
    await button(page, 'Anteprima').press('Enter');
    const preview = page.getByRole('region', { name: 'Backstory', exact: true });
    await preview.locator('strong').getByText('Nella marea', { exact: true }).waitFor();
    await preview.getByText('Una storia tra le onde. Καλημέρα.', { exact: true }).waitFor();
    const saved = await action(page, 'PUT', `${path}/builder/drafts/${draft.id}`, 200, () => button(page, 'Salva bozza').click());
    assert.deepEqual(saved.build.profile, draft.build.profile);
    assert.deepEqual(saved.build.originAbilityAllocation.increases, { str: 1, wis: 1 });
    assert.deepEqual(saved.build.originAbilityTokens, { A: 'str', C: 'wis' });
  } finally {
    await page.close();
  }
}

async function choiceGridState(page) {
  return page.locator('.choice-index-grid').evaluateAll(grids => ({
    scroll: window.scrollY,
    documentHeight: document.documentElement.scrollHeight,
    grids: grids.map(grid => grid.getBoundingClientRect().toJSON()),
    selection: grids.flatMap(grid => [...grid.querySelectorAll('input:checked')].map(input => input.getAttribute('aria-labelledby'))),
  }));
}

async function compareCardDetail(page, name, text, step, verify) {
  const details = button(page, `Dettagli di ${name}`);
  const dialog = page.getByRole('dialog', { name, exact: true });
  const description = dialog.getByText(text, { exact: false });
  await page.getByText('Aggiornamento delle scelte…', { exact: true }).waitFor({ state: 'hidden' });
  await page.evaluate(() => document.fonts.ready);
  for (const [width, height] of [[820, 1180], [1180, 820], [360, 800]]) {
    await page.setViewportSize({ width, height });
    await details.scrollIntoViewIfNeeded();
    const before = await choiceGridState(page);
    await actionModes[width === 820 ? 'keyboard' : 'touch'](details);
    const close = button(dialog, 'Chiudi');
    await description.waitFor();
    await verify?.(dialog);
    assert.deepEqual(await choiceGridState(page), before, `${name}: sfondo invariato a ${width} px`);
    const [targetWidth, targetHeight] = await close.evaluate(el => [el.offsetWidth, el.offsetHeight]);
    assert.ok(targetWidth >= 44 && targetHeight >= 44, `${name}: azione di almeno 44 px`);
    const suffix = width === 360 ? 'mobile' : width === 820 ? 'tablet-verticale' : 'tablet-orizzontale';
    await inspectLayout(page, `${step}-dettaglio-${suffix}`, { viewportOnly: true, preserveScroll: true });
    await description.scrollIntoViewIfNeeded();
    await screenshot(page, `${step}-dettaglio-scorrimento-${suffix}`, { viewportOnly: true, preserveScroll: true });
    if (width === 820) await page.keyboard.press('Escape');
    else await close.tap();
    await dialog.waitFor({ state: 'hidden' });
    await assertFocus(details);
    assert.deepEqual(await choiceGridState(page), before, `${name}: sfondo invariato dopo la chiusura`);
    const control = await button(wizardNav(page), 'Avanti').boundingBox();
    assert.ok(control && control.y >= 0 && control.y + control.height <= height + 1, `${name}: azioni accessibili dopo lo scorrimento`);
  }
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
      await compareCardDetail(page, name, description, screenshotName, async inspector => {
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

export async function wizardProgressJourney({ path, challenger }) {
  const page = await challenger.context.newPage();
  const progress = page.getByRole('navigation', { name: 'Tappe della creazione guidata', exact: true });
  const item = id => progress.locator(`[data-step="${id}"]`);
  const current = async (id, name) => {
    await stepTitle(page, name).waitFor();
    const active = progress.locator('[aria-current="step"]');
    assert.equal(await active.count(), 1);
    assert.match(await active.textContent(), new RegExp(name, 'u'));
    assert.equal(await item(id).getAttribute('data-status'), 'current');
  };
  try {
    await page.setViewportSize({ width: 360, height: 800 });
    await characterPage(page);
    const draft = await beginWizard(page, path);
    const draftPath = `${path}/builder/drafts/${draft.id}`;
    await progress.getByRole('list').waitFor();
    await current('species', 'Specie');
    const rail = progress.getByRole('group', { name: 'Elenco delle tappe' });
    assert.ok(await rail.evaluate(node => node.scrollWidth > node.clientWidth));
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth) <= page.viewportSize().width + 1,
      'The off-screen step labels must stay inside the scrollable rail');
    assert.equal(await item('class').getAttribute('data-status'), 'future');
    assert.equal(await item('class').getByRole('button').count(), 0);
    assert.equal(await item('lineage').count(), 0);
    assert.equal(await item('subclass').count(), 0);
    await selectCard(page, 'Gente di sale', 'keyboard');
    await moveToStep(page, 'Classe', 'keyboard');
    await current('class', 'Classe');
    assert.equal(await item('species').getAttribute('data-status'), 'complete');
    await screenshot(page, 'wizard-progress-classe-360', { viewportOnly: true });
    await item('species').getByRole('button', { name: /^Specie/u }).press('Enter');
    await assertFocus(stepTitle(page, 'Specie'));
    await current('species', 'Specie');
    const saved = await action(page, 'PUT', draftPath, 200, () => button(page, 'Salva bozza').click());
    assert.equal(saved.wizardStep, 'species');
    assert.ok(saved.wizardReached.includes('class'));
    assert.ok(saved.wizardReached.includes('level'));
    await page.reload();
    await click(button(page, new RegExp(campaignName, 'u')));
    await button(page, 'Riprendi bozza Creazione guidata').click();
    await current('species', 'Specie');
    await item('class').getByRole('button', { name: /^Classe/u }).press('Enter');
    await assertFocus(stepTitle(page, 'Classe'));
    await current('class', 'Classe');
  } finally {
    await page.close();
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
    await moveToStep(page, 'Livello', 'touch');
    await chooseLevel(page, 4, 'touch');
    await moveToStep(page, 'Classe', 'touch');
    await compareCardDetail(page, 'Lettore delle secche', 'Porta con sé le carte delle maree', '18-classe');
    await selectCard(page, 'Scandagliatore dei canali', 'touch');
    await field(page, 'Distribuisci i livelli tra più classi').check();
    await field(page, 'Modifica la classe per livello').selectOption('4');
    await selectCard(page, 'Lettore delle secche', 'touch');
    await moveToStep(page, 'Background', 'touch');
    await moveToStep(page, 'Classe', 'touch');
    await field(page, 'Modifica la classe per livello').selectOption('3');
    await selectCard(page, 'Lettore delle secche', 'touch');
    await compareCardDetail(page, 'Lettore delle secche', 'Porta con sé le carte delle maree', '18-classe-multiclasse', async dialog => {
      await dialog.getByText(/Livello di classe 2\s*·\s*Personaggio di livello 4/u).waitFor();
      await dialog.getByText('Sottoclasse al livello di classe 2.', { exact: true }).waitFor();
    });
    await moveToStep(page, 'Sottoclasse', 'touch');
    await page.getByText('Passo 4 di 13', { exact: true }).waitFor();
    const subclassStep = page.getByRole('navigation', { name: 'Tappe della creazione guidata', exact: true })
      .locator('[data-step="subclass"]');
    assert.equal(await subclassStep.getAttribute('data-status'), 'current');
    await compareCardDetail(page, 'Custode del crepuscolo', 'Il custode osserva le luci riflesse sull’acqua', '19-sottoclasse');
    await selectCard(page, 'Custode del crepuscolo', 'touch');
    const subclass = await action(page, 'PUT', draftPath, 200, () => button(page, 'Salva bozza').tap());
    assert.equal(subclass.wizardStep, 'subclass');
    assert.deepEqual(subclass.build.classes, [ref(content.sounder), ref(content.sounder), ref(content.estuaryReader), ref(content.estuaryReader)]);
    await resumeWizard(page, subclass, true);
    await stepTitle(page, 'Sottoclasse').waitFor();
    assert.equal(await choice(page, 'Custode del crepuscolo').isChecked(), true);
    await moveToStep(page, 'Livello', 'keyboard');
    await chooseLevel(page, 3, 'keyboard');
    await page.getByText(/Hai rimosso parte della progressione fino al livello 4/u).waitFor();
    await moveToStep(page, 'Background', 'keyboard');
    await page.getByText('Passo 4 di 12', { exact: true }).waitFor();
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
    for (const ability of ['Forza', 'Destrezza', 'Saggezza']) {
      for (const token of ['A', 'B', 'C']) {
        assert.equal(await originToken(page, token, ability).getAttribute('aria-pressed'), 'false');
      }
    }
    await toggleOriginToken(page, 'C', 'Forza', 'touch');
    assert.equal(await originToken(page, 'A', 'Costituzione').count(), 0);
    const partial = await action(page, 'PUT', draftPath, 200, () => button(page, 'Salva bozza').tap());
    assert.deepEqual(partial.build.originAbilityAllocation, { source: ref(content.buoyMaker), increases: { str: 1 } });
    assert.deepEqual(partial.build.originAbilityTokens, { C: 'str' });
    assert.equal(partial.evaluation.stats.values['ability.str'].value, 8);
    assert.equal(partial.evaluation.complete, false);
    await resumeWizard(page, partial, true);
    await stepTitle(page, 'Punteggi di caratteristica').waitFor();
    assert.equal(await originToken(page, 'C', 'Forza').getAttribute('aria-pressed'), 'true');
    for (const [width, height] of [[360, 800], [820, 1180], [1180, 820]]) {
      await page.setViewportSize({ width, height });
      await inspectLayout(page, `21-aumenti-parziali-${width}`, { viewportOnly: true });
    }
    await toggleOriginToken(page, 'A', 'Destrezza', 'keyboard');
    await toggleOriginToken(page, 'B', 'Destrezza', 'keyboard');
    const split = await action(page, 'PUT', draftPath, 200, () => button(page, 'Salva bozza').tap());
    assert.deepEqual(split.build.abilities.scores, standardScores);
    assert.deepEqual(split.build.originAbilityTokens, { A: 'dex', B: 'dex', C: 'str' });
    assert.equal(split.evaluation.stats.values['ability.str'].value, 9);
    assert.equal(split.evaluation.stats.values['ability.dex'].value, 16);
    const dexterity = page.getByRole('row').filter({ has: field(page, 'Base Destrezza') });
    await dexterity.getByRole('cell', { name: '16', exact: true }).waitFor();
    await dexterity.getByRole('cell', { name: '+3', exact: true }).waitFor();
    assert.equal(await originToken(page, 'C', 'Destrezza').isDisabled(), true);
    await resumeWizard(page, split, true);
    await originToken(page, 'B', 'Destrezza').waitFor();
    assert.equal(await originToken(page, 'B', 'Destrezza').getAttribute('aria-pressed'), 'true');
    await toggleOriginToken(page, 'B', 'Saggezza', 'touch');
    assert.equal(await originToken(page, 'B', 'Destrezza').getAttribute('aria-pressed'), 'false');
    await toggleOriginToken(page, 'C', 'Forza', 'touch', false);
    await toggleOriginToken(page, 'C', 'Forza', 'touch');
    const spread = await action(page, 'PUT', draftPath, 200, () => button(page, 'Salva bozza').tap());
    assert.equal(spread.evaluation.stats.values['ability.dex'].value, 15);
    assert.equal(spread.evaluation.stats.values['ability.wis'].value, 16);
    assert.deepEqual(spread.build.originAbilityTokens, { A: 'dex', B: 'wis', C: 'str' });
    await moveToStep(page, 'Competenze e lingue', 'touch');
    const course = page.getByRole('group', { name: 'Addestramento dell’estuario', exact: true });
    const duplicate = course.getByRole('checkbox', { name: 'Sondaggi', exact: true });
    assert.equal(await duplicate.count(), 0);
    await page.getByRole('listitem').getByText('Sondaggi', { exact: true }).waitFor();
    await activateLabeledChoice(course.getByRole('checkbox', { name: 'Segnali', exact: true }), 'touch');
    const training = await action(page, 'PUT', draftPath, 200, () => button(page, 'Salva bozza').tap());
    const choiceGroup = training.evaluation.choices.find(group => group.label === 'Addestramento dell’estuario');
    assert.ok(choiceGroup);
    assert.equal(choiceGroup.options.find(option => option.id === 'read-soundings')?.issues[0]?.code, 'duplicate_proficiency');
    assert.deepEqual(training.evaluation.retainedChoices[choiceGroup.id], ['read-signals']);
    await moveToStep(page, 'Equipaggiamento e acquisti', 'touch');
    const source = kitSource(page, 'Fabbricante di boe');
    const gear = source.getByRole('group', { name: 'Dotazione del fabbricante', exact: true });
    const backgroundKit = gear.getByRole('checkbox', { name: 'Corredo per le boe', exact: true });
    await gear.getByText('1 × Corredo di marea', { exact: true }).waitFor();
    await activateLabeledChoice(backgroundKit, 'touch');
    const kit = await action(page, 'PUT', draftPath, 200, () => button(page, 'Salva bozza').tap());
    assert.equal(kit.evaluation.shop.budgetCopper, 200);
    const received = shop => shop.sources.find(row => row.source.entryId === content.buoyMaker);
    assert.deepEqual(received(kit.evaluation.shop).items.map(item => [item.entry.entryId, item.quantity]), [[content.tideKit, 1]]);
    assert.equal(await kitToggle(source).getAttribute('aria-expanded'), 'true');
    await activateLabeledChoice(gear.getByRole('checkbox', { name: 'Fondo per il molo', exact: true }), 'touch');
    const money = await action(page, 'PUT', draftPath, 200, () => button(page, 'Salva bozza').tap());
    assert.equal(money.evaluation.shop.budgetCopper, 700);
    assert.deepEqual(received(money.evaluation.shop).items, []);
    await kitToggle(source).tap();
    await assertCollapsedKit(source, 'Fondo per il molo');
    await moveToStep(page, 'Background', 'keyboard');
    await selectCard(page, 'Cartografo dell’estuario', 'keyboard');
    await moveToStep(page, 'Punteggi di caratteristica', 'keyboard');
    const noIncreases = await action(page, 'PUT', draftPath, 200, () => button(page, 'Salva bozza').tap());
    assert.equal(await originToken(page, 'A', 'Forza').count(), 0);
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

export async function selectionCardsJourney({ path, dm, estuaryBuilder: actor, owner, ref }) {
  const pack = JSON.parse(await readFile(new URL('./fixtures/coast.json', import.meta.url), 'utf8'));
  const { value: installed } = await owner('/admin/catalog/install', { method: 'POST', body: pack });
  assert.equal(installed.status, 'installed', JSON.stringify(installed));
  const { value: lock } = await dm.request(`${path}/catalog/lock`);
  const nextReleases = [...lock.releaseIds, installed.releaseId];
  const setLock = (releaseIds, expectedReleaseIds) => dm.request(`${path}/catalog/lock`, {
    method: 'PUT', body: { ruleset: '2024', releaseIds, expectedReleaseIds },
  });
  await setLock(nextReleases, lock.releaseIds);
  const page = await actor.context.newPage();
  page.setDefaultTimeout(10_000);
  try {
    const coast = entryId => ({ packId: 'qa.coast', packVersion: '1.0.0', entryId, revision: 1 });
    const draft = await saveDraft(actor, path, await createDraft(actor, path, { mode: 'guided' }), {
      wizardStep: 'features',
      name: 'Guida delle quattro maree',
      build: {
        species: coast('species.costa.four-tides'), classes: [coast('class.costa.reefer')],
        background: ref(content.bankChartmaker), abilities: { method: 'standard-array', scores: standardScores }, choices: {},
      },
    });
    const draftPath = `${path}/builder/drafts/${draft.id}`;
    const evaluatePath = `${draftPath}/evaluate`;
    await resumeWizard(page, draft, true);
    await stepTitle(page, 'Privilegi di classe').waitFor();
    const style = page.getByRole('group', { name: 'Stile di combattimento', exact: true });
    assert.equal(await choice(style, 'Passo di rupe').isDisabled(), true);
    const tideStyle = choice(style, 'Passo di marea');
    const foamStyle = choice(style, 'Passo di schiuma');
    const tideDetails = button(style, 'Dettagli di Passo di marea');
    await tideDetails.tap();
    const styleDetails = page.getByRole('dialog', { name: 'Passo di marea', exact: true });
    await styleDetails.getByText('Mantieni l’equilibrio sui moli quando sale la marea.', { exact: true }).waitFor();
    await button(styleDetails, 'Chiudi').tap();
    await assertFocus(tideDetails);
    await assertCardSelection(tideStyle, 'Selezionata', false);
    await action(page, 'POST', evaluatePath, 200, () => activateLabeledChoice(tideStyle, 'touch'));
    await assertCardSelection(tideStyle, 'Selezionata', true);
    await action(page, 'POST', evaluatePath, 200, () => activateLabeledChoice(foamStyle, 'keyboard'));
    await assertCardSelection(foamStyle, 'Selezionata', true);
    await assertCardSelection(tideStyle, 'Selezionata', false);

    await moveToStep(page, 'Competenze e lingue', 'touch');
    const group = name => page.getByRole('group', { name, exact: true });
    const standard = group('Lingue standard');
    const explorer = group('Lingue di Esploratore Esperto');
    const checkbox = (scope, name) => scope.getByRole('checkbox', { name, exact: true });
    const toggle = control => action(page, 'POST', evaluatePath, 200, () => activateLabeledChoice(control, 'touch'));
    const cant = 'Gergo delle lanterne';
    const island = 'Parlata delle isole';
    const brine = 'Parlata del sale';
    const reef = 'Parlata della scogliera';
    const shoal = 'Parlata delle secche';
    const silt = 'Parlata del limo';
    await page.getByRole('listitem').getByText(cant, { exact: true }).waitFor();
    assert.equal(await checkbox(standard, cant).count() + await checkbox(explorer, cant).count(), 0);
    assert.equal(await checkbox(standard, silt).count(), 0, 'Il limo è disponibile solo a Esploratore Esperto');
    await toggle(checkbox(standard, island));
    await checkbox(explorer, island).waitFor({ state: 'detached' });
    await toggle(checkbox(standard, brine));
    await checkbox(explorer, brine).waitFor({ state: 'detached' });
    await assertCardSelection(checkbox(standard, island), 'Selezionata', true);
    assert.equal(await checkbox(standard, reef).locator('xpath=ancestor::label[1]').isVisible(), true, 'Una lingua standard idonea resta visibile a gruppo completo');
    assert.equal(await checkbox(standard, reef).isDisabled(), true);
    await toggle(checkbox(standard, island));
    await checkbox(explorer, island).waitFor();
    await toggle(checkbox(standard, reef));
    await checkbox(explorer, reef).waitFor({ state: 'detached' });
    await toggle(checkbox(explorer, island));
    await checkbox(standard, island).waitFor({ state: 'detached' });
    await toggle(checkbox(explorer, silt));
    assert.equal(await checkbox(explorer, shoal).locator('xpath=ancestor::label[1]').isVisible(), true, 'Le alternative di Esploratore Esperto restano visibili a gruppo completo');
    assert.equal(await checkbox(explorer, shoal).isDisabled(), true);
    await toggle(checkbox(explorer, island));
    await checkbox(standard, island).waitFor();
    assert.equal(await checkbox(explorer, shoal).isEnabled(), true);
    await toggle(checkbox(explorer, island));
    await checkbox(standard, island).waitFor({ state: 'detached' });

    const training = group('Addestramento costiero');
    await checkbox(training, 'Sondaggi').waitFor();
    assert.equal(await checkbox(training, 'Nodi').count(), 0, 'La competenza automatica è esclusa dalle scelte');
    const expertise = group('Maestria nelle abilità');
    await checkbox(expertise, 'Segnali').waitFor();
    assert.equal(await checkbox(expertise, 'Sondaggi').count(), 0, 'La Maestria richiede la competenza');
    await toggle(checkbox(expertise, 'Segnali'));
    await assertCardSelection(checkbox(expertise, 'Segnali'), 'Selezionata', true);

    await inspectLayout(page, 'competenze-card-lingue-tablet', { anchor: standard, viewportOnly: true });
    const stored = await action(page, 'PUT', draftPath, 200, () => button(page, 'Salva bozza').tap());
    const languageKeys = stored.evaluation.stats.proficiencies.filter(row => row.key.startsWith('language.costa.')).map(row => row.key).sort();
    assert.deepEqual(languageKeys, ['brine', 'cant', 'island', 'reef', 'silt'].map(id => `language.costa.${id}`));
    const mastered = stored.evaluation.stats.proficiencies.find(row => row.key === 'skill.leggio2024.signals');
    assert.deepEqual(mastered?.expertiseSources, [coast('feature.costa.coastal-explorer')]);
    const standardChoice = stored.evaluation.choices.find(group => group.label === 'Lingue standard');
    assert.ok(standardChoice);
    const { value: duplicate } = await actor.request(evaluatePath, {
      method: 'POST', body: {
        revision: stored.revision, targetLevel: stored.targetLevel, name: stored.name,
        build: { ...stored.build, choices: { ...stored.build.choices, [standardChoice.id]: ['island', 'brine'] } },
      },
    });
    assert.ok(duplicate.evaluation.issues.some(issue => issue.code === 'duplicate_proficiency'));
    assert.notEqual(duplicate.evaluation.stats.proficiencies.find(row => row.key === 'language.costa.island')?.sources.length, 2);
    await resumeWizard(page, stored, true);
    for (const [scope, selected] of [[standard, [brine, reef]], [explorer, [island, silt]]]) {
      for (const name of selected) assert.equal(await checkbox(scope, name).isChecked(), true);
    }
    assert.equal(await checkbox(expertise, 'Segnali').isChecked(), true);
    await desktopWeaponPreview(actor, stored);

    await moveToStep(page, 'Opzioni', 'touch');
    await page.setViewportSize({ width: 360, height: 800 });
    const season = page.getByRole('group', { name: 'Stagione del passo fatato', exact: true });
    for (const [index, [name, phrase]] of [
      ['Primavera', 'Una fioritura accompagna il passaggio.'],
      ['Estate', 'Un bagliore caldo accompagna il passaggio.'],
      ['Autunno', 'Una foglia rossa accompagna il passaggio.'],
      ['Inverno', 'Una brina sottile accompagna il passaggio.'],
    ].entries()) {
      const description = button(season, `Dettagli di ${name}`);
      await description.scrollIntoViewIfNeeded();
      const location = await page.evaluate(() => window.scrollY);
      await actionModes[index % 2 ? 'keyboard' : 'touch'](description);
      const overlay = page.getByRole('dialog', { name, exact: true });
      await overlay.getByText(phrase, { exact: true }).waitFor();
      if (index === 0) await inspectLayout(page, 'passo-fatato-primavera-mobile', { viewportOnly: true, preserveScroll: true });
      await page.keyboard.press('Escape');
      await overlay.waitFor({ state: 'hidden' });
      await assertFocus(description);
      assert.equal(await page.evaluate(() => window.scrollY), location);
      assert.equal(await season.getByRole('radio', { checked: true }).count(), 0);
    }
    await action(page, 'POST', evaluatePath, 200, () => activateLabeledChoice(choice(season, 'Estate'), 'touch'));
    await assertCardSelection(choice(season, 'Estate'), 'Selezionata', true);

    const mastery = page.getByRole('group', { name: 'Maestria delle armi', exact: true });
    assert.equal(await mastery.getByText('Arco da rupe', { exact: true }).count(), 0);
    await button(mastery, 'Dettagli di Bastone della diga').tap();
    const illustratedWeapon = page.getByRole('dialog', { name: 'Bastone della diga', exact: true });
    const art = illustratedWeapon.locator('.weapon-art img');
    await art.waitFor();
    assert.ok(await art.evaluate(async image => {
      await image.decode();
      return image.src.startsWith('blob:') && image.naturalWidth === 320;
    }), 'Illustrazione della voce autorizzata');
    await button(illustratedWeapon, 'Chiudi').tap();
    const weapon = mastery.getByRole('checkbox', { name: 'Lancia da rete', exact: true })
      .or(choice(mastery, 'Lancia da rete'));
    const weaponDetails = button(mastery, 'Dettagli di Lancia da rete');
    await weaponDetails.tap();
    const weaponDialog = page.getByRole('dialog', { name: 'Lancia da rete', exact: true });
    for (const text of ['Galleggiante', 'Sospinta']) await weaponDialog.getByText(text, { exact: false }).first().waitFor();
    await weaponDialog.locator('.weapon-art > span').waitFor();
    await inspectLayout(page, 'maestria-arma-mobile', { viewportOnly: true, preserveScroll: true });
    await button(weaponDialog, 'Chiudi').tap();
    await assertFocus(weaponDetails);
    await assertCardSelection(weapon, 'Selezionata', false);
    const picked = await action(page, 'POST', evaluatePath, 200, () => activateLabeledChoice(weapon, 'touch'));
    await assertCardSelection(weapon, 'Selezionata', true);
    assert.deepEqual(picked.evaluation.stats.weaponMasteries.map(mastered => mastered.entry.entryId), ['weapon.costa.net-spear']);
    await revokeWeaponBeforeSnapshot(actor, stored, path, installed.releaseId, nextReleases, setLock);
  } catch (error) {
    await screenshot(page, 'errore-card-selezione').catch(() => {});
    throw error;
  } finally {
    await page.close();
    await setLock(lock.releaseIds, nextReleases);
  }
}

async function inspectOptionsBeforeSnapshot(actor, draft, inspect) {
  const context = await actor.context.browser().newContext({
    baseURL: origin, storageState: await actor.context.storageState(), viewport: { width: 1180, height: 900 },
  });
  const page = await context.newPage();
  page.setDefaultTimeout(10_000);
  const releaseHandshake = Promise.withResolvers();
  const releaseCatalog = Promise.withResolvers();
  const isInitialHandshake = url => url.pathname === '/socket.io/'
    && url.searchParams.get('transport') === 'polling' && !url.searchParams.has('sid');
  const isClassCatalog = url => url.pathname.endsWith('/builder/catalog') && url.searchParams.get('kind') === 'class';
  let closing = false;
  const hold = (match, gate) => page.route(match, async route => {
    await gate.promise;
    if (!closing) await route.continue().catch(() => {});
  });
  await hold(isInitialHandshake, releaseHandshake);
  await hold(isClassCatalog, releaseCatalog);
  try {
    await Promise.all([
      page.waitForRequest(request => isInitialHandshake(new URL(request.url()))),
      page.waitForRequest(request => isClassCatalog(new URL(request.url()))),
      resumeWizard(page, draft),
    ]);
    await moveToStep(page, 'Opzioni');
    await page.evaluate(() => document.fonts.ready);
    await inspect(page, () => releaseHandshake.resolve(), async () => {
      const received = page.waitForResponse(response => isClassCatalog(new URL(response.url())));
      releaseCatalog.resolve();
      const response = await received;
      assert.equal(response.status(), 200);
      assert.equal(await response.finished(), null);
    });
  } finally {
    closing = true;
    releaseHandshake.resolve();
    releaseCatalog.resolve();
    await context.close();
  }
}

async function desktopWeaponPreview(actor, draft) {
  await inspectOptionsBeforeSnapshot(actor, draft, async (page, releaseHandshake, finishCatalog) => {
    const option = page.locator('.step-option').filter({ hasText: 'Lancia da rete' });
    // Keep the first campaign snapshot pending until the player is already inspecting a card.
    await option.scrollIntoViewIfNeeded();
    await page.evaluate(() => window.scrollTo(0, Math.min(120, document.documentElement.scrollHeight - window.innerHeight)));
    await option.hover({ position: { x: 16, y: 16 } });
    // Completing a catalog read during hover must preserve the option's detail control.
    const details = await button(option, 'Dettagli di Lancia da rete').elementHandle();
    try {
      await finishCatalog();
      await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
      assert.equal(await details.evaluate(el => el.isConnected), true, 'La lettura del catalogo lascia montato il controllo');
    } finally {
      await details.dispose();
    }
    const tooltip = page.getByRole('tooltip').filter({ hasText: 'Maestria · Sospinta' });
    await tooltip.getByText(/Il colpo spinge il bersaglio verso il mare/u).waitFor();
    await tooltip.getByText('Galleggiante', { exact: false }).waitFor();
    await tooltip.locator('.weapon-art > span').waitFor();
    assert.equal(await option.locator('input').isChecked(), false);
    await screenshot(page, 'maestria-arma-anteprima-desktop', { viewportOnly: true, preserveScroll: true });

    const pointer = await option.evaluate(el => {
      const { x, y } = el.getBoundingClientRect();
      return { x: x + 17, y: y + 17 };
    });
    const view = () => option.evaluate((el, point) => ({
      scroll: window.scrollY,
      hoveredCard: el.contains(document.elementFromPoint(point.x, point.y)),
      selection: el.querySelector('input').checked,
    }), pointer);
    const before = await view();
    assert.ok(before.scroll > 0 && before.hoveredCard, 'La scelta è già in consultazione con pagina scorsa');
    await page.getByText('Collegamento alla diretta…', { exact: true }).waitFor({ state: 'attached' });
    releaseHandshake();
    await page.getByText('Diretta sincronizzata', { exact: true }).waitFor({ state: 'attached' });
    await option.waitFor();
    const after = await view();
    await screenshot(page, 'maestria-dopo-sincronizzazione-desktop', { viewportOnly: true, preserveScroll: true });
    assert.deepEqual(after, before, 'La prima sincronizzazione mantiene posizione, carta puntata e scelta');
    await tooltip.getByText(/Il colpo spinge il bersaglio verso il mare/u).waitFor();
    await page.keyboard.press('Escape');
    await tooltip.waitFor({ state: 'hidden' });
  });
}

async function revokeWeaponBeforeSnapshot(actor, draft, path, releaseId, releaseIds, setLock) {
  const reduced = releaseIds.filter(release => release !== releaseId);
  const description = 'Il colpo spinge il bersaglio verso il mare.';
  await inspectOptionsBeforeSnapshot(actor, draft, async (page, releaseHandshake, finishCatalog) => {
    await finishCatalog();
    const option = page.locator('.step-option').filter({ hasText: 'Lancia da rete' });
    const details = button(option, 'Dettagli di Lancia da rete');
    const tooltip = page.getByRole('tooltip').filter({ hasText: description });
    const dialog = page.getByRole('dialog', { name: 'Lancia da rete', exact: true });
    await option.hover({ position: { x: 16, y: 16 } });
    await tooltip.waitFor();
    await details.click();
    await dialog.getByText(description, { exact: true }).waitFor();
    await setLock(reduced, releaseIds);
    try {
      await actor.request(`${path}/catalog/entries/weapon.costa.net-spear?releaseId=${releaseId}&revision=1`, { status: 404 });
      assert.equal(await dialog.isVisible(), true, 'La nuova autorizzazione non è ancora arrivata al browser');
      releaseHandshake();
      await page.getByText('Diretta sincronizzata', { exact: true }).waitFor({ state: 'attached' });
      await dialog.waitFor({ state: 'hidden' });
      await stepTitle(page, 'Opzioni').waitFor();
      await option.waitFor({ state: 'detached' });
      assert.equal(await tooltip.count(), 0);
      assert.equal(await page.getByText(description, { exact: true }).count(), 0);
      await screenshot(page, 'maestria-revocata-prima-sincronizzazione', { viewportOnly: true, preserveScroll: true });
    } finally {
      await setLock(releaseIds, reduced);
    }
  });
}

async function desktopOriginOverlay(actor, draft) {
  const context = await actor.context.browser().newContext({
    baseURL: origin, storageState: await actor.context.storageState(), viewport: { width: 1920, height: 1080 },
  });
  const page = await context.newPage();
  page.setDefaultTimeout(10_000);
  try {
    await resumeWizard(page, draft);
    const details = button(page, 'Dettagli di Gente dei fari');
    await details.scrollIntoViewIfNeeded();
    const grid = page.locator('.choice-index-grid').first();
    const desktopGrid = await grid.boundingBox();
    assert.ok(desktopGrid.width >= 1920 * 0.85, 'La griglia occupa la larghezza utile');
    assert.ok(desktopGrid.x > 0 && desktopGrid.x < 1920 * 0.09, 'Il margine non limita il Builder a 74 rem');
    const before = await choiceGridState(page);
    const tooltip = page.getByRole('tooltip').filter({ hasText: 'I suoi fari segnalano la via verso l’isola.' });
    const dialog = page.getByRole('dialog', { name: 'Gente dei fari', exact: true });
    const option = choice(page, 'Gente dei fari');
    await page.locator('.choice-card').filter({ has: option }).hover({ position: { x: 16, y: 16 } });
    await tooltip.waitFor();
    assert.equal(await dialog.count(), 0);
    assert.deepEqual(await choiceGridState(page), before);
    const bounds = await tooltip.boundingBox();
    assert.ok(bounds.x >= 0 && bounds.y >= 0 && bounds.x + bounds.width <= 1920 && bounds.y + bounds.height <= 1080);
    assert.equal(await tooltip.evaluate(el => {
      const { x, y, width, height } = el.getBoundingClientRect();
      return el.contains(document.elementFromPoint(x + width / 2, y + height / 2));
    }), false, 'L’anteprima lascia passare il puntatore ai contenuti sottostanti');
    await inspectLayout(page, 'specie-anteprima-hover-desktop', { viewportOnly: true, preserveScroll: true });
    await page.keyboard.press('Escape');
    await tooltip.waitFor({ state: 'hidden' });
    await page.mouse.move(0, 0);
    await page.keyboard.press('Tab');
    await option.focus();
    await tooltip.waitFor();
    await page.evaluate(() => {
      document.addEventListener('animationstart', event => {
        if (event.target instanceof HTMLDialogElement) window.builderTestDialogAnimation = event.animationName;
      }, { capture: true });
    });
    await details.press('Enter');
    await page.waitForFunction(() => Boolean(window.builderTestDialogAnimation));
    await dialog.waitFor();
    await tooltip.waitFor({ state: 'hidden' });
    await page.keyboard.press('Escape');
    await dialog.waitFor({ state: 'hidden' });
    await assertFocus(details);
    assert.deepEqual(await choiceGridState(page), before);

    await page.emulateMedia({ reducedMotion: 'reduce' });
    await details.press('Enter');
    await dialog.waitFor();
    assert.ok(await dialog.evaluate(el => el.getAnimations().every(animation => {
      const duration = animation.effect?.getTiming().duration;
      return typeof duration === 'number' && duration <= 1;
    })), 'Il movimento ridotto elimina la transizione del dialog');
    await button(dialog, 'Chiudi').click();
    await dialog.waitFor({ state: 'hidden' });
    await assertFocus(details);

    await page.setViewportSize({ width: 2560, height: 1440 });
    const zoomedOut = await grid.boundingBox();
    assert.ok(zoomedOut.width > desktopGrid.width + 480, 'La griglia si amplia a zoom ridotto');
    assert.ok(zoomedOut.x > 0 && zoomedOut.x < 2560 * 0.09, 'Il gutter rimane proporzionato');
    await inspectLayout(page, 'specie-desktop-zoom-ridotto', { viewportOnly: true });
  } finally {
    await context.close();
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
  const portraits = page.locator('.choice-card img');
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
    const descriptions = await illustratedChoice.evaluate(input => input.getAttribute('aria-describedby').split(' ')
      .map(id => document.getElementById(id)?.textContent.trim()));
    assert.ok(descriptions.includes('Synthetic Bank · 2024'), 'Il nome del manuale descrive la scelta');
    assert.deepEqual(await speciesChoices.getByRole('heading', { level: 3 }).allTextContents(), [
      'Synthetic Handbook 2024 · 2024', 'Synthetic Atlas · 2024', 'Synthetic Bank · 2024',
    ]);
    await placeholder.waitFor();

    await portraits.nth(1).waitFor();
    assert.equal(await portraits.count(), 2);
    await portraits.evaluateAll(async images => {
      await Promise.all(images.map(image => image.decode()));
      window.builderTestPortraits = images.map(image => ({
        image, src: image.src, width: image.offsetWidth, height: image.offsetHeight,
      }));
    });
    const requestsAfterLoad = [];
    const watchThumbnail = request => {
      if (new URL(request.url()).pathname.endsWith('/thumbnail')) requestsAfterLoad.push(new URL(request.url()).pathname);
    };
    page.on('request', watchThumbnail);
    const samePortraits = async () => {
      assert.deepEqual(await portraits.evaluateAll(images => images.map((image, index) => {
        const before = window.builderTestPortraits[index];
        return image === before.image && image.src === before.src
          && image.offsetWidth === before.width && image.offsetHeight === before.height;
      })), [true, true], 'Gli stessi due ritratti restano decodificati, senza cambio di URL o misura');
      assert.deepEqual(requestsAfterLoad, [], 'Cache HTTP disabilitata da Playwright, nessuna nuova richiesta');
    };
    try {
      for (const name of ['Gente delle fiaccole', 'Gente dei fari']) {
        await action(page, 'POST', `${path}/builder/drafts/${created.id}/evaluate`, 200, async () => {
          await selectCard(page, name, 'touch');
          await samePortraits();
        });
        await page.getByText('Aggiornamento delle scelte…', { exact: true }).waitFor({ state: 'hidden' });
        await samePortraits();
      }
    } finally {
      page.off('request', watchThumbnail);
    }

    await compareCardDetail(page, 'Gente delle fiaccole', /Ogni viaggiatore accende una fiaccola/u, '17-specie-illustrata');
    await desktopOriginOverlay(actor, created);
    await button(page, 'Dettagli di Gente delle fiaccole').tap();
    const description = page.getByRole('dialog', { name: 'Gente delle fiaccole', exact: true });
    await description.getByText(/Ogni viaggiatore accende una fiaccola/u).waitFor();

    await lock(restrictedLock, releaseIds);
    try {
      const unavailable = await actor.context.request.get(`/api/v1${thumbnailURL}`);
      assert.equal(unavailable.status(), 404);
      await description.waitFor({ state: 'hidden' });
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
    await heading(page, legacy.name).waitFor();
    assert.equal(await heading(page, 'I tuoi personaggi').count(), 0, 'Scheda apre la trascrizione attiva');
    await sheetTab(page, 'Inventario').click();
    await page.getByText('Fibbia delle secche', { exact: true }).waitFor();
    await page.getByRole('region', { name: 'Equipaggiamento', exact: true }).getByText('Corredo di marea', { exact: true }).waitFor();
    await inspectLayout(page, '06-scheda-trascritta-desktop');
    return sheet;
  } catch (error) {
    await screenshot(page, 'errore-trascrizione').catch(() => {});
    throw error;
  } finally {
    await page.close();
  }
}

export async function publishDefinition(dm, characterName, itemName, inventoryPath) {
  const page = await dm.context.newPage();
  try {
    page.setDefaultTimeout(10_000);
    await characterPage(page);
    await openSheet(page, characterName);
    await sheetTab(page, 'Inventario').click();
    await page.getByRole('region', {name:'Equipaggiamento'}).getByRole('button').filter({hasText:itemName}).click();
    const dialog = page.getByRole('dialog');
    await dialog.getByText('Gestione del Dungeon Master', { exact: true }).click();
    await button(dialog, 'Salva definizione').click();
    await button(dialog, 'Verifica operazione').click();
    const definition = await action(page, 'POST', inventoryPath, 200,
      () => button(dialog, 'Conferma').click());
    await dialog.waitFor({ state: 'hidden' });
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
  await activateLabeledChoice(page.getByRole('checkbox', { name: 'Segnale nella bruma' }), 'keyboard');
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
    { width: 1180, height: 820, label: 'tablet-orizzontale' },
    { width: 360, height: 800, label: 'mobile' },
    { width: 320, height: 568, label: 'mobile-stretto' },
  ];
  const expectedTabs = ['Generale', 'Risorse', 'Magia', 'Inventario', 'Profilo'];
  for (const { width, height, label } of sizes) {
    for (const [actor, name, kind] of [[player, 'Edda del Porto', 'guidata'], [transcriber, legacy.name, 'trascritta']]) {
      const context = await browser.newContext({ baseURL: origin, viewport: { width, height }, hasTouch: true, isMobile: true });
      try {
        await api(context)('/auth/login', { method: 'POST', body: { username: actor.username, password } });
        const page = await context.newPage();
        page.setDefaultTimeout(10_000);
        await characterPage(page, true);
        await heading(page, name).waitFor();
        assert.equal(await heading(page, 'I tuoi personaggi').count(), 0);
        const tabs = sheetTabs(page).getByRole('tab');
        assert.deepEqual((await tabs.allTextContents()).map(text => text.trim()), expectedTabs);
        for (const control of await tabs.all()) {
          const bounds = await control.boundingBox();
          assert.ok(bounds && bounds.width >= 44 && bounds.height >= 44, 'I sottotab sono raggiungibili al tocco');
        }
        await sheetTab(page, 'Generale').press('ArrowRight');
        await assertFocus(sheetTab(page, 'Risorse'));
        assert.equal(await sheetTab(page, 'Risorse').getAttribute('aria-selected'), 'true');
        await sheetTab(page, 'Risorse').press('End');
        await assertFocus(sheetTab(page, 'Profilo'));
        await sheetTab(page, 'Profilo').press('Home');
        await assertFocus(sheetTab(page, 'Generale'));
        if (kind === 'trascritta') {
          await sheetTab(page, 'Inventario').tap();
          await page.getByText('Fibbia delle secche', { exact: true }).waitFor();
          await sheetTab(page, 'Generale').tap();
        }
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
    assert.equal(await button(wizardNav(page), 'Avanti').isDisabled(), true);
    await stepTitle(page, 'Specie').waitFor();
    assert.equal(await button(page, 'Salva bozza').isEnabled(), true);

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
    await moveToStep(page, lineageStep);
    await lineage.waitFor();
    await moveToStep(page, 'Specie');
    await page.getByText('Aggiornamento delle scelte…', { exact: true }).waitFor({ state: 'hidden' });
    // Visiting the conditional lineage step adds unsaved navigation progress.
    assert.equal(await button(page, 'Salva bozza').isEnabled(), true);

    await moveToStep(page, 'Livello');
    const levelPreview = holdPreview();
    await chooseLevel(page, 2);
    assert.equal(await levelPreview.ready.promise, 200);
    const levelPending = page.getByText('Aggiornamento delle scelte…', { exact: true });
    await levelPending.waitFor();
    await moveToStep(page, lineageStep);
    await releasePreview(levelPreview);
    await levelPending.waitFor({ state: 'hidden' });
    await moveToStep(page, 'Specie');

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
      await action(page, 'GET', draftPath, 200, () => changeLock(reduced, lock.releaseIds), { readBody: false });
      await releasePreview(oldCatalog);
      await saltCard.waitFor();
      assert.equal(await lineage.count(), 0);
    } finally {
      const { value: current } = await dm.request(lockPath);
      if (current.releaseIds.length !== lock.releaseIds.length) {
        await action(page, 'GET', draftPath, 200, () => changeLock(lock.releaseIds, current.releaseIds), { readBody: false });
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
    await moveToStep(page, lineageStep);
    await lineage.waitFor();

    await moveToStep(page, 'Classe');
    await selectCard(page, 'Ricamatrice di inchiostro');
    await moveToStep(page, 'Equipaggiamento e acquisti');
    const beforeProfile = holdPreview();
    await selectCard(page, 'Fondo per il viaggio');
    assert.equal(await beforeProfile.ready.promise, 200);
    await moveToStep(page, 'Identità e profilo');
    await name.fill('Profilo durante l’anteprima');
    assert.equal(await name.inputValue(), 'Profilo durante l’anteprima');
    assert.equal(await button(page, 'Attiva personaggio').isDisabled(), true);
    await releasePreview(beforeProfile);

    const revealPath = `${path}/catalog/entries/${content.secretGlass}/revelations/${challenger.id}?releaseId=${releases['qa.atlas']}`;
    const secretName = 'Lente della carta segreta';
    const secretDetail = page.getByText('Mostra una seconda carta.', { exact: true });
    await action(page, 'GET', draftPath, 200, () => dm.request(revealPath, { method: 'PUT', body: {}, status: 204 }), { readBody: false });
    await moveToStep(page, 'Equipaggiamento e acquisti');
    await field(page, 'Cerca nel catalogo').fill(secretName);
    await button(page, `Dettagli di ${secretName}`).click();
    await secretDetail.waitFor();
    const beforeConceal = holdPreview();
    await button(page, `Aggiungi ${secretName}`).click();
    assert.equal(await beforeConceal.ready.promise, 200);
    await action(page, 'GET', draftPath, 200, () => dm.request(revealPath, { method: 'DELETE', status: 204 }), { readBody: false });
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
