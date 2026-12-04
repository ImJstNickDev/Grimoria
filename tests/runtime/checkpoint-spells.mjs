import assert from 'node:assert/strict';
import { mkdir, readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { content } from '../builder/support.mjs';
import { evidence, origin, playwright, readBaseline, signIn } from './checkpoint-fixture.mjs';

const baseline = await readBaseline();
const caster = JSON.parse(await readFile(join(evidence, 'caster.json'), 'utf8'));
const browser = await playwright.chromium.launch({ executablePath: process.env.GRIMORIA_QA_CHROMIUM });
const context = await browser.newContext({ baseURL: origin, viewport: { width: 1180, height: 820 }, hasTouch: true });
const out = join(evidence, 'candidate-screens');
await mkdir(out, { recursive: true });

try {
  const asDm = process.env.GRIMORIA_QA_SPELL_ACTOR !== 'player';
  const actor = asDm ? baseline.actors.dm : caster.actor;
  const request = await signIn(context, actor);
  const characterPath = `${baseline.path}/characters/${caster.id}`;
  const sheet = (await request(characterPath + '/sheet')).value;
  const spell = sheet.references.find(pin => pin.entryId === content.fold);
  assert.ok(spell, 'The fixture needs a versioned first-level spell');
  assert.equal(spell.spellLevel, 1);
  assert.ok(sheet.spellcasting.some(source => Number.isInteger(source.attackBonus) && source.saveDc === source.attackBonus + 8));

  async function levelOne() {
    const {value} = await request(characterPath + '/runtime');
    const pool = value.resources.find(row => row.kind === 'spellSlot' && row.slotLevel === 1);
    assert.ok(pool, 'Ordinary level I slots must be present in the authoritative projection');
    assert.equal(value.capabilities.spendResource, true, 'The fixture needs an active session for the player slot journey');
    return {current: pool.current, mayRecover: value.capabilities.recoverResource};
  }

  const page = await context.newPage();
  const errors = [];
  page.setDefaultTimeout(10_000);
  page.on('pageerror', error => errors.push(error.message));
  await page.goto('/');
  await page.getByRole('button', { name: baseline.campaignName, exact: false }).click();
  if (asDm) {
    await page.getByRole('navigation', {name: 'Navigazione campagna'})
      .getByRole('button', {name: 'Personaggi', exact: true}).click();
    await page.getByRole('button', {name: `Apri scheda di ${caster.name}`, exact: true}).click();
  }
  await page.getByRole('tab', { name: 'Magia', exact: true }).click();

  const spellButton = page.getByRole('button', { name: spell.name, exact: false }).first();
  const dialog = page.getByRole('dialog');
  const confirm = dialog.getByRole('button', { name: 'Conferma uso dello slot', exact: true }).and(dialog.locator('button:enabled'));
  const start = await levelOne();
  assert.ok(start.current >= 1, 'At least one available spell slot is required');
  await spellButton.click();
  await dialog.getByRole('heading', { name: spell.name, exact: true }).waitFor();
  await confirm.waitFor();
  assert.deepEqual(await levelOne(), start);
  await dialog.getByRole('button', { name: 'Chiudi', exact: true }).click();
  assert.deepEqual(await levelOne(), start, 'Closing a spell description must not spend a slot');

  async function commit(button) {
    const response = page.waitForResponse(item =>
      item.request().method() === 'POST' && new URL(item.url()).pathname.endsWith('/runtime'));
    await button.click();
    assert.ok((await response).ok());
  }

  await spellButton.click();
  await confirm.waitFor();
  const contentFits = await dialog.evaluate(element => element.scrollWidth <= element.clientWidth + 1);
  assert.ok(contentFits, 'Versioned prose must wrap within the dialog');
  await page.screenshot({path: join(out, '1180x820-magia-conferma.png'), animations: 'disabled'});
  const inspectOnly = process.env.GRIMORIA_QA_INSPECT_ONLY === '1';
  if (inspectOnly) await dialog.getByRole('button', {name: 'Chiudi', exact: true}).click();
  else await commit(confirm);
  const spent = inspectOnly ? 0 : 1;
  assert.equal((await levelOne()).current, start.current - spent);
  await dialog.waitFor({state: 'hidden'});

  const levelButton = page.getByRole('button', { name: /^Gestisci Livello I,/u });
  await levelButton.locator('.symbols').click();
  await dialog.getByRole('button', { name: 'Usa uno slot', exact: true }).waitFor();
  await dialog.getByText('Caricamento della voce…', {exact: true}).waitFor({state: 'hidden'});
  assert.equal((await levelOne()).current, start.current - spent, 'Opening a pool must not spend a slot');
  await page.screenshot({path: join(out, '1180x820-magia-riserva.png'), animations: 'disabled'});
  if (!inspectOnly && start.mayRecover) {
    await commit(dialog.getByRole('button', { name: 'Recupera uno slot', exact: true }));
    assert.equal((await levelOne()).current, start.current);
  }
  assert.deepEqual(errors, []);
  console.log(inspectOnly ? 'Descrizione e riserva fotografate senza modificare il saldo.'
    : `Conferma del consumo, apertura della riserva dai simboli e ${start.mayRecover ? 'recupero' : 'permesso di recupero'} verificati contro il server.`);
} finally {
  await browser.close();
}
