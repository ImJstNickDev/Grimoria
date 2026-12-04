import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import {
  activateDraft, api, campaignName, content, createDraft, draftChoice, invite, password,
  provision, readSheet, saveDraft, standardScores, woundedState,
} from '../builder/support.mjs';

export const origin = process.env.GRIMORIA_PUBLIC_ORIGIN ?? 'http://127.0.0.1:8511';
export const evidence = process.env.GRIMORIA_QA_OUT;
const originUrl = new URL(origin);
const local = originUrl.protocol === 'http:' && originUrl.hostname === '127.0.0.1';
const isolatedLan = originUrl.protocol === 'https:' && originUrl.hostname === '192.168.77.1'
  && process.env.GRIMORIA_QA_TLS_SPKI;
assert.ok((local || isolatedLan) && originUrl.origin === origin, 'Use an isolated local instance');
assert.ok(evidence, 'Set GRIMORIA_QA_OUT to the local evidence directory');
const playwrightPath = process.env.GRIMORIA_PLAYWRIGHT;
export const playwright = playwrightPath
  ? await import(pathToFileURL(playwrightPath))
  : await import('../builder/node_modules/playwright-core/index.mjs');

const fixturePath = join(evidence, 'migration-v050.json');
const baselineRelease = process.env.GRIMORIA_QA_BASELINE_RELEASE ?? '0.5.0';

export async function readBaseline() {
  return JSON.parse(await readFile(fixturePath, 'utf8'));
}

export async function signIn(context, actor) {
  const request = api(context);
  const { value } = await request('/auth/login', {
    method: 'POST', body: { username: actor.username, password },
  });
  assert.equal(value.id, actor.id);
  return request;
}

async function guide(actor, path, ref) {
  const build = {
    species: ref(content.saltfolk), background: ref(content.buoyMaker),
    classes: Array(2).fill(ref(content.estuaryReader)),
    abilities: { method: 'standard-array', scores: standardScores }, choices: {},
    profile: { backstory: 'Quaderno riservato. Ada annota le maree all’alba.' },
  };
  let draft = await saveDraft(actor, path, await createDraft(actor, path, { mode: 'guided' }), { targetLevel: 2, build });
  const choice = draft.evaluation.choices.find(group =>
    group.options.some(option => option.entry?.entryId === content.eveningKeeper));
  assert.ok(choice);
  build.choices[choice.id] = [choice.options.find(option => option.entry?.entryId === content.eveningKeeper).id];
  build.choices[draftChoice(draft.evaluation, 'split').id] = ['split'];
  draft = await saveDraft(actor, path, draft, { build });
  build.choices[draftChoice(draft.evaluation, 'str-2-dex-1').id] = ['str-2-dex-1'];
  draft = await saveDraft(actor, path, draft, { name: 'Ada del Molo', wizardStep: 'profile', build });
  return (await activateDraft(actor, path, draft)).value;
}

async function transcribe(actor, path, ref) {
  const draft = await createDraft(actor, path, { mode: 'transcription' });
  const transcription = woundedState(ref);
  transcription.hitPoints = { current: 38, maximum: 45, temporary: 5 };
  transcription.resources.push(
    { id: randomUUID(), kind: 'spellSlot', slotLevel: 1, current: 3, maximum: 4 },
  );
  if (baselineRelease === '0.5.1') {
    transcription.resources.push(
      { id: randomUUID(), kind: 'hitDie', die: 'd8', current: 2, maximum: 5 },
      { id: randomUUID(), kind: 'hitDie', die: 'd6', current: 1, maximum: 2 },
    );
  }
  transcription.references.push(ref(content.pageLight), ref(content.fold), ref('spell.atlante.storm'));
  const ready = await saveDraft(actor, path, draft, {
    name: 'Iria Valcorvo', targetLevel: transcription.level, transcription,
    build: {
      ...draft.build,
      species: ref(content.saltfolk),
      classes: [...Array(5).fill(ref(content.lamplighter)), ...Array(2).fill(ref(content.estuaryReader))],
      background: ref(content.buoyMaker),
      profile: {
        appearance: 'Un mantello color salvia con un fermaglio d’ottone.',
        backstory: 'Quaderno riservato. Iria custodisce il faro delle correnti.',
      },
    },
  });
  return (await activateDraft(actor, path, ready)).value;
}

function requestContext(contexts) {
  return {
    async newContext({ baseURL }) {
      const request = await playwright.request.newContext({ baseURL });
      contexts.push(request);
      return { request };
    },
  };
}

async function seed(clients) {
  if (baselineRelease === '0.5.1') {
    const request = api(await clients.newContext({ baseURL: origin }));
    const { value: status } = await request('/status');
    assert.match(status.release.version, /^0\.5\.1(?:$|[-+])/u, 'Use the v0.5.1 server to seed this fixture');
  }
  const magic = process.env.GRIMORIA_QA_MAGIC_FIXTURE === '1';
  const { path, owner, dm, player: transcribed, reconstruction: guided, ref } = await provision(clients, { published: true, magic });
  const secondDm = { username: 'dm-secondo-qa', request: api(await clients.newContext({ baseURL: origin })) };
  secondDm.id = await invite(owner, secondDm.request, path, secondDm.username, 'Il Dungeon Master del Faro', 'dm');
  const actors = { transcribed, guided, dm, secondDm };
  const names = Object.fromEntries(Object.entries(actors).map(([key, { id, username }]) => [key, { id, username }]));
  const [iri, ada] = await Promise.all([transcribe(transcribed, path, ref), guide(guided, path, ref)]);
  assert.equal(iri.status, 'active');
  assert.equal(ada.status, 'active');
  const charPath = key => path + '/characters/' + key;
  const iriPath = charPath(iri.id);
  const grants = (await transcribed.request(iriPath + '/disclosures')).value;
  const portrait = await readFile(new URL('../../apps/web/review/runtime/portrait.webp', import.meta.url));
  const { value: illustration } = await transcribed.request(iriPath + '/illustration', {
    method: 'PUT', body: {
      protocolVersion: 1, commandId: randomUUID(), expectedMembershipEpoch: grants.membershipEpoch,
      expectedToken: null, mediaType: 'image/webp', content: portrait.toString('base64'),
    },
  });
  // Keep a historical PF change in the v0.5.0 database for migration checks.
  const hp = (await dm.request(iriPath + '/hp')).value;
  await dm.request(iriPath + '/hp', {
    method: 'POST', body: {
      protocolVersion: 1, commandId: randomUUID(), expectedRevision: hp.revision,
      expectedSessionId: hp.sessionId, expectedMembershipEpoch: hp.membershipEpoch,
      operation: { kind: 'setCurrent', current: 37 },
    },
  });
  const history = (await transcribed.request(path + '/history')).value;
  const sheets = {
    transcribed: await readSheet(transcribed, path, iri.id),
    guided: await readSheet(guided, path, ada.id),
  };
  const baseline = { path, campaignName, actors: names, sheets, history, illustration: illustration.url, ...(magic ? {magic} : {}) };
  await writeFile(fixturePath, JSON.stringify(baseline, null, 2), { mode: 0o600, flag: 'wx' });
  console.log(`Fixture ${magic ? 'Magic & Conditions' : 'v' + baselineRelease} acquisita con due schede private, due Dungeon Master e cronologia PF.`);
  await verify(clients);
}

async function verify(clients) {
  const baseline = await readBaseline();
  const actors = Object.fromEntries(await Promise.all(
    Object.entries(baseline.actors).map(async ([role, actor]) => [
      role, { request: await signIn(await clients.newContext({ baseURL: origin }), actor) },
    ]),
  ));
  for (const kind of ['guided', 'transcribed']) {
    const source = baseline.sheets[kind];
    const hpPath = baseline.path + '/characters/' + source.id + '/hp';
    for (const actor of [actors[kind], actors.dm, actors.secondDm]) {
      const sheet = await readSheet(actor, baseline.path, source.id);
      for (const key of ['id', 'mode', 'status', 'name', 'revision', 'build']) {
        assert.deepEqual(sheet[key], source[key], kind + '.' + key);
      }
      assert.equal(sheet.references.length, source.references.length, kind + '.reference count');
      for (const reference of source.references) {
        const originalKeys = Object.keys(reference);
        const exact = sheet.references.find(pin => pin.releaseId === reference.releaseId
          && pin.entryId === reference.entryId && pin.revision === reference.revision);
        assert.ok(exact, reference.entryId);
        assert.deepEqual(Object.fromEntries(originalKeys.map(key => [key, exact[key]])), reference);
      }
      for (const [key, value] of Object.entries(source.state)) {
        assert.deepEqual(sheet.state[key], value, kind + '.state.' + key);
      }
      const hp = (await actor.request(hpPath)).value;
      assert.deepEqual(hp.hitPoints, source.state.hitPoints);
    }
    const outsider = actors[kind === 'guided' ? 'transcribed' : 'guided'];
    await outsider.request(hpPath, { status: [403, 404] });
    await outsider.request(baseline.path + '/characters/' + source.id + '/sheet', { status: [403, 404] });
  }
  assert.deepEqual((await actors.transcribed.request(baseline.path + '/history')).value, baseline.history);
  for (const role of ['transcribed', 'dm', 'secondDm', 'guided']) {
    const context = await clients.newContext({ baseURL: origin });
    await signIn(context, baseline.actors[role]);
    const portrait = await context.request.get(baseline.illustration);
    assert.ok(role === 'guided' ? [403, 404].includes(portrait.status()) : portrait.status() === 200);
  }
  console.log('Due schede, revisioni, saldi PF, storico e visibilità dell’illustrazione verificati per quattro ruoli.');
}

const action = process.argv[2];
if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  assert.ok(process.env.GRIMORIA_PUBLIC_ORIGIN, 'Set GRIMORIA_PUBLIC_ORIGIN for Builder test support');
  assert.ok(['seed', 'verify'].includes(action), 'Usage: node checkpoint-fixture.mjs seed|verify');
  assert.ok(['0.5.0', '0.5.1'].includes(baselineRelease), 'Use baseline release 0.5.0 or 0.5.1');
  const contexts = [];
  try {
    await (action === 'seed' ? seed : verify)(requestContext(contexts));
  } finally {
    await Promise.all(contexts.map(context => context.dispose()));
  }
}
