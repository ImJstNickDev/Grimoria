import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { mkdir, readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { performance } from 'node:perf_hooks';
import { content } from '../builder/support.mjs';
import { evidence, origin, playwright, readBaseline, signIn } from './checkpoint-fixture.mjs';

const baseline = await readBaseline();
const caster = JSON.parse(await readFile(join(evidence, 'caster.json'), 'utf8'));
const browser = await playwright.chromium.launch({ executablePath: process.env.GRIMORIA_QA_CHROMIUM });
const context = await browser.newContext({ baseURL: origin, viewport: { width: 1440, height: 900 }, hasTouch: true });
const out = join(evidence, 'magic-screens');
await mkdir(out, { recursive: true });

try {
  const request = await signIn(context, caster.actor);
  const dmContext = await browser.newContext({ baseURL: origin });
  const dm = await signIn(dmContext, baseline.actors.dm);
  const secondDmContext = await browser.newContext({baseURL: origin, serviceWorkers:'block'});
  await signIn(secondDmContext, baseline.actors.secondDm);
  const characterPath = `${baseline.path}/characters/${caster.id}`;
  const {value: runtime} = await request(characterPath + '/runtime');
  if (!runtime.sessionId) await dm(baseline.path + '/sessions', {method:'POST', body:{}});
  const sheet = (await request(characterPath + '/sheet')).value;
  const spell = sheet.references.find(pin => pin.entryId === content.fold);
  assert.ok(spell, 'The fixture needs a versioned first-level spell');
  assert.equal(spell.spellLevel, 1);
  assert.ok(sheet.spellcasting.some(source => Number.isInteger(source.attackBonus) && source.saveDc === source.attackBonus + 8));

  async function balances() {
    const {value} = await request(characterPath + '/runtime');
    return value.resources.filter(row => row.kind === 'spellSlot').map(pool => [pool.slotLevel, pool.current]);
  }

  async function casts(client, path) {
    return (await client(path + '/magic')).value.casts;
  }

  const page = await context.newPage();
  const errors = [];
  const timings = {};
  async function measure(id, callback) {
    const started = performance.now();
    await callback();
    timings[id] = Math.round((performance.now() - started) * 10) / 10;
  }
  page.setDefaultTimeout(10_000);
  page.on('pageerror', error => errors.push(error.message));
  await page.goto('/');
  await page.getByRole('button', { name: baseline.campaignName, exact: false }).click();
  await measure('magicTabMs', async () => {
    await page.getByRole('tab', { name: 'Magia', exact: true }).click();
    await page.getByRole('heading', { name: 'Magia', exact: true }).waitFor();
  });
  const start = await balances();
  assert.ok(start.some(([level, current]) => level === 2 && current >= 1));
  const spellButton = page.locator('.spellbook').getByRole('button', {name: spell.name, exact:false}).first();
  const dialog = page.getByRole('dialog');
  const firstCasts = await casts(request, characterPath);
  const initialHitPoints = (await request(characterPath + '/hp')).value.hitPoints;
  const dmPage = await dmContext.newPage();
  dmPage.setDefaultTimeout(10_000);
  dmPage.on('pageerror', error => errors.push(error.message));
  await dmPage.goto('/');
  await dmPage.getByRole('button', {name: baseline.campaignName, exact:false}).click();
  const peer = await secondDmContext.newPage();
  peer.setDefaultTimeout(10_000);
  peer.on('pageerror', error => errors.push(error.message));
  const socketEvents = [];
  const connected = Promise.withResolvers();
  peer.on('websocket', socket => {
    if (new URL(socket.url()).pathname !== '/socket.io/') return;
    socket.on('framesent', ({payload}) => {
      // Engine.IO finishes the upgrade from long polling with packet 5.
      if (payload === '5') connected.resolve();
    });
    socket.on('framereceived', ({payload}) => {
      if (typeof payload !== 'string') return;
      if (payload.startsWith('40') || payload.startsWith('42["sync",')) connected.resolve();
      if (!payload.startsWith('42["sync",')) return;
      const [, envelope] = JSON.parse(payload.slice(2));
      for (const event of envelope.sync.events) socketEvents.push({kind:event.kind, received:performance.now()});
    });
  });
  await peer.goto('/');
  await peer.getByRole('button',{name:baseline.campaignName,exact:false}).click();
  const connection = setTimeout(() => connected.reject(new Error('Il secondo Dungeon Master non è collegato via WebSocket.')),10000);
  try { await connected.promise; } finally { clearTimeout(connection); }
  const peerNotice = peer.getByRole('button',{name:/Lancio di un incantesimo/u}).first();
  assert.equal(await peerNotice.count(),0,'The peer must not see an older cast notice');

  await measure('spellDetailMs', async () => {
    await spellButton.click();
    await dialog.getByRole('button', {name:'Lancia incantesimo'}).waitFor();
  });
  await page.screenshot({path:join(out, 'desktop-shadowfell-detail.png'), animations:'disabled'});
  assert.deepEqual(await balances(), start);
  assert.deepEqual(await casts(request, characterPath), firstCasts);
  await dialog.getByRole('button', {name:'Lancia incantesimo'}).click();
  await dialog.getByRole('heading',{name:'Prepara il lancio'}).waitFor();
  const level = dialog.getByLabel('Modalità e livello', {exact:true});
  await level.selectOption({label:(await level.getByRole('option',{name:/Slot.*2° livello/u}).textContent()).trim()});
  await dialog.getByLabel('Posso usare la voce.').check();
  await dialog.getByLabel('Bersagli',{exact:true}).selectOption('self');
  await dialog.getByText('2d6', {exact:true}).waitFor();
  assert.deepEqual(await balances(), start);
  assert.deepEqual(await casts(request, characterPath), firstCasts, 'Preview must not create an intent');

  await dialog.getByRole('button', {name:'Annulla',exact:true}).click();
  await dialog.getByRole('button', {name:'Lancia incantesimo'}).click();
  const targetMode = dialog.getByLabel('Bersagli',{exact:true});
  await targetMode.selectOption('self');
  await targetMode.selectOption('description');
  await dialog.getByLabel('Bersaglio descritto',{exact:true}).fill('Alleata alla soglia');
  await dialog.getByLabel('Posso usare la voce.').check();
  await level.selectOption({label:(await level.getByRole('option',{name:/Slot.*2° livello/u}).textContent()).trim()});
  await dialog.getByText('2d6',{exact:true}).waitFor();
  assert.ok(await dialog.evaluate(element => element.scrollWidth <= element.clientWidth + 1));
  const castControlsInView = async () => {
    for (const control of [dialog.getByRole('button',{name:'Conferma lancio'}), dialog.getByText('2d6',{exact:true})]) {
      assert.equal(await control.evaluate(element => {
        const {left, top, right, bottom, width, height} = element.getBoundingClientRect();
        return left >= 0 && top >= 0 && right <= innerWidth && bottom <= innerHeight
          && element.contains(document.elementFromPoint(left + width / 2, top + height / 2));
      }),true);
    }
  };
  await page.setViewportSize({width:1280,height:800});
  await castControlsInView();
  await page.screenshot({path:join(out, 'tablet-shadowfell-upcast.png'), animations:'disabled'});
  await page.setViewportSize({width:390,height:844});
  await page.evaluate(() => { localStorage.setItem('grimoria.theme','light'); document.documentElement.dataset.theme = 'light'; });
  assert.equal(await dialog.evaluate(element => element.scrollWidth <= element.clientWidth + 1),true);
  await castControlsInView();
  await dialog.getByLabel('Posso usare la voce.').focus();
  await page.keyboard.press('Tab');
  await castControlsInView();
  await page.screenshot({path:join(out, 'phone-celestia-upcast.png'), animations:'disabled'});
  await page.setViewportSize({width:1280,height:800});
  await dialog.getByRole('button', {name:'Salva bozza'}).click();
  await dialog.getByRole('button', {name:'Chiudi',exact:true}).click();
  const saved = (await casts(request, characterPath)).find(row => row.status === 'prepared' && row.selection.spell.entryId === spell.entryId);
  assert.ok(saved, 'The cast draft must be available after navigation');
  assert.ok(saved.selection.targets.some(target => target.kind === 'description' && target.text === 'Alleata alla soglia'));
  assert.ok(saved.preview.targets.some(target => target.name === 'Alleata alla soglia'));
  assert.deepEqual(await balances(), start);

  await page.reload();
  const campaign = page.getByRole('button', {name: baseline.campaignName, exact:false});
  const tab = page.getByRole('tab',{name:'Magia',exact:true});
  await campaign.or(tab).first().waitFor();
  if (await campaign.isVisible()) await campaign.click();
  await tab.click();
  await page.getByText('Lanci della sessione',{exact:false}).first().click();
  await page.getByRole('button',{name:new RegExp(spell.name + '.*Bozza','u')}).first().click();
  await dialog.getByText('2d6',{exact:true}).waitFor();
  assert.equal(await dialog.getByLabel('Bersaglio descritto',{exact:true}).inputValue(),'Alleata alla soglia');

  const confirm = dialog.getByRole('button', {name:'Conferma lancio'});
  let commandSent;
  const captureConfirm = request => {
    if (request.method() === 'POST' && request.url().endsWith('/magic/commands')
      && request.postDataJSON()?.operation?.kind === 'confirm') commandSent = performance.now();
  };
  page.on('request', captureConfirm);
  const peerVisible = peerNotice.waitFor().then(() => performance.now());
  await measure('confirmMs', async () => {
    await confirm.click();
    await dialog.getByRole('heading',{name:'Lancio confermato'}).waitFor();
  });
  const visibleAt = await peerVisible;
  page.off('request', captureConfirm);
  assert.ok(commandSent != null && visibleAt >= commandSent);
  const peerInvalidation = socketEvents.find(event => event.received >= commandSent && event.received <= visibleAt
    && (event.kind === 'magic.changed' || event.kind === 'notifications.changed'));
  assert.ok(peerInvalidation, `The connected observer must receive a relevant WebSocket event: ${JSON.stringify(socketEvents.map(event => event.kind))}`);
  timings.secondDmSocketMs = Math.round((peerInvalidation.received - commandSent) * 10) / 10;
  timings.secondDmNoticeMs = Math.round((visibleAt - commandSent) * 10) / 10;
  assert.equal((await balances()).find(([rank])=>rank === 2)[1], start.find(([rank])=>rank === 2)[1] - 1);
  const id = (await casts(request, characterPath)).find(row => row.status === 'confirmed' && row.selection.spell.entryId === spell.entryId)?.id;
  assert.equal(id,saved.id);
  const shared = (await casts(dm, baseline.path)).find(row => row.id === id);
  assert.equal(shared?.status, 'confirmed');
  assert.ok(shared.preview.targets.some(target => target.name === 'Alleata alla soglia'));
  await peerNotice.click();
  const peerDialog = peer.getByRole('dialog');
  await peerDialog.getByRole('heading',{name:spell.name,exact:true}).waitFor();
  await peerDialog.getByText('Alleata alla soglia',{exact:false}).waitFor();
  const notice = dmPage.getByRole('button',{name:/Lancio di un incantesimo/u}).first();
  await measure('dmNoticeMs', async () => {
    await notice.waitFor();
    await notice.click();
    const noticeDialog=dmPage.getByRole('dialog');
    await noticeDialog.getByRole('heading',{name:spell.name,exact:true}).waitFor();
    await noticeDialog.getByText('Alleata alla soglia',{exact:false}).waitFor();
  });
  const playerAccess = await context.request.get('/api/v1' + baseline.path + '/magic');
  assert.equal(playerAccess.status(), 403);
  for (const actor of [baseline.actors.guided, baseline.actors.transcribed]) {
    const member = await browser.newContext({baseURL: origin});
    await signIn(member, actor);
    const spotlight = await member.request.get('/api/v1' + baseline.path + '/magic');
    const castingSheet = await member.request.get('/api/v1' + characterPath + '/magic');
    assert.equal(spotlight.status(),403);
    assert.ok([403,404].includes(castingSheet.status()));
    await member.close();
  }

  await dialog.getByText('Tipo di risultato e altre comunicazioni',{exact:true}).click();
  await dialog.getByLabel('Tieni aperta la risoluzione per altri risultati.',{exact:true}).check();
  await dialog.getByLabel('Risultato del tiro fisico',{exact:true}).fill('8');
  await dialog.getByRole('button',{name:'Comunica al Dungeon Master'}).click();
  await dialog.getByText('8',{exact:true}).waitFor();
  assert.equal((await casts(dm, baseline.path)).find(row => row.id === id)?.status,'confirmed');
  await dialog.getByLabel('Tieni aperta la risoluzione per altri risultati.',{exact:true}).uncheck();
  await dialog.getByLabel('Risultato del tiro fisico',{exact:true}).fill('9');
  await measure('physicalResultMs', async () => {
    await dialog.getByRole('button',{name:'Comunica al Dungeon Master'}).click();
    await dialog.getByText('Risultato comunicato',{exact:true}).waitFor();
  });
  const finalReport = (await casts(dm, baseline.path)).find(row => row.id === id);
  assert.equal(finalReport?.result.total,9);
  assert.deepEqual(finalReport.result.entries.map(entry => entry.total),[8,9]);
  await peerDialog.getByText('Risultato comunicato',{exact:true}).waitFor();
  await peerDialog.getByText('9',{exact:true}).waitFor();
  await dmPage.getByRole('dialog').getByText('Risultato comunicato',{exact:true}).waitFor();
  if (baseline.magic) {
    const effectDialog = dmPage.getByRole('dialog');
    const applyEffect = effectDialog.getByRole('button',{name:'Applica effetto',exact:true});
    const recipient = effectDialog.getByLabel('Destinatario dell’effetto',{exact:true});
    await recipient.waitFor();
    assert.equal(await applyEffect.isEnabled(),false);
    await recipient.selectOption({label: caster.name});
    await applyEffect.click();
    await dmPage.getByText('Effetto applicato a ' + caster.name + '.',{exact:true}).waitFor();
    const linked = (await dm(characterPath + '/effects')).value.effects.find(effect => effect.name === spell.name);
    assert.ok(linked?.concentrationId);
    await dmPage.screenshot({path:join(out,'desktop-dm-applied-effect.png'),animations:'disabled'});
  }
  await dmPage.screenshot({path:join(out,'desktop-dm-private-result.png'),animations:'disabled'});
  assert.deepEqual((await request(characterPath + '/hp')).value.hitPoints,initialHitPoints);
  if (baseline.magic) {
    const current = (await request(characterPath + '/effects')).value.concentration;
    assert.ok(current?.id, 'Concentration must be stored as its own active record');
    await dialog.getByRole('button',{name:'Chiudi',exact:true}).click();
    await spellButton.click();
    await dialog.getByRole('button',{name:'Lancia incantesimo'}).click();
    await dialog.getByText('Confermo che il nuovo lancio terminerà la concentrazione attuale.').waitFor();
    await dialog.getByRole('button',{name:'Annulla',exact:true}).click();
    await dialog.getByRole('button',{name:'Chiudi',exact:true}).click();
    assert.equal((await request(characterPath + '/effects')).value.concentration.id,current.id);
    for (const [name, dependency] of [['Sostegno concentrato', current.id], ['Ricordo del molo', undefined]]) {
      const {value:view} = await dm(characterPath + '/effects');
      await dm(characterPath + '/effects', {method:'POST', body:{
        protocolVersion:1, commandId:randomUUID(), expectedRevision:view.revision, expectedSessionId:view.sessionId,
        expectedMembershipEpoch:view.membershipEpoch, operation:{kind:'apply', effect:{
          name, description:'Effetto sintetico', concentration:Boolean(dependency), concentrationId:dependency, modifiers:[],
        }},
      }});
    }
    await page.locator('[data-effects-trigger]').click();
    const effects = page.getByRole('dialog',{name:'Effetti attivi'});
    await effects.getByRole('heading',{name:'Concentrazione',exact:true}).waitFor();
    await page.screenshot({path:join(out,'tablet-celestia-concentration.png'),animations:'disabled'});
    await effects.getByRole('button',{name:'Termina concentrazione',exact:true}).click();
    await effects.getByRole('button',{name:'Conferma termine',exact:true}).click();
    await effects.getByRole('heading',{name:'Concentrazione',exact:true}).waitFor({state:'hidden'});
    const after = (await request(characterPath + '/effects')).value;
    assert.equal(after.concentration,null);
    assert.ok(after.effects.some(effect => effect.name === 'Ricordo del molo'));
    assert.ok(!after.effects.some(effect => effect.name === 'Sostegno concentrato' || effect.name === spell.name));
    await effects.getByRole('button',{name:'Chiudi effetti',exact:true}).click();
    const spark = sheet.references.find(pin => pin.entryId === content.pageLight);
    assert.ok(spark, 'The fixture needs its versioned reaction cantrip');
    const {packId, packVersion, entryId, revision} = spark;
    const reactionSpell = {packId, packVersion, entryId, revision};
    const scope = (await dm(characterPath + '/magic/options',{method:'POST',body:{spell:reactionSpell}})).value;
    const open = await dm(characterPath + '/magic/reactions', {method:'POST',body:{
      protocolVersion:1, commandId:randomUUID(), expectedRevision:scope.revision, expectedSessionId:scope.sessionId,
      expectedMembershipEpoch:scope.membershipEpoch, operation:{kind:'open',trigger:'incomingAttack',spell:reactionSpell},
    }});
    assert.equal(open.value.status,'pending');
    const prompt = page.getByRole('button',{name:/Opportunità di reazione/u}).first();
    await prompt.click();
    const reaction = page.getByRole('dialog',{name:'Opportunità di reazione',exact:true});
    await reaction.getByRole('button',{name:'Lancia',exact:true}).click();
    await reaction.getByLabel('Posso usare la voce.').check();
    await reaction.getByRole('heading',{name:'Prepara il lancio',exact:true}).waitFor();
    await page.screenshot({path:join(out,'tablet-celestia-reaction.png'),animations:'disabled'});
    await reaction.getByRole('button',{name:'Conferma lancio',exact:true}).click();
    await reaction.waitFor({state:'hidden'});
    const response = (await request(characterPath + '/effects')).value;
    assert.ok(response.effects.some(effect => effect.name === spark.name));
  }
  assert.deepEqual(errors, []);
  console.log(JSON.stringify({timings, start, end: await balances(), castId:id, result:9},null,2));
} finally {
  await browser.close();
}
