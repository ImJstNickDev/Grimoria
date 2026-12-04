import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { api, campaignName, invite } from './support.mjs';

const origin = process.env.GRIMORIA_PUBLIC_ORIGIN;
const button = (parent, name) => parent.getByRole('button', { name, exact: true });
const heading = (page, name) => page.getByRole('heading', { name, exact: true });
const tabs = page => page.getByRole('tablist', { name: 'Sezioni della scheda', exact: true });
const health = (page, current) => page.getByRole('button', { name: new RegExp(`^Punti ferita\\. ${current} su 52`, 'u') });
const correction = page => page.getByRole('slider', { name: 'Correzione PF correnti', exact: true });

async function openCampaign(page) {
  await page.goto('/');
  await page.getByRole('button', { name: new RegExp(campaignName, 'u') }).click();
  await heading(page, campaignName).waitFor();
}

function command(view, current) {
  return {
    protocolVersion: 1, commandId: randomUUID(), expectedRevision: view.revision,
    expectedSessionId: view.sessionId, expectedMembershipEpoch: view.membershipEpoch,
    operation: { kind: 'setCurrent', current },
  };
}

export async function characterFirstJourney(browser, { owner, dm, path, player, transcriber, legacy }) {
  const contexts = await Promise.all([
    browser.newContext({ baseURL: origin, storageState: await transcriber.context.storageState(),
      viewport: { width: 820, height: 1180 }, hasTouch: true, isMobile: true }),
    browser.newContext({ baseURL: origin, storageState: await player.context.storageState() }),
    browser.newContext({ baseURL: origin, storageState: await dm.context.storageState() }),
    browser.newContext({ baseURL: origin }),
  ]);
  try {
    const [ownerContext, peerContext, dmContext, secondDmContext] = contexts;
    const playerRequest = api(ownerContext);
    const peerRequest = api(peerContext);
    const secondDmRequest = api(secondDmContext);
    const secondDmId = await invite(owner, secondDmRequest, path, 'dm-character-first', 'Il Dungeon Master del Faro', 'dm');
    const { value: { characters } } = await peerRequest(`${path}/characters`);
    const peerSheet = characters.find(character => character.status === 'active' && character.sheetBacked);
    assert.ok(peerSheet);
    const [ownerPage, peerPage, dmPage, secondDmPage] = await Promise.all(contexts.map(context => context.newPage()));
    const errors = [];
    for (const page of [ownerPage, peerPage, dmPage, secondDmPage]) {
      page.setDefaultTimeout(7500);
      page.on('pageerror', error => errors.push(error.message));
    }
    await Promise.all([ownerPage, peerPage, dmPage, secondDmPage].map(openCampaign));
    await tabs(ownerPage).waitFor();
    await tabs(peerPage).waitFor();
    await heading(ownerPage, legacy.name).waitFor();
    await heading(peerPage, peerSheet.name).waitFor();
    const hpPath = `${path}/characters/${legacy.id}/hp`;
    const historyPath = `${path}/history?characterId=${legacy.id}`;
    const { value: closed } = await playerRequest(hpPath);
    assert.equal(closed.sessionId, null);
    assert.equal(closed.capabilities.editCurrent, false);
    await playerRequest(hpPath, { method: 'POST', status: 403, body: command(closed, 30) });
    await peerRequest(hpPath, { status: 404 });
    assert.deepEqual((await peerRequest(historyPath)).value.events, []);
    const earlierEvents = (await playerRequest(historyPath)).value.events;
    assert.equal(await correction(ownerPage).isVisible(), false);

    await button(dmPage, 'Avvia sessione').click();
    await dmPage.getByText('Sessione in corso', { exact: true }).waitFor();
    for (const page of [dmPage, secondDmPage]) {
      const navigation = page.getByRole('navigation', { name: 'Navigazione campagna', exact: true });
      await button(navigation, 'Personaggi').click();
      await button(page, `Apri scheda di ${legacy.name}`).click();
      await tabs(page).waitFor();
    }
    await health(ownerPage, 31).tap();
    if (!await correction(ownerPage).isVisible()) await button(ownerPage, 'Correzioni').tap();
    await correction(ownerPage).waitFor();
    const { value: { sync: checkpoint } } = await peerRequest(`${path}/sync`);
    await correction(ownerPage).press('ArrowLeft');
    assert.equal((await playerRequest(hpPath)).value.hitPoints.current, 31);
    await button(ownerPage, 'Calcola anteprima').tap();
    await button(ownerPage, 'Applica').tap();
    await health(ownerPage, 30).waitFor();
    for (const page of [dmPage, secondDmPage]) {
      await health(page, 30).waitFor();
    }

    await ownerContext.setOffline(true);
    await ownerPage.waitForFunction(() => !navigator.onLine);
    await tabs(ownerPage).waitFor({ state: 'hidden' });
    const contenders = [dm.request, secondDmRequest];
    const [{ value: current }, { value: alternate }] = await Promise.all(contenders.map(request => request(hpPath)));
    assert.equal(current.hitPoints.current, 30);
    assert.equal(alternate.revision, current.revision);
    const commands = [command(current, 28), command(alternate, 29)];
    const responses = await Promise.all(contenders.map((request, index) =>
      request(hpPath, { method: 'POST', status: [200, 409], body: commands[index] })));
    assert.deepEqual(responses.map(({ status }) => status).sort(), [200, 409]);
    assert.equal(responses.find(({ status }) => status === 409).value.error.code, 'revision_conflict');
    const winner = responses.findIndex(({ status }) => status === 200);
    const outcome = responses[winner].value;
    const finalPoints = outcome.resolution.after.current;
    const replay = await contenders[winner](hpPath, { method: 'POST', body: commands[winner] });
    assert.deepEqual(replay.value, outcome);

    const { value: { sync: delta } } = await peerRequest(`${path}/sync?cursor=${encodeURIComponent(checkpoint.cursor)}`);
    assert.deepEqual(delta.events, []);
    assert.deepEqual((await peerRequest(historyPath)).value.events, []);
    assert.equal(delta.cursor, checkpoint.cursor);
    await heading(peerPage, peerSheet.name).waitFor();
    assert.equal(await heading(peerPage, legacy.name).count(), 0);

    await ownerContext.setOffline(false);
    await health(ownerPage, finalPoints).waitFor();
    await ownerPage.getByText('Cronologia di gioco', { exact: true }).tap();
    await ownerPage.getByText('PF correnti corretti', { exact: true }).first().waitFor();
    const { value: { events } } = await playerRequest(historyPath);
    assert.deepEqual(events.slice(2), earlierEvents);
    assert.deepEqual(events.slice(0, 2).map(event => event.kind), ['hp.current_corrected', 'hp.current_corrected']);
    assert.deepEqual(events.slice(0, 2).map(event => event.actorId), [winner === 0 ? dm.id : secondDmId, transcriber.id]);
    assert.equal(events[0].commandId, commands[winner].commandId);
    assert.equal(events[0].sessionId, current.sessionId);

    const stale = command((await playerRequest(hpPath)).value, 25);
    await dm.request(`${path}/sessions/${current.sessionId}/end`, { method: 'POST', status: 204, body: {} });
    await correction(ownerPage).waitFor({ state: 'hidden' });
    const { value: conflict } = await playerRequest(hpPath, { method: 'POST', status: 409, body: stale });
    assert.equal(conflict.error.code, 'session_changed');
    await secondDmRequest(`${path}/members/${transcriber.id}`, { method: 'DELETE', status: 204 });
    await heading(ownerPage, 'Campagne').waitFor();
    await tabs(ownerPage).waitFor({ state: 'hidden' });
    await playerRequest(hpPath, { status: 404 });
    await playerRequest(historyPath, { status: 404 });
    assert.deepEqual(errors, []);
  } finally {
    await Promise.all(contexts.map(context => context.close()));
  }
}
