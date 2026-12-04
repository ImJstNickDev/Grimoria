import assert from 'node:assert/strict';
import { mkdir } from 'node:fs/promises';
import { join } from 'node:path';
import { campaignName, provision } from '../builder/support.mjs';
import { evidence, origin, playwright } from './checkpoint-fixture.mjs';

const browser = await playwright.chromium.launch({executablePath: process.env.GRIMORIA_QA_CHROMIUM});
await mkdir(evidence, {recursive: true});

try {
  const {path, simple: player} = await provision(browser, {legacyOnly: true});
  const page = await player.context.newPage();
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  page.setDefaultTimeout(10_000);
  await page.goto(origin);
  await page.getByRole('button', {name: campaignName, exact: false}).click();
  await page.getByRole('navigation', {name: 'Navigazione campagna'})
    .getByRole('button', {name: 'Scheda', exact: true}).tap();
  const create = page.waitForResponse(item =>
    item.request().method() === 'POST' && new URL(item.url()).pathname === `/api/v1${path}/builder/drafts`);
  await page.getByRole('button', {name: 'Trascrivi una scheda', exact: true}).tap();
  const created = await create;
  assert.equal(created.status(), 201);
  const draft = await created.json();
  await page.getByLabel('Nome del personaggio', {exact: true}).fill('Marea delle Chiuse');
  await page.getByRole('button', {name: 'Registra i punteggi di caratteristica'}).tap();
  const scores = page.getByRole('group', {name: 'Punteggi di caratteristica'});
  await scores.getByRole('spinbutton', {name: 'Saggezza', exact: true}).fill('14');
  await scores.getByRole('spinbutton', {name: 'Destrezza', exact: true}).fill('14');
  const controls = page.locator('details').filter({hasText: 'Competenze in abilità e tiri salvezza'});
  const skills = controls.getByRole('group', {name: 'Abilità', exact: true});
  const saves = controls.getByRole('group', {name: 'Tiri salvezza', exact: true});
  const rank = (section, name) => section.getByRole('combobox', {name, exact: true});
  assert.equal(await controls.evaluate(details => details.open), false);
  await controls.locator('summary').tap();

  assert.equal(await rank(skills, 'Percezione').inputValue(), '');
  await rank(skills, 'Percezione').selectOption({label: 'Maestria'});
  await rank(skills, 'Acrobazia').selectOption({label: 'Mezza competenza'});
  await rank(skills, 'Furtività').selectOption({label: 'Senza competenza'});
  await rank(skills, 'Medicina').selectOption({label: 'Competenza'});
  await rank(skills, 'Medicina').selectOption({label: 'Non registrata'});
  await rank(saves, 'Saggezza').selectOption({label: 'Competenza'});
  assert.equal(await rank(saves, 'Saggezza').locator('option[value="expertise"]').count(), 0);

  const expected = {
    'saving-throw.wis': 'proficient',
    'skill.acrobatics': 'half',
    'skill.perception': 'expertise',
    'skill.stealth': 'none',
  };
  const draftPath = `${path}/builder/drafts/${draft.id}`;
  const save = page.waitForResponse(item =>
    item.request().method() === 'PUT' && new URL(item.url()).pathname === `/api/v1${draftPath}`);
  await page.getByRole('button', {name: 'Salva bozza', exact: true}).tap();
  const saved = await save;
  assert.equal(saved.status(), 200, await saved.text());
  assert.deepEqual((await saved.json()).transcription.proficiencyRanks, expected);
  assert.deepEqual((await player.request(draftPath)).value.transcription.proficiencyRanks, expected);
  await controls.locator('summary').evaluate(summary => summary.scrollIntoView({block: 'start', behavior: 'instant'}));
  await page.screenshot({path: join(evidence, 'trascrizione-competenze-tablet.png'), animations: 'disabled'});

  const invalid = await page.locator('form :invalid').evaluateAll(fields =>
    fields.map(field => ({id: field.id, value: field.value, reason: field.validationMessage})));
  assert.deepEqual(invalid, [], 'The browser must consider the completed transcription valid');
  const activation = page.waitForResponse(item =>
    item.request().method() === 'POST' && new URL(item.url()).pathname === `/api/v1${draftPath}/activate`);
  const [activated] = await Promise.all([
    activation,
    page.getByRole('button', {name: 'Attiva personaggio', exact: true}).tap(),
  ]);
  assert.equal(activated.status(), 201, await activated.text());
  const sheet = await activated.json();
  const persisted = (await player.request(`${path}/characters/${sheet.id}/sheet`)).value;
  assert.deepEqual(persisted.state.proficiencyRanks, expected);
  for (const [stat, value] of Object.entries({
    'skill.perception': 6, 'skill.acrobatics': 3, 'skill.stealth': 2, 'saving-throw.wis': 4,
  })) {
    assert.equal(persisted.runtimeStatistics.values[stat].value, value, stat);
  }
  assert.ok(persisted.runtimeStatistics.unverifiedChecks.includes('skill.medicine'));
  assert.ok(!persisted.runtimeStatistics.unverifiedChecks.includes('skill.stealth'));
  await page.getByRole('heading', {name: 'Marea delle Chiuse', exact: true}).waitFor();
  assert.deepEqual(errors, []);
  console.log('Competenze e tiri salvezza trascritti, salvati, attivati e riletti con i risultati autorevoli.');
} finally {
  await browser.close();
}
