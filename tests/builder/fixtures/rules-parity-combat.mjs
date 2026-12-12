const epoch = '10000000-0000-4000-8000-000000000001';
const session = '10000000-0000-4000-8000-000000000002';
const id = '10000000-0000-4000-8000-000000000003';
export const bearerId = '10000000-0000-4000-8000-000000000004';
export const holderId = '10000000-0000-4000-8000-000000000005';
export const creatureId = '10000000-0000-4000-8000-000000000006';
export const itemId = '10000000-0000-4000-8000-000000000007';
export const candidateId = '10000000-0000-4000-8000-000000000008';
export const callId = '10000000-0000-4000-8000-000000000009';
export const effectId = '10000000-0000-4000-8000-000000000010';
export const attemptId = '10000000-0000-4000-8000-000000000011';
export const itemLabel = 'Anello del vetraio';
export const privateCreature = 'Custode di quarzo riservato';
export const sources = {
  grapple: { releaseId: '10000000-0000-4000-8000-000000000012', revision: 7 },
  escape: { releaseId: '10000000-0000-4000-8000-000000000012', revision: 3 },
};

const name = 'Lina Cartografa';
const holderName = 'Custode di terracotta';
const path = '/api/v1/campaigns/synthetic-combat';
const actors = [
  { id: bearerId, rowId: 'row-lina', name, kind: 'character', turnActive: true, conditions: [],
    characterId: '10000000-0000-4000-8000-000000000013' },
  { id: holderId, rowId: 'row-custode', name: holderName, kind: 'enemy', turnActive: false, hp: 18, maxHp: 24 },
];

export async function mockCombat(context, origin, role, scenario) {
  const commands = [];
  const unexpected = [];
  const reads = [];
  let revision = 40;
  let actionRevision = 12;
  let available = true;
  let callState = role === 'dm' ? 'scheduled' : 'ready';
  let candidateBound = false;
  let grappling = false;
  let resolved = false;
  let attempt;
  let nextReply;
  let placements = 0;
  const rollId = '10000000-0000-4000-8000-000000000014';

  function projection() {
    const [bearer, holder] = structuredClone(actors);
    bearer.economy = {
      revision: actionRevision, canTrack: true, mode: 'automatic',
      pools: [{ id: 'action', kind: 'action', label: 'Azione', maximum: 1,
        used: available ? 0 : 1, remaining: available ? 1 : 0, available }],
    };
    const active = {
      id, title: 'Il ponte dei vetrai', revision, phase: 'running', mode: 'hidden', round: 2,
      currentRow: bearer.rowId,
      participants: role === 'other' ? [holder] : [bearer, holder],
      rows: [],
    };
    active.rows = active.participants.map((member, index) => ({
      id: member.rowId, name: member.name, total: 15 - index * 3, members: [member.id],
    }));

    if (role !== 'dm') {
      (role === 'other' ? holder : bearer).own = true;
      delete active.revision;
    }
    if (scenario === 'recall' && role !== 'other') {
      const row = { itemId, itemRevision: 5, itemName: itemLabel, participantId: bearerId, state: callState };
      if (['scheduled', 'arrived'].includes(callState)) row.callId = callId;
      active.boundCreatureCalls = { calls: [row], candidates: [] };
      if (role === 'dm') {
        Object.assign(row, { creatureId, creatureName: privateCreature, rangeFeet: 60, arrivalVisit: 11 });
        if (!candidateBound) {
          active.boundCreatureCalls.candidates.push({
            itemId: candidateId, itemName: 'Fibbia del ceramista', itemRevision: 2, participantId: bearerId,
            bearerName: name, creatures: [{ id: holderId, name: holderName }],
          });
        } else {
          active.boundCreatureCalls.calls.push({
            itemId: candidateId, itemName: 'Fibbia del ceramista', itemRevision: 2,
            participantId: bearerId, state: 'bound', creatureName: holderName,
          });
        }
      } else {
        row.canSchedule = callState === 'ready';
      }
    }
    if (scenario === 'grapple' && role === 'dm') {
      active.classicGrappleSources = sources;
      bearer.classicGrapple = { eligibleEffects: !grappling && !resolved ? [effectId] : [], attempt: attempt ?? null };
      if (grappling) {
        bearer.grapples = [{ id: effectId, holderId, holderName, contest: true, canEscape: true }];
      }
    }
    return { membershipEpoch: epoch, sessionId: session, active };
  }

  function apply(command) {
    switch (command.kind) {
      case 'scheduleBoundCreatureCall':
        callState = 'scheduled';
        available = false;
        actionRevision++;
        break;
      case 'bindCreatureCall':
        candidateBound = true;
        break;
      case 'placeBoundCreatureCall':
        placements++;
        callState = 'arrived';
        break;
      case 'bindClassicGrapple':
        grappling = true;
        break;
      case 'beginClassicGrappleEscape':
        attempt = {
          id: attemptId, effectId, check: command.payload.check,
          target: { kind: 'requestedRoll', rollId, status: 'pending', revision: 12 },
          holder: { kind: 'physicalTotal' },
        };
        available = false;
        actionRevision++;
        break;
      case 'resolveClassicGrappleEscape':
        grappling = false;
        resolved = true;
        attempt = undefined;
        break;
      default:
        unexpected.push(command.kind);
        return;
    }
    revision++;
  }

  await context.route('**/*', async route => {
    const request = route.request();
    const url = new URL(request.url());
    if (url.origin !== origin) {
      unexpected.push(url.href);
      return route.abort();
    }
    if (!url.pathname.startsWith('/api/')) return route.continue();
    if (request.method() === 'GET') {
      if (url.pathname === path + '/combat') {
        const view = projection();
        reads.push({ search: url.search, view });
        return route.fulfill({ json: view });
      }
      if (url.pathname === path + '/characters/' + actors[0].characterId + '/inventory') {
        return route.fulfill({ json: { items: [] } });
      }
      if (url.pathname === path + '/characters/' + actors[0].characterId + '/runtime') {
        return route.fulfill({ json: { resources: [] } });
      }
      if (url.pathname === path + '/characters/' + actors[0].characterId + '/hp') {
        return route.fulfill({ status: 404, json: { error: { code: 'not_found' } } });
      }
    }
    if (request.method() === 'POST' && url.pathname === path + '/combat/commands') {
      const command = request.postDataJSON();
      commands.push(command);
      const reply = nextReply;
      nextReply = undefined;
      if (reply) {
        reply.observe(command);
        const status = await reply.release;
        if (status !== 200) return route.fulfill({ status, json: { error: { code: 'fixture_failure' } } });
      }
      apply(command);
      return route.fulfill({ json: { id, revision } });
    }
    unexpected.push(request.method() + ' ' + url.pathname);
    return route.fulfill({ status: 404, json: { error: { code: 'unknown_fixture_endpoint' } } });
  });

  return {
    commands, reads, unexpected, epoch, session, id,
    get placements() { return placements; },
    moveActionRevision() { actionRevision++; },
    answer() { attempt.target = { kind: 'requestedRoll', rollId, status: 'answered', revision: 13 }; },
    holdNextWrite() {
      const awaited = Promise.withResolvers();
      const gate = Promise.withResolvers();
      nextReply = { observe: awaited.resolve, release: gate.promise };
      return { requested: awaited.promise, reply: (status = 200) => gate.resolve(status) };
    },
  };
}
