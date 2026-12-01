import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { readFile } from 'node:fs/promises';

const origin = process.env.GRIMORIA_PUBLIC_ORIGIN;
export const campaignName = 'Il porto delle lanterne';
export const password = 'Frase sintetica per la prova del porto #7';

export const content = {
  sounder: 'class.leggio2024.sounder',
  olderClass: 'class.leggio2014.shore-warden',
  olderSpecies: 'species.leggio2014.driftfolk',
  saltfolk: 'species.leggio2024.saltfolk',
  chartmaker: 'background.leggio2024.chartmaker',
  tideKit: 'item.leggio2024.tide-kit',
  lamplighter: 'class.fanale.lamplighter',
  fogSignal: 'spell.fanale.fog-signal',
  warmWick: 'spell.fanale.warm-wick',
  tideMark: 'spell.fanale.tide-mark',
  splitVision: 'feat.fanale.dual-sight',
  safeCrossing: 'feature.fanale.safe-crossing',
  embers: 'resource.fanale.sparks',
  foldsmith: 'background.molo.foldsmith',
  copperBox: 'item.molo.copper-box',
};

export const standardScores = { str: 8, dex: 14, con: 13, int: 12, wis: 15, cha: 10 };
export const physicalScores = { str: 10, dex: 14, con: 14, int: 12, wis: 14, cha: 8 };

export function api(context) {
  return async (path, { method = 'GET', body, status = 200 } = {}) => {
    const response = await context.request.fetch(`/api/v1${path}`, {
      method,
      headers: { origin },
      data: body,
    });
    const raw = await response.text();
    const ok = Array.isArray(status) ? status.includes(response.status()) : response.status() === status;
    const isJson = response.headers()['content-type']?.includes('application/json');
    assert.ok(ok, `${method} ${path} → ${response.status()}, expected ${status}: ${isJson ? raw : raw.slice(0, 400)}`);
    assert.ok(response.status() === 204 || isJson, `${method} ${path} must return JSON`);
    return { status: response.status(), value: raw ? JSON.parse(raw) : null };
  };
}

async function invite(owner, actor, path, username, name, role = 'player') {
  const { value: registration } = await owner('/admin/invites', {
    method: 'POST', status: 201, body: { maxUses: 1, expiresInHours: 1 },
  });
  const { value: account } = await actor('/auth/register', {
    method: 'POST', status: 201, body: { token: registration.token, username, name, password },
  });
  const { value: membership } = await owner(`${path}/invites`, { method: 'POST', status: 201, body: { role } });
  await actor('/campaign-invites/accept', { method: 'POST', body: { token: membership.token } });
  return account.id;
}

export async function provision(browser) {
  const ownerContext = await browser.newContext({ baseURL: origin });
  const owner = api(ownerContext);
  await owner('/setup', {
    method: 'POST', status: 201,
    body: { token: process.env.GRIMORIA_BUILDER_TEST_TOKEN, username: 'owner-synthetic', name: 'Owner sintetico', password },
  });
  const { value: campaign } = await owner('/campaigns', { method: 'POST', status: 201, body: { name: campaignName } });
  const path = `/campaigns/${campaign.id}`;

  const packs = await Promise.all(['handbooks', 'supplement', 'homebrew'].map(async name =>
    JSON.parse(await readFile(new URL(`./fixtures/${name}.json`, import.meta.url), 'utf8'))));
  const releases = {};
  const references = {};
  for (const pack of packs) {
    const { value: installed } = await owner('/admin/catalog/install', { method: 'POST', body: pack });
    assert.equal(installed.status, 'installed');
    releases[installed.packId] = installed.releaseId;
    for (const { id, revision } of pack.entries) {
      references[id] = { packId: installed.packId, packVersion: installed.version, entryId: id, revision };
    }
  }
  async function actor(username, name, role) {
    const context = await browser.newContext({ baseURL: origin, viewport: { width: 1440, height: 900 } });
    const request = api(context);
    const id = await invite(owner, request, path, username, name, role);
    return { id, username, context, request };
  }

  const [dm, player, transcriber, reconstruction, challenger] = await Promise.all([
    actor('dm-port', 'Il Dungeon Master', 'dm'),
    actor('player-guided', 'Edda del Porto'),
    actor('player-transcribe', 'Tito delle Secche'),
    actor('player-reconstruct', 'Ada del Molo'),
    actor('player-concurrency', 'Nora del Sale'),
  ]);

  // Create a sheetless character through the original roster before the Builder is enabled.
  const { value: legacy } = await transcriber.request(`${path}/characters`, {
    method: 'POST', status: 201, body: { name: 'Tito delle Secche' },
  });
  await transcriber.request(`${path}/characters/${legacy.id}/activate`, { method: 'POST', body: {} });

  const { value: lock } = await dm.request(`${path}/catalog/lock`, {
    method: 'PUT', body: { ruleset: '2024', releaseIds: Object.values(releases), expectedReleaseIds: [] },
  });
  assert.deepEqual(new Set(lock.releaseIds), new Set(Object.values(releases)));
  return { path, releases, dm, player, transcriber, reconstruction, challenger, legacy, ref: id => references[id] };
}

export function createDraft(actor, path, data) {
  return actor.request(`${path}/builder/drafts`, { method: 'POST', status: 201, body: data }).then(({ value }) => value);
}

export function saveDraft(actor, path, draft, change = {}) {
  const { revision, name, build, targetLevel, transcription, policy } = draft;
  return actor.request(`${path}/builder/drafts/${draft.id}`, {
    method: 'PUT', body: { revision, name, build, targetLevel, transcription, policy, ...change },
  }).then(({ value }) => value);
}

export function activateDraft(actor, path, draft, status = 201) {
  return actor.request(`${path}/builder/drafts/${draft.id}/activate`, {
    method: 'POST', status, body: { revision: draft.revision },
  });
}

export async function readSheet(actor, path, id) {
  const { value } = await actor.request(`${path}/characters/${id}/sheet`);
  return value;
}

export function draftChoice(evaluation, optionId) {
  const choice = evaluation.choices.find(group => group.options.some(option => option.id === optionId));
  assert.ok(choice, `Choice containing ${optionId} should be available`);
  return choice;
}

export function woundedState(ref) {
  return {
    level: 7,
    abilityScores: { strength: 17, dexterity: 9, constitution: 15, intelligence: 11, wisdom: 14, charisma: 20 },
    hitPoints: { current: 31, maximum: 52, temporary: 2 },
    resources: [
      { id: randomUUID(), kind: 'spellSlot', slotLevel: 2, current: 1, maximum: 3 },
      { id: randomUUID(), kind: 'custom', name: 'Braci raccolte', current: 0, maximum: 2 },
    ],
    coins: { cp: 2, sp: 4, ep: 0, gp: 19, pp: 0 },
    items: [
      { id: randomUUID(), name: 'Corredo di marea', description: 'Logorato dal sale', quantity: 1, reference: ref(content.tideKit) },
      { id: randomUUID(), name: 'Fibbia delle secche', description: 'Una fibbia donata dal Dungeon Master', quantity: 1 },
    ],
    effects: [{ id: randomUUID(), name: 'Sale sulle mani', description: 'Una scia bianca lungo i polsi' }],
    corrections: [{ id: randomUUID(), label: 'Velocità del passo', value: '35 ft' }],
    references: [ref(content.fogSignal)],
  };
}
