import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { origin, playwright, readBaseline, signIn } from './checkpoint-fixture.mjs';

assert.equal(process.env.GRIMORIA_QA_DISPOSABLE, '1', 'Use a disposable campaign fixture');
const fixture = await readBaseline();
const character = fixture.sheets.transcribed;
const campaignPath = fixture.path + '/game/policy';
const characterPath = fixture.path + '/game/characters/' + character.id + '/policy';
const setting = 'Talenti facoltativi del 2014';
const button = (parent, name) => parent.getByRole('button', { name, exact: true });
const region = (page, name) => page.getByRole('region', { name, exact: true });

const browser = await playwright.chromium.launch({ executablePath: process.env.GRIMORIA_QA_CHROMIUM });
try {
  const context = await browser.newContext({ baseURL: origin, serviceWorkers: 'block' });
  const request = await signIn(context, fixture.actors.dm);
  const initialCampaign = (await request(campaignPath)).value;
  const initialCharacter = (await request(characterPath)).value;
  assert.equal(initialCampaign.legacyAsiFeats ?? false, false, 'The fixture starts with optional feats disabled');
  const player = await playwright.request.newContext({ baseURL: origin });
  try {
    const playerRequest = await signIn({ request: player }, fixture.actors.transcribed);
    await playerRequest(campaignPath, { status: 403 });
    await playerRequest(characterPath, { status: 403 });
  } finally {
    await player.dispose();
  }
  const page = await context.newPage();

  async function restore(path, previous) {
    const { value: current } = await request(path);
    await request(path, { method: 'PUT', body: {
      protocolVersion: 1, commandId: randomUUID(), expectedRevision: current.revision,
      expectedMembershipEpoch: current.membershipEpoch, actions: previous.actions, details: previous.details,
      ...(path === campaignPath && {
        outsideSession: previous.outsideSession, legacyAsiFeats: previous.legacyAsiFeats ?? false,
      }),
    } });
  }

  let firstRead = true;
  let revoked = false;
  await page.route('**' + campaignPath, async route => {
    if (route.request().method() !== 'GET') return route.continue();
    if (revoked) return route.fulfill({ status: 403, json: { error: { code: 'forbidden', message: 'Accesso revocato.' } } });
    if (!firstRead) return route.continue();
    firstRead = false;
    const upstream = await route.fetch();
    assert.equal(upstream.ok(), true);
    const policy = await upstream.json();
    delete policy.legacyAsiFeats;
    return route.fulfill({ response: upstream, json: policy });
  });

  async function save(form, path) {
    const [response] = await Promise.all([
      page.waitForResponse(response => response.request().method() === 'PUT' && new URL(response.url()).pathname === '/api/v1' + path),
      button(form, 'Salva permessi').click(),
    ]);
    assert.equal(response.status(), 200);
    await form.getByText('Permessi salvati.', { exact: true }).waitFor();
    return { sent: response.request().postDataJSON(), policy: await response.json() };
  }

  try {
    await page.goto('/');
    await page.getByRole('button', { name: fixture.campaignName, exact: true }).click();
    const navigation = page.getByRole('navigation', { name: 'Navigazione campagna' });
    await button(navigation, 'Impostazioni').click();
    const form = region(page, 'Permessi di gioco');
    const select = form.getByLabel(setting, { exact: true });
    const submit = button(form, 'Salva permessi');
    await select.waitFor();
    assert.equal(await select.inputValue(), 'false');
    assert.equal(await submit.isDisabled(), true);

    await select.selectOption('true');
    assert.equal(await submit.isEnabled(), true);
    await button(form, 'Scarta modifiche').click();
    assert.equal(await select.inputValue(), 'false');
    assert.equal(await submit.isDisabled(), true);

    await select.selectOption('true');
    const enabled = await save(form, campaignPath);
    assert.equal(enabled.sent.legacyAsiFeats, true);
    assert.equal(enabled.policy.legacyAsiFeats, true);
    assert.equal((await request(campaignPath)).value.legacyAsiFeats, true);

    await button(navigation, 'Personaggi').click();
    await button(page, 'Apri scheda di ' + character.name).click();
    const override = region(page, 'Permessi del personaggio');
    const currentHp = override.getByLabel('PF correnti', { exact: true });
    await currentHp.waitFor();
    assert.equal(await override.getByLabel(setting, { exact: true }).count(), 0);
    await currentHp.selectOption(initialCharacter.actions.currentHp === true ? 'false' : 'true');
    const characterUpdate = await save(override, characterPath);
    assert.equal(Object.hasOwn(characterUpdate.sent, 'legacyAsiFeats'), false);
    assert.equal(Object.hasOwn(characterUpdate.policy, 'legacyAsiFeats'), false);
    assert.equal((await request(campaignPath)).value.legacyAsiFeats, true);

    await button(navigation, 'Impostazioni').click();
    await select.waitFor();
    assert.equal(await select.inputValue(), 'true');
    await select.selectOption('false');
    const disabled = await save(form, campaignPath);
    assert.equal(disabled.sent.legacyAsiFeats, false);
    assert.equal(disabled.policy.legacyAsiFeats ?? false, false);
    assert.equal(await select.inputValue(), 'false');
    assert.equal(await submit.isDisabled(), true);
    assert.equal((await request(campaignPath)).value.legacyAsiFeats ?? false, false);

    revoked = true;
    await button(navigation, 'Personaggi').click();
    await button(navigation, 'Impostazioni').click();
    await form.getByRole('alert').waitFor();
    assert.equal(await select.count(), 0);
    assert.equal(await submit.count(), 0);
  } finally {
    await restore(campaignPath, initialCampaign);
    await restore(characterPath, initialCharacter);
    await context.close();
  }
} finally {
  await browser.close();
}
