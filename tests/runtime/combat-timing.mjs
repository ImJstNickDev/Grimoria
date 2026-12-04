// Dedicated restored campaign only. The five authenticated QA accounts are supplied locally.
import assert from 'node:assert/strict';
import { readFile, writeFile } from 'node:fs/promises';
import { randomUUID } from 'node:crypto';
import { chromium } from '../builder/node_modules/playwright-core/index.mjs';

assert.equal(process.env.GRIMORIA_QA_DISPOSABLE, '1', 'A dedicated disposable campaign is required');
const origin = process.env.GRIMORIA_QA_ORIGIN;
const fixtures = JSON.parse(await readFile(process.env.GRIMORIA_QA_CLIENTS, 'utf8'));
const output = process.env.GRIMORIA_QA_REPORT;
assert.ok(output && ['localhost','127.0.0.1'].includes(new URL(origin).hostname));
const base = '/api/v1/campaigns/' + fixtures.dm.campaign;
const timings = [];
let inventoryInstances = 0;
const selectedCharacterReads = [];
let size;
let view;
let peer;
let player;
const now = () => performance.timeOrigin + performance.now();

async function call(actor, path, body, method = body ? 'POST' : 'GET') {
  const response = await fetch(origin + base + path, { method, headers: {
    Cookie: 'grimoria_session=' + fixtures[actor].token,
    Origin: origin, 'Content-Type': 'application/json',
  }, body: body && JSON.stringify(body) });
  const result = await response.json();
  assert.ok(response.ok, method + ' ' + path + ' · ' + response.status + ' ' + JSON.stringify(result));
  return result;
}
async function read(actor = 'dm', label) {
  const start = now();
  const result = await call(actor, label === 'library' ? '/combat' : '/combat?scope=active');
  if (label) timings.push({size, label, http: now()-start});
  return result;
}
async function command(kind, payload = {}, label, options = {}) {
  const id = randomUUID();
  const body = {kind, payload, protocolVersion:1, commandId:id,
    expectedMembershipEpoch:view.membershipEpoch, expectedSessionId:view.sessionId,
    expectedRevision: options.expectedRevision ?? view.active?.revision ?? 0,
    encounterId:view.active?.id};
  const start = now();
  const receipt = await call('dm','/combat/commands',body);
  const completed = now();
  if (view.active) view.active.revision = receipt.revision;
  const sample = {size, label, id, http:completed-start};
  if (label && peer && kind !== 'conclude') {
    // Use the animation-frame clock on the observer; Playwright polling itself is excluded.
    const frame = await peer.evaluate(revision => new Promise((resolve,reject) => {
      const check = () => {
        if (document.querySelector('.cb-encounter')?.dataset.combatRevision === String(revision)) {
          requestAnimationFrame(() => resolve(performance.timeOrigin + performance.now()));
        } else if (performance.now() > deadline) reject(new Error('Revisione non visualizzata: '+revision));
        else requestAnimationFrame(check);
      };
      const deadline = performance.now() + 15000;
      check();
    }), receipt.revision);
    sample.secondDmFrame = frame-start;
  }
  if (label) timings.push(sample);
  return receipt;
}
const visible = {identity:true,initiative:true,health:true,conditions:true};
function seed(name, quantity, group) {
  return {name, quantity, group, kind:'enemy',maxHp:36,armorClass:15,speedFeet:30,visibility:visible};
}
async function openBrowserSession(browser, actor, dm) {
  const context = await browser.newContext({baseURL:origin,viewport:dm?{width:1440,height:900}:{width:820,height:1180}});
  await context.addCookies([{name:'grimoria_session',value:fixtures[actor].token,url:origin}]);
  const page = await context.newPage();
  await page.goto('/');
  const campaign = await call(actor,'');
  await page.getByRole('button',{name: new RegExp(campaign.name)}).first().click();
  if (dm) await page.getByRole('button',{name:'Combattimento',exact:true}).click();
  return page;
}
const browser = await chromium.launch({args:['--disable-dev-shm-usage']});
try {
  view = await read();
  assert.ok(!view.active || view.active.title.startsWith('Collaudo Combat '),'Usare una campagna di prova dedicata');
  if (view.active) await command('conclude');
  if (!view.sessionId) await call('dm','/sessions',{});
  const inventory = '/characters/' + fixtures.b.character + '/inventory';
  let bag = await call('dm',inventory);
  while (bag.items.length < 60) {
    await call('dm',inventory,{protocolVersion:1,commandId:randomUUID(),
      expectedMembershipEpoch:bag.membershipEpoch,expectedSessionId:bag.sessionId,expectedRevision:bag.revision,
      operation:{kind:'assign',reward:{kind:'grantItem',distribution:'each',quantity:1,reason:'Banco Combat',
        item:{name:'Strumento di viaggio '+bag.items.length}}}});
    bag = await call('dm',inventory);
  }
  inventoryInstances = bag.items.length;
  for (size of [6,24,90]) {
    peer = undefined;
    view = await read('dm','library');
    const def = await command('saveDefinition',{title:'Collaudo Combat '+size,mode:'discover',
      creatures:[seed('Capitano',1),seed('Sentinella',size-3,'Le sentinelle')]},'saveDefinition',{expectedRevision:0});
    await command('startEncounter',{definitionId:def.id,definitionRevision:def.revision,
      characters:[fixtures.a.character,fixtures.b.character]},'startEncounter');
    view = await read();
    assert.equal(view.active.participants.length,size);
    await command('requestInitiative',{},'requestInitiative');
    view = await read();
    for (const [actor,total] of [['a',16],['b',12]]) {
      const personal = await read(actor);
      const start = now();
      await call(actor,'/narrative/rolls/'+personal.active.rollId+'/'+fixtures[actor].character,
        {action:'answer',total,commandId:randomUUID(),protocolVersion:1,expectedRevision:1,
          expectedMembershipEpoch:personal.membershipEpoch},'PUT');
      timings.push({size,label:'physicalAnswer',http:now()-start});
    }
    view = await read();
    const captain = view.active.participants.find(p=>p.name==='Capitano');
    for (const row of view.active.rows.filter(r=>r.total==null)) {
      await command('initiative',{rowId:row.id,total:row.id===captain.rowId?18:8});
    }
    const sheetMember=view.active.participants.find(p=>p.characterId===fixtures.b.character);
    await command('condition',{participantId:sheetMember.id,operation:'apply',expectedSheetRevision:sheetMember.sheetRevision,
      effect:{name:'Guardia al ponte',description:'Collaudo',concentration:false,modifiers:[{kind:'armorClass',amount:1}]}});
    await command('startTurns',{},'startTurns');
    peer = await openBrowserSession(browser,'secondDm',true);
    player = await openBrowserSession(browser,'a',false);
    await peer.locator('.cb-encounter').waitFor();
    await player.locator('.combat-player').waitFor();
    await Promise.all([
      peer.waitForResponse(response => new URL(response.url()).pathname.endsWith('/characters/' + fixtures.b.character + '/inventory') && response.ok()),
      peer.locator('.cb-order-pick').filter({hasText:fixtures.b.name}).click(),
    ]);
    for (let i=0;i<5;i++) {
      await command('condition',{participantId:captain.id,operation:'apply',
        effect:{name:'Protection '+i,description:'Collaudo',concentration:false,modifiers:[]}},'applyEffect');
    }
    view = await read();
    const effect = view.active.participants.find(p=>p.id===captain.id).effects[0];
    await command('anchorEffect',{participantId:captain.id,effectId:effect.id,rounds:1,
      anchor:'turnEnd',anchorParticipantId:captain.id},'anchorEffect');
    const reads = {size, runtime:0, inventory:0, initiativeRequest:0};
    const trackRead = request => {
      const path = new URL(request.url()).pathname;
      if (path.endsWith('/runtime')) reads.runtime++;
      if (path.endsWith('/inventory')) reads.inventory++;
      if (path.includes('/narrative/rolls/')) reads.initiativeRequest++;
    };
    peer.on('request',trackRead);
    for (let i=0;i<16;i++) {
      const start = now();
      await command('nextTurn',{},i===0?'turnWithExpiry':'nextTurn');
      view = await read('dm','dmProjection');
      const current = view.active.rows.find(r=>r.id===view.active.currentRow);
      if (current.members.includes(view.active.participants.find(p=>p.characterId===fixtures.a.character).id)) {
        await player.locator('.cb-expand [role=status]').filter({hasText:'È il tuo turno'}).waitFor();
        const frame = await player.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>resolve(performance.timeOrigin+performance.now()))));
        timings.push({size,label:'yourTurnObserved',frameUpperBound:frame-start});
      }
      await read('a','playerProjection');
      if (current.id===captain.rowId) await command('economy',{participantId:captain.id,poolId:'action',
        operation:'spend',amount:1,confirm:true},'spendAction');
      await command('creatureHp',{participantId:captain.id,operation:{kind:'setCurrent',current:i%2?25:24}},'creatureHp');
    }
    peer.off('request',trackRead);
    assert.deepEqual(reads,{size,runtime:0,inventory:0,initiativeRequest:0},'La consultazione deve restare stabile durante i turni');
    selectedCharacterReads.push(reads);
    await command('reinforce',{creatures:[seed('Rinforzo',2,'Pattuglia')]},'reinforce');
    await player.context().setOffline(true);
    await command('setMode',{mode:'public'});
    const start=now();
    await player.context().setOffline(false);
    await player.locator('.cb-expand').click();
    await player.locator('.combat-player li').filter({hasText:'Rinforzo'}).first().waitFor();
    await player.locator('.combat-player').waitFor();
    timings.push({size,label:'reconnectPlayer',frameUpperBound:now()-start});
    assert.equal((await read('excluded')).active,null);
    view=await read();
    const sheet=view.active.participants.find(p=>p.characterId===fixtures.b.character);
    await command('endEffect',{participantId:sheet.id,effectId:sheet.effects.find(e=>e.name==='Guardia al ponte').id,
      expectedSheetRevision:sheet.sheetRevision});
    await command('conclude',{},'conclude');
    await Promise.all([peer.context().close(),player.context().close()]);
    console.log('Qualificato incontro con '+size+' partecipanti');
  }
  if (process.env.GRIMORIA_QA_SERVER_LOG) {
    const phases = new Map();
    for (const line of (await readFile(process.env.GRIMORIA_QA_SERVER_LOG,'utf8')).split('\n')) {
      const [tag,phase,time,id] = line.split(' ');
      if (tag !== 'runtime_timing') continue;
      const item = phases.get(id) ?? {};
      item[phase] = Number(time)/1000;
      phases.set(id,item);
    }
    for (const sample of timings) {
      const mark = phases.get(sample.id);
      if (mark?.committed && mark.authorized) Object.assign(sample,{
        authorization:mark.authorized-mark.received,
        executeAndOutbox:mark.commit_started-mark.authorized,
        commit:mark.committed-mark.commit_started,
      });
    }
  }
  const metrics=[];
  for(const size of [6,24,90]) {
    const rows=timings.filter(row=>row.size===size);
    for(const label of new Set(rows.map(row=>row.label))) {
      const samples=rows.filter(row=>row.label===label);
      for(const field of ['http','authorization','executeAndOutbox','commit','secondDmFrame','frameUpperBound']) {
        const sorted=samples.map(row=>row[field]).filter(Number.isFinite).sort((a,b)=>a-b);
        if (!sorted.length) continue;
        const quantile=q=>Number(sorted[Math.ceil(sorted.length*q)-1].toFixed(2));
        metrics.push({size,label,field,count:sorted.length,p50:quantile(.5),p95:quantile(.95)});
      }
    }
  }
  await writeFile(output,JSON.stringify({browser:browser.version(),inventoryInstances,selectedCharacterReads,metrics},null,2)+'\n');
} finally { await browser.close(); }
