import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { mkdir, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { evidence, origin, playwright, readBaseline, signIn } from './checkpoint-fixture.mjs';

assert.equal(process.env.GRIMORIA_QA_DISPOSABLE, '1', 'Run on a disposable clone seeded from v0.5.1');
const output = join(evidence, 'rest-recovery-web');
await mkdir(output, { recursive: true });
const fixture = await readBaseline();
const campaign = fixture.path;
const ir = fixture.sheets.transcribed;
const ada = fixture.sheets.guided;
const character = campaign + '/characters/' + ir.id;
const second = campaign + '/characters/' + ada.id;
const checks = [];
const errors = [];
const screenshots = [];
const browser = await playwright.chromium.launch({ executablePath: process.env.GRIMORIA_QA_CHROMIUM });
const contexts = [];
const button = (parent, name) => parent.getByRole('button', { name, exact: true });
const nav = page => page.getByRole('navigation', { name: 'Navigazione campagna' });
const tabs = page => page.getByRole('tablist', { name: 'Sezioni della scheda' });
let stage = 'inizializzazione';

async function open(role, { width, height, theme = 'dark', touch = false }) {
  const context = await browser.newContext({ baseURL: origin, viewport: { width, height }, locale: 'it-IT',
    isMobile: touch, hasTouch: touch, serviceWorkers: 'block' });
  contexts.push(context);
  await context.addInitScript(preference => localStorage.setItem('grimoria.theme', preference), theme);
  const request = await signIn(context, fixture.actors[role]);
  const page = await context.newPage();
  page.setDefaultTimeout(15_000);
  page.on('pageerror', error => errors.push({ role, message: error.message }));
  const frames = [];
  page.on('websocket', socket => {
    if (new URL(socket.url()).searchParams.get('transport') === 'websocket') {
      socket.on('framereceived', ({ payload }) => frames.push(payload));
    }
  });
  await page.goto('/');
  await button(page, fixture.campaignName).or(page.getByRole('button', { name: fixture.campaignName })).first().click();
  await nav(page).waitFor();
  return { role, page, context, request, frames };
}

async function snapshot(page, file) {
  const dimensions = await page.evaluate(async () => {
    await document.fonts.ready;
    return { width: innerWidth, height: innerHeight, scrollWidth: document.documentElement.scrollWidth,
      theme: document.documentElement.dataset.theme };
  });
  assert.ok(dimensions.scrollWidth <= dimensions.width + 1, `${file} supera la larghezza del viewport`);
  await page.screenshot({path: join(output, file + '.png'), animations: 'disabled'});
  screenshots.push({ file: file + '.png', ...dimensions });
}

async function enterSheet(page, name) {
  if (!await tabs(page).isVisible()) {
    const open = button(page, 'Apri scheda di ' + name);
    if (!await open.isVisible() && await button(nav(page),'Personaggi').isVisible()) await button(nav(page),'Personaggi').click();
    await open.or(tabs(page)).first().waitFor();
    if (await open.isVisible()) await open.click();
  }
  await tabs(page).waitFor();
  await page.getByText(name, { exact: true }).first().waitFor();
}

async function read(actor, target) {
  return (await actor.request(target)).value;
}

const ids = state => ({expectedMembershipEpoch: state.membershipEpoch, expectedSessionId: state.sessionId});
const command = (state, next) => ({ protocolVersion: 1, commandId: randomUUID(), ...ids(state), expectedRevision: state.revision, ...next });
const post = (actor, target, body, status = 200) => actor.request(target, { method: 'POST', body, status });
const responseFor = (page, method, path) => page.waitForResponse(response => response.request().method() === method &&
  new URL(response.url()).pathname === '/api/v1' + path);

async function assertResponse(response, status) {
  assert.equal(response.status(), status, await response.text());
  return status === 204 ? null : response.json();
}

try {
  stage = 'navigazione di campagna';
  const [player, peer, dm, secondDm] = await Promise.all([
    open('transcribed', { width: 820, height: 1180, theme: 'light', touch: true }),
    open('guided', { width: 390, height: 844, theme: 'dark', touch: true }),
    open('dm', { width: 1280, height: 800 }),
    open('secondDm', { width: 1180, height: 820, touch: true }),
  ]);
  for (const [client, name] of [[player, ir.name], [peer, ada.name], [dm, ir.name], [secondDm, ir.name]]) {
    await enterSheet(client.page, name);
    assert.deepEqual((await tabs(client.page).getByRole('tab').allTextContents()).map(text => text.trim()),
      ['Generale', 'Risorse', 'Magia', 'Inventario', 'Profilo']);
    assert.equal(await button(client.page, 'Tutti i personaggi').count(), 1);
    assert.equal(await button(client.page, 'Tutte le campagne').count(), 0);
  }
  await snapshot(dm.page, '1280x800-dm-scheda');
  await snapshot(player.page, '820x1180-player-scheda');
  await snapshot(peer.page, '390x844-player-scheda');
  await snapshot(secondDm.page, '1180x820-dm-scheda');
  for (const [client, name] of [[dm, ir.name], [peer, ada.name]]) {
    await button(client.page, 'Tutti i personaggi').click();
    await button(client.page, 'Tutte le campagne').waitFor();
    await button(client.page, 'Apri scheda di ' + name).waitFor();
    assert.equal(await tabs(client.page).count(), 0);
    await snapshot(client.page, `lista-personaggi-${client.role}`);
    await button(client.page, 'Tutte le campagne').click();
    await client.page.getByRole('button', { name: fixture.campaignName }).click();
    await nav(client.page).waitFor();
    await enterSheet(client.page, name);
  }
  checks.push('Quattro sessioni indipendenti e transizione scheda → personaggi → campagne per Il Dungeon Master e il giocatore');

  stage = 'sessione e autorizzazioni';
  await button(nav(dm.page), 'Sessione').click();
  const started = responseFor(dm.page, 'POST', campaign + '/sessions');
  await button(dm.page, 'Avvia sessione').click();
  const session = await assertResponse(await started, 200);
  const playerRest = character + '/rests';
  const campaignRest = campaign + '/rests';
  const effects = character + '/effects';
  await peer.request(playerRest, {status:[403,404]});
  await player.request(campaignRest, {status:[403,404]});
  await peer.request(effects, {status:[403,404]});
  const initialPeer = await read(peer, second + '/runtime');
  const roster = await read(dm, campaignRest);
  assert.equal(roster.sessionId, session.id);
  assert.deepEqual(roster.participants.map(p => p.characterId).sort(), [ir.id, ada.id].sort());
  const ownRest = await read(player, playerRest);
  await post(player, campaignRest, {protocolVersion:1, commandId:randomUUID(), ...ids(ownRest), requirementsConfirmed:true,
    kind:'short', participants:[{characterId:ir.id, expectedRevision:ownRest.revision}]}, [403,404]);

  stage = 'riposo breve e dadi vita';
  const restForm = dm.page.getByRole('region', {name:'Dichiara un riposo'});
  await restForm.getByRole('radio', {name:'Riposo breve', exact:true}).check();
  await restForm.getByRole('checkbox', {name:ir.name, exact:true}).check();
  await restForm.getByRole('checkbox', {name:'Confermo i requisiti del riposo', exact:true}).check();
  await restForm.evaluate(form=>form.scrollIntoView({block:'start'}));
  await snapshot(dm.page, '1280x800-dm-riposo-breve');
  const shortSent = responseFor(dm.page, 'POST', campaignRest);
  await button(restForm, 'Dichiara riposo').click();
  const shortResponse = await shortSent;
  const short = await assertResponse(shortResponse, 200);
  assert.deepEqual(short.participants.map(p=>p.characterId), [ir.id]);
  assert.deepEqual((await post(dm, campaignRest, shortResponse.request().postDataJSON())).value, short);
  assert.equal((await read(peer, second + '/runtime')).revision, initialPeer.revision);
  const shortView = await read(player, playerRest);
  const pendingShort = shortView.pending.find(p=>p.restId===short.restId);
  assert.ok(pendingShort);
  const diceChoice = pendingShort.choices.find(p=>p.choice.kind==='spendHitDice');
  assert.ok(diceChoice?.canResolve);
  const die = diceChoice.choice.dice.find(d=>d.faces===8);
  const resolvePath = playerRest + '/' + short.restId + '/choices';
  await post(peer, resolvePath, command(shortView, {choiceId:diceChoice.id,
    resolution:{kind:'spendHitDice', rolls:[{resourceId:die.resourceId,result:4}]}}), [403,404]);
  await player.page.reload();
  await player.page.getByRole('button',{name:fixture.campaignName}).click();
  await enterSheet(player.page,ir.name);
  const resumedShort = (await read(player,playerRest)).pending.find(p=>p.restId===short.restId);
  assert.ok(resumedShort.choices.some(choice=>choice.id===diceChoice.id));
  const restTrigger = button(player.page, 'Riepilogo del riposo');
  await restTrigger.waitFor();
  await restTrigger.click();
  const restDialog = player.page.getByRole('dialog');
  await restDialog.waitFor();
  await snapshot(player.page, '820x1180-player-scelta-riposo');
  const beforeShort = await read(player, character + '/hp');
  const resolution = {kind:'spendHitDice', rolls:[{resourceId:die.resourceId,result:4}]};
  const choiceCommand = command(shortView, {choiceId:diceChoice.id, resolution});
  await restDialog.getByRole('textbox',{name:/d8 ·/}).fill('4');
  const resolutionSent = responseFor(player.page,'POST',resolvePath);
  await button(restDialog,'Conferma scelta').click();
  const resolutionResponse = await resolutionSent;
  const applied = await assertResponse(resolutionResponse,200);
  assert.deepEqual(resolutionResponse.request().postDataJSON().resolution,choiceCommand.resolution);
  assert.deepEqual((await post(player,resolvePath,resolutionResponse.request().postDataJSON())).value,applied);
  const afterShort = await read(secondDm, character + '/hp');
  assert.equal(afterShort.hitPoints.current, Math.min(beforeShort.hitPoints.maximum, beforeShort.hitPoints.current + 4 + diceChoice.choice.constitutionModifier));
  assert.equal((await read(player, character + '/runtime')).resources.find(r=>r.id===die.resourceId).current, die.current-1);
  await player.page.keyboard.press('Escape');
  checks.push('Riposo breve dichiarato dalla UI per un personaggio, scelta ritrovata dopo il reload, tiro fisico d8 autorizzato e retry senza doppio consumo e saldi del secondo giocatore invariati');

  stage = 'riposo lungo condiviso';
  await button(nav(secondDm.page), 'Sessione').click();
  const longForm = secondDm.page.getByRole('region',{name:'Dichiara un riposo'});
  await longForm.getByRole('radio', {name:'Riposo lungo', exact:true}).check();
  await button(longForm,'Seleziona tutti').click();
  for (const who of [ir.name, ada.name]) {
    const reason = longForm.getByRole('textbox',{name:'Motivo della deroga per '+who});
    if (await reason.isVisible()) await reason.fill('Il tavolo conferma la regola per questa prova sintetica.');
  }
  await longForm.getByRole('checkbox', {name:'Confermo i requisiti del riposo', exact:true}).check();
  await longForm.evaluate(form=>form.scrollIntoView({block:'start'}));
  await snapshot(secondDm.page, '1180x820-dm-riposo-lungo');
  const longSent = responseFor(secondDm.page, 'POST', campaignRest);
  await button(longForm, 'Dichiara riposo').click();
  const long = await assertResponse(await longSent, 200);
  assert.deepEqual(long.participants.map(p=>p.characterId).sort(), [ir.id, ada.id].sort());
  const afterLong = await read(player, character + '/hp');
  const resources = (await read(player, character + '/runtime')).resources;
  assert.equal(afterLong.hitPoints.current, afterLong.hitPoints.maximum);
  for (const r of resources.filter(r=>r.kind==='spellSlot' || r.kind==='hitDie')) assert.equal(r.current,r.maximum,r.label ?? r.kind);
  checks.push('Il secondo Dungeon Master dichiara il riposo lungo selezionando tutti; PF, slot e Dadi Vita riempiti nella scheda trascritta');

  stage = 'effetto operativo e realtime';
  await enterSheet(dm.page, ir.name);
  await enterSheet(secondDm.page, ir.name);
  const baseArmor = (await read(player,character+'/sheet')).runtimeStatistics.values['armor.class']?.value;
  const baseEffects = await read(player, effects);
  assert.equal(baseEffects.canManage, false);
  const initialEffects = baseEffects.effects.length;
  const name = 'Scudo opaco del Faro QA';
  const description = 'Regola sintetica privata di Iria, invisibile al pari.';
  const effect = { name, description, concentration:true, modifiers:[{kind:'armorClass',amount:3},{kind:'resistance',damageType:'fire'}] };
  await post(player, effects, command(baseEffects, {operation:{kind:'apply',effect}}), [403,404]);
  const trigger = page => page.getByRole('button',{name:/^Effetti attivi, /});
  await trigger(dm.page).click();
  const drawer = dm.page.getByRole('dialog',{name:'Effetti attivi'});
  await button(drawer,'Applica effetto').click();
  await drawer.getByLabel('Nome dell’effetto').fill(name);
  await drawer.getByLabel('Descrizione e regole da risolvere al tavolo').fill(description);
  await drawer.getByLabel('Concentrazione',{exact:true}).check();
  await button(drawer,'Aggiungi modificatore').click();
  await drawer.getByLabel('Tipo di modificatore').selectOption('armorClass');
  await drawer.getByLabel('Variazione').fill('3');
  await button(drawer,'Inserisci modificatore').click();
  await snapshot(dm.page,'1280x800-dm-modifica-effetto');
  const effectSent = responseFor(dm.page,'POST',effects);
  await button(drawer,'Conferma applicazione').click();
  const effectReceipt = await assertResponse(await effectSent,200);
  const byPlayer = await read(player,effects);
  const actual = byPlayer.effects.find(row=>row.name===name);
  assert.ok(actual);
  assert.equal(byPlayer.effects.length, initialEffects+1);
  assert.equal(byPlayer.revision,effectReceipt.revision);
  if (typeof baseArmor === 'number') assert.equal((await read(player,character+'/sheet')).runtimeStatistics.values['armor.class'].value,baseArmor+3);
  await player.page.waitForFunction(count => [...document.querySelectorAll('button')].some(b=>b.getAttribute('aria-label')===`Effetti attivi, ${count}`), initialEffects+1);
  await trigger(player.page).click();
  const privateDrawer = player.page.getByRole('dialog',{name:'Effetti attivi'});
  await privateDrawer.getByText(name,{exact:true}).waitFor();
  assert.equal(await button(privateDrawer,'Applica effetto').count(),0);
  await snapshot(player.page,'820x1180-player-effetto-attivo');
  await player.page.keyboard.press('Escape');
  let view = await read(secondDm,effects);
  const corrected = {...effect,modifiers:[{kind:'armorClass',amount:1},{kind:'resistance',damageType:'fire'}]};
  await post(secondDm,effects,command(view,{operation:{kind:'correct',effectId:actual.id,effect:corrected}}));
  view = await read(secondDm,effects);
  assert.deepEqual(view.effects.find(row=>row.id===actual.id).modifiers, corrected.modifiers);
  const hp = await read(player,character+'/hp');
  const preview = (await post(player,character+'/hp/preview',{...ids(hp),expectedRevision:hp.revision,
    operation:{kind:'damage',basis:'original',parts:[{type:'fire',amount:6}]}})).value;
  assert.equal(preview.resolution.parts[0].finalAmount,3);
  await post(secondDm,effects,command(view,{operation:{kind:'end',effectId:actual.id}}));
  assert.equal((await read(player,effects)).effects.some(row=>row.id===actual.id),false);
  view = await read(secondDm,effects);
  const storm = ir.references.find(r=>r.entryId==='spell.atlante.storm');
  const reference = Object.fromEntries(['packId','packVersion','entryId','revision'].map(key=>[key,storm[key]]));
  await post(secondDm,effects,command(view,{operation:{kind:'apply',effect:{name:'Tempesta sintetica',description:'Riferimento consultabile.',concentration:false,modifiers:[],reference}}}));
  view = await read(player,effects);
  const stormEffect = view.effects.find(e=>e.reference?.entryId===reference.entryId);
  assert.ok(stormEffect);
  assert.equal(stormEffect.qualified,false);
  assert.deepEqual(stormEffect.modifiers,[]);
  const currentEffects = await read(secondDm,effects);
  await post(secondDm,effects,command(currentEffects,{operation:{kind:'end',effectId:stormEffect.id}}));
  assert.ok(player.frames.length > 0 && secondDm.frames.length > 0);
  assert.ok(!JSON.stringify(peer.frames).includes(description));
  assert.ok(!JSON.stringify(peer.frames).includes(name));
  checks.push('Applicazione dalla UI e aggiornamento realtime della scheda owner. Correzione del secondo Dungeon Master, resistenza effettiva nella preview PF, conclusione e privacy');

  stage = 'artwork e rivelazioni';
  const sticker = character+'/illustration';
  const original = await read(player,sticker);
  assert.equal(original.url,fixture.illustration);
  const download = (client,url)=>client.context.request.get(url);
  assert.equal((await download(peer,original.url)).status(),404);
  await tabs(player.page).getByRole('tab',{name:'Profilo',exact:true}).click();
  await player.page.getByRole('heading',{name:'Illustrazione',exact:true}).waitFor();
  await snapshot(player.page,'820x1180-player-profilo-illustrazione');
  const focus = {protocolVersion:1,commandId:randomUUID(),expectedMembershipEpoch:original.membershipEpoch,
    expectedToken:original.url.split('/').at(-1),expectedFocalPoint:original.focalPoint,focalPoint:[73,24]};
  await dm.request(sticker,{method:'PATCH',body:focus,status:[403,404]});
  await player.request(sticker,{method:'PATCH',body:focus,status:204});
  await player.request(sticker,{method:'PATCH',body:focus,status:204});
  assert.deepEqual((await read(secondDm,sticker)).focalPoint,[73,24]);
  assert.equal((await read(player,sticker)).url,original.url);
  await player.request(sticker,{method:'PATCH',body:{...focus,commandId:randomUUID(),focalPoint:[24,73]},status:409});
  const disclosures = character+'/disclosures';
  const beforeGrant = await read(player,disclosures);
  const grant = {protocolVersion:1,expectedMembershipEpoch:beforeGrant.membershipEpoch,
    expectedIllustrationToken:beforeGrant.illustrationToken, field:'illustration', audience:'campaign'};
  await player.request(disclosures,{method:'PUT',body:{...grant,commandId:randomUUID()},status:[200,204]});
  const permitted = await download(peer,original.url);
  assert.equal(permitted.status(),200);
  assert.match(permitted.headers()['cache-control'],/no-store/);
  await player.request(disclosures,{method:'DELETE',body:{...grant,commandId:randomUUID()},status:[200,204]});
  assert.equal((await download(peer,original.url)).status(),404);
  const edit = button(player.page,'Modifica illustrazione');
  await tabs(player.page).getByRole('tab',{name:'Generale',exact:true}).click();
  await edit.click();
  const crop = button(player.page,'Posiziona il punto focale');
  await crop.scrollIntoViewIfNeeded();
  const box = await crop.boundingBox();
  await player.page.mouse.move(box.x + box.width*.3,box.y + box.height*.4);
  await player.page.mouse.down();
  await player.page.mouse.move(box.x + box.width*.5,box.y + box.height*.6,{steps:5});
  await player.page.mouse.up();
  await crop.press('ArrowRight');
  const focusSent = responseFor(player.page,'PATCH',sticker);
  await button(player.page,'Conferma illustrazione').click();
  await assertResponse(await focusSent,204);
  assert.deepEqual((await read(player,sticker)).focalPoint,[51,60]);
  await player.page.reload();
  if (!await nav(player.page).isVisible()) await player.page.getByRole('button',{name:fixture.campaignName}).click();
  await enterSheet(player.page,ir.name);
  await player.page.waitForFunction(()=>[...document.querySelectorAll('.game-sheet img')].some(element=>getComputedStyle(element).objectPosition==='51% 60%'));
  await tabs(player.page).getByRole('tab',{name:'Profilo',exact:true}).click();
  await button(player.page,'Gestisci illustrazione').click();
  const replacement = await player.page.evaluate(async url => {
    const image = new Image();
    image.src = url;
    await image.decode();
    const canvas = document.createElement('canvas');
    canvas.width = 512;
    canvas.height = Math.round(canvas.width * image.naturalHeight / image.naturalWidth);
    const context = canvas.getContext('2d');
    context.translate(canvas.width, 0);
    context.scale(-1, 1);
    context.drawImage(image, 0, 0, canvas.width, canvas.height);
    return canvas.toDataURL('image/png').split(',')[1];
  }, original.url);
  await player.page.getByLabel('File illustrazione').setInputFiles({
    name: 'ritratto-sintetico.png', mimeType: 'image/png', buffer: Buffer.from(replacement, 'base64'),
  });
  await button(player.page,'Conferma illustrazione').waitFor();
  await crop.scrollIntoViewIfNeeded();
  await snapshot(player.page,'820x1180-player-ritaglio-illustrazione');
  const pictureSent = responseFor(player.page,'PUT',sticker);
  await button(player.page,'Conferma illustrazione').click();
  const picture = await assertResponse(await pictureSent,200);
  assert.notEqual(picture.url, original.url);
  assert.equal((await download(secondDm,picture.url)).status(),200);
  assert.equal((await download(peer,picture.url)).status(),404);
  assert.equal((await download(player,original.url)).status(),404);
  checks.push('Illustrazione migrata, focale modificabile dal proprietario, concorrenza e retry, rivelazione e revoca, sostituzione da Profilo');

  stage = 'matrice finale';
  await tabs(player.page).getByRole('tab',{name:'Generale',exact:true}).click();
  await snapshot(player.page,'820x1180-player-artwork-aggiornato');
  await tabs(player.page).getByRole('tab',{name:'Profilo',exact:true}).click();
  await button(player.page,'Gestisci illustrazione').click();
  await button(player.page,'Rimuovi illustrazione').click();
  const removalSent = responseFor(player.page,'DELETE',sticker);
  await button(player.page,'Conferma rimozione').click();
  await assertResponse(await removalSent,204);
  assert.equal((await read(player,sticker)).url,null);
  assert.equal((await download(secondDm,picture.url)).status(),404);
  checks.push('Rimozione confermata dalla UI e revoca immediata dell’URL precedente');
  const history = campaign + '/history';
  const events = (await read(secondDm, history)).events.filter(event => event.characterId === ir.id);
  for (const kind of [
    'rest.declared', 'rest.choice_resolved', 'character.effect_applied', 'character.effect_corrected',
    'character.effect_ended', 'character.illustration.reframed', 'character.illustration.removed',
  ]) {
    assert.ok(events.some(event => event.kind === kind), kind);
  }
  assert.equal((await read(peer, history)).events.some(event => event.characterId === ir.id), false);
  checks.push('Storico operativo consultato dal secondo Dungeon Master e filtrato per il secondo giocatore');

  await tabs(peer.page).getByRole('tab',{name:'Profilo',exact:true}).click();
  await snapshot(peer.page,'390x844-player-profilo');
  assert.deepEqual(errors,[]);
  await writeFile(join(output,'results.json'),JSON.stringify({browser:browser.version(),checks,screenshots, errors},null,2));
  console.log(checks.join('\n'));
} catch (error) {
  console.error('Fase della qualifica', stage);
  for (const [index, context] of contexts.entries()) {
    const page = context.pages().at(-1);
    if (!page) continue;
    await page.screenshot({path:join(output,`debug-${index}.png`)}).catch(()=>{});
    const aria = await page.locator('body').ariaSnapshot({timeout:2000}).catch(()=>null);
    if (aria) await writeFile(join(output,`debug-${index}.txt`),aria);
  }
  throw error;
} finally {
  await browser.close();
}
