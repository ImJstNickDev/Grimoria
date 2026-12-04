import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { evidence, origin, playwright, readBaseline, signIn } from './checkpoint-fixture.mjs';

assert.equal(process.env.GRIMORIA_QA_DISPOSABLE, '1');
assert.equal(new URL(origin).hostname, '127.0.0.1');
const fixture = await readBaseline();
const root = fixture.path + '/narrative';
const browser = await playwright.chromium.launch({ executablePath: process.env.GRIMORIA_QA_CHROMIUM });
const context = await browser.newContext({ baseURL: origin, viewport: { width: 1440, height: 900 } });
const button = (page, name) => page.getByRole('button', { name, exact: true }).filter({ visible: true });

try {
  const request = await signIn(context, fixture.actors.secondDm);
  const read = async path => (await request(root + path)).value;
  const { membershipEpoch } = await read('/program');
  const write = async (path, fields, method = 'POST') => (await request(root + path, { method, body: {
    protocolVersion: 1, commandId: randomUUID(), expectedMembershipEpoch: membershipEpoch, ...fields,
  } })).value;

  // Drive the same server interpreter on both snapshots. Participant IDs and activation IDs belong to each run.
  async function simulate(graph) {
    const run = await write('/engine/simulations', { graph, title: 'Porta magica', participants: 2 });
    const path = '/engine/runs/' + run.id;
    let state = await read(path);
    const actors = [...state.recipients].sort((a, b) => a.name.localeCompare(b.name));
    for (const [index, actor] of actors.entries()) {
      const current = state.paths.find(p => p.waiting === 'roll' && p.participants.includes(actor.participantId));
      assert.ok(current, 'Both characters receive a physical roll');
      await write(path, { action: 'rollResult', expectedRevision: state.revision, activationId: current.activationId,
        participantId: actor.participantId, value: index === 0 ? 18 : 8 }, 'PUT');
      state = await read(path);
    }
    const seal = state.paths.find(p => p.waiting === 'reveal');
    assert.deepEqual(seal.participants, [actors[0].participantId]);
    await write(path, { action: 'reveal', expectedRevision: state.revision, activationId: seal.activationId,
      participantId: actors[0].participantId }, 'PUT');
    state = await read(path);
    assert.equal(state.status, 'completed');
    assert.equal(state.trace.partial, false);
    return actors.map(({ participantId }, index) => {
      const trace = state.trace.participants[participantId];
      assert.ok(trace.traversedEdges.some(e => e.port === (index === 0 ? 'success' : 'failure')));
      const participant = state.participants.find(p => p.participantId === participantId);
      return { trace, variables: participant.variables, responses: participant.view.responses.map(r => r.response),
        effects: state.effects.filter(e => e.recipients.includes(participantId)).map(e => ({ kind: e.kind, content: e.content })) };
    });
  }

  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', err => errors.push(err.message));
  await page.goto('/');
  await page.getByRole('button', { name: new RegExp(fixture.campaignName) }).click();
  await button(page, 'RTDungeon').click();
  await button(page, 'Libreria').click();
  await button(page, 'Nuova esperienza').click();
  await button(page, 'Modelli').click();
  await page.locator('.ns-template').filter({ hasText: 'Porta magica' }).click();
  const title = 'Porta del corvo · ' + randomUUID();
  await page.getByLabel('Titolo dell’esperienza').fill(title);
  async function save() {
    await button(page, 'Salva bozza').click();
    await page.getByText('Bozza salvata in Libreria.', { exact: true }).waitFor();
  }
  await save();
  const [entry] = (await read('/library?q=' + encodeURIComponent(title))).items;
  const first = await read('/library/' + entry.id);
  const original = first.content.experience;
  const baseline = await simulate(original);

  const mode = name => page.getByRole('group', { name: 'Modalità di composizione' }).getByRole('button', { name, exact: true });
  for (let pass = 0; pass < 3; pass++) {
    await mode('Nodi').click();
    await page.locator('.canvas-node').first().waitFor();
    assert.equal(await page.locator('.canvas-node').count(), original.nodes.length);
    if (pass === 0) {
      await button(page, 'Disponi automaticamente').click();
      await button(page, 'Zoom avanti').click();
      await page.locator('[data-node-grip="' + original.entry + '"]').click();
      await page.locator('.ne-inspector').getByLabel('Titolo in Diretta').fill('La porta di ossidiana');
    }
    await mode('Blocchi').click();
    await page.locator('.ne-flow:visible').waitFor();
    if (pass === 0) {
      const field = page.locator('.ne-inspector').getByLabel('Titolo in Diretta');
      assert.equal(await field.inputValue(), 'La porta di ossidiana');
      await field.fill(original.nodes.find(n => n.id === original.entry).params.document.title);
    }
  }
  await save();
  const final = await read('/library/' + entry.id);
  assert.deepEqual(final.content.experience, original);
  assert.notDeepEqual(final.content.editorLayout, first.content.editorLayout);
  assert.deepEqual(await simulate(final.content.experience), baseline);
  assert.deepEqual(errors, []);
  await writeFile(join(evidence, 'studio-equivalenza.json'), JSON.stringify({ switches: 6, nodes: original.nodes.length,
    participants: baseline.length, completedPaths: baseline.map(p => p.trace.traversedEdges.map(e => e.port)) }, null, 2));
} finally {
  await browser.close();
}
