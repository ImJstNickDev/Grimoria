import assert from 'node:assert/strict';
import { mkdir, readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { content } from '../builder/support.mjs';
import { evidence, origin, playwright, readBaseline, signIn } from './checkpoint-fixture.mjs';

const baseline = await readBaseline();
assert.ok(baseline.magic, 'Use the dedicated Magic & Conditions fixture.');
const caster = JSON.parse(await readFile(join(evidence, 'caster.json'), 'utf8'));
const browser = await playwright.chromium.launch({executablePath: process.env.GRIMORIA_QA_CHROMIUM});
const out = join(evidence, 'magic-screens');
await mkdir(out, {recursive:true});

try {
  const context = await browser.newContext({baseURL:origin, viewport:{width:1024,height:1366}, hasTouch:true});
  const player = await signIn(context, caster.actor);
  const path = `${baseline.path}/characters/${caster.id}`;
  const sheet = (await player(path + '/sheet')).value;
  const spell = sheet.references.find(pin => pin.entryId === content.fold);
  assert.ok(spell);
  const page = await context.newPage();
  page.setDefaultTimeout(7500);
  const errors = [];
  page.on('pageerror', cause => errors.push(cause.message));
  const openCampaign = page.getByRole('button',{name:baseline.campaignName,exact:false});
  const magicTab = page.getByRole('tab',{name:'Magia',exact:true});
  const spellButton = page.locator('.spellbook').getByRole('button',{name:spell.name,exact:false}).first();
  const dialog = page.getByRole('dialog');
  const currentCasts = async () => (await player(path + '/magic')).value.casts;
  const ongoing = async () => (await currentCasts()).find(row => row.status === 'casting');
  const slots = async () => (await player(path + '/runtime')).value.resources
    .filter(pool => pool.kind === 'spellSlot').map(pool => [pool.id,pool.current]);
  const initialSlots = await slots();
  const concentration = async () => (await player(path + '/effects')).value.concentration;

  async function beginRitual() {
    await spellButton.click();
    await dialog.getByRole('button',{name:'Lancia incantesimo'}).click();
    const modes = dialog.getByLabel('Modalità e livello',{exact:true});
    const ritual = await modes.getByRole('option',{name:/Rituale/u}).textContent();
    await modes.selectOption({label:ritual.trim()});
    await dialog.getByLabel('Posso usare la voce.').check();
    await dialog.getByText('Registra il lancio dall’inizio',{exact:true}).click();
    if (await concentration()) {
      await dialog.getByLabel(/Confermo che (il nuovo lancio|iniziare il lancio) terminerà la concentrazione attuale/u).check();
    }
    await dialog.getByRole('button',{name:'Inizia e registra'}).click();
    await dialog.getByRole('heading',{name:'Lancio in corso',exact:true}).waitFor();
    assert.deepEqual(await slots(),initialSlots);
    const record = await ongoing();
    assert.ok(record?.id);
    assert.ok((await concentration())?.id);
    return record;
  }

  await page.goto('/');
  await openCampaign.click();
  await magicTab.click();
  const interrupted = await beginRitual();
  await dialog.getByRole('button',{name:'Interrompi',exact:true}).click();
  await dialog.getByRole('heading',{name:'Lancio interrotto',exact:true}).waitFor();
  assert.equal((await currentCasts()).find(row => row.id === interrupted.id)?.status,'interrupted');
  assert.equal(await concentration(),null);
  assert.deepEqual(await slots(),initialSlots);
  await dialog.getByRole('button',{name:'Chiudi',exact:true}).click();

  const tracked = await beginRitual();
  const focus = (await concentration()).id;
  await page.reload();
  await openCampaign.or(magicTab).first().waitFor();
  if (await openCampaign.isVisible()) await openCampaign.click();
  await magicTab.click();
  await page.getByText('Lanci della sessione',{exact:false}).first().click();
  await page.getByRole('button',{name:new RegExp(spell.name + '.*Lancio in corso','u')}).first().click();
  await dialog.getByRole('heading',{name:'Lancio in corso',exact:true}).waitFor();
  const finish = dialog.getByRole('button',{name:'Completa lancio',exact:true});
  assert.equal(await finish.isEnabled(),false);
  await dialog.getByLabel(/Confermo di aver completato il tempo e le azioni/u).check();
  await page.setViewportSize({width:390,height:844});
  await page.evaluate(() => { localStorage.setItem('grimoria.theme','light'); document.documentElement.dataset.theme = 'light'; });
  assert.equal(await dialog.evaluate(element => element.scrollWidth <= element.clientWidth + 1),true);
  await page.screenshot({path:join(out,'phone-celestia-long-cast.png'),animations:'disabled'});
  await finish.click();
  await dialog.getByRole('heading',{name:'Lancio confermato',exact:true}).waitFor();
  assert.equal((await currentCasts()).find(row => row.id === tracked.id)?.status,'confirmed');
  assert.equal((await concentration()).id,focus);
  assert.deepEqual(await slots(),initialSlots);
  assert.deepEqual(errors,[]);
  console.log('Rituale registrato, interrotto e ripreso dal registro dopo la riconnessione. Concentrazione e saldi verificati.');
} finally {
  await browser.close();
}
