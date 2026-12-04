import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { password } from '../builder/support.mjs';

assert.equal(process.env.GRIMORIA_QA_DISPOSABLE, '1', 'Use a disposable baseline restore');
const origin = new URL(process.env.GRIMORIA_PUBLIC_ORIGIN);
assert.equal(origin.hostname, '127.0.0.1');
const output = process.env.GRIMORIA_QA_OUT;
const { path, actors, sheets } = JSON.parse(await readFile(join(output, 'migration-v050.json'), 'utf8'));
const campaign = '/api/v1' + path;
const narrative = campaign + '/narrative';
const runtimePath = id => `${campaign}/characters/${id}/runtime`;

async function request(path, actor, { method = 'GET', body, status = 200 } = {}) {
  const headers = { origin: origin.origin, 'content-type': 'application/json' };
  if (actor?.cookie) headers.cookie = actor.cookie;
  const response = await fetch(new URL(path, origin), { method, headers, body: JSON.stringify(body) });
  const value = await response.json();
  assert.equal(response.status, status, `${method} ${path} ${JSON.stringify(value).slice(0, 400)}`);
  return { value, cookie: response.headers.get('set-cookie')?.split(';')[0] };
}

async function login(username) {
  const { value, cookie } = await request('/api/v1/auth/login', null, { method: 'POST', body: { username, password } });
  const actor = { id: value.id, cookie };
  actor.epoch = (await request(narrative + '/program', actor)).value.membershipEpoch;
  return actor;
}

function command(actor, body) {
  return { protocolVersion: 1, commandId: randomUUID(), expectedMembershipEpoch: actor.epoch, ...body };
}

async function mutation(path, actor, body, method = 'POST') {
  return (await request(path, actor, { method, body })).value;
}

const version = (await request('/api/v1/status', null)).value.release.version;
assert.match(version, /^0\.5\.5\b/u);
const [dm, coDm, player, peer] = await Promise.all([
  actors.dm.username, actors.secondDm.username, actors.transcribed.username, actors.guided.username,
].map(login));
const own = runtimePath(sheets.transcribed.id);
const excluded = runtimePath(sheets.guided.id);
const readOwn = async () => (await request(own, player)).value;
const readPeer = async () => (await request(excluded, peer)).value;
let before = await readOwn();
if (!before.sessionId) {
  await mutation(`${campaign}/sessions`, dm, {});
  before = await readOwn();
}
const peerBefore = await readPeer();
assert.ok(before.sessionId, 'The fixture must open a playable session');
assert.equal(before.inspiration.available, false);
assert.equal(before.inspiration.excess, false);
await request(own, peer, { status: 404 });

const node = (id, op, params = {}) => ({ id, op, version: 1, params });
const edge = (from, to) => ({ from, port: 'next', to });
const graph = {
  version: 1, registryVersion: 1, entry: 'qualify', variables: [],
  nodes: [
    node('qualify', 'prompt', { title: 'Raggiungi il faro?', kind: 'confirm' }),
    node('grant', 'gameAction', { operation: 'grantHeroicInspiration' }),
    node('end', 'end'),
  ],
  edges: [edge('qualify', 'grant'), edge('grant', 'end')],
};

const simulations = narrative + '/engine/simulations';
const runs = narrative + '/engine/runs';
const simulation = await mutation(simulations, dm, command(dm, { graph, title: 'Il faro · Simulazione', participants: 1 }));
const simulationPath = `${runs}/${simulation.id}`;
const preview = (await request(simulationPath, dm)).value;
const projected = preview.previews[0];
await mutation(simulationPath, dm, command(dm, {
  expectedRevision: preview.revision, action: 'respond', value: true,
  participantId: projected.participantId, activationId: projected.interaction.activationId,
}), 'PUT');
const simulated = (await request(simulationPath, dm)).value;
assert.equal(simulated.status, 'completed');
assert.equal(simulated.effects.filter(effect => effect.kind === 'gameAction').length, 1);
assert.deepEqual(await readOwn(), before);
await request(simulationPath, peer, { status: 404 });

const document = await mutation(narrative + '/library', dm, command(dm, {
  content: { title: 'Il faro · Ispirazione Eroica', kind: 'experience', experience: graph },
}));
const program = (await request(narrative + '/program', dm)).value;
const start = command(dm, {
  documentId: document.id, revision: document.revision, source: 'draft', expectedProgramRevision: program.programRevision,
  recipients: [{ accountId: player.id, characterId: sheets.transcribed.id }], notice: { mode: 'silent' },
});
const initial = await mutation(runs, dm, start);
assert.deepEqual(await mutation(runs, dm, start), initial);
const actualPath = `${runs}/${initial.id}`;
await request(actualPath, peer, { status: 404 });
const active = (await request(actualPath, player)).value;
const response = command(player, {
  expectedRevision: active.revision, action: 'respond', activationId: active.interaction.activationId, value: true,
});
const replays = await Promise.all([mutation(actualPath, player, response, 'PUT'), mutation(actualPath, player, response, 'PUT')]);
assert.deepEqual(replays[0], replays[1]);
const granted = await readOwn();
assert.equal(granted.revision, before.revision + 1);
assert.equal(granted.inspiration.available, true);
assert.equal(granted.inspiration.excess, false);
assert.equal(granted.inspiration.origin, 'dungeonMaster');
const staff = (await request(actualPath, coDm)).value;
assert.equal(staff.status, 'completed');
const effects = staff.effects.filter(effect => effect.kind === 'gameAction');
assert.equal(effects.length, 1);
assert.deepEqual(effects[0].recipients, [sheets.transcribed.id]);
assert.deepEqual(await readPeer(), peerBefore);

await mutation(own, player, command(player, {
  expectedRevision: granted.revision, expectedSessionId: granted.sessionId, operation: { kind: 'spendInspiration' },
}));
const spent = await readOwn();
assert.equal(spent.revision, granted.revision + 1);
assert.equal(spent.inspiration.available, false);
assert.deepEqual(await mutation(actualPath, player, response, 'PUT'), replays[0]);
assert.deepEqual(await readOwn(), spent);

const transientTitle = 'Il sigillo del faro';
const secret = 'AMBRA-DI-PROVA';
const followupTitle = 'La porta del faro';
const revealGraph = {
  version: 1, registryVersion: 1, entry: 'secret', variables: [],
  nodes: [
    node('secret', 'reveal', { title: transientTitle, mode: 'immediate', secret, persist: false }),
    node('followup', 'publish', { document: { title: followupTitle, kind: 'text', markdown: 'Il ponte resta aperto.' } }),
    node('end', 'end'),
  ],
  edges: [edge('secret', 'followup'), edge('followup', 'end')],
};
const revealDocument = await mutation(narrative + '/library', dm, command(dm, {
  content: { title: 'Il faro · Ricevuta', kind: 'experience', experience: revealGraph },
}));
const programBeforeReveal = (await request(narrative + '/program', dm)).value;
const revealRun = await mutation(runs, dm, command(dm, {
  documentId: revealDocument.id, revision: revealDocument.revision, source: 'draft', expectedProgramRevision: programBeforeReveal.programRevision,
  recipients: [{ accountId: player.id, characterId: sheets.transcribed.id }], notice: { mode: 'silent' },
}));
const revealed = (await request(`${runs}/${revealRun.id}`, player)).value;
assert.equal(revealed.status, 'completed');
assert.equal(revealed.reveals[0].secret, secret);
const playerProgram = (await request(narrative + '/program', player)).value;
assert.equal(playerProgram.current.content.title, followupTitle);
const archive = (await request(narrative + '/inventory', player)).value;
assert.ok(!archive.items.some(item => item.content.title === transientTitle));
await request(`${runs}/${revealRun.id}`, peer, { status: 404 });

const evidence = {
  release: version,
  simulationAppliedOnlyInPreview: true,
  assignedByCharacterRuntime: true,
  grantsAfterConcurrentReplay: effects.length,
  excludedCharacterUnchanged: true,
  spendSucceeded: true,
  retryAfterSpendDidNotGrantAgain: true,
  transientRevealReceiptSurvivedProgramReplacement: true,
  transientRevealAbsentFromInventory: true,
};
await writeFile(join(output, 'engine-consequence.json'), JSON.stringify(evidence, null, 2) + '\n');
console.log(JSON.stringify(evidence));
