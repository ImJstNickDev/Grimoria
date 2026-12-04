import assert from 'node:assert/strict';
import { readFile, mkdir, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { performance } from 'node:perf_hooks';
import { randomUUID } from 'node:crypto';

const origin = process.env.GRIMORIA_PUBLIC_ORIGIN ?? 'http://127.0.0.1:18581';
assert.ok(/^http:\/\/127\.0\.0\.1:\d+$/.test(origin), 'Use a disposable local campaign');
const output = process.env.GRIMORIA_QA_OUT;
const accountsFile = process.env.GRIMORIA_COMBAT_QA_ACCOUNTS;
assert.ok(output && accountsFile, 'Set GRIMORIA_QA_OUT and GRIMORIA_COMBAT_QA_ACCOUNTS');
const accounts = JSON.parse(await readFile(accountsFile, 'utf8'));
const playwright = process.env.GRIMORIA_PLAYWRIGHT
  ? await import(pathToFileURL(process.env.GRIMORIA_PLAYWRIGHT))
  : await import('../builder/node_modules/playwright-core/index.mjs');
const browser = await playwright.chromium.launch({ executablePath: process.env.GRIMORIA_QA_CHROMIUM });
const campaign = '/api/v1/campaigns/' + accounts.dm.campaign;
const settingsPath = '/api/v1/settings/me?campaign=' + accounts.dm.campaign;
const title = process.env.GRIMORIA_COMBAT_QA_TITLE ?? 'Presidio delle chiuse di Vetricciolo ' + new Date().toISOString().slice(11,23);
const combat = '.cb-encounter';
const errors = [];
const privateNote = 'Il capitano vigila sul ponte sommerso. Le pattuglie hanno il sigillo di ferro.';
const privacy = {excludedFrames:0, excludedPayloadLeaks:0, apiCacheEntries:0, shellCacheEntries:0};
const timings = {};
const button = (page, name) => page.getByRole('button', { name, exact: true }).filter({ visible: true });
const pause = delay => new Promise(resolve => setTimeout(resolve, delay));
await mkdir(output, { recursive: true });

async function read(role, path, method = 'GET', body) {
  const response = await fetch(origin + path, {
    method,
    headers: { Cookie: 'grimoria_session=' + accounts[role].token, 'Content-Type': 'application/json' },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const value = await response.json();
  assert.ok(response.ok,path + ' · ' + response.status + ' · ' + (value.error?.message ?? ''));
  return value;
}

async function reach(callback, text) {
  const start = performance.now();
  while (performance.now() - start < 8000) {
    if (await callback()) return +(performance.now() - start).toFixed(1);
    await pause(40);
  }
  assert.fail(text);
}

async function enter(role, name, viewport, light = false) {
  const context = await browser.newContext({ baseURL:origin, viewport, hasTouch:viewport.width <= 1024 });
  await context.addCookies([{ name:'grimoria_session', value:accounts[role].token, url:origin }]);
  if (light) await context.addInitScript(() => localStorage.setItem('grimoria.theme', 'light'));
  const page = await context.newPage();
  page.setDefaultTimeout(7500);
  if (role === 'excluded') {
    page.on('websocket', socket => socket.on('framereceived', ({payload}) => {
      privacy.excludedFrames++;
      if ([title, privateNote, 'Civetta di ebano', 'Sentinella delle chiuse'].some(marker => String(payload).includes(marker))) {
        privacy.excludedPayloadLeaks++;
      }
    }));
  }
  page.on('pageerror', error => errors.push(role + ' ' + error.message));
  page.on('response', response => {
    if (response.status() >= 400 && new URL(response.url()).pathname.endsWith('/combat/commands'))
      void response.json().then(body => console.error(role, response.status(), body.error?.message));
  });
  await page.goto('/');
  await page.getByRole('button', {name, exact:false}).first().click();
  if (role === 'dm' || role === 'secondDm') await button(page, 'Combattimento').click();
  return { context, page };
}

async function screenshot(page, name) {
  await page.evaluate(() => document.fonts.ready);
  await page.screenshot({path:join(output, name + '.png')});
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1), true, name + ' overflow');
}

async function command(page, action, confirm = 'Conferma') {
  await button(page, action).click();
  await button(page.getByRole('dialog'), confirm).click();
}

async function setTotal(page, row, total) {
  await button(page, 'Modifica il totale di ' + row).click();
  const dialog = page.getByRole('dialog');
  await dialog.getByRole('textbox',{name:'Totale fisico, modificatore incluso',exact:true}).fill(String(total));
  await button(dialog, 'Conferma').click();
  await dialog.waitFor({ state:'hidden' });
}

const creatureName = 'Cavaliere dell’ultimo argine';
async function ensureCreature() {
  const catalog = campaign + '/catalog';
  const query = '/search?' + new URLSearchParams({q:creatureName,kind:'creature',lang:'it'});
  const existing = (await read('dm',catalog+query)).items.find(item => item.id === 'creature.combat-qa.ultimo-argine');
  if (existing) return existing;
  const entry = {
    id:'creature.combat-qa.ultimo-argine',kind:'creature',source:'combat-qa',revision:1,visibility:'dm',relations:[],
    translations:{
      it:{name:creatureName,description:'Il guardiano del ponte custodisce un sigillo di ferro annerito.'},
      en:{name:'Knight of the Last Embankment',description:'The bridge watch carries a blackened iron seal.'},
    },
    data:{statBlock:{
      type:'Umanoide',size:'medium',armorClass:17,hitPoints:36,
      movement:[{mode:'walk',feet:30}],abilities:{str:14,dex:12,con:15,int:10,wis:13,cha:9},
      senses:['Vista crepuscolare'],skills:[{name:'Percezione',bonus:3}],
      traits:[{name:'Giuramento dell’argine',description:'Il cavaliere custodisce il ponte sotto l’ultima lanterna.'}],
      actions:[{name:'Lancia delle chiuse',description:'Consulta al tavolo il bersaglio e il tiro fisico.'}],
      reactions:[{name:'Parata',description:'Alza lo scudo e chiama le sentinelle.'}],
    }},
  };
  const drafts = (await read('dm', catalog+'/drafts')).drafts;
  const previous = drafts.find(row => row.entry.id === entry.id);
  const draft = previous ? await read('dm', catalog+'/drafts/'+previous.id, 'PUT', {entry,version:previous.version})
    : await read('dm', catalog+'/drafts', 'POST', {entry});
  const release = await read('dm', catalog+'/publish', 'POST', {
    drafts:[{id:draft.id,version:draft.version}],scope:'campaign',manifest:{
      id:'fixture.combat-qa',version:'1.0.0',name:'Creature di prova',schemaVersion:1,
      sources:[{id:'combat-qa',name:'Creature di prova',edition:'system',family:'combat-qa'}],
      languages:['en','it'],dependencies:[],
    },
  });
  const lock=await read('dm',catalog+'/lock');
  await read('dm',catalog+'/lock','PUT',{ruleset:'2024',releaseIds:[...lock.releaseIds,release.releaseId],expectedReleaseIds:lock.releaseIds});
  const creature=(await read('dm',catalog+query)).items.find(item => item.id === entry.id);
  assert.ok(creature, 'Versioned creature visible in the authorized catalog');
  return creature;
}

async function publishCinema() {
  const narrative = campaign + '/narrative';
  const program = await read('dm', narrative + '/program');
  const library = await read('dm', narrative + '/library?kind=sequence');
  const doc = library.items.at(0);
  assert.ok(doc, 'Seed a sequence in the disposable campaign');
  const recipient = program.recipients.find(person => person.characterId === accounts.a.character);
  assert.ok(recipient);
  const command = () => ({protocolVersion:1,commandId:randomUUID(),expectedMembershipEpoch:program.membershipEpoch});
  await read('dm', narrative + '/program', 'POST', {
    ...command(), expectedProgramRevision:program.programRevision,
    documentId:doc.id, revision:doc.revision, source:'draft', all:false,
    recipients:[{accountId:recipient.accountId,characterId:recipient.characterId}],
    notice:{mode:'cinematic',dismissible:false,deferrable:false,priority:0},
  });
  return async () => {
    const current=(await read('a',narrative+'/program')).current;
    if (!current?.playbacks?.[0] || current.notice.mode !== 'cinematic') return;
    const playback=current.playbacks[0];
    await read('dm', narrative + '/program/' + current.id + '/playback/' + playback.id, 'PUT', {
      ...command(), expectedProgramRevision:(await read('dm', narrative+'/program')).programRevision,
      expectedPlaybackRevision:playback.revision, action:'end',
    });
  };
}

async function seedItem(prep, name, hp, group = '', quantity = 1) {
  await button(prep, 'Creatura improvvisata').click();
  await prep.getByLabel('Nome', {exact:true}).fill(name);
  await prep.getByLabel('PF iniziali').fill(String(hp));
  await prep.getByLabel('Esemplari').fill(String(quantity));
  if (group) await prep.getByLabel('Gruppo di iniziativa').fill(group);
  await prep.getByText('Visibilità per il gruppo',{exact:true}).click();
  await prep.getByLabel('Identità',{exact:true}).check();
  await prep.getByLabel('Salute qualitativa',{exact:true}).check();
  await prep.getByLabel('Condizioni divulgabili',{exact:true}).check();
  await prep.getByText('Visibilità per il gruppo',{exact:true}).click();
}

let endCinema;
let previousDensity;
try {
  await ensureCreature();
  previousDensity = (await read('secondDm', settingsPath)).density;
  await read('secondDm', settingsPath, 'PUT', {density:'compact'});
  const {name} = await read('dm', campaign);
  assert.equal((await read('dm', campaign + '/combat')).active, null, 'Use an isolated campaign with an open session and no active combat');
  const [{page:dm}, {page:co}, {page:one,context:oneContext}, {page:two}, {page:excluded}] = await Promise.all([
    enter('dm', name, {width:1440,height:900}),
    enter('secondDm', name, {width:1280,height:800}, true),
    enter('a', name, {width:360,height:800}, true),
    enter('b', name, {width:820,height:1180}),
    enter('excluded', name, {width:320,height:680}),
  ]);
  await button(dm, 'Nuovo incontro').click();
  const prep = dm.getByRole('region',{name:'Preparazione dell’incontro'});
  await prep.getByLabel('Titolo', {exact:true}).fill(title);
  await prep.getByLabel('Note private', {exact:true}).fill(privateNote);
  await button(prep,'Dal Compendium').click();
  const catalog = prep.getByRole('region',{name:'Creature del Compendium'});
  await catalog.getByLabel('Cerca nel Compendium').fill(creatureName);
  const option = catalog.getByRole('button',{name:new RegExp(creatureName)});
  await option.waitFor();
  await screenshot(dm,'01-preparazione-compendium');
  await option.click();
  await prep.getByText('Visibilità per il gruppo',{exact:true}).click();
  await prep.getByLabel('Identità',{exact:true}).check();
  await prep.getByLabel('Salute qualitativa',{exact:true}).check();
  await prep.getByLabel('Condizioni divulgabili',{exact:true}).check();
  await seedItem(prep, 'Sentinella delle chiuse', 11, 'Pattuglia delle lanterne spente', 3);
  await seedItem(prep, 'Civetta di ebano', 7);
  await prep.getByLabel('Ruolo').selectOption('familiar');
  await prep.getByLabel('Controllore').selectOption(accounts.a.character);
  await button(prep,'Salva incontro').click();
  await button(dm,title).waitFor();
  await screenshot(dm,'02-libreria');
  await button(dm,'Avvia '+title).click();
  const start = dm.getByRole('dialog',{name:'Partecipanti all’incontro'});
  await start.getByLabel(accounts.excluded.name,{exact:true}).uncheck();
  await button(start,'Avvia incontro').click();
  await dm.locator(combat).waitFor();
  await button(co,'Incontro attivo').click();
  await co.locator(combat).waitFor();
  assert.equal(await excluded.locator('.combat-player').count(),0);
  assert.equal((await read('excluded',campaign+'/combat')).active,null);
  await command(dm,'Tirate iniziativa','Invia richiesta');
  const roll = one.getByRole('dialog',{name:'Richiesta di tiro',exact:true});
  await roll.getByRole('heading',{name:'Tira iniziativa',exact:true}).waitFor();
  await button(roll,'Inserisci totale').click();
  const physical = roll.getByRole('textbox',{name:'Totale del tiro fisico, modificatori inclusi',exact:true});
  await physical.fill('16');
  await screenshot(one,'03-tiro-fisico-telefono');
  // Another command can update Combat while the player has an unsent total.
  await setTotal(dm,'Pattuglia delle lanterne spente',12);
  await reach(async () => await physical.inputValue() === '16','Il totale digitato deve sopravvivere a un aggiornamento');
  await button(roll,'Invia totale').click();
  await roll.waitFor({state:'hidden'});
  await reach(async () => (await button(dm, 'Modifica il totale di ' + accounts.a.name).innerText()).trim() === '16','Il totale 16 ricevuto dal Dungeon Master');
  await setTotal(dm,accounts.b.name,10);
  await setTotal(dm,'Cavaliere dell’ultimo argine',20);
  await setTotal(dm,'Civetta di ebano',9);
  const started = performance.now();
  await button(dm,'Inizia i turni').click();
  await dm.getByText('Combattimento in corso · Round 1',{exact:true}).waitFor();
  await one.locator('.cb-expand').waitFor();
  timings.startVisibleMs = +(performance.now() - started).toFixed(1);
  await one.locator('.cb-expand').click();
  await one.getByRole('list',{name:'Ordine di iniziativa'}).getByText('Cavaliere dell’ultimo argine',{exact:false}).waitFor();
  assert.equal(await one.getByText('Pattuglia delle lanterne spente',{exact:false}).count(),0);
  await screenshot(dm,'04-workspace-turno-shadowfell');
  await screenshot(co,'05-workspace-turno-celestia');
  await screenshot(one,'06-discover-telefono');

  // A turn arrives behind Locked Live. The Combat bar restores only the current notice.
  endCinema = await publishCinema();
  await one.getByRole('dialog',{name:'Live',exact:true}).waitFor();
  await one.locator('.combat-player').waitFor({state:'hidden'});
  await button(dm,'Prossimo turno').click();
  await dm.locator('.cb-turn-context').getByText(accounts.a.name,{exact:true}).waitFor();
  assert.equal(await one.locator('.combat-player').isVisible(),false);
  const baseline = performance.now();
  await endCinema();
  endCinema = undefined;
  await reach(async () => await one.locator('.cb-expand').isVisible() && (await one.locator('.cb-expand').innerText()).includes('È il tuo turno'),'Avviso dopo Live');
  timings.turnAfterLiveMs = +(performance.now() - baseline).toFixed(1);
  assert.equal(await one.locator('.cb-expand').getAttribute('aria-expanded'), 'false');
  await one.locator('.cb-expand').click();
  await screenshot(two,'07-barra-giocatore-ipad');
  await button(dm,'Prossimo turno').click();
  await dm.locator('.cb-turn-context').getByText('Pattuglia delle lanterne spente',{exact:true}).waitFor();
  await one.getByRole('list',{name:'Ordine di iniziativa'}).getByText('Sentinella delle chiuse 1',{exact:false}).waitFor();
  await button(dm,'Prossimo turno').click();
  await reach(async () => (await two.locator('.cb-expand').innerText()).includes('È il tuo turno'),'Avviso del turno ad Ada');
  const economy = two.locator('.turn-pools').first();
  await economy.getByRole('button',{name:/^Azione di /}).click();
  const track = two.getByRole('dialog',{name:'Registra azione'});
  await button(track,'Registra utilizzo').click();
  await track.waitFor({state:'hidden'});
  await economy.getByRole('button',{name:/^Movimento/}).click();
  const movement = two.getByRole('dialog',{name:'Registra movimento'});
  await movement.getByLabel('Metri percorsi').fill('1,5');
  await button(movement,'Registra utilizzo').click();
  await movement.waitFor({state:'hidden'});
  await screenshot(two,'08-action-economy-tablet');
  await button(dm,'Prossimo turno').click();
  await reach(async () => (await one.locator('.cb-expand').innerText()).includes('È il turno del tuo famiglio'),'Avviso del turno della civetta');
  await screenshot(one,'08-famiglio-telefono');
  assert.equal(await one.getByRole('button',{name:/turno (successivo|precedente)|prossimo turno/i}).count(),0);

  const knight = dm.getByRole('button',{name:/^Cavaliere dell’ultimo argine Nemico/});
  await knight.click();
  const damage = dm.getByRole('region',{name:'Partecipante selezionato'});
  await button(damage,'Registra danno').click();
  const hurt = dm.getByRole('dialog',{name:'Punti ferita · Cavaliere dell’ultimo argine'});
  await hurt.waitFor();
  await hurt.getByRole('textbox',{name:'Quantità',exact:true}).filter({visible:true}).fill('12');
  await screenshot(dm,'09-registra-danno');
  await button(hurt,'Applica danno').click();
  await hurt.waitFor({state:'hidden'});
  await reach(async () => (await read('dm',campaign+'/combat')).active.participants.find(p => p.name === 'Cavaliere dell’ultimo argine')?.hp === 24,'Danno registrato sulla singola creatura');
  await button(damage,'Applica').click();
  const apply = dm.getByRole('dialog',{name:'Applica una condizione o un effetto'});
  await apply.getByRole('combobox',{name:'Condizione',exact:true}).selectOption('prone');
  await apply.getByLabel('Nome dell’effetto').fill('Prono');
  await button(apply,'Conferma applicazione').click();
  await apply.waitFor({state:'hidden'});
  await damage.getByText('Dettagli e durata di Prono',{exact:true}).click();
  await button(damage,'Imposta durata').click();
  const duration = dm.getByRole('dialog',{name:'Durata nei turni'});
  await duration.getByLabel('Round residui').fill('3');
  await button(duration,'Salva durata').click();
  await duration.waitFor({state:'hidden'});
  await screenshot(dm,'10-ancoraggio');

  await button(dm,'Discover').click();
  const mode = dm.getByRole('dialog',{name:'Visibilità dell’iniziativa'});
  await mode.getByRole('combobox',{name:'Modalità'}).selectOption('public');
  await button(mode,'Conferma').click();
  await mode.waitFor({state:'hidden'});
  await reach(async () => (await read('a',campaign+'/combat')).active.mode === 'public','Public visibile ai destinatari');
  await screenshot(one,'11-public-telefono');
  await button(dm,'Public').click();
  await mode.getByRole('combobox',{name:'Modalità'}).selectOption('hidden');
  await button(mode,'Conferma').click();
  await mode.waitFor({state:'hidden'});
  await reach(async () => await one.getByRole('list',{name:'Ordine di iniziativa'}).getByText('Cavaliere dell’ultimo argine',{exact:false}).count() === 0,'In Hidden il cavaliere deve scomparire');
  assert.doesNotMatch(JSON.stringify((await read('a',campaign+'/combat')).active), /Cavaliere|Pattuglia|statBlock|maxHp/);
  const hidden = await one.evaluate(async path => {
    const response = await fetch(path, {cache:'no-store'});
    return {snapshot:await response.json(), cacheControl:response.headers.get('Cache-Control')};
  }, campaign + '/combat');
  assert.match(hidden.cacheControl,/no-store/);
  const hiddenBody = JSON.stringify(hidden.snapshot);
  for (const marker of [privateNote,creatureName,'Sentinella delle chiuse']) assert.ok(!hiddenBody.includes(marker));
  await screenshot(one,'11-hidden-telefono');
  await oneContext.setOffline(true);
  await oneContext.setOffline(false);
  await reach(async () => await one.locator('.cb-expand').isVisible(),'La barra si riprende dopo la riconnessione');

  for (const [width,height] of [[1920,1080],[1280,800],[1180,820],[820,1180],[360,800],[320,680]]) {
    await dm.setViewportSize({width,height});
    await dm.locator('.cb-encounter').evaluate(element => element.scrollIntoView({block:'start'}));
    if (width <= 760) {
      await button(dm,'Iniziativa').click();
      const next = await button(dm,'Prossimo turno').boundingBox();
      assert.ok(next && next.width >= 44 && next.height >= 44 && next.height <= 64,'Controllo del turno compatto e raggiungibile');
    }
    await screenshot(dm,`12-dm-${width}x${height}`);
  }
  await command(dm,'Concludi','Concludi incontro');
  await reach(async () => (await read('dm',campaign+'/combat')).active === null,'Conclusione consolidata');
  await reach(async () => await one.locator('.combat-player').count() === 0,'Barra scompare alla conclusione');

  await dm.setViewportSize({width:1440,height:900});
  await button(dm,'Libreria').click();
  await button(dm,'Improvvisa incontro').click();
  await dm.getByLabel('Titolo',{exact:true}).fill('Presidio delle chiuse di Vetricciolo · ritorno');
  await button(dm,'Scegli i partecipanti').click();
  const nextEncounter = dm.getByRole('dialog',{name:'Partecipanti all’incontro'});
  await nextEncounter.getByLabel(accounts.a.name,{exact:true}).uncheck();
  await nextEncounter.getByLabel(accounts.excluded.name,{exact:true}).uncheck();
  await button(nextEncounter,'Avvia incontro').click();
  await dm.locator(combat).waitFor();
  await button(dm,'Rinforzi').click();
  const reinforcements = dm.getByRole('dialog',{name:'Aggiungi rinforzi'});
  await reinforcements.getByRole('combobox',{name:'Aggiungi'}).selectOption('return');
  await reinforcements.getByRole('combobox',{name:'Incontro concluso'}).selectOption({label:title+' · Round 1'});
  const creatures = reinforcements.getByRole('combobox',{name:'Creatura',exact:true});
  await creatures.getByRole('option',{name:creatureName+' · 24 / 36 PF'}).waitFor({state:'attached'});
  await creatures.selectOption({label:creatureName+' · 24 / 36 PF'});
  await screenshot(dm,'13-richiamo-sospeso');
  await button(reinforcements,'Richiama creatura').click();
  await reinforcements.waitFor({state:'hidden'});
  await setTotal(dm,accounts.b.name,20);
  await setTotal(dm,creatureName,10);
  await button(dm,'Inizia i turni').click();
  await dm.getByText('Combattimento in corso · Round 1',{exact:true}).waitFor();
  await dm.getByRole('button',{name:/^Cavaliere dell’ultimo argine Nemico/}).click();
  const effectPanel = dm.getByRole('region',{name:'Condizioni ed effetti'});
  await effectPanel.getByText('Conteggio sospeso · 3 round',{exact:true}).waitFor();
  await effectPanel.getByText('Dettagli e durata di Prono',{exact:true}).click();
  await button(effectPanel,'Riprendi conteggio').click();
  const resume = dm.getByRole('dialog',{name:'Riprendi conteggio'});
  await screenshot(dm,'14-ripresa-effetto');
  await button(resume,'Riprendi conteggio').click();
  await resume.waitFor({state:'hidden'});
  await button(dm,'Prossimo turno').click();
  await effectPanel.getByText('2 round residui',{exact:true}).waitFor();
  await command(dm,'Concludi','Concludi incontro');
  const cached = await excluded.evaluate(async () => {
    const keys = await caches.keys();
    const entries = (await Promise.all(keys.map(async key => (await (await caches.open(key)).keys()).map(r => new URL(r.url).pathname)))).flat();
    return {shell:entries.length, api:entries.filter(path => path.startsWith('/api/')).length};
  });
  privacy.apiCacheEntries = cached.api;
  privacy.shellCacheEntries = cached.shell;
  assert.ok(cached.shell > 0 && privacy.excludedFrames > 0);
  assert.equal(privacy.excludedPayloadLeaks,0);
  assert.equal(privacy.apiCacheEntries,0);
  assert.deepEqual(errors,[]);
  await writeFile(join(output,'journey.json'),JSON.stringify({browser:browser.version(),timings,privacy,checks:['library','versioned creature','requests','groups','familiar','auth','public','discover','hidden','cinematic priority','economy','effects','suspended effect recall','reconnect','responsive','compact']},null,2));
  console.log('Percorso del Dungeon Master e del giocatore qualificato in Chromium.');
} finally {
  if (endCinema) await endCinema().catch(() => {});
  if (previousDensity !== undefined) await read('secondDm',settingsPath,'PUT',{density:previousDensity}).catch(() => {});
  await browser.close();
}
