import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { activateDraft, createDraft, saveDraft } from '../builder/support.mjs';
import { evidence, origin, playwright, readBaseline, signIn } from './checkpoint-fixture.mjs';

assert.equal(process.env.GRIMORIA_QA_DISPOSABLE, '1', 'Run only on a disposable migrated fixture clone');
const fixture = await readBaseline();
const caster = JSON.parse(await readFile(join(evidence, 'caster.json'), 'utf8'));
const contexts = [];
const checks = [];
const path = fixture.path;
const character = fixture.sheets.transcribed.id;
const sheet = id => path + '/characters/' + id;
const hpPath = sheet(character) + '/hp';
const runtimePath = sheet(character) + '/runtime';
const casterRuntime = sheet(caster.id) + '/runtime';
const flags = state => ({
  expectedRevision: state.revision, expectedMembershipEpoch: state.membershipEpoch, expectedSessionId: state.sessionId,
});
const command = (state, operation) => ({ protocolVersion: 1, commandId: randomUUID(), ...flags(state), operation });

async function post(actor, endpoint, body, status = 200) {
  return actor(endpoint, { method: 'POST', body, status });
}
async function mutate(actor, endpoint, operation, status = 200) {
  const { value: state } = await actor(endpoint);
  return (await post(actor, endpoint, command(state, operation), status)).value;
}
async function read(actor, endpoint) {
  return (await actor(endpoint)).value;
}

try {
  const users = { ...fixture.actors, caster: caster.actor };
  const roles = Object.fromEntries(await Promise.all(Object.entries(users).map(async ([name, actor]) => {
    const client = await playwright.request.newContext({ baseURL: origin });
    contexts.push(client);
    return [name, await signIn({ request: client }, actor)];
  })));
  const { transcribed: player, guided: peer, dm, secondDm, caster: spellcaster } = roles;

  const status = await read(player, '/status');
  assert.match(status.release.version, /^0\.5\.1\b/u);
  await peer(runtimePath, { status: [403, 404] });
  const start = await read(player, runtimePath);
  const privateCaster = await read(spellcaster, casterRuntime);
  assert.equal(privateCaster.resources.find(pool => pool.key === 'hit-dice.d6')?.kind, 'hitDie');
  const slot = privateCaster.resources.find(pool => pool.kind === 'spellSlot' && pool.slotLevel === 1);
  assert.ok(slot?.current >= 1);
  const spent = { kind: 'spendResource', resourceId: slot.id, amount: 1 };
  await post(spellcaster, casterRuntime, command(privateCaster, spent), 403);
  const { value: session } = await post(dm, path + '/sessions', {});
  assert.equal((await read(player, runtimePath)).sessionId, session.id);
  assert.equal((await read(player, runtimePath)).inspiration.available, false);
  assert.deepEqual(start.favorites, []);
  checks.push('Proiezioni private e lettura delle riserve guidate migrate. Le scritture seguono la sessione.');

  const firstView = await read(spellcaster, casterRuntime);
  const requests = [command(firstView, spent), command(firstView, spent)];
  const allocation = await Promise.all(requests.map(body => post(spellcaster, casterRuntime, body, [200, 409])));
  assert.deepEqual(allocation.map(row => row.status).sort(), [200, 409]);
  const applied = allocation.findIndex(row => row.status === 200);
  assert.deepEqual((await post(spellcaster, casterRuntime, requests[applied])).value, allocation[applied].value);
  let balance = (await read(secondDm, casterRuntime)).resources.find(pool => pool.id === slot.id);
  assert.equal(balance.current, slot.current - 1);
  await mutate(spellcaster, casterRuntime, { kind: 'recoverResource', resourceId: slot.id, amount: 1 });
  balance = (await read(spellcaster, casterRuntime)).resources.find(pool => pool.id === slot.id);
  assert.equal(balance.current, slot.current);
  checks.push('Spesa e recupero slot guidato. Su due comandi concorrenti uno solo modifica il saldo. Il retry ripete l’esito originale.');

  await mutate(secondDm, runtimePath, { kind: 'grantInspiration' });
  assert.equal((await read(player, runtimePath)).inspiration.available, true);
  await mutate(dm, runtimePath, { kind: 'grantInspiration' });
  const excess = (await read(player, runtimePath)).inspiration;
  assert.equal(excess.excess, true);
  const publicPeer = (await read(player, path + '/people')).people.find(person => person.accountId === fixture.actors.guided.id);
  const target = excess.recipients.find(recipient => recipient.id === publicPeer.revealTargetId);
  assert.notEqual(target?.id, fixture.sheets.guided.id);
  assert.ok(target, 'Il personaggio attivo del secondo giocatore può ricevere l’eccedenza');
  await mutate(player, runtimePath, { kind: 'assignInspiration', recipientId: target.id });
  assert.equal((await read(peer, sheet(fixture.sheets.guided.id) + '/runtime')).inspiration.available, true);
  assert.equal((await read(player, runtimePath)).inspiration.excess, false);
  await mutate(player, runtimePath, { kind: 'spendInspiration' });
  assert.equal((await read(dm, runtimePath)).inspiration.available, false);
  checks.push('Ispirazione concessa, trasferimento dell’eccedenza e consumo fra due giocatori e due Dungeon Master.');

  const original = (await read(player, hpPath)).hitPoints;
  await mutate(player, hpPath, { kind: 'grantTemporary', amount: 3, replace: false }, 403);
  const keep = await mutate(dm, hpPath, { kind: 'grantTemporary', amount: 3, replace: false });
  assert.equal(keep.resolution.after.temporary, original.temporary);
  const replaced = await mutate(secondDm, hpPath, { kind: 'grantTemporary', amount: 8, replace: true });
  assert.equal(replaced.resolution.after.temporary, 8);
  await mutate(dm, hpPath, {
    kind: 'configureRules', mode: 'automatic',
    defenses: [{ type: 'fire', kind: 'resistance', applicability: 'always' }],
  });
  const damage = { kind: 'damage', basis: 'original', parts: [
    { type: 'fire', amount: 3 }, { type: 'fire', amount: 3 },
    { type: 'generic', amount: 2 }, { type: 'generic', amount: 4 },
  ] };
  const before = await read(player, hpPath);
  const preview = (await post(player, hpPath + '/preview', { ...flags(before), operation: damage })).value;
  assert.deepEqual(preview.resolution.parts.map(entry => entry.finalAmount), [3, 6]);
  assert.equal(preview.resolution.after.temporary, 0);
  assert.equal(preview.resolution.after.current, original.current - 1);
  assert.deepEqual((await post(player, hpPath, command(before, damage))).value.resolution, preview.resolution);
  checks.push('Danno composto raggruppato per tipologia prima delle difese, due componenti Generico, anteprima autorevole e PF temporanei non cumulativi.');

  await mutate(secondDm, hpPath, { kind: 'setCurrent', current: 0 });
  const ordinary20 = await mutate(player, hpPath, { kind: 'deathSave', natural: 15, total: 20 });
  assert.deepEqual(ordinary20.life, { state: 'dying', successes: 1, failures: 0 });
  const natural1 = await mutate(player, hpPath, { kind: 'deathSave', natural: 1, total: 12 });
  assert.equal(natural1.life.failures, 2);
  const natural20 = await mutate(player, hpPath, { kind: 'deathSave', natural: 20, total: 22 });
  assert.equal(natural20.life.state, 'healthy');
  assert.equal((await read(dm, hpPath)).hitPoints.current, 1);
  await mutate(secondDm, hpPath, { kind: 'setCurrent', current: 0 });
  await mutate(secondDm, hpPath, { kind: 'correctDeathSaves', successes: 2, failures: 0, stable: false });
  const stable = await mutate(player, hpPath, { kind: 'deathSave', natural: 10, total: 10 });
  assert.equal(stable.life.state, 'stable');
  const critical = await mutate(secondDm, hpPath, {
    kind: 'damage', basis: 'final', parts: [{ type: 'generic', amount: 1 }], critical: true,
  });
  assert.equal(critical.life.failures, 2);
  const pending = await mutate(secondDm, hpPath, {
    kind: 'damage', basis: 'final', parts: [{ type: 'generic', amount: 100 }],
  });
  assert.equal(pending.life.state, 'pending');
  const death = { revision: pending.revision, action: 'finalize' };
  const waiting = await read(dm, sheet(character) + '/sheet');
  assert.equal(waiting.status, 'active');
  await post(player, sheet(character) + '/death', death, 403);
  const archived = (await post(secondDm, sheet(character) + '/death', death)).value;
  assert.equal(archived.status, 'archived');
  checks.push('Tiri fisici naturali distinti dal totale, stabilizzazione, critico a 0 PF, danno massiccio, conferma riservata al Dungeon Master.');

  const newDraft = await createDraft({ request: player }, path, { mode: 'transcription' });
  const replacement = await saveDraft({ request: player }, path, newDraft, {
    name: 'Luce delle Acque', targetLevel: 1, transcription: { level: 1, hitPoints: { current: 8, maximum: 8 } },
  });
  const { value: next } = await activateDraft({ request: player }, path, replacement);
  assert.equal(next.status, 'active');
  assert.deepEqual((await read(player, sheet(next.id) + '/runtime')).favorites, []);
  assert.equal((await read(player, sheet(next.id) + '/runtime')).inspiration.available, false);
  await peer(sheet(next.id) + '/runtime', { status: [403, 404] });

  const events = (await read(dm, path + '/history')).events;
  const kinds = new Set(events.map(event => event.kind));
  for (const kind of ['character.resource_recovered', 'character.inspiration_assigned', 'hp.death_save_recorded', 'character.death.finalize']) {
    assert.ok(kinds.has(kind), kind);
  }
  assert.ok(!(await read(peer, path + '/history')).events.some(event =>
    event.characterId === next.id || event.characterId === character || event.characterId === caster.id));
  const commandBeforeRevocation = command(await read(spellcaster, casterRuntime), spent);
  await dm(path + '/members/' + caster.actor.id, { method: 'DELETE', status: 204 });
  await spellcaster(casterRuntime, { status: [403, 404] });
  const { value: invitation } = await post(dm, path + '/invites', { role: 'player' }, 201);
  await post(spellcaster, '/campaign-invites/accept', { token: invitation.token });
  assert.notEqual((await read(spellcaster, casterRuntime)).membershipEpoch, commandBeforeRevocation.expectedMembershipEpoch);
  await post(spellcaster, casterRuntime, commandBeforeRevocation, 409);
  checks.push('Nuovo personaggio, storico filtrato, perdita di accesso per revoca e rifiuto del comando riferito alla membership precedente.');
  await writeFile(join(evidence, 'candidate-commands.json'), JSON.stringify({ release: status.release, checks }, null, 2));
  for (const check of checks) console.log(check);
} finally {
  await Promise.all(contexts.map(context => context.dispose()));
}
