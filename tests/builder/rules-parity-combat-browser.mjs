import assert from 'node:assert/strict';
import { mkdir, mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, before, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { chromium } from 'playwright-core';
import { createServer } from 'vite';
import {
  attemptId, bearerId, callId, candidateId, createCallContinuity, createCallReformation, creatureId, effectId, holderId, itemId, itemLabel,
  mockCombat, privateCreature, sources, survivorName, survivorReference,
  communicationForm, communicationReference, restrictedLanguage, sceneReference, sceneTitle,
} from './fixtures/rules-parity-combat.mjs';
import { createSceneVehicles, vehicleFixtures } from './fixtures/scene-vehicles.mjs';

const web = fileURLToPath(new URL('../../apps/web/', import.meta.url));
const desktop = { width: 1280, height: 900 };
const compact = { width: 390, height: 760 };
const output = process.env.GRIMORIA_RULES_BROWSER_RECORD;
let temporary, vite, origin, browser;

before(async () => {
  temporary = await mkdtemp(join(tmpdir(), 'grimoria-rules-browser-'));
  if (output) await mkdir(output, { recursive: true });
  vite = await createServer({
    root: web,
    configFile: false,
    cacheDir: join(temporary, 'vite'),
    clearScreen: false,
    plugins: [svelte()],
    optimizeDeps: { noDiscovery: true, include: ['markdown-it', 'socket.io-client'] },
    server: { host: '127.0.0.1', port: 0, watch: null, ws: false },
  });
  await vite.listen();
  origin = 'http://127.0.0.1:' + vite.httpServer.address().port;
  browser = await chromium.launch({ executablePath: process.env.CHROMIUM || undefined });
  console.log('Chromium ' + browser.version() + ', Vite loopback, risposte HTTP sintetiche');
});

after(async () => {
  await browser?.close();
  await vite?.close();
  if (temporary) await rm(temporary, { recursive: true, force: true });
});

async function setup(t, role, scenario, viewport, lifecycle, vehicleFixture) {
  const context = await browser.newContext({ viewport, serviceWorkers: 'block', reducedMotion: 'reduce' });
  const api = await mockCombat(context, origin, role, scenario, lifecycle, vehicleFixture);
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  page.setDefaultTimeout(4500);
  t.after(async () => {
    await context.close();
    assert.deepEqual(errors, [], 'Client exceptions');
    assert.deepEqual(api.unexpected, [], 'Unmocked network or unexpected commands');
  });
  const initialCombat = page.waitForResponse(response => {
    const url = new URL(response.url());
    return url.pathname.endsWith('/synthetic-combat/combat') && !url.search;
  }, { timeout: 15_000 });
  try {
    await Promise.all([
      page.goto(origin + '/test/browser/rules-parity/?role=' + role
        + (['scene', 'vehicle'].includes(scenario) ? '&scene=1' : scenario === 'grip' ? '&grip=1'
          : scenario === 'created-object-campaign' ? '&objects=1' : ''), {
        waitUntil: 'domcontentloaded', timeout: 15_000,
      }),
      initialCombat,
    ]);
  } catch (error) {
    t.diagnostic('Stato del caricamento ' + role + ': ' + JSON.stringify({
      clientErrors: errors, reads: api.reads.length, document: await page.locator('body').textContent(),
    }));
    throw error;
  }
  return { page, api };
}

function checkEnvelope(command, api, revision, kind, payload) {
  assert.match(command.commandId, /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/u);
  assert.deepEqual(command, {
    protocolVersion: 1, commandId: command.commandId,
    expectedMembershipEpoch: api.epoch, expectedSessionId: api.session,
    encounterId: api.id, expectedRevision: revision, kind, payload,
  });
}

test('A custodian offers an encounter branch only to the Dungeon Master and keeps an uncertain command intact', async t => {
  const {page,api} = await setup(t,'dm','scene',compact);
  await page.getByRole('button',{name:new RegExp(sceneTitle)}).click();
  await page.getByRole('button',{name:'Rami della scena in Combattimento'}).click();
  const panel = page.getByRole('region',{name:'Rami della scena · ' + sceneTitle});
  await panel.waitFor();
  await panel.getByLabel('Ramo',{exact:true}).selectOption('paper-gate/open-way');
  api.authorizeScene(false);
  await page.evaluate(() => window.dispatchEvent(new Event('fixture:catalog-changed')));
  await panel.getByText('Nessun ramo disponibile per questa fonte nell’incontro.').waitFor();
  assert.equal(api.commands.length,0);
  api.authorizeScene(true);
  await page.evaluate(() => window.dispatchEvent(new Event('fixture:catalog-changed')));
  await panel.getByLabel('Ramo',{exact:true}).selectOption('paper-gate/open-way');
  const submit = panel.getByRole('button',{name:'Conferma il ramo'});
  assert.equal(await submit.isDisabled(),true);
  await panel.getByLabel('Disposizione',{exact:true}).selectOption('neutral');
  const pending = api.holdNextWrite();
  await submit.click();
  const requested = await pending.requested;
  checkEnvelope(requested,api,40,'chooseSceneBranch',{
    source:sceneReference,sceneId:'paper-gate',branchId:'open-way',disposition:'neutral',
  });
  assert.equal(await submit.isDisabled(),true);
  pending.reply(503);
  await page.getByRole('button',{name:'Verifica l’operazione'}).first().click();
  await panel.getByText('Nessun ramo disponibile per questa fonte nell’incontro.').waitFor();
  assert.equal(api.commands.length,2);
  assert.deepEqual(api.commands[0],api.commands[1]);
  assert.equal(api.sceneReads[0].path.endsWith('/combat/scene-branches'),true);
  assert.equal(api.sceneReads[1].path.endsWith(`/combat/${api.id}/scene-branches`),true);
  assert.deepEqual(api.sceneReads[1].query,{...sceneReference,revision:String(sceneReference.revision)});

  const player = await setup(t,'player','scene',compact);
  await player.page.getByRole('button',{name:new RegExp(sceneTitle)}).click();
  await player.page.getByRole('heading',{name:sceneTitle,exact:true}).waitFor();
  assert.equal(await player.page.getByRole('button',{name:'Rami della scena in Combattimento'}).count(),0);
  assert.deepEqual(player.api.sceneReads,[]);
  assert.deepEqual(player.api.commands,[]);
});

test('La prova di guida vincola fonte, terreno e conferma alla sessione', async t => {
  const {page,api} = await setup(t,'dm','grip',compact);
  await page.getByRole('button',{name:'Nuova richiesta',exact:true}).click();
  const form = page.locator('.n-roll-form');
  await form.getByLabel('Tipo di tiro').selectOption('ability');
  await form.getByLabel('Lina Cartografa').check();
  await form.getByLabel('Titolo della richiesta').fill('Guida nella tempesta');
  await form.getByLabel('Controllo del veicolo').selectOption({label:'Guida · Manuale di prova'});
  const send = form.getByRole('button',{name:'Invia richiesta',exact:true});
  const confirm = form.getByLabel('Confermo le circostanze difficili');
  assert.equal(await confirm.isDisabled(),true);
  assert.equal(await send.isDisabled(),true);
  await form.getByLabel('Terreno').selectOption('land');
  await confirm.check();
  assert.equal(await send.isEnabled(),true);
  await form.getByLabel('Terreno').selectOption('water');
  assert.equal(await confirm.isChecked(),false);
  assert.equal(await send.isDisabled(),true);
  await confirm.check();
  await send.click();
  await page.getByText('Richiesta inviata.',{exact:true}).waitFor();
  assert.equal(api.rollRequests.length,1);
  assert.deepEqual(api.rollRequests[0].vehicleControl,{
    source:{releaseId:candidateId,entryId:'rule.test.navigation',revision:3},
    terrain:'water',confirmDifficult:true,
  });
  assert.equal(api.rollRequests[0].expectedSessionId,api.session);
});

test('Posizione in sella e mani attestate nel tiro fisico del Dungeon Master', async t => {
  const {page,api} = await setup(t,'dm','grip',compact);
  const mountButton = page.getByRole('button',{name:'Posizione in sella'});
  await press(page,mountButton);
  const modal = page.getByRole('dialog',{name:'Posizione in sella'});
  await modal.getByLabel('Partecipante in sella',{exact:true}).selectOption(bearerId);
  const applyMount = modal.getByRole('button',{name:'Conferma la posizione'});
  assert.equal(await applyMount.isDisabled(),true);
  await modal.getByLabel('Posizione del partecipante',{exact:true}).selectOption(holderId);
  await applyMount.click();
  await modal.waitFor({state:'hidden'});
  checkEnvelope(api.commands[0],api,40,'attestMountedPosition',{riderId:bearerId,mountId:holderId});

  await page.getByRole('button',{name:'Nuova richiesta',exact:true}).click();
  await page.locator('.n-roll-form select').first().selectOption('attack');
  const form = page.locator('.n-roll-form.attack-form');
  await form.getByLabel('Chi tira').selectOption({label:'Lina Cartografa'});
  await form.getByLabel('Bersaglio del tiro').selectOption('creature:' + holderId);
  await form.getByText('Circostanze del tiro').click();
  const weapon = form.getByLabel('Arma impugnata',{exact:true});
  await weapon.selectOption({label:'Arma di prova a due mani'});
  const fixedGrip = form.getByLabel('Mani usate nel tiro',{exact:true});
  await fixedGrip.waitFor();
  assert.equal(await fixedGrip.locator('option[value="1"]').count(),0);
  assert.equal(await form.getByLabel('Posizione per questo tiro',{exact:true}).count(),0);
  await fixedGrip.selectOption({label:'Due mani'});
  await weapon.selectOption(itemId);
  await form.getByLabel('Titolo della richiesta').fill('Colpo di prova in sella');
  const send = form.getByRole('button',{name:'Invia richiesta',exact:true});
  assert.equal(await send.isDisabled(),true);
  await form.getByLabel('Mani usate nel tiro',{exact:true}).selectOption({label:'Una mano'});
  assert.equal(await form.getByLabel('Mani occupate da altri oggetti',{exact:true}).evaluate(field=>field.required),true);
  await form.getByLabel('Posizione per questo tiro',{exact:true}).selectOption({label:'In sella al tavolo'});
  await form.getByLabel('Mani occupate da altri oggetti',{exact:true}).selectOption({label:'Nessuna'});
  await record(page,'conditional-grip-compact');
  await send.click();
  await page.getByText('Richiesta inviata.',{exact:true}).waitFor();
  assert.equal(api.rollRequests.length,1);
  assert.deepEqual(api.rollRequests[0].attackContext.weaponGrip,
    {itemId,itemRevision:7,grip:{hands:1,mountedAtTable:true,otherHandsAtTable:0}});
  assert.equal(api.rollRequests[0].attackContext.weaponUse,undefined);
  assert.equal(api.commands.length,1,'L’attestazione del tiro non modifica la sella registrata');

  const player = await setup(t,'player','grip',compact);
  assert.equal(await player.page.getByRole('button',{name:'Posizione in sella'}).count(),0);
  assert.deepEqual(player.api.commands,[]);
});

test('Veicoli del Dungeon Master dalla scena, danni ai componenti e azioni dell’arma fisica', async t => {
  const fixture = createSceneVehicles(sceneReference);
  const { page, api } = await setup(t, 'dm', 'vehicle', compact, undefined, fixture);
  const [ferry, lock] = vehicleFixtures;
  const vehicles = page.getByRole('region', {name:'Veicoli'});
  await page.getByRole('button', {name:new RegExp(sceneTitle)}).click();
  await page.getByRole('button', {name:'Rami della scena in Combattimento'}).click();
  const branches = page.getByRole('region', {name:'Rami della scena · ' + sceneTitle});
  await branches.getByLabel('Ramo', {exact:true}).waitFor();
  assert.equal(await vehicles.count(), 0);
  for (const [index, row] of vehicleFixtures.entries()) {
    await branches.getByLabel('Ramo', {exact:true}).selectOption(row.sceneId + '/launch');
    await branches.getByRole('button', {name:'Conferma il ramo'}).click();
    await vehicles.getByRole('button', {name:new RegExp(row.name)}).waitFor();
    checkEnvelope(api.commands[index], api, 40 + index, 'chooseSceneBranch', {
      source:sceneReference, sceneId:row.sceneId, branchId:'launch',
    });
  }

  const open = vehicles.getByRole('button', {name:new RegExp(ferry.name)});
  await press(page, open);
  const panel = page.getByRole('dialog', {name:ferry.name});
  await panel.waitFor();
  await assertFits(page, panel);
  const hull = panel.getByRole('region', {name:'Scafo',exact:true});
  const weapon = panel.getByRole('region', {name:'Deck bolt'});
  assert.match(await hull.textContent(), /CA14.*Soglia12/su);
  assert.match(await weapon.textContent(), /PF9\/9.*CA13/su);

  const confirm = panel.getByRole('button', {name:'Conferma',exact:true});
  async function damage(label, component, amount, revision) {
    await panel.getByRole('button', {name:label,exact:true}).click();
    assert.equal(await confirm.isDisabled(), true);
    await panel.getByLabel('Danno finale 1').fill(String(amount));
    await confirm.click();
    await panel.getByRole('status').getByText('Operazione registrata.').waitFor();
    checkEnvelope(api.commands.at(-1), api, revision, 'applyVehicleDamage', {
      target:{vehicleId:ferry.id,component}, parts:[{type:'generic',amount}],
    });
  }
  await damage('Danno allo scafo', {kind:'hull'}, 11, 42);
  await hull.getByText('70/70', {exact:true}).waitFor();
  await damage('Danno allo scafo', {kind:'hull'}, 12, 43);
  await hull.getByText('58/70', {exact:true}).waitFor();
  await damage('Danno all’arma', {kind:'siegeWeapon',weaponId:'deck-bolt'}, 2, 44);
  await weapon.getByText('7/9', {exact:true}).waitFor();
  await hull.getByText('58/70', {exact:true}).waitFor();

  async function attestAction(crew) {
    await panel.getByLabel('Equipaggio disponibile').fill(String(crew));
    await panel.getByLabel('È stata spesa un’azione ordinaria').check();
  }
  await weapon.getByRole('button', {name:'Carica',exact:true}).click();
  await attestAction(1);
  assert.equal(await confirm.isDisabled(), true);
  await attestAction(2);
  const uncertain = api.holdNextWrite(true);
  await confirm.click();
  const requested = await uncertain.requested;
  checkEnvelope(requested, api, 45, 'operateSiegeWeapon', {
    vehicleId:ferry.id, weaponId:'deck-bolt', availableCrew:2, actionAttested:true, operation:{kind:'load'},
  });
  uncertain.reply(503);
  await panel.getByRole('button', {name:'Verifica l’operazione'}).click();
  await weapon.getByRole('button', {name:'Mira',exact:true}).waitFor();
  assert.deepEqual(api.commands.at(-1), requested);
  assert.equal(api.commands.length, 7);

  await weapon.getByRole('button', {name:'Mira',exact:true}).click();
  await attestAction(2);
  await panel.getByLabel('Bersaglio', {exact:true}).selectOption(lock.id);
  api.advanceEncounterRevision();
  await page.evaluate(() => window.dispatchEvent(new Event('fixture:combat-changed')));
  await panel.getByText(/L’incontro è cambiato/u).waitFor();
  assert.equal(await confirm.isDisabled(), true);
  await panel.getByRole('button', {name:'Torna al veicolo'}).click();
  await weapon.getByRole('button', {name:'Mira',exact:true}).click();
  await attestAction(2);
  await panel.getByLabel('Bersaglio', {exact:true}).selectOption(lock.id);
  await confirm.click();
  await weapon.getByRole('button', {name:'Fai fuoco',exact:true}).waitFor();
  checkEnvelope(api.commands.at(-1), api, 47, 'operateSiegeWeapon', {
    vehicleId:ferry.id, weaponId:'deck-bolt', availableCrew:2, actionAttested:true,
    operation:{kind:'aim',target:{vehicleId:lock.id,component:{kind:'hull'}}},
  });

  await weapon.getByRole('button', {name:'Fai fuoco',exact:true}).click();
  await attestAction(2);
  await panel.getByLabel('Distanza in piedi').fill('81');
  assert.equal(await confirm.isDisabled(), true);
  await panel.getByLabel('Distanza in piedi').fill('80');
  await panel.getByLabel('Primo d20 fisico').fill('17');
  assert.equal(await confirm.isDisabled(), true);
  await panel.getByLabel('Secondo d20 fisico').fill('12');
  await panel.getByLabel('Totale dei dadi di danno').fill('13');
  await record(page, 'vehicle-physical-compact');
  await confirm.click();
  await weapon.getByRole('button', {name:'Carica',exact:true}).waitFor();
  checkEnvelope(api.commands.at(-1), api, 48, 'operateSiegeWeapon', {
    vehicleId:ferry.id, weaponId:'deck-bolt', availableCrew:2, actionAttested:true,
    operation:{kind:'fire',distanceFeet:80,attackDice:[17,12],damageTotal:13,otherAdvantage:false,otherDisadvantage:false},
  });
  await hull.getByText('58/70', {exact:true}).waitFor();
  await panel.getByRole('button', {name:'Chiudi',exact:true}).click();
  await page.waitForFunction(() => document.activeElement?.textContent?.includes('Traghetto di carta'));
  const damaged = vehicles.getByRole('button', {name:/Chiusa di vetro/u});
  assert.match(await damaged.textContent(), /57\/70 PF/u);

  const player = await setup(t, 'player', 'vehicle-player', compact, undefined, fixture);
  assert.equal(await player.page.getByRole('region', {name:'Veicoli'}).count(), 0);
  assert.doesNotMatch(await player.page.locator('body').textContent(), /Traghetto di carta|Chiusa di vetro|Deck bolt/u);
  assert.ok(player.api.reads.every(({view}) => view.active.vehicles === undefined));
  assert.deepEqual(player.api.commands, []);
});

async function press(page, target) {
  await target.focus();
  await page.keyboard.press('Enter');
}

async function awaitFocus(page, selector) {
  await page.waitForFunction(value => document.activeElement?.matches(value), selector);
}

async function assertFits(page, target) {
  await target.scrollIntoViewIfNeeded();
  const box = await target.boundingBox();
  const width = page.viewportSize().width;
  assert.ok(box && box.x >= -1 && box.x + box.width <= width + 1, JSON.stringify(box));
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1));
}

async function record(page, name) {
  if (!output) return;
  await page.evaluate(() => document.fonts.ready);
  await page.screenshot({path: join(output, name + '.png'), animations: 'disabled'});
}

const recall = page => page.getByRole('region', {name: 'Richiamo di creature legate'});
const dialog = page => page.getByRole('dialog', {name: 'Richiamo di una creatura legata'});
const confirm = parent => parent.getByRole('button', {name: 'Conferma', exact: true});

test('Richiamo del giocatore compatto, tastiera, revisione e singolo invio', async t => {
  const { page, api } = await setup(t, 'player', 'recall', compact);
  const open = recall(page).getByRole('button', {name: 'Richiama', exact: true});
  await open.waitFor();
  assert.match(await recall(page).textContent(), /Anello del vetraio/u);
  assert.doesNotMatch(await page.locator('body').textContent(), /riservato|Associa creatura|Conferma collocazione/u);
  const view = api.reads[0].view;
  assert.equal(view.active.boundCreatureCalls.calls[0].creatureId, undefined);
  assert.deepEqual(view.active.boundCreatureCalls.candidates, []);

  await press(page, open);
  const modal = dialog(page);
  await modal.getByText('Spendi un’azione.', {exact: false}).waitFor();
  await awaitFocus(page, 'dialog[open] [aria-label="Chiudi"]');
  await page.keyboard.press('Tab');
  await awaitFocus(page, 'dialog[open] button[type="submit"]');
  await assertFits(page, modal);
  await record(page, 'richiamo-player-390');
  api.moveActionRevision();
  const reread = page.waitForResponse(response => new URL(response.url()).searchParams.get('scope') === 'active');
  await page.evaluate(() => window.dispatchEvent(new Event('fixture:combat-changed')));
  const outcome = await (await reread).json();
  assert.equal(outcome.active.participants[0].economy.revision, 13);
  try {
    await modal.getByText(/stato del combattimento è cambiato/u).waitFor();
  } catch (error) {
    t.diagnostic('Stato del dialogo dopo la rilettura: ' + await page.locator('dialog').allTextContents());
    throw error;
  }
  assert.equal(await confirm(modal).isDisabled(), true);
  await page.keyboard.press('Escape');
  await page.locator('dialog').waitFor({state: 'detached'});
  await page.waitForFunction(() => document.activeElement?.textContent?.trim() === 'Richiama');
  assert.equal(api.commands.length, 0);

  await press(page, open);
  const pending = api.holdNextWrite();
  await press(page, confirm(modal));
  const command = await pending.requested;
  try {
    assert.equal(await confirm(modal).isDisabled(), true);
    assert.equal(api.commands.length, 1);
    checkEnvelope(command, api, 13, 'scheduleBoundCreatureCall',
      { itemId, itemRevision: 5, participantId: bearerId });
  } finally {
    pending.reply();
  }
  await recall(page).getByText(/in attesa del prossimo turno/u).waitFor();
  await modal.waitFor({state: 'hidden'});
  assert.equal(await open.count(), 0);
  assert.ok(api.reads.some(read => read.search === '?scope=active'));
});

test('Richiamo riservato del Dungeon Master e attestazioni di associazione e collocazione', async t => {
  const { page, api } = await setup(t, 'dm', 'recall', desktop);
  const section = recall(page);
  await section.getByText(privateCreature, {exact: false}).waitFor();
  assert.equal(await section.getByRole('button', {name: 'Richiama', exact: true}).count(), 0);
  const modal = dialog(page);
  await section.getByRole('button', {name: 'Associa creatura'}).click();
  await modal.getByRole('combobox', {name: /^Creatura/u}).selectOption(holderId);
  await modal.getByRole('checkbox', {name: /indossa l’esemplare/u}).check();
  await confirm(modal).click();
  assert.equal(api.commands.length, 0);
  await modal.getByRole('checkbox', {name: /già legata/u}).check();
  await confirm(modal).click();
  assert.equal(api.commands.length, 0);
  await modal.getByRole('checkbox', {name: /Affido la creatura al portatore/u}).check();
  await confirm(modal).click();
  await section.getByText(/Fibbia del ceramista.*Creatura presente/u).waitFor();
  await modal.waitFor({state: 'hidden'});
  checkEnvelope(api.commands[0], api, 40, 'bindCreatureCall', {
    itemId: candidateId, itemRevision: 2, participantId: bearerId, creatureId: holderId,
    wearerConfirmed: true, associationConfirmed: true, controlConfirmed: true,
  });

  await section.getByRole('button', {name: 'Conferma collocazione'}).click();
  await modal.getByLabel('Posizione').fill('  Ai piedi del ponte  ');
  const distance = modal.getByRole('spinbutton', {name: /Distanza dal portatore/u});
  await distance.fill('61');
  await modal.getByRole('checkbox', {name: /spazio è libero/u}).check();
  await confirm(modal).click();
  assert.equal(await distance.evaluate(control => control.validity.rangeOverflow), true);
  assert.equal(api.commands.length, 1);
  await distance.fill('45');
  await record(page, 'richiamo-dm-1280');
  await confirm(modal).click();
  await section.getByText(/Richiamo risolto/u).waitFor();
  await modal.waitFor({state: 'hidden'});
  assert.equal(api.placements, 1);
  assert.equal(api.reads[0].view.active.boundCreatureCalls.calls[0].creatureId, creatureId);
  checkEnvelope(api.commands[1], api, 41, 'placeBoundCreatureCall', {
    itemId, callId, placement: { position: 'Ai piedi del ponte', distanceFeet: 45, unoccupied: true },
  });

  await section.getByRole('button', {name: 'Registra il tempo trascorso'}).click();
  await modal.getByText('Minuti registrati 15 di 60.').waitFor();
  const minutes = modal.getByRole('spinbutton', {name: /Minuti complessivi di gioco/u});
  await minutes.fill('15');
  await confirm(modal).click();
  assert.equal(await minutes.evaluate(control => control.validity.rangeUnderflow), true);
  assert.equal(api.commands.length, 2);
  await minutes.fill('60');
  await record(page, 'servizio-dm-1280');
  await confirm(modal).click();
  await section.getByText(/Servizio scaduto/u).waitFor();
  await modal.waitFor({state: 'hidden'});
  checkEnvelope(api.commands[2], api, 42, 'attestBoundCreatureElapsedTime', {
    itemId, callId, elapsedMinutes: 60,
  });
});

test('Congedo del portatore compatto, disponibilità e dati riservati', async t => {
  const { page, api } = await setup(t, 'player', 'dismiss', compact);
  const section = recall(page);
  await section.getByText(/Richiamo risolto/u).waitFor();
  assert.equal(api.reads[0].view.active.boundCreatureCalls.calls[0].presence, undefined);
  assert.equal(await section.getByRole('button', {name: 'Registra il tempo trascorso'}).count(), 0);
  await press(page, section.getByRole('button', {name: 'Congeda'}));
  const modal = dialog(page);
  await modal.getByText('Spendi un’azione e congeda la creatura.').waitFor();
  await assertFits(page, modal);
  await record(page, 'congedo-player-390');
  await press(page, confirm(modal));
  await modal.waitFor({state: 'hidden'});
  await section.getByText(/Richiamo indisponibile/u).waitFor();
  assert.equal(await section.getByRole('button', {name: 'Congeda'}).count(), 0);
  checkEnvelope(api.commands[0], api, 12, 'dismissBoundCreatureCall', {
    itemId, callId, itemRevision: 5, participantId: bearerId,
  });
});

test('Stato del personaggio estraneo privo delle superfici riservate', async t => {
  const { page, api } = await setup(t, 'other', 'recall', compact);
  await page.getByRole('region', {name: 'Combattimento'}).waitFor();
  assert.equal(await recall(page).count(), 0);
  assert.doesNotMatch(JSON.stringify(api.reads[0].view), /Anello del vetraio|quarzo riservato/u);
  assert.equal(api.commands.length, 0);
});

test('Richiamo con risposta incerta ripete lo stesso comando', async t => {
  const { page, api } = await setup(t, 'player', 'recall', compact);
  await recall(page).getByRole('button', {name: 'Richiama', exact: true}).click();
  const modal = dialog(page);
  const pending = api.holdNextWrite();
  await confirm(modal).click();
  const first = await pending.requested;
  pending.reply(503);
  await modal.getByRole('alert').getByText(/esito dell’operazione è da verificare/u).waitFor();
  assert.equal(await confirm(modal).isDisabled(), true);
  await modal.getByRole('button', {name: 'Verifica l’operazione'}).click();
  await recall(page).getByText(/in attesa del prossimo turno/u).waitFor();
  assert.equal(api.commands.length, 2);
  assert.deepEqual(api.commands[1], first);
  await modal.waitFor({state: 'hidden'});
});

async function refreshCombat(page) {
  const read = page.waitForResponse(response => new URL(response.url()).searchParams.get('scope') === 'active');
  await page.evaluate(() => window.dispatchEvent(new Event('fixture:combat-changed')));
  return (await read).json();
}

for (const [nextBearerTurn, description] of [
  ['waiting', 'il turno deve ancora iniziare'],
  ['attestedElapsed', 'il turno è già trascorso'],
]) {
  test('Richiamo trasferito con azione già spesa, ' + description, async t => {
    const continuity = createCallContinuity();
    const player = await setup(t, 'player', 'continuity', compact, continuity);
    const dm = await setup(t, 'dm', 'continuity', desktop, continuity);
    assert.notEqual(player.api.epoch, dm.api.epoch);
    const playerSection = recall(player.page);
    const dmSection = recall(dm.page);
    await press(player.page, playerSection.getByRole('button', {name: 'Richiama', exact: true}));
    await press(player.page, confirm(dialog(player.page)));
    await playerSection.getByText(/in attesa del prossimo turno/u).waitFor();
    checkEnvelope(player.api.commands[0], player.api, 12, 'scheduleBoundCreatureCall', {
      itemId, itemRevision: 5, participantId: bearerId,
    });
    const previous = player.api.reads.at(-1).view.active;
    assert.equal(previous.id, continuity.source);
    assert.equal(previous.participants[0].economy.pools[0].used, 1);
    assert.equal(previous.boundCreatureCalls.calls[0].callId, callId);

    await dmSection.getByText(privateCreature, {exact: false}).waitFor();
    continuity.changeEncounter();
    const newPlayerView = await refreshCombat(player.page);
    const newDmView = await refreshCombat(dm.page);
    await playerSection.waitFor({state: 'hidden'});
    assert.equal(newPlayerView.active.id, continuity.destination);
    assert.equal(newPlayerView.active.participants[0].id, continuity.returningBearer);
    assert.equal(newPlayerView.active.boundCreatureCalls.transfers, undefined);
    assert.deepEqual(newPlayerView.active.boundCreatureCalls.calls, []);
    assert.doesNotMatch(JSON.stringify(newPlayerView), /Il ponte dei vetrai|quarzo riservato/u);
    assert.equal(await player.page.getByRole('button', {name: 'Trasferisci il legame'}).count(), 0);
    const transfer = newDmView.active.boundCreatureCalls.transfers[0];
    assert.equal(transfer.sourceEncounterId, continuity.source);
    assert.equal(transfer.sourceTitle, continuity.sourceTitle);
    await dmSection.getByText(privateCreature + ' · ' + continuity.sourceTitle).waitFor();

    await press(dm.page, dmSection.getByRole('button', {name: 'Trasferisci il legame'}));
    const modal = dialog(dm.page);
    const turn = modal.getByRole('combobox', {name: /^Turno successivo del portatore/u});
    assert.equal(await turn.inputValue(), '');
    await modal.getByRole('checkbox', {name: /indossa ancora/u}).check();
    await modal.getByRole('checkbox', {name: /stessa creatura è ancora valido/u}).check();
    await modal.getByRole('checkbox', {name: /Affido la creatura al portatore/u}).check();
    await confirm(modal).click();
    assert.equal(dm.api.commands.length, 0);
    await turn.selectOption(nextBearerTurn);
    await assertFits(dm.page, modal);
    await record(dm.page, 'richiamo-trasferimento-' + nextBearerTurn + '-dm-1280');
    await press(dm.page, confirm(modal));
    await modal.waitFor({state: 'hidden'});
    checkEnvelope(dm.api.commands[0], dm.api, 70, 'transferBoundCreatureCall', {
      sourceEncounterId: continuity.source,
      itemId, itemRevision: 5, participantId: continuity.returningBearer,
      wearerConfirmed: true, associationConfirmed: true, controlConfirmed: true, nextBearerTurn,
    });
    assert.equal(await dmSection.getByRole('button', {name: 'Trasferisci il legame'}).count(), 0);

    const transferred = await refreshCombat(player.page);
    const expectedState = nextBearerTurn === 'waiting' ? 'scheduled' : 'awaitingPlacement';
    const resumeLabel = nextBearerTurn === 'waiting' ? /in attesa del prossimo turno/u : /Collocazione da confermare/u;
    await playerSection.getByText(resumeLabel).waitFor();
    assert.equal(transferred.active.participants[0].economy.pools[0].used, 0);
    const receipt = transferred.active.boundCreatureCalls.calls[0];
    assert.equal(receipt.callId, callId);
    assert.equal(receipt.participantId, continuity.returningBearer);
    assert.equal(receipt.state, expectedState);
    assert.equal(receipt.canSchedule, false);
    for (const key of ['creatureId', 'creatureName', 'rangeFeet', 'placement']) assert.equal(Object.hasOwn(receipt, key), false);
    assert.equal(await playerSection.getByRole('button', {name: 'Richiama', exact: true}).count(), 0);
    assert.equal(await playerSection.getByRole('button', {name: 'Conferma collocazione'}).count(), 0);
    await record(player.page, 'richiamo-trasferimento-' + nextBearerTurn + '-player-390');

    if (nextBearerTurn === 'waiting') {
      await dm.page.getByRole('button', {name: 'Prossimo turno', exact: true}).click();
      await dmSection.getByText(/Collocazione da confermare/u).waitFor();
      checkEnvelope(dm.api.commands[1], dm.api, 71, 'nextTurn', {});
    }

    await dmSection.getByRole('button', {name: 'Conferma collocazione'}).click();
    await modal.getByLabel('Posizione').fill('La soglia dell’officina');
    await modal.getByRole('spinbutton', {name: /Distanza dal portatore/u}).fill('30');
    await modal.getByRole('checkbox', {name: /spazio è libero/u}).check();
    await confirm(modal).click();
    await dmSection.getByText(/Richiamo risolto/u).waitFor();
    const revision = nextBearerTurn === 'waiting' ? 72 : 71;
    checkEnvelope(dm.api.commands.at(-1), dm.api, revision, 'placeBoundCreatureCall', {
      itemId, callId, placement: { position: 'La soglia dell’officina', distanceFeet: 30, unoccupied: true },
    });
    const arrivedDm = dm.api.reads.at(-1).view.active.boundCreatureCalls.calls[0];
    assert.equal(arrivedDm.creatureId, creatureId);
    assert.equal(arrivedDm.callId, callId);
    const arrivedPlayer = await refreshCombat(player.page);
    await playerSection.getByText(/Richiamo risolto/u).waitFor();
    assert.equal(arrivedPlayer.active.boundCreatureCalls.calls[0].callId, callId);
    assert.equal(arrivedPlayer.active.participants[0].economy.pools[0].used, 0);
    assert.doesNotMatch(JSON.stringify(arrivedPlayer), /quarzo riservato|soglia dell’officina|Il ponte dei vetrai/u);
    assert.equal(player.api.commands.length, 1);
  });
}

test('Ciclo Richiamo, servizio già apparso conserva collocazione e orologio', async t => {
  const lifecycle = createCallContinuity({ appeared: true });
  const dm = await setup(t, 'dm', 'continuity', desktop, lifecycle);
  const player = await setup(t, 'player', 'continuity', compact, lifecycle);
  const dmSection = recall(dm.page);
  const playerSection = recall(player.page);
  await dmSection.getByText(/Richiamo risolto/u).waitFor();
  await playerSection.getByText(/Richiamo risolto/u).waitFor();
  const before = dm.api.reads.at(-1).view.active.boundCreatureCalls.calls[0];
  assert.equal(before.presence.elapsedMinutes, 15);
  assert.equal(before.presence.appearanceEncounterId, lifecycle.source);
  assert.equal(before.placement.position, 'L’arcata originaria');

  lifecycle.changeEncounter();
  await refreshCombat(dm.page);
  await refreshCombat(player.page);
  await playerSection.waitFor({state: 'hidden'});
  await press(dm.page, dmSection.getByRole('button', {name: 'Trasferisci il legame'}));
  const modal = dialog(dm.page);
  const minutes = modal.getByRole('spinbutton', {name: /dalla comparsa originaria/u});
  assert.equal(await minutes.inputValue(), '15');
  assert.equal(await modal.getByRole('textbox').count(), 0);
  assert.equal(await modal.getByRole('spinbutton').count(), 1);
  assert.equal(await modal.getByRole('combobox').count(), 0);
  await modal.getByRole('checkbox', {name: /indossa ancora/u}).check();
  await modal.getByRole('checkbox', {name: /stessa creatura è ancora valido/u}).check();
  await modal.getByRole('checkbox', {name: /Affido la creatura/u}).check();
  await minutes.fill('14');
  await confirm(modal).click();
  assert.equal(await minutes.evaluate(input => input.validity.rangeUnderflow), true);
  assert.equal(dm.api.commands.length, 0);
  await minutes.fill('35');
  await assertFits(dm.page, modal);
  await record(dm.page, 'richiamo-servizio-gia-apparso-dm-1280');
  await press(dm.page, confirm(modal));
  await modal.waitFor({state: 'hidden'});
  checkEnvelope(dm.api.commands[0], dm.api, 70, 'transferBoundCreatureCall', {
    sourceEncounterId: lifecycle.source, itemId, itemRevision: 5, participantId: lifecycle.returningBearer,
    wearerConfirmed: true, associationConfirmed: true, controlConfirmed: true, elapsedMinutes: 35,
  });

  const after = dm.api.reads.at(-1).view.active.boundCreatureCalls.calls[0];
  assert.equal(after.creatureId, before.creatureId);
  assert.equal(after.callId, before.callId);
  assert.deepEqual(after.placement, before.placement);
  assert.deepEqual(after.presence, { ...before.presence, elapsedMinutes: 35 });
  await dmSection.getByRole('button', {name: 'Registra il tempo trascorso'}).click();
  await modal.getByText('Minuti registrati 35 di 60.').waitFor();
  await dm.page.keyboard.press('Escape');
  await dm.page.locator('dialog').waitFor({state: 'detached'});

  const playerView = await refreshCombat(player.page);
  await playerSection.getByText(/Richiamo risolto/u).waitFor();
  const receipt = playerView.active.boundCreatureCalls.calls[0];
  assert.equal(receipt.callId, callId);
  assert.equal(receipt.participantId, lifecycle.returningBearer);
  assert.equal(playerView.active.participants[0].economy.pools[0].used, 0);
  for (const key of ['creatureId', 'creatureName', 'presence', 'arrivalEncounterId', 'placement']) {
    assert.equal(Object.hasOwn(receipt, key), false);
  }
  assert.doesNotMatch(JSON.stringify(playerView), /arcata originaria|quarzo riservato|Il ponte dei vetrai/u);
  assert.equal(await playerSection.getByRole('button', {name: /Richiama|Trasferisci il legame|Registra il tempo trascorso/u}).count(), 0);
  await record(player.page, 'richiamo-servizio-gia-apparso-player-390');
  assert.equal(player.api.commands.length, 0);
});

test('Ciclo Richiamo, riformazione con episodio e tempi distinti', async t => {
  const lifecycle = createCallReformation();
  const dm = await setup(t, 'dm', 'reformation', compact, lifecycle);
  const player = await setup(t, 'player', 'reformation', compact, lifecycle);
  const playerSection = recall(player.page);
  const dead = playerSection.getByRole('listitem').filter({ hasText: lifecycle.selected.itemName });
  await dead.getByText(/Richiamo indisponibile/u).waitFor();
  assert.equal(await playerSection.getByRole('button', {name: 'Attesta riformazione'}).count(), 0);
  assert.equal(await dead.getByRole('button', {name: 'Richiama', exact: true}).count(), 0);
  assert.ok(player.api.reads[0].view.active.boundCreatureCalls.calls.every(row => !Object.hasOwn(row, 'reformation')));

  const dmSection = recall(dm.page);
  const selected = dmSection.getByRole('listitem').filter({ hasText: lifecycle.selected.itemName });
  await press(dm.page, selected.getByRole('button', {name: 'Attesta riformazione'}));
  const modal = dialog(dm.page);
  const attestation = modal.getByRole('checkbox', {name: /Cisterna di quarzo riservata/u});
  await attestation.check();
  const reform = modal.getByRole('spinbutton', {name: /dalla morte alla riformazione/u});
  const observe = modal.getByRole('spinbutton', {name: /dalla morte all’osservazione/u});
  const hp = modal.getByRole('spinbutton', {name: /PF attuali scelti al tavolo/u});
  await reform.fill('61');
  await observe.fill('75');
  await hp.fill('17');
  await confirm(modal).click();
  assert.equal(await reform.evaluate(input => input.validity.rangeOverflow), true);
  await reform.fill('32');
  await observe.fill('31');
  await confirm(modal).click();
  assert.equal(await observe.evaluate(input => input.validity.rangeUnderflow), true);
  await observe.fill('75');
  await hp.fill('25');
  await confirm(modal).click();
  assert.equal(await hp.evaluate(input => input.validity.rangeOverflow), true);
  assert.equal(dm.api.commands.length, 0);
  await hp.fill('17');
  await assertFits(dm.page, modal);
  await record(dm.page, 'richiamo-riformazione-dm-390');
  await press(dm.page, confirm(modal));
  await modal.waitFor({state: 'hidden'});
  checkEnvelope(dm.api.commands[0], dm.api, 40, 'attestBoundCreatureReformation', {
    itemId, episodeId: lifecycle.selected.episodeId, destinationConfirmed: true,
    destinationLabel: lifecycle.selected.destinationLabel, reformedAtMinutes: 32, observedAtMinutes: 75, hitPoints: 17,
  });

  const rows = dm.api.reads.at(-1).view.active.boundCreatureCalls.calls;
  assert.equal(rows[1].creatureId, creatureId);
  assert.equal(rows[1].reformation.pending, false);
  assert.deepEqual(rows[1].reformation.confirmation, {
    commandId: dm.api.commands[0].commandId, reformedAtMinutes: 32, observedAtMinutes: 75, hitPoints: 17,
  });
  assert.equal(rows[0].reformation.episodeId, lifecycle.earlier.episodeId);
  assert.equal(rows[0].reformation.pending, true);
  const resumed = await refreshCombat(player.page);
  await dead.getByRole('button', {name: 'Richiama', exact: true}).waitFor();
  assert.equal(await playerSection.getByRole('button', {name: 'Richiama', exact: true}).count(), 1);
  assert.ok(resumed.active.boundCreatureCalls.calls.every(row => !Object.hasOwn(row, 'reformation')));
  assert.doesNotMatch(JSON.stringify(resumed), /Cisterna di quarzo|Deposito delle anfore|observedAtMinutes|episodeId/u);
  assert.equal(await playerSection.getByRole('button', {name: 'Attesta riformazione'}).count(), 0);
  assert.equal(player.api.commands.length, 0);
});

const grapple = page => page.getByRole('region', {name: 'Prese con prova contrapposta'});

test('Prese 2014 compatte, dettaglio, prova fisica e risposta aggiornata', async t => {
  const { page, api } = await setup(t, 'dm', 'grapple', compact);
  const order = page.getByRole('region', {name: 'Iniziativa', exact: true});
  const profile = page.getByRole('region', {name: 'Partecipante selezionato'});
  const section = grapple(page);
  await press(page, order.getByRole('button', {name: /^Lina Cartografa/u}));
  await profile.getByRole('heading', {name: 'Lina Cartografa'}).waitFor();
  await awaitFocus(page, '.cb-participant[aria-label="Partecipante selezionato"]');
  const bind = section.getByRole('button', {name: 'Associa presa'});
  assert.equal(await bind.isDisabled(), true);
  const binding = section.getByRole('combobox', {name: /^Effetto Afferrato/u});
  await binding.getByRole('option', {name: /Manuale dell’Atelier/u}).waitFor({state: 'attached'});
  await binding.selectOption({label: 'Afferrato · Compendio del Porto'});
  await section.getByRole('combobox', {name: /^Afferratore/u}).selectOption(holderId);
  assert.equal(await bind.isDisabled(), true);
  await section.getByRole('checkbox', {name: /Confermo la presa/u}).check();
  await press(page, bind);
  await section.getByText('Afferrato da Custode di terracotta').waitFor();
  checkEnvelope(api.commands[0], api, 40, 'bindClassicGrapple', {
    participantId: bearerId, effectId, holderId, source: sources[1].grapple,
    escapeSource: sources[1].escape, confirm: true,
  });

  await page.getByRole('button', {name: 'Iniziativa', exact: true}).click();
  await press(page, order.getByRole('button', {name: /^Custode di terracotta/u}));
  await profile.getByRole('heading', {name: 'Custode di terracotta'}).waitFor();
  assert.equal(await section.count(), 0);
  await page.getByRole('button', {name: 'Iniziativa', exact: true}).click();
  await press(page, order.getByRole('button', {name: /^Lina Cartografa/u}));
  await awaitFocus(page, '.cb-participant[aria-label="Partecipante selezionato"]');
  await section.getByLabel('Prova dell’afferrato').selectOption('acrobatics');
  await press(page, section.getByRole('button', {name: 'Tenta la fuga'}));
  await section.getByText(/In attesa di una risposta valida/u).waitFor();
  checkEnvelope(api.commands[1], api, 41, 'beginClassicGrappleEscape', {
    participantId: bearerId, effectId, source: sources[1].escape, check: 'acrobatics',
  });

  const finish = section.getByRole('button', {name: 'Risolvi la prova contrapposta'});
  const physical = section.getByRole('spinbutton', {name: /Totale fisico di Atletica/u});
  await physical.fill('14');
  assert.equal(await finish.isDisabled(), true);
  api.answer();
  await press(page, section.getByRole('button', {name: 'Aggiorna risposte'}));
  await section.getByText(/Risposta registrata/u).waitFor();
  await physical.fill('14.5');
  assert.equal(await finish.isDisabled(), true);
  await physical.fill('14');
  await assertFits(page, finish);
  await record(page, 'prese-dm-390');
  await press(page, finish);
  await section.waitFor({state: 'hidden'});
  checkEnvelope(api.commands[2], api, 42, 'resolveClassicGrappleEscape', {
    participantId: bearerId, attemptId, target: { kind: 'requestedRoll', revision: 13 },
    holder: { kind: 'physicalTotal', total: 14 },
  });
  assert.equal(api.commands.length, 3);
});

test('Prese 2014 assenti dalla proiezione del giocatore', async t => {
  const { page, api } = await setup(t, 'player', 'grapple', desktop);
  await page.getByRole('region', {name: 'Combattimento'}).waitFor();
  assert.equal(await grapple(page).count(), 0);
  assert.doesNotMatch(JSON.stringify(api.reads[0].view), /classicGrapple|eligibleEffects/u);
});


test('Avanzamento del sopravvissuto con dado fisico, tastiera e riferimento congelato', async t => {
  const { page, api } = await setup(t, 'dm', 'survivor', compact);
  await page.getByRole('button', {name: new RegExp('^' + survivorName, 'u'), pressed: false}).click();
  const region = page.getByRole('region', {name:'Avanzamento del sopravvissuto'});
  const open = region.getByRole('button', {name:'Avanza al livello 2'});
  const title = 'Avanza il sopravvissuto';
  const modal = page.getByRole('dialog', {name:title, exact:true});
  const dialogNode = page.locator('dialog').filter({hasText:title});
  const submit = modal.getByRole('button', {name:'Registra avanzamento'});
  const ready = modal.getByRole('button', {name:'Registra avanzamento', disabled:false});
  const face = modal.getByRole('spinbutton', {name:'Risultato del d6 fisico', exact:true});
  await region.getByText('Livello 1 · Dadi Vita 2d6').waitFor();
  await press(page, open);
  await awaitFocus(page, 'dialog[open] [aria-label="Chiudi"]');
  await page.keyboard.press('Tab');
  await awaitFocus(page, 'dialog[open] input[type="number"]');
  await face.fill('7');
  assert.equal(await submit.isDisabled(), true);
  await page.keyboard.press('Enter');
  assert.equal(api.commands.length, 0);
  await face.fill('2');
  await assertFits(page, modal);
  await record(page, 'survivor-advancement-dm-390');
  api.changeSurvivorSource();
  await refreshCombat(page);
  await modal.getByText(/Riapri l’avanzamento/u).waitFor();
  assert.equal(await submit.isDisabled(), true);
  await page.keyboard.press('Escape');
  // The native dialog restores focus before Svelte unmounts it in the close event.
  await dialogNode.waitFor({state:'detached'});
  await page.waitForFunction(() => document.activeElement?.textContent?.trim() === 'Avanza al livello 2');
  assert.equal(api.commands.length, 0);

  await press(page, open);
  await face.fill('1');
  await ready.waitFor();
  const pending = api.holdNextWrite();
  await face.press('Enter');
  const request = await pending.requested;
  try {
    assert.equal(await submit.isDisabled(), true);
    checkEnvelope(request, api, 40, 'advanceSurvivor', {
      participantId:holderId, reference:{...survivorReference, revision:4}, expectedLevel:1, hitDieResult:1,
    });
  } finally {
    pending.reply();
  }
  await dialogNode.waitFor({state:'detached'});
  await region.getByText('Livello 2 · Dadi Vita 3d6').waitFor();
  const next = region.getByRole('button', {name:'Avanza al livello 3'});
  await press(page, next);
  await face.fill('6');
  await ready.waitFor();
  await face.press('Enter');
  await dialogNode.waitFor({state:'detached'});
  await region.getByText('Livello 3 · Dadi Vita 4d6').waitFor();
  assert.equal(await region.getByRole('button').count(), 0);
  await awaitFocus(page, 'h4[tabindex="-1"]:focus');
  assert.equal(api.commands.length, 2);
  checkEnvelope(api.commands[1], api, 41, 'advanceSurvivor', {
    participantId:holderId, reference:{...survivorReference, revision:4}, expectedLevel:2, hitDieResult:6,
  });
  await page.getByRole('button', {name:'Registro', exact:true}).click();
  await page.getByText(/PF massimi 25 → 30.*Dadi Vita 3d6 → 4d6.*Dado fisico 6/u).waitFor();
});

test('Avanzamento riservato al Dungeon Master per profili e istanze ammissibili', async t => {
  const { page, api } = await setup(t, 'dm', 'survivor', desktop);
  await page.getByRole('button', {name: new RegExp('^' + survivorName, 'u'), pressed: false}).click();
  const action = page.getByRole('button', {name:'Avanza al livello 2'});
  await action.waitFor();
  for (const status of ['no-source', 'undeclared', 'dead', 'summoned', 'object']) {
    api.changeSurvivorStatus(status);
    await refreshCombat(page);
    await action.waitFor({state:'hidden'});
    api.changeSurvivorStatus('eligible');
    await refreshCombat(page);
    await action.waitFor();
  }
  assert.equal(api.commands.length, 0);

  const player = await setup(t, 'player', 'survivor', compact);
  const active = player.api.reads[0].view.active;
  const controlled = active.participants.find(member => member.id === holderId);
  assert.equal(controlled.own, true);
  assert.equal(controlled.turnActive, true);
  assert.equal(active.currentRow, controlled.rowId);
  assert.equal(controlled.survivorAdvancement, undefined);
  const combat = player.page.getByRole('region', {name:'Combattimento'});
  const notice = `È il turno di ${survivorName}`;
  const status = combat.getByRole('status').filter({hasText:notice});
  await status.waitFor();
  assert.equal(await status.textContent(), notice);
  assert.equal(await player.page.getByRole('button', {name:/Avanza al livello/u}).count(), 0);
  const observer = await setup(t, 'other', 'survivor', desktop);
  assert.equal(observer.api.reads[0].view.active.participants.some(member => member.own), false);
  assert.equal(await observer.page.getByRole('button', {name:/Avanza al livello/u}).count(), 0);
});

test('Comunicazione del partecipante con lingue autorizzate e note consultive', async t => {
  for (const viewport of [compact, desktop]) {
    const { page, api } = await setup(t, 'dm', 'communication', viewport);
    await page.getByRole('button', { name: new RegExp('^' + survivorName, 'u'), pressed: false }).click();
    const panel = page.getByRole('region', { name: 'Comunicazione', exact: true });
    const spoken = panel.getByText('Lingua delle maree', { exact: true });
    await spoken.waitFor();
    await panel.getByText('Altre modalità di comunicazione al tavolo', { exact: true }).waitFor();
    const notes = panel.getByText(/Comprende il dialetto delle grotte senza parlarlo/u);
    assert.match(await notes.textContent(), /Telepatia entro 30 piedi, solo con chi comprende la Lingua delle maree/u);
    assert.match(await notes.textContent(), /trasmettere emozioni/u);
    assert.deepEqual(api.communicationReads[0], {
      releaseId: communicationReference.releaseId, revision: String(communicationReference.revision), includeLinks: 'true',
    });
    await assertFits(page, panel);
    await record(page, 'combat-communication-dm-' + viewport.width);
    await page.getByText('Voce del Compendium · ' + survivorName, { exact: true }).click();
    assert.equal(await page.getByText(restrictedLanguage, { exact: true }).count(), 0);
    assert.equal(await page.getByText('language.synthetic.maree', { exact: true }).count(), 0);

    api.authorizeCommunication(false);
    await refreshCombat(page);
    await spoken.waitFor({ state: 'hidden' });
    await notes.waitFor();
    assert.equal(await page.getByText('Voce del Compendium · ' + survivorName, { exact: true }).count(), 0);

    api.authorizeCommunication(true);
    api.changeCommunicationForm('active');
    await refreshCombat(page);
    const formLanguage = panel.getByText('Lingua lunare', { exact: true });
    await formLanguage.waitFor();
    assert.equal(await spoken.count(), 0);
    await panel.getByText('Con la telepatia comunica soltanto emozioni.', { exact: true }).waitFor();
    assert.deepEqual(api.communicationFormReads[0], {
      packId: communicationForm.packId, packVersion: communicationForm.packVersion,
      revision: String(communicationForm.revision), includeLinks: 'true',
    });
    api.changeCommunicationForm('blocked');
    await refreshCombat(page);
    await formLanguage.waitFor({ state: 'hidden' });
    await panel.getByText('Con la telepatia comunica soltanto emozioni.', { exact: true }).waitFor();
    api.changeCommunicationForm('suppressed');
    await refreshCombat(page);
    await spoken.waitFor();
    assert.equal(await formLanguage.count(), 0);
    assert.equal(api.commands.length, 0);
  }

  const player = await setup(t, 'player', 'communication', compact);
  await player.page.getByRole('status').filter({ hasText: 'È il turno di ' + survivorName }).waitFor();
  const controlled = player.api.reads[0].view.active.participants.find(member => member.id === holderId);
  assert.equal(controlled.own, true);
  assert.equal(controlled.reference, undefined);
  assert.equal(controlled.statBlock, undefined);
  assert.equal(await player.page.getByRole('region', { name: 'Comunicazione', exact: true }).count(), 0);
  assert.equal(await player.page.getByText(/Lingua delle maree|Telepatia entro 30 piedi/u).count(), 0);
  assert.deepEqual(player.api.communicationReads, []);
  assert.deepEqual(player.api.communicationFormReads, []);
});

test('Oggetti creati nella campagna conservano il controllo dopo il trasferimento', async t => {
  const { page, api } = await setup(t, 'dm', 'created-object-campaign', compact);
  await page.getByText('Oggetti creati nella campagna', {exact:true}).click();
  await page.getByRole('button', {name:'Sposta o collega'}).click();
  const panel = page.getByRole('dialog', {name:'Sposta o collega l’oggetto'});
  const confirm = panel.getByRole('button', {name:'Conferma'});
  assert.equal(await confirm.isDisabled(), true);
  await panel.getByLabel('Posizione', {exact:true}).fill('Piano di lavoro');
  await panel.getByLabel('Collega a un incontro').selectOption(api.id);
  await panel.getByLabel('Zona di prova', {exact:true}).check();
  await panel.getByLabel('Ho verificato tutte le aree di antimagia nella posizione indicata').check();
  await assertFits(page, panel);
  await confirm.click();
  await panel.waitFor({state:'hidden'});
  await page.getByText(/Piano di lavoro · Temporaneamente assente/u).waitFor();
  assert.equal(api.objectCommands.length, 1);
  assert.deepEqual(api.objectCommands[0].operation, {
    kind:'move',objectId:creatureId,encounterId:api.id,position:'Piano di lavoro',contactSourceIds:[itemId],
  });
  assert.equal(api.objectCommands[0].expectedObjectRevision, 1);
  assert.equal(api.objectCommands[0].expectedSessionId, api.session);

  api.closeObjectSession();
  await refreshCombat(page);
  await page.getByText(/Piano di lavoro · Temporaneamente assente/u).waitFor();
  assert.equal(await page.getByRole('button', {name:'Sposta o collega'}).isDisabled(), true);
  const player = await setup(t, 'player', 'created-object-campaign', compact);
  assert.equal(await player.page.getByText('Oggetti creati nella campagna', {exact:true}).count(), 0);
});

test('Talenti del sopravvissuto mostrano la scelta registrata e impediscono di ripeterla', async t => {
  const { page, api } = await setup(t, 'dm', 'survivor', compact);
  await page.getByRole('button', {name:new RegExp('^' + survivorName, 'u'), pressed:false}).click();
  assert.equal(await page.getByRole('button', {name:/Scegli talento di livello/u}).count(), 0);

  const dialog = page.getByRole('dialog', {name:'Scegli il talento del sopravvissuto'});
  const advance = page.getByRole('dialog', {name:'Avanza il sopravvissuto'});
  async function levelUp(level) {
    await press(page, page.getByRole('button', {name:`Avanza al livello ${level}`}));
    await advance.getByRole('spinbutton').fill('3');
    await advance.getByRole('button', {name:'Registra avanzamento'}).click();
    await advance.waitFor({state:'hidden'});
  }
  await levelUp(2);
  const two = page.getByRole('button', {name:'Scegli talento di livello 2'});
  await two.waitFor();
  api.changeSurvivorStatus('no-talents');
  await refreshCombat(page);
  await two.waitFor({state:'hidden'});
  api.changeSurvivorStatus('eligible');
  await refreshCombat(page);
  await press(page, two);
  await awaitFocus(page, 'dialog[open] [aria-label="Chiudi"]');
  await dialog.getByLabel('Talento').selectOption('ward-training');
  const submit = dialog.getByRole('button', {name:'Registra talento'});
  assert.equal(await submit.isDisabled(), true);
  await dialog.getByLabel('Tiro salvezza').selectOption('con');
  await press(page, submit);
  await dialog.waitFor({state:'hidden'});
  const detail = page.getByRole('region', {name:'Talenti del sopravvissuto'});
  await detail.getByText('Livello 2 · Resilienza · Costituzione').waitFor();
  assert.equal(await two.count(), 0);
  checkEnvelope(api.commands[1], api, 43, 'chooseSurvivorTalent', {
    participantId:holderId, reference:survivorReference, expectedLevel:2, level:2,
    choiceId:'ward-training', proficiencies:['con'],
  });

  await levelUp(3);
  const three = page.getByRole('button', {name:'Scegli talento di livello 3'});
  await press(page, three);
  assert.equal(await dialog.getByRole('option', {name:'Resilienza'}).count(), 0);
  await dialog.getByLabel('Prima abilità').selectOption('arcana');
  assert.equal(await dialog.getByLabel('Seconda abilità').getByRole('option', {name:'Arcano'}).isDisabled(), true);
  assert.equal(await submit.isDisabled(), true);
  await dialog.getByLabel('Seconda abilità').selectOption('sleight-of-hand');
  await press(page, submit);
  await dialog.waitFor({state:'hidden'});
  await detail.getByText('Livello 3 · Abile · Arcano, Rapidità di Mano').waitFor();
  assert.equal(await three.count(), 0);
  checkEnvelope(api.commands[3], api, 45, 'chooseSurvivorTalent', {
    participantId:holderId, reference:survivorReference, expectedLevel:3, level:3,
    choiceId:'field-practice', proficiencies:['arcana', 'sleight-of-hand'],
  });

  for (const role of ['player', 'other']) {
    const viewer = await setup(t, role, 'survivor', desktop);
    assert.equal(await viewer.page.getByRole('button', {name:/Scegli talento di livello/u}).count(), 0);
    assert.doesNotMatch(JSON.stringify(viewer.api.reads[0].view), /survivorTalents/u);
  }
});

test('Talenti del sopravvissuto seguono quantità e tipo della sola alternativa dichiarata', async t => {
  const { page, api } = await setup(t, 'dm', 'survivor', compact);
  await page.getByRole('button', {name:new RegExp('^' + survivorName, 'u'), pressed:false}).click();
  api.changeSurvivorStatus('single-talent');
  await refreshCombat(page);
  await press(page, page.getByRole('button',{name:'Avanza al livello 2'}));
  const advancement = page.getByRole('dialog',{name:'Avanza il sopravvissuto'});
  await advancement.getByRole('spinbutton').fill('3');
  await advancement.getByRole('button',{name:'Registra avanzamento'}).click();
  await advancement.waitFor({state:'hidden'});
  await press(page, page.getByRole('button',{name:'Scegli talento di livello 2'}));
  const form = page.getByRole('dialog',{name:'Scegli il talento del sopravvissuto'});
  assert.equal(await form.getByLabel('Talento').inputValue(), 'field-practice');
  assert.equal(await form.getByRole('option',{name:'Resilienza'}).count(), 0);
  assert.equal(await form.getByLabel('Prima abilità').count(), 0);
  await form.getByLabel('Tiro salvezza 1').selectOption('con');
  const second = form.getByLabel('Tiro salvezza 2');
  assert.equal(await second.getByRole('option',{name:'Costituzione'}).isDisabled(), true);
  await second.selectOption('wis');
  await press(page, form.getByRole('button',{name:'Registra talento'}));
  await form.waitFor({state:'hidden'});
  await page.getByText('Livello 2 · Riserva della guida · Costituzione, Saggezza').waitFor();
  checkEnvelope(api.commands[1], api, 42, 'chooseSurvivorTalent', {
    participantId:holderId, reference:survivorReference, expectedLevel:2, level:2,
    choiceId:'field-practice', proficiencies:['con', 'wis'],
  });
});

test('Scatto segue la disponibilità e invia soltanto la modalità scelta', async t => {
  const { page, api } = await setup(t, 'player', 'dash', compact);
  await page.getByRole('button', {name: /^Azione bonus di /u}).click();
  const bonus = page.getByRole('dialog', {name: 'Registra azione bonus'});
  await bonus.getByText('Lama dello Scatto').waitFor();
  assert.equal(await bonus.getByRole('checkbox', {name: 'Registra uno Scatto'}).count(), 0);
  await page.keyboard.press('Escape');
  await bonus.waitFor({state: 'hidden'});

  await page.getByRole('button', {name: /^Azione di /u}).click();
  const action = page.getByRole('dialog', {name: 'Registra azione'});
  await action.getByRole('checkbox', {name: 'Registra uno Scatto'}).check();
  await action.getByLabel('Velocità per questo Scatto').selectOption('fly');
  await assertFits(page, action);
  assert.equal(api.commands.length, 0);
  await action.getByRole('button', {name: 'Registra utilizzo'}).click();
  await action.waitFor({state: 'hidden'});
  assert.equal(api.commands.length, 1);
  checkEnvelope(api.commands[0], api, 12, 'economy', {
    participantId: bearerId, poolId: 'action', operation: 'spend', amount: 1, choice: 'dash', dashMode: 'fly',
  });
});


test('L’azione aggiuntiva registra soltanto un uso dichiarato e lascia disponibile l’azione ordinaria', async t => {
  const { page, api } = await setup(t, 'player', 'additional-action', compact);
  const extra = page.getByRole('button', {name: /^Azione aggiuntiva di /u});
  await extra.click();
  const dialog = page.getByRole('dialog', {name: 'Registra azione aggiuntiva'});
  const choice = dialog.getByLabel('Uso dell’azione aggiuntiva');
  assert.deepEqual(await choice.locator('option').allTextContents(), ['Scegli un uso', 'Schivata', 'Scatto']);
  const submit = dialog.getByRole('button', {name: 'Registra utilizzo'});
  assert.equal(await submit.isDisabled(), true);
  await choice.selectOption('dodge');
  assert.equal(await submit.isDisabled(), true);
  await dialog.getByRole('checkbox', {name: 'Confermo che l’utilizzo rispetta la regola al tavolo'}).check();
  await submit.click();
  await dialog.waitFor({state: 'hidden'});
  checkEnvelope(api.commands[0], api, 12, 'economy', {
    participantId: bearerId, poolId: 'effect-action:synthetic', operation: 'spend', amount: 1,
    choice: 'dodge', confirm: true,
  });
  assert.equal(await extra.isDisabled(), true);
  assert.equal(await page.getByRole('button', {name: /^Azione di /u}).isEnabled(), true);
});


for (const [edition, scenario, labels, selected] of [
  ['2014', 'additional-action-classic', ['Un attacco con arma', 'Usare un Oggetto'], 'useObject'],
  ['2024', 'additional-action-revised', ['Un attacco', 'Utilizzo'], 'utilize'],
]) {
  test(`La scelta fisica mostra gli usi della revisione ${edition}`, async t => {
    const { page, api } = await setup(t, 'player', scenario, compact);
    await page.getByRole('button', {name: /^Azione aggiuntiva di /u}).click();
    const dialog = page.getByRole('dialog', {name: 'Registra azione aggiuntiva'});
    const choices = dialog.getByLabel('Uso dell’azione aggiuntiva');
    assert.deepEqual(await choices.locator('option').allTextContents(), ['Scegli un uso', ...labels]);
    await choices.selectOption(selected);
    await dialog.getByRole('checkbox', {name: 'Confermo che l’utilizzo rispetta la regola al tavolo'}).check();
    await dialog.getByRole('button', {name: 'Registra utilizzo'}).click();
    await dialog.waitFor({state: 'hidden'});
    checkEnvelope(api.commands[0], api, 12, 'economy', {
      participantId: bearerId, poolId: 'effect-action:synthetic', operation: 'spend', amount: 1,
      choice: selected, confirm: true,
    });
  });
}
