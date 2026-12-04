import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { once } from 'node:events';
import { readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { password } from '../builder/support.mjs';

const origin = new URL(process.env.GRIMORIA_PUBLIC_ORIGIN);
const output = process.env.GRIMORIA_QA_OUT;
const binary = process.env.GRIMORIA_TEST_SERVER;
const fixture = JSON.parse(await readFile(join(output, 'migration-v050.json'), 'utf8'));
const base = '/api/v1' + fixture.path + '/narrative';
assert.equal(origin.hostname, '127.0.0.1');
assert.ok(binary, 'Set GRIMORIA_TEST_SERVER and migrate a disposable, unoccupied qualification database.');
const count = 24;
let server;
async function startServer() {
  assert.equal(await fetch(new URL('/health/ready',origin)).then(() => true, () => false), false);
  server = spawn(binary, ['serve'], { stdio: ['ignore', 'inherit', 'inherit'] });
  const start = performance.now();
  for (let i=0; i<200; i++) {
    assert.equal(server.exitCode, null, 'The qualification process exited');
    if (await fetch(new URL('/health/ready',origin)).then(r => r.ok, () => false)) return performance.now()-start;
    await delay(25);
  }
  throw Error('Readiness timed out');
}
async function stopServer(signal) {
  if (!server || server.exitCode !== null || server.signalCode !== null) return;
  const exited = once(server, 'exit');
  server.kill(signal);
  await exited;
}
async function request(path, actor, method='GET', data) {
  const res = await fetch(new URL(path, origin), {method,headers:{cookie:actor?.cookie??'','content-type':'application/json',origin:origin.origin},body:JSON.stringify(data)});
  const value = await res.json();
  assert.equal(res.status,200,JSON.stringify(value));
  return {value,cookie:res.headers.get('set-cookie')?.split(';')[0]};
}
async function login(username) {
  const {value,cookie} = await request('/api/v1/auth/login',null,'POST',{username,password});
  const actor = {id:value.id,cookie};
  actor.epoch = (await request(base+'/program',actor)).value.membershipEpoch;
  return actor;
}
const command = (actor, data) => ({protocolVersion:1,commandId:randomUUID(),expectedMembershipEpoch:actor.epoch,...data});
const rss = async () => Number((await readFile('/proc/'+server.pid+'/status','utf8')).match(/^VmRSS:\s+(\d+)/m)[1]);
const node = (id,op,params={}) => ({id,op,params,version:1});
const edge = (from,to) => ({from,port:'next',to});
const graph = {version:1,registryVersion:1,entry:'question',variables:[],nodes:[
  node('question','prompt',{kind:'confirm',title:'Apri il sigillo?'}),
  node('attesa','wait',{kind:'duration',durationMs:1600}),
  node('segno','reveal',{mode:'immediate',title:'Il segno ritrovato',secret:'IL GIGLIO',persist:true}),
  node('fine','end')], edges:[edge('question','attesa'),edge('attesa','segno'),edge('segno','fine')]};
try {
  await startServer();
  const dm=await login(fixture.actors.dm.username),player=await login(fixture.actors.guided.username);
  const program=(await request(base+'/program',dm)).value;
  const recipients=program.recipients.filter(p=>p.accountId===player.id).map(({accountId,characterId})=>({accountId,characterId}));
  assert.equal(recipients.length,1);
  const saved=(await request(base+'/library',dm,'POST',command(dm,{content:{kind:'experience',title:'Il sigillo in attesa',experience:graph}}))).value;
  const start=()=>request(base+'/engine/runs',dm,'POST',command(dm,{documentId:saved.id,revision:saved.revision,source:'draft',recipients,expectedProgramRevision:program.programRevision,notice:{mode:'silent'}}));
  const first=(await start()).value;
  const warm=await rss();
  const burst=performance.now();
  const others=await Promise.all(Array.from({length:count-1}, start));
  const parallelMs=performance.now()-burst;
  assert.equal(new Set([first.id,...others.map(r=>r.value.id)]).size,count);
  const resident=await rss();
  const url=base+'/engine/runs/'+first.id;
  const prompt=(await request(url,player)).value;
  const answer=command(player,{action:'respond',activationId:prompt.interaction.activationId,expectedRevision:prompt.revision,value:true});
  const receipt=(await request(url,player,'PUT',answer)).value;
  await stopServer('SIGKILL');
  await delay(1750);
  const restart=performance.now();
  const readyMs=await startServer();
  let resumed;
  for(let i=0;i<80;i++) {
    resumed=(await request(url,player)).value;
    if(resumed.status==='completed')break;
    await delay(35);
  }
  const recoveredMs=performance.now()-restart;
  assert.equal(resumed.status,'completed');
  assert.equal(resumed.reveals.length,1);
  const pub=resumed.reveals[0].publicationId;
  assert.ok(pub);
  assert.deepEqual((await request(url,player,'PUT',answer)).value,receipt);
  await stopServer('SIGKILL');
  await startServer();
  const verified=(await request(url,player)).value;
  assert.deepEqual(verified.reveals,resumed.reveals);
  for(const {value} of others) {
    const row=(await request(base+'/engine/runs/'+value.id,player)).value;
    assert.equal(row.interaction.title,'Apri il sigillo?');
  }
  const report={concurrent:count,parallelStarts:count-1,burstMs:parallelMs,rssKiB:{afterWarmup:warm,allWaiting:resident,afterRestart:await rss()},processReadinessMs:readyMs,expiredTimerToProjectionFromSpawnMs:recoveredMs,restoredPending:others.length,answerRetrySameReceipt:true,revealAfterSecondRestart:verified.reveals.length};
  await writeFile(join(output,'engine-restart.json'),JSON.stringify(report,null,2));
  console.log(JSON.stringify(report));
} finally { await stopServer('SIGTERM'); }
