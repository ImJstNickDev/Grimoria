import assert from 'node:assert/strict';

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
export const survivorName = 'Custode di terracotta';
export const survivorReference = {
  entryId: 'creature.synthetic.custode', releaseId: '10000000-0000-4000-8000-000000000022', revision: 3,
};
export const communicationReference = {
  entryId: 'creature.synthetic.messenger', releaseId: '10000000-0000-4000-8000-000000000024', revision: 5,
};
const communicationLink = {
  target: 'language.synthetic.maree', name: 'Lingua delle maree', releaseId: communicationReference.releaseId,
  revision: 1, packId: 'synthetic.atlas', packVersion: '1.0.0',
};
export const restrictedLanguage = 'language.synthetic.restricted';
const communicationStatBlock = {
  languages: [{ target: communicationLink.target }],
  notes: [{ name: 'Languages', description:
    'Comprende il dialetto delle grotte senza parlarlo. Telepatia entro 30 piedi, solo con chi comprende la Lingua delle maree. Può trasmettere emozioni tramite questa telepatia.' }],
};
export const communicationForm = {
  entryId:'creature.synthetic.moth', revision:2, packId:'synthetic.atlas', packVersion:'1.0.0',
};
const communicationFormLink = {
  ...communicationLink, target:'language.synthetic.lunare', name:'Lingua lunare',
};
const communicationFormBlock = {
  languages:[{ target:communicationFormLink.target }],
  notes:[{ name:'Languages', description:'Con la telepatia comunica soltanto emozioni.' }],
};
export const sceneReference = {
  entryId:'lore.synthetic.paper-gates', releaseId:'10000000-0000-4000-8000-000000000023', revision:4,
};
export const sceneTitle = 'Le porte di carta';
const sceneEntry = {
  id:sceneReference.entryId, name:sceneTitle, kind:'lore', language:'it', source:'synthetic',
  sourceName:'Atlante di prova', edition:'2024', family:'synthetic', packId:'synthetic.paper',
  version:'1.0.0', releaseId:sceneReference.releaseId, revision:sceneReference.revision,
};
const makeProfile = (name, releaseId, book) => ({
  name,
  grapple: { releaseId, entryId: 'rule.synthetic-' + book + '.grapple', revision: 7 },
  escape: { releaseId, entryId: 'action.synthetic-' + book + '.escape', revision: 3 },
});
export const sources = [
  makeProfile('Manuale dell’Atelier', '10000000-0000-4000-8000-000000000012', 'atelier'),
  makeProfile('Compendio del Porto', '10000000-0000-4000-8000-000000000015', 'porto'),
];

const name = 'Lina Cartografa';
const holderName = survivorName;
const path = '/api/v1/campaigns/synthetic-combat';
const actors = [
  { id: bearerId, rowId: 'row-lina', name, kind: 'character', turnActive: true, conditions: [],
    characterId: '10000000-0000-4000-8000-000000000013' },
  { id: holderId, rowId: 'row-custode', name: holderName, kind: 'enemy', turnActive: false, hp: 18, maxHp: 24 },
];

export async function mockCombat(context, origin, role, scenario, lifecycle, vehicleFixture) {
  const membershipEpoch = lifecycle && role === 'dm' ? '10000000-0000-4000-8000-000000000018' : epoch;
  const commands = [];
  const rollRequests = [];
  const unexpected = [];
  const reads = [];
  const sceneReads = [];
  const communicationReads = [];
  const communicationFormReads = [];
  let communicationAuthorized = true;
  let communicationFormState;
  let sceneAuthorized = true;
  let sceneChosen = false;
  let mounted = false;
  const objectCommands = [];
  let objectSession = session;
  let campaignObject = {
    id: creatureId, name: 'Fiala di carta', position: 'Banco', revision: 1, elapsedMinutes: 2, remainingMinutes: 8,
    state: 'available', encounterId: null, suppressionSources: {},
  };
  let extraActionUsed = false;
  let revision = 40;
  let actionRevision = 12;
  let available = true;
  let callState = scenario === 'dismiss' ? 'arrived' : role === 'dm' ? 'scheduled' : 'ready';
  let elapsedMinutes = 15;
  let candidateBound = false;
  let grappling = false;
  let resolved = false;
  let attempt;
  let escapeSource;
  let nextReply;
  let placements = 0;
  let survivorLevel = 1;
  let survivorMaximum = 24;
  let survivorStatus = 'eligible';
  let survivorSource = survivorReference;
  const survivorLog = [];
  const survivorTalents = [];
  const survivorOptions = () => survivorStatus === 'single-talent'
    ? [{id:'field-practice', label:'Riserva della guida', kind:'savingThrow', count:2}]
    : [{id:'ward-training', label:'Resilienza', kind:'savingThrow', count:1},
       {id:'field-practice', label:'Abile', kind:'skill', count:2}];
  const survivorState = () => ({level: survivorLevel, hitDice: {count: survivorLevel + 1, sides: 6}});

  const rollId = '10000000-0000-4000-8000-000000000014';

  function projection() {
    const [bearer, holder] = structuredClone(actors);
    bearer.economy = {
      revision: actionRevision, canTrack: true, mode: 'automatic',
      pools: [{ id: 'action', kind: 'action', label: 'Azione', maximum: 1,
        used: available ? 0 : 1, remaining: available ? 1 : 0, available }],
    };
    if (scenario.startsWith('additional-action')) {
      const choices = scenario === 'additional-action-classic' ? ['weaponAttackOnce', 'useObject']
        : scenario === 'additional-action-revised' ? ['attackOnce', 'utilize'] : ['dodge', 'dash'];
      bearer.economy.pools.push({
        id: 'effect-action:synthetic', kind: 'action', label: 'Azione aggiuntiva', maximum: 1,
        used: extraActionUsed ? 1 : 0, remaining: extraActionUsed ? 0 : 1, available: !extraActionUsed,
        actionChoices: choices, canDash: choices.includes('dash'), restrictions: ['Solo gli usi previsti dall’effetto'],
      });
    }
    if (scenario === 'dash') {
      bearer.economy.pools[0].canDash = true;
      bearer.economy.dashModes = [{mode: 'walk', feet: 30}, {mode: 'fly', feet: 60}];
      bearer.economy.pools.push({
        id: 'bonusAction', kind: 'bonusAction', label: 'Azione bonus', maximum: 1,
        used: 0, remaining: 1, available: true, canDash: false, options: ['Lama dello Scatto'],
      });
    }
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
    if (scenario === 'survivor') {
      if (role === 'dm') {
        holder.statBlock = {type:'humanoid', abilities:{con:9}};
        holder.maxHp = survivorMaximum;
        if (survivorStatus !== 'no-source') holder.reference = survivorSource;
        if (survivorStatus !== 'undeclared') holder.survivorAdvancement = survivorState();
        if (survivorStatus !== 'undeclared' && survivorStatus !== 'no-talents') {
          holder.survivorTalents = {
            choices: survivorTalents,
            options: survivorOptions().filter(option => !survivorTalents.some(row => row.choiceId === option.id)),
            openLevels: [2, 3].filter(level => level <= survivorLevel && !survivorTalents.some(row => row.level === level)),
          };
        }
        if (survivorStatus === 'dead') holder.dead = true;
        if (survivorStatus === 'summoned') holder.summonId = creatureId;
        if (survivorStatus === 'object') holder.transformedObject = true;
        active.log = [...survivorLog];
      } else {
        bearer.own = false;
        bearer.turnActive = false;
        holder.own = role === 'player';
        holder.turnActive = true;
        active.currentRow = holder.rowId;
        delete holder.hp;
        delete holder.maxHp;
      }
    }
    if (scenario === 'communication') {
      if (role === 'dm') {
        holder.reference = communicationReference;
        holder.statBlock = { ...communicationStatBlock, languages: [
          ...communicationStatBlock.languages, { target: restrictedLanguage },
        ] };
        if (communicationFormState) {
          const suppressed = communicationFormState === 'suppressed';
          holder.transformation = { form:communicationForm, retained:[], suppressed,
            blocksSpeech:communicationFormState === 'blocked' };
          if (!suppressed) holder.statBlock = communicationFormBlock;
        }
      } else {
        bearer.own = false;
        bearer.turnActive = false;
        holder.own = role === 'player';
        holder.turnActive = true;
        active.currentRow = holder.rowId;
        delete holder.hp;
        delete holder.maxHp;
      }
    }
    if (['recall', 'dismiss'].includes(scenario) && role !== 'other') {
      const state = role === 'player' && callState === 'dismissed' ? 'unavailable' : callState;
      const row = { itemId, itemRevision: 5, itemName: itemLabel, participantId: bearerId, state };
      if (['scheduled', 'arrived'].includes(callState)) row.callId = callId;
      active.boundCreatureCalls = { calls: [row], candidates: [] };
      if (role === 'dm') {
        Object.assign(row, { creatureId, creatureName: privateCreature, rangeFeet: 60, arrivalVisit: 11 });
        if (['arrived', 'expired'].includes(callState)) {
          row.presence = { id: callId, state: callState, elapsedMinutes, durationMinutes: 60 };
        }
        if (!candidateBound) {
          active.boundCreatureCalls.candidates.push({
            itemId: candidateId, itemName: 'Fibbia del ceramista', itemRevision: 2, participantId: bearerId,
            bearerName: name, creatures: [{ id: holderId, name: holderName }], requiresControlConfirmation: true,
          });
        } else {
          active.boundCreatureCalls.calls.push({
            itemId: candidateId, itemName: 'Fibbia del ceramista', itemRevision: 2,
            participantId: bearerId, state: 'bound', creatureName: holderName,
          });
        }
      } else {
        row.canSchedule = callState === 'ready';
        if (callState === 'arrived') row.canDismiss = true;
      }
    }
    if (scenario === 'grapple' && role === 'dm') {
      active.classicGrappleSources = sources;
      const eligible = !grappling && !resolved ? sources.map(profile => ({ effectId, escape: profile.escape })) : [];
      bearer.classicGrapple = { eligible, attempt: attempt ?? null };
      if (grappling) {
        bearer.grapples = [{ id: effectId, holderId, holderName, contest: true, canEscape: true, escapeSource }];
      }
    }
    vehicleFixture?.project(role, active);
    if (scenario === 'grip' && mounted) {
      if (role === 'dm') active.mounted = [{riderId:bearerId,mountId:holderId}];
      else if (role === 'player') bearer.mounted = true;
    }
    return { membershipEpoch, sessionId: objectSession, active: objectSession ? active : undefined };
  }

  function apply(command) {
    if (vehicleFixture) {
      if (vehicleFixture.apply(role, command, revision)) revision++;
      return;
    }
    switch (command.kind) {
      case 'attestMountedPosition':
        assert.equal(scenario,'grip');
        assert.equal(role,'dm');
        assert.equal(command.expectedRevision,revision);
        assert.equal(command.payload.riderId,bearerId);
        assert.ok(command.payload.mountId === null || command.payload.mountId === holderId);
        mounted = command.payload.mountId === holderId;
        break;
      case 'economy':
        assert.equal(role, 'player');
        if (scenario.startsWith('additional-action')) {
          assert.equal(extraActionUsed, false);
          extraActionUsed = true;
        } else {
          assert.equal(scenario, 'dash');
          available = false;
        }
        actionRevision++;
        break;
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
      case 'attestBoundCreatureElapsedTime':
        elapsedMinutes = command.payload.elapsedMinutes;
        if (elapsedMinutes >= 60) callState = 'expired';
        break;
      case 'dismissBoundCreatureCall':
        callState = 'dismissed';
        available = false;
        actionRevision++;
        break;
      case 'bindClassicGrapple':
        grappling = true;
        escapeSource = command.payload.escapeSource;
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
      case 'advanceSurvivor': {
        assert.equal(scenario, 'survivor');
        assert.equal(role, 'dm');
        const { expectedLevel, hitDieResult, participantId, reference } = command.payload;
        assert.equal(expectedLevel, survivorLevel);
        assert.equal(participantId, holderId);
        assert.deepEqual(reference, survivorSource);
        assert.ok(Number.isInteger(hitDieResult) && hitDieResult >= 1 && hitDieResult <= 6);
        const before = {...survivorState(), maxHp: survivorMaximum};
        survivorLevel++;
        survivorMaximum += Math.max(1, hitDieResult - 1);
        survivorLog.unshift({id: command.commandId, kind:'combat.command', at:'2026-01-01T00:00:00Z',
          detail:{name:survivorName, operation:'advanceSurvivor', hitDieResult, before,
            after:{...survivorState(), maxHp: survivorMaximum}}});
        break;
      }
      case 'chooseSurvivorTalent': {
        assert.equal(scenario, 'survivor');
        assert.equal(role, 'dm');
        const { expectedLevel, level, choiceId, proficiencies, participantId, reference } = command.payload;
        assert.equal(expectedLevel, survivorLevel);
        assert.equal(participantId, holderId);
        assert.deepEqual(reference, survivorSource);
        assert.ok(level >= 2 && level <= survivorLevel);
        const option = survivorOptions().find(option => option.id === choiceId);
        assert.ok(option);
        assert.ok(!survivorTalents.some(recorded => recorded.level === level || recorded.choiceId === choiceId));
        assert.equal(proficiencies.length, option.count);
        assert.equal(new Set(proficiencies).size, option.count);
        survivorTalents.push({level, choiceId, label:option.label, kind:option.kind, proficiencies});
        break;
      }
      case 'chooseSceneBranch':
        assert.equal(scenario,'scene');
        assert.equal(role,'dm');
        assert.equal(sceneChosen,false);
        assert.deepEqual(command.payload,{source:sceneReference,sceneId:'paper-gate',branchId:'open-way',disposition:'neutral'});
        sceneChosen = true;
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
      if (scenario === 'grip' && url.pathname === path + '/narrative/rolls') {
        return route.fulfill({ json:{items:[],nextCursor:null} });
      }
      if (scenario === 'grip' && role === 'dm' && url.pathname === path + '/narrative/rolls/vehicle-options') {
        return route.fulfill({ json:{sessionId:session, sources:[{
          source:{releaseId:candidateId,entryId:'rule.test.navigation',revision:3},
          name:'Guida',manual:'Manuale di prova',terrains:['land','water'],
        }]} });
      }
      if (scenario === 'grip' && url.pathname === path + '/narrative/rolls/missile-attraction') {
        return route.fulfill({ json:{candidates:[]} });
      }
      if (url.pathname === path + '/combat') {
        const view = projection();
        lifecycle?.project(role, view.active);
        reads.push({ search: url.search, view });
        return route.fulfill({ json: view });
      }
      if (role === 'dm' && url.pathname === path + '/created-objects') {
        const objects = scenario === 'created-object-campaign' ? [campaignObject] : [];
        return route.fulfill({json:{sessionId:objectSession,membershipEpoch,casts:[],objects,
          suppressionSources:objects.length ? [{id:itemId,title:'Zona di prova',casterId:null,casterName:'',suppressesSummons:true}] : []}});
      }
      if (scenario === 'scene' || vehicleFixture) {
        if (url.pathname === path + '/catalog/language') return route.fulfill({json:{language:'it'}});
        if (url.pathname === path + '/catalog/search') {
          return route.fulfill({json:{items:[sceneEntry], total:1,
            facets:{sources:[{id:'synthetic',name:'Atlante di prova'}],kinds:['lore']}}});
        }
        if (url.pathname === path + '/catalog/entries/' + sceneReference.entryId) {
          return route.fulfill({json:{...sceneEntry, description:'Una scena sintetica.', visibility:'public', data:{}, relations:[]}});
        }
        if ([path + '/combat/scene-branches', path + `/combat/${id}/scene-branches`].includes(url.pathname)) {
          sceneReads.push({path:url.pathname, query:Object.fromEntries(url.searchParams)});
          if (role !== 'dm') {
            unexpected.push('Scene request by ' + role);
            return route.fulfill({status:404,json:{error:{code:'not_found'}}});
          }
          const branches = sceneChosen || !sceneAuthorized ? [] : vehicleFixture?.branches() ??
            [{sceneId:'paper-gate',branchId:'open-way',quantity:1,disposition:null}];
          return route.fulfill({json:{source:sceneReference,encounterId:id,revision,branches}});
        }
      }
      if (scenario === 'survivor' && url.pathname === path + '/catalog/entries/' + survivorReference.entryId) {
        return route.fulfill({ json: {id:survivorReference.entryId, name:survivorName, sourceName:'Atlante di prova',
          revision:Number(url.searchParams.get('revision')), releaseId:survivorReference.releaseId, language:'en',
          description:'Synthetic profile.', data:{}, links:[]} });
      }
      if (scenario === 'communication' && url.pathname === path + '/catalog/entries/' + communicationReference.entryId) {
        communicationReads.push(Object.fromEntries(url.searchParams));
        if (role !== 'dm' || !communicationAuthorized) {
          return route.fulfill({ status:404, json:{error:{code:'not_found'}} });
        }
        return route.fulfill({ json:{
          id:communicationReference.entryId, name:holderName, sourceName:'Atlante di prova',
          revision:communicationReference.revision, releaseId:communicationReference.releaseId, language:'it',
          description:'Profilo sintetico.', data:{statBlock:communicationStatBlock}, links:[communicationLink],
        } });
      }
      if (scenario === 'communication' && url.pathname === path + '/catalog/entries/' + communicationForm.entryId) {
        communicationFormReads.push(Object.fromEntries(url.searchParams));
        if (role !== 'dm' || !communicationAuthorized) {
          return route.fulfill({ status:404, json:{error:{code:'not_found'}} });
        }
        return route.fulfill({ json:{
          id:communicationForm.entryId, name:'Falena', sourceName:'Atlante di prova',
          revision:communicationForm.revision, releaseId:communicationReference.releaseId, language:'it',
          packId:communicationForm.packId, version:communicationForm.packVersion, description:'Forma sintetica.',
          data:{statBlock:communicationFormBlock}, links:[communicationFormLink],
        } });
      }
      if (url.pathname === path + '/characters/' + actors[0].characterId + '/inventory') {
        if (scenario === 'grip') {
          const damage = [{formula:'1d10',damageType:'piercing'}];
          const minimumHands = mounted ? 1 : 2;
          const item = {id:itemId,name:'Asta di prova',description:'Asta sintetica con impugnatura condizionale.',
            revision:7,quantity:1,properties:[],gear:{kind:'weapon',equipped:true,weapon:{
              abilities:['strength'],proficient:true,attackBonus:5,damage,properties:[],mastery:null,
              rangeFeet:null,longRangeFeet:null,gripRequirement:{hands:2,whileMounted:1},gripAttackMode:'melee',
              minimumHands,otherHandsUnverified:true,options:[{ability:'strength',attackMode:'melee',grip:'standard',
                attackBonus:5,damage,available:true,requiredHands:minimumHands}]
            }}};
          const fixed = structuredClone(item);
          fixed.id = candidateId;
          fixed.name = 'Arma di prova a due mani';
          fixed.gear.weapon.gripRequirement = {hands:2};
          fixed.gear.weapon.minimumHands = 2;
          fixed.gear.weapon.options[0].requiredHands = 2;
          return route.fulfill({json:{items:[item, fixed]}});
        }
        return route.fulfill({ json: { items: [] } });
      }
      if (url.pathname === path + '/characters/' + actors[0].characterId + '/runtime') {
        return route.fulfill({ json: { resources: [] } });
      }
      if (url.pathname === path + '/characters/' + actors[0].characterId + '/hp') {
        return route.fulfill({ json: {
          revision: 1, sessionId: session, membershipEpoch, mode: 'automatic',
          hitPoints: { current: 18, maximum: 21, temporary: 0 },
          life: { state: 'healthy', successes: 0, failures: 0 }, capabilities: {},
        } });
      }
      if (url.pathname === path + '/characters/' + actors[0].characterId + '/hp/reactions') {
        return route.fulfill({ json: { pending: null } });
      }
    }
    if (request.method() === 'POST' && scenario === 'grip' && url.pathname === path + '/narrative/rolls') {
      rollRequests.push(request.postDataJSON());
      return route.fulfill({json:{id:rollId}});
    }
    if (request.method() === 'POST' && scenario === 'created-object-campaign' && url.pathname === path + '/created-objects') {
      const command = request.postDataJSON();
      objectCommands.push(command);
      assert.equal(role, 'dm');
      const { operation } = command;
      assert.equal(operation.kind, 'move');
      assert.equal(operation.objectId, creatureId);
      campaignObject = {...campaignObject, position:operation.position, encounterId:operation.encounterId, revision:2,
        state:operation.contactSourceIds.length ? 'absent' : 'available',
        suppressionSources:operation.contactSourceIds.length ? {[itemId]:'absent'} : {}};
      return route.fulfill({json:campaignObject});
    }
    if (request.method() === 'POST' && url.pathname === path + '/combat/commands') {
      const command = request.postDataJSON();
      commands.push(command);
      const reply = nextReply;
      nextReply = undefined;
      if (reply) {
        reply.observe(command);
        const status = await reply.release;
        if (status !== 200) {
          if (reply.commitBeforeStatus) apply(command);
          return route.fulfill({ status, json: { error: { code: 'fixture_failure' } } });
        }
      }
      if (lifecycle) {
        lifecycle.apply(role, command);
        return route.fulfill({ json: { id: lifecycle.encounter, revision: lifecycle.revision } });
      }
      apply(command);
      return route.fulfill({ json: { id, revision } });
    }
    unexpected.push(request.method() + ' ' + url.pathname);
    return route.fulfill({ status: 404, json: { error: { code: 'unknown_fixture_endpoint' } } });
  });

  return {
    commands, objectCommands, rollRequests, reads, sceneReads, communicationReads, communicationFormReads, unexpected,
    epoch: membershipEpoch, session,
    get id() { return lifecycle?.encounter ?? id; },
    get placements() { return placements; },
    moveActionRevision() { actionRevision++; },
    authorizeScene(allowed) { sceneAuthorized = allowed; },
    authorizeCommunication(allowed) { communicationAuthorized = allowed; revision++; },
    closeObjectSession() { objectSession = null; },
    changeCommunicationForm(state) { communicationFormState = state; revision++; },
    advanceEncounterRevision() { revision++; },
    changeSurvivorStatus(status) { survivorStatus = status; revision++; },
    changeSurvivorSource() { survivorSource = { ...survivorSource, revision: survivorSource.revision + 1 }; },

    answer() { attempt.target = { kind: 'requestedRoll', rollId, status: 'answered', revision: 13 }; },
    holdNextWrite(commitBeforeStatus = false) {
      const awaited = Promise.withResolvers();
      const gate = Promise.withResolvers();
      nextReply = { observe: awaited.resolve, release: gate.promise, commitBeforeStatus };
      return { requested: awaited.promise, reply: (status = 200) => gate.resolve(status) };
    },
  };
}
export function createCallContinuity({ appeared = false } = {}) {
  const destination = '10000000-0000-4000-8000-000000000016';
  const returningBearer = '10000000-0000-4000-8000-000000000017';
  const sourceTitle = 'Il ponte dei vetrai';
  let encounter = id;
  let revision = 40;
  let actionRevision = 12;
  let ownTurn = true;
  let paid = appeared;
  let transferred = false;
  let callState = appeared ? 'arrived' : 'ready';
  let elapsedMinutes = 15;
  let placement = appeared
    ? { position: 'L’arcata originaria', distanceFeet: 45, unoccupied: true }
    : undefined;

  function project(role, active) {
    const bearer = active.participants[0];
    active.id = encounter;
    if (role === 'dm') active.revision = revision;
    bearer.economy.revision = actionRevision;
    const action = bearer.economy.pools[0];
    action.used = Number(encounter === id && paid);
    action.remaining = 1 - action.used;
    action.available = ownTurn && action.used === 0;
    if (encounter === destination) {
      active.title = 'L’officina sulla riva';
      active.round = 1;
      active.rows[0].members[0] = returningBearer;
      bearer.id = returningBearer;
      bearer.turnActive = ownTurn;
      active.participants[1].turnActive = !ownTurn;
      active.currentRow = ownTurn ? bearer.rowId : active.participants[1].rowId;
    }

    active.boundCreatureCalls = { calls: [], candidates: [] };
    if (encounter === destination && !transferred) {
      if (role === 'dm') {
        active.boundCreatureCalls.transfers = [{
          sourceEncounterId: id, sourceTitle, creatureName: privateCreature, itemId,
          itemName: itemLabel, itemRevision: 5, participantId: returningBearer,
          state: callState, rangeFeet: 60, requiresControlConfirmation: true,
          service: appeared ? { elapsedMinutes, durationMinutes: 60 } : null,
        }];
      }
      return;
    }
    if (appeared && role === 'dm') {
      active.participants.push({ id: creatureId, name: privateCreature, kind: 'ally',
        rowId: 'row-arcata', hp: 18, maxHp: 24 });
      active.rows.push({ id: 'row-arcata', name: privateCreature, total: 9, members: [creatureId] });
    }
    const call = { itemId, itemName: itemLabel, itemRevision: 5, participantId: bearer.id, state: callState };
    if (paid) call.callId = callId;
    if (role === 'dm') {
      Object.assign(call, { creatureId, creatureName: privateCreature, rangeFeet: 60, placement });
      if (appeared) {
        call.arrivalEncounterId = id;
        call.presence = { id: callId, state: callState, elapsedMinutes, durationMinutes: 60,
          appearanceVisit: 11, appearanceEncounterId: id };
      }
    } else {
      call.canSchedule = !paid;
    }
    active.boundCreatureCalls.calls.push(call);
  }

  function apply(role, command) {
    switch (command.kind) {
      case 'scheduleBoundCreatureCall':
        assert.ok(role === 'player' && encounter === id && !paid);
        paid = true;
        callState = 'scheduled';
        actionRevision++;
        break;
      case 'transferBoundCreatureCall':
        assert.ok(role === 'dm' && encounter === destination && paid && !transferred);
        transferred = true;
        if (appeared) {
          assert.ok(command.payload.elapsedMinutes >= elapsedMinutes && command.payload.elapsedMinutes < 60);
          elapsedMinutes = command.payload.elapsedMinutes;
        } else {
          assert.ok(['waiting', 'attestedElapsed'].includes(command.payload.nextBearerTurn));
          if (command.payload.nextBearerTurn === 'attestedElapsed') callState = 'awaitingPlacement';
        }
        break;
      case 'nextTurn':
        assert.ok(role === 'dm' && encounter === destination && transferred && !ownTurn);
        ownTurn = true;
        actionRevision++;
        callState = 'awaitingPlacement';
        break;
      case 'placeBoundCreatureCall':
        assert.ok(role === 'dm' && callState === 'awaitingPlacement');
        callState = 'arrived';
        placement = command.payload.placement;
        break;
      default:
        assert.fail('Unexpected continuity command: ' + command.kind);
    }
    revision++;
  }

  return {
    source: id, destination, returningBearer, sourceTitle, project, apply,
    get encounter() { return encounter; },
    get revision() { return revision; },
    changeEncounter() {
      assert.ok(paid && encounter === id);
      encounter = destination;
      revision = 70;
      actionRevision = 21;
      ownTurn = false;
    },
  };
}

export function createCallReformation() {
  const earlier = {
    itemId: candidateId, itemName: 'Fibbia del ceramista', creatureId: '10000000-0000-4000-8000-000000000021',
    episodeId: '10000000-0000-4000-8000-000000000019', destinationLabel: 'Deposito delle anfore riservato',
  };
  const selected = {
    itemId, itemName: itemLabel, creatureId,
    episodeId: '10000000-0000-4000-8000-000000000020', destinationLabel: 'Cisterna di quarzo riservata',
  };
  let revision = 40;
  let confirmed;
  function project(role, active) {
    const calls = [earlier, selected].map(episode => {
      const restored = confirmed?.payload.episodeId === episode.episodeId;
      const row = {
        itemId: episode.itemId, itemName: episode.itemName, itemRevision: 5, participantId: bearerId,
        state: role === 'dm' ? (restored ? 'absent' : 'creatureDead') : (restored ? 'ready' : 'unavailable'),
      };
      if (role === 'dm') {
        row.creatureId = episode.creatureId;
        row.reformation = {
          episodeId: episode.episodeId, pending: !restored, canAttest: !restored,
          destinationLabel: episode.destinationLabel, withinMinutes: 60, maximumHitPoints: 24,
          confirmation: restored ? {
            commandId: confirmed.commandId, reformedAtMinutes: confirmed.payload.reformedAtMinutes,
            observedAtMinutes: confirmed.payload.observedAtMinutes, hitPoints: confirmed.payload.hitPoints,
          } : null,
        };
      } else {
        row.canSchedule = restored;
      }
      return row;
    });
    if (role === 'dm') active.revision = revision;
    active.boundCreatureCalls = { calls, candidates: [] };
  }
  function apply(role, command) {
    assert.ok(role === 'dm' && command.kind === 'attestBoundCreatureReformation' && !confirmed);
    confirmed = command;
    revision++;
  }
  return { encounter: id, earlier, selected, project, apply, get revision() { return revision; } };
}
