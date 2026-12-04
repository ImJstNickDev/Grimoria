import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { mkdir, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { evidence, origin, playwright, readBaseline, signIn } from './checkpoint-fixture.mjs';

assert.equal(process.env.GRIMORIA_QA_DISPOSABLE, '1', 'Run on a disposable migrated fixture clone');
const fixture = await readBaseline();
const chapter = fixture.path;
const character = fixture.sheets.transcribed.id;
const peer = fixture.sheets.guided.id;
const hpPath = chapter + '/characters/' + character + '/hp';
const inspirationPath = id => chapter + '/characters/' + id + '/runtime';
const output = join(evidence, 'dialogs');
const browser = await playwright.chromium.launch({ executablePath: process.env.GRIMORIA_QA_CHROMIUM });
const screens = [];
const checks = [];
const errors = [];

async function actor(kind, viewport, theme, density, touch = false) {
  const context = await browser.newContext({ baseURL: origin, viewport, hasTouch: touch, isMobile: touch, locale: 'it-IT', serviceWorkers: 'block' });
  await context.addInitScript(theme => localStorage.setItem('grimoria.theme', theme), theme);
  const api = await signIn(context, fixture.actors[kind]);
  await api('/settings/me', { method: 'PUT', body: { density } });
  const page = await context.newPage();
  page.setDefaultTimeout(13_000);
  page.on('pageerror', error => errors.push(error.message));
  return { api, page, viewport, theme, density };
}

async function values(actor, path = hpPath) {
  return (await actor.api(path)).value;
}

async function mutate(actor, path, operation) {
  const view = await values(actor, path);
  const body = {
    protocolVersion: 1, commandId: randomUUID(), expectedRevision: view.revision,
    expectedSessionId: view.sessionId, expectedMembershipEpoch: view.membershipEpoch, operation,
  };
  return (await actor.api(path, { method: 'POST', body })).value;
}

async function enter(actor, isDm = false) {
  const page = actor.page;
  await page.goto('/');
  await page.getByRole('button', { name: fixture.campaignName, exact: false }).click();
  if (isDm) {
    await page.getByRole('navigation', { name: 'Navigazione campagna' })
      .getByRole('button', { name: 'Personaggi', exact: true }).click();
    await page.getByRole('button', { name: 'Apri scheda di ' + fixture.sheets.transcribed.name, exact: true }).click();
  }
  await page.getByRole('tablist', { name: 'Sezioni della scheda' }).waitFor();
}

function dialog(page) {
  return page.getByRole('dialog');
}

async function openHealth(page) {
  await page.getByRole('button', { name: /^Punti ferita\. /u }).click();
  await page.getByRole('dialog', { name: 'Punti ferita', exact: true }).waitFor();
}

function button(area, name) {
  return area.getByRole('button', { name, exact: true });
}

async function digits(area, amount) {
  for (const digit of String(amount)) await button(area, digit).click();
}

async function waitReady(target) {
  await target.page().waitForFunction(element => !element.disabled, await target.elementHandle());
}

async function capture(actor, id, lifePhase) {
  const { page, theme, density, viewport } = actor;
  const actual = await page.evaluate(async () => {
    await document.fonts.ready;
    const modal = document.querySelector('dialog[open]');
    return {
      theme: document.documentElement.dataset.theme,
      density: document.querySelector('.campaign-workspace')?.dataset.density,
      overflow: document.documentElement.scrollWidth > document.documentElement.clientWidth + 1,
      modalOverflow: modal && modal.scrollWidth > modal.clientWidth + 1,
    };
  });
  assert.equal(actual.theme, theme);
  assert.equal(actual.density, density);
  assert.equal(actual.overflow, false);
  assert.ok(!actual.modalOverflow);
  const file = id + '.png';
  await page.screenshot({ path: join(output, file), animations: 'disabled' });
  screens.push({ file, viewport, theme, density, lifePhase });
}

async function correctCurrent(actor, sliderKey, expected) {
  const page = actor.page;
  await openHealth(page);
  await button(dialog(page), 'Correzioni').click();
  const slider = dialog(page).getByRole('slider', { name: 'Correzione PF correnti' });
  for (const key of sliderKey) await slider.press(key);
  assert.equal(await slider.inputValue(), String(expected));
  await button(dialog(page), 'Calcola anteprima').click();
  await button(dialog(page), 'Applica').click();
  await dialog(page).waitFor({ state: 'hidden' });
  assert.equal((await values(actor)).hitPoints.current, expected);
}

async function temp(actor, amount, replace, expected) {
  const page = actor.page;
  await openHealth(page);
  await dialog(page).getByRole('tab', { name: 'PF Temporanei' }).click();
  await digits(dialog(page), amount);
  assert.ok(await button(dialog(page), 'Concedi PF temporanei').isDisabled());
  await dialog(page).getByRole('radio', { name: replace ? 'Sostituisci con ' + amount : 'Conserva ' + expected }).check();
  const commit = button(dialog(page), replace ? 'Concedi PF temporanei' : 'Conserva i PF attuali');
  await waitReady(commit);
  if (replace) await capture(actor, '820-temporanei-sostituisci', 'Dialogo PF, sostituzione temporanei 5 → 8');
  await commit.click();
  await dialog(page).waitFor({ state: 'hidden' });
  assert.equal((await values(actor)).hitPoints.temporary, expected);
}

async function reopenDuringPermissionRead(actor, before) {
  const page = actor.page;
  const endpoint = origin + '/api/v1' + hpPath;
  const gate = Promise.withResolvers();
  let wrote = false;
  // Delay transport only. Release every request to the migrated server.
  const stallRead = async route => {
    const method = route.request().method();
    if (method === 'POST') wrote = true;
    const held = wrote && method === 'GET';
    if (held) await gate.promise;
    try {
      await route.continue();
    } catch (error) {
      // A newer refresh can cancel a held request before the test releases it.
      if (!held || !String(error).includes('Route is already handled!')) throw error;
    }
  };
  await page.route(endpoint, stallRead);
  const started = page.waitForRequest(request => wrote && request.url() === endpoint && request.method() === 'GET');
  try {
    await temp(actor, 3, false, before);
    await started;
    await openHealth(page);
    const opened = dialog(page);
    assert.equal(await opened.getAttribute('aria-busy'), 'true');
    await opened.getByRole('tab', { name: 'PF Temporanei' }).click();
    await digits(opened, 7);
    await opened.getByRole('radio', { name: 'Sostituisci con 7' }).check();
    assert.ok(await button(opened, 'Concedi PF temporanei').isDisabled());
    await opened.getByRole('button', { name: 'Chiudi punti ferita' }).click();
    await opened.waitFor({ state: 'hidden' });
    assert.equal((await values(actor)).hitPoints.temporary, before);
  } finally {
    gate.resolve();
    await page.unroute(endpoint, stallRead);
  }
}

async function roll(actor, natural, total, expected, photo) {
  const page = actor.page;
  await button(page, 'Registra tiro salvezza').click();
  await digits(dialog(page), natural);
  await dialog(page).getByRole('checkbox', { name: 'Totale modificato' }).check();
  await digits(dialog(page), total);
  const commit = button(dialog(page), 'Registra il tiro');
  await waitReady(commit);
  if (photo) await capture(actor, photo, `Tiro contro morte, naturale ${natural} e totale ${total}`);
  const request = page.waitForRequest(request => request.method() === 'POST' && request.url().endsWith('/hp'));
  await commit.click();
  assert.deepEqual((await request).postDataJSON().operation, { kind: 'deathSave', natural, total });
  await dialog(page).waitFor({ state: 'hidden' });
  assert.deepEqual((await values(actor)).life, expected);
}

async function openInspiration(actor) {
  await actor.page.getByRole('button', { name: /^Ispirazione eroica (disponibile|esaurita)$/u }).click();
  await actor.page.getByRole('dialog', { name: 'Ispirazione eroica', exact: true }).waitFor();
}

try {
  await mkdir(output, { recursive: true });
  const player = await actor('transcribed', { width: 820, height: 1180 }, 'light', 'comfortable', true);
  const dm = await actor('dm', { width: 1280, height: 800 }, 'dark', 'comfortable');
  const secondDm = await actor('secondDm', { width: 820, height: 1180 }, 'light', 'comfortable', true);
  const other = await actor('guided', { width: 360, height: 800 }, 'dark', 'compact', true);
  const status = await values(player, '/status');
  assert.match(status.release.version, /^0\.5\.1\b/u);
  const before = await values(dm);
  const old = fixture.sheets.transcribed.state.hitPoints;
  assert.deepEqual(before.hitPoints, fixture.sheets.transcribed.state.hitPoints);
  assert.equal(before.life.state, 'healthy');
  await other.api(hpPath, { status: [403, 404] });
  await other.api(inspirationPath(character), { status: [403, 404] });
  const session = before.sessionId ? { id: before.sessionId }
    : (await dm.api(chapter + '/sessions', { method: 'POST', body: {} })).value;
  await Promise.all([enter(dm, true), enter(player)]);
  const damagePermissions = (await values(player)).capabilities;
  assert.equal(damagePermissions.editMaximum, false);
  assert.equal(damagePermissions.configureRules, false);
  await openHealth(player.page);
  if (damagePermissions.editCurrent) {
    await button(dialog(player.page), 'Correzioni').click();
    assert.equal(await dialog(player.page).getByRole('slider', { name: 'Correzione PF correnti' }).count(), 1);
    assert.equal(await dialog(player.page).getByRole('combobox', { name: 'Operazione' }).count(), 0);
    await button(dialog(player.page), 'Chiudi').click();
  } else {
    assert.equal(await button(dialog(player.page), 'Correzioni').count(), 0);
    await dialog(player.page).getByRole('button', { name: 'Chiudi punti ferita' }).click();
  }
  await correctCurrent(dm, ['ArrowLeft', 'ArrowLeft'], before.hitPoints.current - 2);
  checks.push('Lo slider funziona dal dialogo in produzione e distingue correzione da danno. Al giocatore non sono esposte correzione dei massimi e configurazione delle difese.');

  await mutate(dm, hpPath, { kind: 'configureRules', mode: 'automatic', defenses: [{ type: 'fire', kind: 'resistance', applicability: 'always' }] });
  await enter(secondDm, true);
  await reopenDuringPermissionRead(secondDm, old.temporary);
  checks.push('Durante la rilettura dei permessi è possibile riaprire e chiudere il dialogo PF. L’invio resta bloccato fino alla verifica del contesto.');
  await temp(secondDm, 8, true, 8);
  checks.push('La concessione di PF temporanei conserva 5 o li sostituisce con 8 senza sommarli.');

  await enter(dm, true);
  await openHealth(dm.page);
  const health = dialog(dm.page);
  assert.ok(await health.getByRole('radio', { name: 'Generico', exact: true }).isChecked());
  await health.getByRole('radio', { name: 'Fuoco', exact: true }).check();
  await digits(health, 3);
  await button(health, 'Aggiungi componente').click();
  await health.getByText('1 componente da completare', { exact: true }).waitFor();
  assert.ok(await button(health, 'Applica danno').isDisabled());
  await health.getByRole('radio', { name: 'Fuoco', exact: true }).check();
  await digits(health, 3);
  for (const amount of [2, 4]) {
    await button(health, 'Aggiungi componente').click();
    assert.ok(await button(health, 'Aggiungi componente').isDisabled());
    await digits(health, amount);
  }
  await health.getByText('Assorbiti dai PF temporanei', { exact: true }).waitFor();
  await health.getByText('3 + 3', { exact: true }).waitFor();
  await health.getByText('2 + 4', { exact: true }).waitFor();
  await capture(dm, '1280-danno-composto', 'Dialogo PF, danno composto con difesa e assorbimento applicati');
  await button(health, 'Applica danno').click();
  await health.waitFor({ state: 'hidden' });
  const damaged = (await values(secondDm)).hitPoints;
  assert.equal(damaged.temporary, 0);
  assert.equal(damaged.current, before.hitPoints.current - 3);
  checks.push('Danno composto Fuoco 3+3 e Generico 2+4, anteprima parziale, resistenza e assorbimento. Il secondo Dungeon Master legge il saldo effettivo.');

  await correctCurrent(dm, ['Home'], 0);
  await enter(player);
  await player.page.getByRole('heading', { name: 'Tiri salvezza contro morte', exact: true }).waitFor();
  await capture(player, '820-zero-pf', 'Generale a 0 PF e tiri contro morte');
  await roll(player, 15, 20, { state: 'dying', successes: 1, failures: 0 }, '820-tiro-totale-20');
  await roll(player, 1, 12, { state: 'dying', successes: 1, failures: 2 });
  await roll(player, 20, 22, { state: 'healthy', successes: 0, failures: 0 });
  assert.equal((await values(secondDm)).hitPoints.current, 1);
  checks.push('Totale 20 con naturale 15: un successo. Naturale 1 con totale 12: due fallimenti. Naturale 20 con totale 22: 1 PF e azzeramento dei contatori.');

  await openInspiration(dm);
  await button(dialog(dm.page), 'Concedi').click();
  await dialog(dm.page).waitFor({ state: 'hidden' });
  await mutate(secondDm, inspirationPath(character), { kind: 'grantInspiration' });
  assert.equal((await values(player, inspirationPath(character))).inspiration.excess, true);
  await enter(player);
  await openInspiration(player);
  const peerTarget = (await values(player, chapter + '/people')).people
    .find(person => person.accountId === fixture.actors.guided.id)?.revealTargetId;
  assert.ok(peerTarget);
  assert.notEqual(peerTarget, peer);
  await dialog(player.page).getByRole('combobox', { name: 'Destina la nuova Ispirazione' }).selectOption(peerTarget);
  await capture(player, '820-ispirazione-eccedenza', 'Ispirazione eroica disponibile ed eccedenza da assegnare');
  await button(dialog(player.page), 'Assegna').click();
  await dialog(player.page).waitFor({ state: 'hidden' });
  assert.equal((await values(other, inspirationPath(peer))).inspiration.available, true);
  assert.equal((await values(player, inspirationPath(character))).inspiration.excess, false);
  await openInspiration(player);
  await button(dialog(player.page), 'Spendi Ispirazione').click();
  await dialog(player.page).waitFor({ state: 'hidden' });
  assert.equal((await values(secondDm, inspirationPath(character))).inspiration.available, false);
  await mutate(other, inspirationPath(peer), { kind: 'spendInspiration' });
  checks.push('Concessione, assegnazione dell’eccedenza a un altro giocatore e consumo sono persistenti e visibili soltanto ai destinatari autorizzati.');

  await mutate(secondDm, hpPath, { kind: 'setCurrent', current: before.hitPoints.current });
  await mutate(secondDm, hpPath, { kind: 'setTemporary', temporary: before.hitPoints.temporary });
  await mutate(secondDm, hpPath, { kind: 'configureRules', mode: before.mode, defenses: before.defenses ?? [] });
  assert.deepEqual((await values(player)).hitPoints, before.hitPoints);
  assert.deepEqual((await values(player)).life, before.life);
  await dm.api(chapter + '/sessions/' + session.id + '/end', { method: 'POST', body: {}, status: 204 });
  assert.equal((await values(dm)).sessionId, null);
  assert.equal((await values(other, inspirationPath(peer))).inspiration.available, false);
  assert.deepEqual(errors, []);
  await writeFile(join(output, 'screenshots.json'), JSON.stringify({ release: status.release, chromium: browser.version(), screens, checks }, null, 2));
  for (const check of checks) console.log(check);
} finally {
  await browser.close();
}
