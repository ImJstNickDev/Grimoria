import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { mkdir } from 'node:fs/promises';
import { join } from 'node:path';
import { api, campaignName, content, password, readSheet, standardScores } from './support.mjs';

const origin = process.env.GRIMORIA_PUBLIC_ORIGIN;
const artifacts = process.env.GRIMORIA_BUILDER_ARTIFACTS;
const button = (parent, name) => parent.getByRole('button', { name, exact: typeof name === 'string' });
const heading = (page, name) => page.getByRole('heading', { name, exact: typeof name === 'string' });
const field = (page, name) => page.getByLabel(name, { exact: typeof name === 'string' });

async function click(locator, touch = false) {
  if (touch) await locator.tap();
  else await locator.click();
}

async function characterPage(page, touch = false) {
  await page.goto('/');
  await click(button(page, new RegExp(campaignName, 'u')), touch);
  const nav = page.getByRole('navigation', { name: 'Navigazione campagna' });
  await click(button(nav, 'Personaggi'), touch);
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

async function screenshot(page, label) {
  if (!artifacts) return;
  await mkdir(artifacts, { recursive: true });
  await page.evaluate(() => window.scrollTo(0, 0));
  await page.screenshot({ path: join(artifacts, `${label}.png`), fullPage: true, animations: 'disabled' });
}

async function inspectLayout(page, label) {
  await page.evaluate(() => document.fonts.ready);
  const geometry = await page.evaluate(() => ({
    viewport: document.documentElement.clientWidth,
    content: document.documentElement.scrollWidth,
    controls: [...document.querySelectorAll('main button, main select, main input, main textarea')]
      .filter(el => el.getClientRects().length && !el.closest('nav.campaign-navigation'))
      .flatMap(el => {
        const { left, right } = el.getBoundingClientRect();
        return left < -1 || right > document.documentElement.clientWidth + 1
          ? [{ label: el.textContent.trim() || el.id || el.tagName, left, right }] : [];
      }),
  }));
  await screenshot(page, label);
  assert.equal(geometry.viewport, page.viewportSize()?.width, `${label}: larghezza effettiva`);
  assert.ok(geometry.content <= geometry.viewport + 1, `${label}: ${JSON.stringify(geometry)}`);
  assert.deepEqual(geometry.controls, [], `${label}: controlli fuori schermo`);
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
    const created = await action(page, 'POST', `${path}/builder/drafts`, 201,
      () => button(page, 'Creazione guidata').click());
    await heading(page, 'Creazione guidata').waitFor();
    const name = 'Edda del Porto';
    await field(page, 'Nome del personaggio').fill(name);
    await field(page, 'Specie').selectOption({ label: 'Gente di sale · Synthetic Handbook 2024' });
    await field(page, 'Background').selectOption({ label: 'Cartografo di nebbia · Synthetic Handbook 2024' });
    const classes = field(page, 'Classe al livello 1');
    assert.equal(await classes.locator('option').filter({ hasText: 'Guardiano della Riva Antica' }).count(), 0);
    await classes.selectOption({ label: 'Lanternaio della bruma · Synthetic 5e Supplement' });
    await field(page, 'Metodo per i punteggi').selectOption('point-buy');
    await field(page, 'Forza').selectOption('15');
    await page.getByText(/Punti rimasti\s+18\s+\/\s+27/u).waitFor();
    await field(page, 'Metodo per i punteggi').selectOption('standard-array');
    const labels = { str: 'Forza', dex: 'Destrezza', con: 'Costituzione', int: 'Intelligenza', wis: 'Saggezza', cha: 'Carisma' };
    for (const [ability, score] of Object.entries(standardScores)) {
      await field(page, labels[ability]).selectOption(String(score));
    }
    await page.getByRole('checkbox', { name: 'Sondaggi' }).check();
    await page.getByRole('checkbox', { name: 'Segnali' }).check();
    await page.getByRole('checkbox', { name: 'Stoppino tiepido' }).check();
    assert.equal(await page.getByRole('checkbox', { name: 'Nodi' }).isDisabled(), true);
    const saved = await action(page, 'PUT', `${path}/builder/drafts/${created.id}`, 200,
      () => button(page, 'Salva bozza').click());
    assert.equal(saved.evaluation.complete, true, JSON.stringify(saved.evaluation.issues));
    assert.deepEqual(saved.build.abilities, { method: 'standard-array', scores: standardScores });
    assert.equal(saved.evaluation.stats.values['armor.class'].value, 12);
    assert.equal(saved.evaluation.stats.values['movement.walk'].value, 30);
    const embers = saved.evaluation.stats.resources.find(resource => resource.entry?.entryId === content.embers);
    assert.equal(embers?.maximum, 2);
    const equipmentName = page.getByRole('group', { name: 'Equipaggiamento iniziale' }).getByText('Corredo di marea', { exact: true });
    await equipmentName.waitFor();
    await inspectLayout(page, '01-creazione-guidata-desktop');

    // The production UI must recover the saved choices from a new document.
    await characterPage(page);
    const draftRow = page.getByRole('listitem').filter({ has: page.getByText(name, { exact: true }) });
    await button(draftRow, /Riprendi|Apri/u).click();
    await heading(page, 'Creazione guidata').waitFor();
    assert.equal(await field(page, 'Nome del personaggio').inputValue(), name);
    assert.equal(await field(page, 'Saggezza').inputValue(), '15');
    assert.equal(await page.getByRole('checkbox', { name: 'Sondaggi' }).isChecked(), true);
    assert.equal(await page.getByRole('checkbox', { name: 'Segnali' }).isChecked(), true);
    await equipmentName.waitFor();
    for (const [label, width, height] of [['tablet', 820, 1180], ['mobile', 360, 800]]) {
      await page.setViewportSize({ width, height });
      await inspectLayout(page, `01-creazione-guidata-${label}`);
    }
    await page.setViewportSize({ width: 1440, height: 900 });

    const sheet = await action(page, 'POST', `${path}/builder/drafts/${created.id}/activate`, 201,
      () => button(page, 'Attiva personaggio').click());
    await heading(page, name).waitFor();
    assert.equal(sheet.status, 'active');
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
