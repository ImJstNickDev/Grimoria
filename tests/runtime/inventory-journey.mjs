import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { evidence, origin, playwright, readBaseline, signIn } from './checkpoint-fixture.mjs';

assert.equal(process.env.GRIMORIA_QA_DISPOSABLE, '1', 'Use a disposable migration fixture');
assert.equal(new URL(origin).hostname, '127.0.0.1');
const fixture = await readBaseline();
const donor = fixture.sheets.guided.id;
const recipient = fixture.sheets.transcribed.id;
const path = id => `${fixture.path}/characters/${id}/inventory`;
const browser = await playwright.chromium.launch({ executablePath: process.env.GRIMORIA_QA_CHROMIUM });
const name = `Sigillo del ponte ${randomUUID().slice(0, 8)}`;
const failures = [];

try {
  const staff = await browser.newContext({ baseURL: origin });
  const reader = await browser.newContext({ baseURL: origin, viewport: { width: 820, height: 1180 }, hasTouch: true });
  const dm = await signIn(staff, fixture.actors.dm);
  const player = await signIn(reader, fixture.actors.transcribed);
  const bag = async (actor, id) => (await actor(path(id))).value;
  const submit = async (id, operation) => {
    const view = await bag(dm, id);
    const body = {
      protocolVersion: 1, commandId: randomUUID(), expectedRevision: view.revision,
      expectedMembershipEpoch: view.membershipEpoch, expectedSessionId: view.sessionId, operation,
    };
    return (await dm(path(id), { method: 'POST', body })).value;
  };

  const secret = 'Proprietà riservata ' + randomUUID();
  await submit(donor, {
    kind: 'assign',
    reward: {
      kind: 'grantItem', distribution: 'each', quantity: 3, reason: 'Preparazione del ponte',
      item: { name, secrets: [{ field: 'text', label: 'Incisione', value: secret }] },
    },
  });
  const before = await bag(dm, donor);
  const item = before.items.find(row => row.name === name);
  assert.equal(item.quantity, 3);
  const offer = await submit(donor, {
    kind: 'offerItem', itemId: item.id, expectedItemRevision: item.revision, quantity: 2,
    recipientId: before.recipients.find(entry => entry.characterId === recipient).id,
  });
  const page = await reader.newPage();
  page.on('pageerror', error => failures.push(error.message));
  await page.goto('/');
  await page.getByRole('button', { name: fixture.campaignName, exact: false }).first().click();
  await page.getByRole('tab', { name: 'Inventario', exact: true }).click();
  const inventory = page.locator('.inv-page');
  await inventory.getByRole('button', { name: /Offerte/ }).click();
  const offerRow = page.locator('.inv-transaction').filter({ hasText: name });
  await offerRow.getByRole('button', { name: 'Accetta' }).click();
  let dialog = page.getByRole('dialog');
  await dialog.getByRole('button', { name: 'Verifica operazione' }).click();
  await dialog.getByRole('button', { name: 'Conferma' }).waitFor();
  const pending = await bag(player, recipient);
  assert.equal(pending.offers.find(row => row.id === offer.offerId).status, 'pending');
  assert.ok(!pending.items.some(row => row.name === name));
  assert.ok(!JSON.stringify(pending).includes(secret));

  const committed = page.waitForRequest(request =>
    request.method() === 'POST' && request.url().endsWith(path(recipient)));
  await dialog.getByRole('button', { name: 'Conferma' }).click();
  const original = await committed;
  const response = await original.response();
  assert.equal(response.status(), 200);
  const replay = await player(path(recipient), { method: 'POST', body: original.postDataJSON() });
  assert.deepEqual(replay.value, await response.json());
  await inventory.getByRole('button', { name: new RegExp(name) }).click();
  dialog = page.getByRole('dialog');
  await dialog.getByRole('button', { name: 'Chiudi' }).click();
  const owned = await bag(player, recipient);
  assert.equal(owned.items.filter(row => row.name === name).length, 1);
  assert.equal(owned.items.find(row => row.name === name).quantity, 2);
  assert.ok(!JSON.stringify(owned).includes(secret));
  assert.equal((await bag(dm, donor)).items.find(row => row.id === item.id).quantity, 1);

  await reader.setOffline(true);
  await page.waitForFunction(() => !navigator.onLine);
  const credit = await submit(recipient, {
    kind: 'walletEntry', direction: 'credit', coins: { cp: 1 }, reason: 'Ritrovamento al ponte',
  });
  await reader.setOffline(false);
  await page.waitForFunction(revision =>
    Number(document.querySelector('.inv-page')?.dataset.inventoryRevision) >= revision, credit.revision);
  const displayed = inventory.locator('.inv-purse dl div').filter({ has: page.getByText('Rame', { exact: true }) });
  const after = await bag(player, recipient);
  assert.equal(after.wallet.cp, owned.wallet.cp + 1);
  assert.equal(await displayed.locator('dd').innerText(), new Intl.NumberFormat('it-IT').format(after.wallet.cp));
  assert.deepEqual(failures, []);
  const result = { browser: browser.version(), offered: 2, donorQuantity: 1, recipientQuantity: 2, replayed: true, reconnect: true };
  await writeFile(join(evidence, 'inventory-journey.json'), JSON.stringify(result, null, 2) + '\n');
} finally {
  await browser.close();
}
