import assert from 'node:assert/strict';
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
  const spellButton = page.getByRole('button', { name: spell.name, exact: false }).first();
  const dialog = page.getByRole('dialog');
  const firstCasts = await casts(request, characterPath);
  const initialHitPoints = (await request(characterPath + '/hp')).value.hitPoints;
  const dmPage = await dmContext.newPage();
  dmPage.setDefaultTimeout(10_000);
  dmPage.on('pageerror', error => errors.push(error.message));
  await dmPage.goto('/');
  await dmPage.getByRole('button', {name: baseline.campaignName, exact:false}).click();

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
  await dialog.getByLabel(/Bersagli/u).selectOption('self');
  await dialog.getByText('2d6', {exact:true}).waitFor();
  assert.deepEqual(await balances(), start);
  assert.deepEqual(await casts(request, characterPath), firstCasts, 'Preview must not create an intent');

  await dialog.getByRole('button', {name:'Annulla',exact:true}).click();
  await dialog.getByRole('button', {name:'Lancia incantesimo'}).click();
  const targetMode = dialog.getByLabel(/Bersagli/u);
  await targetMode.selectOption('description');
  await dialog.getByLabel('Bersaglio descritto',{exact:true}).fill('Alleata alla soglia');
  await dialog.getByLabel('Posso usare la voce.').check();
  await level.selectOption({label:(await level.getByRole('option',{name:/Slot.*2° livello/u}).textContent()).trim()});
  await dialog.getByText('2d6',{exact:true}).waitFor();
  assert.ok(await dialog.evaluate(element => element.scrollWidth <= element.clientWidth + 1));
  await page.setViewportSize({width:1280,height:800});
  await page.screenshot({path:join(out, 'tablet-shadowfell-upcast.png'), animations:'disabled'});
  await page.setViewportSize({width:390,height:844});
  await page.evaluate(() => { localStorage.setItem('grimoria.theme','light'); document.documentElement.dataset.theme = 'light'; });
  assert.equal(await dialog.evaluate(element => element.scrollWidth <= element.clientWidth + 1),true);
  await page.screenshot({path:join(out, 'phone-celestia-upcast.png'), animations:'disabled'});
  await page.setViewportSize({width:1280,height:800});
  await dialog.getByRole('button', {name:'Salva bozza'}).click();
  await dialog.getByRole('button', {name:'Chiudi',exact:true}).click();
  const saved = (await casts(request, characterPath)).find(row => row.status === 'prepared' && row.selection.spell.entryId === spell.entryId);
  assert.ok(saved, 'The cast draft must be available after navigation');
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
  await measure('confirmMs', async () => {
    await confirm.click();
    await dialog.getByRole('heading',{name:'Lancio confermato'}).waitFor();
  });
  assert.equal((await balances()).find(([rank])=>rank === 2)[1], start.find(([rank])=>rank === 2)[1] - 1);
  const id = (await casts(request, characterPath)).find(row => row.status === 'confirmed' && row.selection.spell.entryId === spell.entryId)?.id;
  assert.equal(id,saved.id);
  assert.equal((await casts(dm, baseline.path)).find(row => row.id === id)?.status, 'confirmed');
  const notice = dmPage.getByRole('button',{name:/Lancio di un incantesimo/u}).first();
  await measure('dmNoticeMs', async () => {
    await notice.waitFor();
    await notice.click();
    await dmPage.getByRole('dialog').getByRole('heading',{name:spell.name,exact:true}).waitFor();
  });
  const playerAccess = await context.request.get('/api/v1' + baseline.path + '/magic');
  assert.equal(playerAccess.status(), 403);

  await dialog.getByLabel('Risultato del tiro fisico',{exact:true}).fill('9');
  await measure('physicalResultMs', async () => {
    await dialog.getByRole('button',{name:'Comunica al Dungeon Master'}).click();
    await dialog.getByText('Risultato comunicato',{exact:true}).waitFor();
  });
  assert.equal((await casts(dm, baseline.path)).find(row => row.id === id)?.result.total, 9);
  await dmPage.getByRole('dialog').getByText('Risultato comunicato',{exact:true}).waitFor();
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
    await page.locator('[data-effects-trigger]').click();
    const effects = page.getByRole('dialog',{name:'Effetti attivi'});
    await effects.getByRole('heading',{name:'Concentrazione',exact:true}).waitFor();
    await page.screenshot({path:join(out,'tablet-celestia-concentration.png'),animations:'disabled'});
    await effects.getByRole('button',{name:'Termina concentrazione',exact:true}).click();
    await effects.getByRole('button',{name:'Conferma termine',exact:true}).click();
    await effects.getByRole('heading',{name:'Concentrazione',exact:true}).waitFor({state:'hidden'});
    assert.equal((await request(characterPath + '/effects')).value.concentration,null);
  }
  assert.deepEqual(errors, []);
  console.log(JSON.stringify({timings, start, end: await balances(), castId:id, result:9},null,2));
} finally {
  await browser.close();
}
