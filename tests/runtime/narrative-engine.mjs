import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { readFile,writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { io } from 'socket.io-client';
import { password } from '../builder/support.mjs';

const origin=new URL(process.env.GRIMORIA_PUBLIC_ORIGIN);
assert.equal(origin.hostname,'127.0.0.1','Use a disposable qualification instance');
const out=process.env.GRIMORIA_QA_OUT;
const {path,actors}=JSON.parse(await readFile(join(out,'migration-v050.json'),'utf8'));
const base='/api/v1'+path+'/narrative';
const trials=Number(process.env.GRIMORIA_ENGINE_TRIALS??20);
const stats={},peers=[];
async function query(url,actor,method='GET',body,status=200){
  const res=await fetch(new URL(url,origin),{method,headers:{origin:origin.origin,cookie:actor?.cookie??'','content-type':'application/json'},body:JSON.stringify(body)});
  const value=await res.json();
  assert.equal(res.status,status,method+' '+url+' '+JSON.stringify(value).slice(0,350));
  return {value,cookie:res.headers.get('set-cookie')?.split(';')[0],cache:res.headers.get('cache-control')};
}
async function login(username){
  const {value,cookie}=await query('/api/v1/auth/login',null,'POST',{username,password});
  const actor={id:value.id,cookie};
  actor.epoch=(await get('/program',actor)).membershipEpoch;
  return actor;
}
const get=async(url,actor)=>(await query(base+url,actor)).value;
const cmd=(actor,data)=>({commandId:randomUUID(),protocolVersion:1,expectedMembershipEpoch:actor.epoch,...data});
async function post(url,actor,data,method='POST'){
  return (await query(base+url,actor,method,cmd(actor,data))).value;
}
async function connect(actor){
  const socket=io(origin.origin,{transports:['websocket'],extraHeaders:{cookie:actor.cookie,origin:origin.origin},autoConnect:false,reconnection:false});
  const ready=new Promise((resolve,reject)=>{socket.once('connect',resolve);socket.once('connect_error',reject)});
  socket.connect();await ready;
  const ack=await socket.timeout(5000).emitWithAck('subscribe',{protocolVersion:1,campaignId:path.split('/').at(-1)});
  assert.equal(ack.ok,true);
  actor.socket=socket;peers.push(socket);
}
function watch(actor){
  return new Promise((resolve,reject)=>{
    const handler=(p)=>{
      if(!p.sync?.events?.some(e=>e.kind==='narrative.engine')) return;
      clearTimeout(timer);actor.socket.off('sync',handler);
      assert.doesNotMatch(JSON.stringify(p),/Sigillo d.ambra|CORVUS|valico/);
      resolve();
    };
    const timer=setTimeout(()=>{actor.socket.off('sync',handler);reject(Error('Missing authorized engine invalidation'));},7000);
    actor.socket.on('sync',handler);
  });
}
function record(key,start){(stats[key]??=[]).push(performance.now()-start);}
function distribution(values){
  const sorted=[...values].sort((a,b)=>a-b);
  const p=q=>Number(sorted[Math.max(0,Math.ceil(q*sorted.length)-1)].toFixed(2));
  return {n:values.length,p50:p(.5),p95:p(.95),max:p(1)};
}
const node=(id,op,params={})=>({id,op,params,version:1});
const edge=(from,port,to)=>({from,port,to});
const graph={version:1,registryVersion:1,entry:'vote',variables:[],nodes:[
  node('vote','prompt',{kind:'vote',title:'Quale sentiero seguiamo?',mode:'dm',editable:true,options:[{id:'valico',label:'Il valico'},{id:'riva',label:'La riva'}]}),
  node('sigillo','reveal',{mode:'player',title:'Sigillo d’ambra',secret:'CORVUS',persist:true}),node('ultimo','end')],
  edges:[edge('vote','next','sigillo'),edge('sigillo','next','ultimo')]};

try{
  const [dm,co,a,b]=await Promise.all([actors.dm,actors.secondDm,actors.transcribed,actors.guided].map(x=>login(x.username)));
  await Promise.all([connect(a),connect(co)]);
  const recipients=(await get('/program',dm)).recipients.filter(p=>[a.id,b.id].includes(p.accountId)).map(({characterId,accountId})=>({characterId,accountId}));
  assert.equal(recipients.length,2);
  const doc=await post('/library',dm,{content:{kind:'experience',title:'I sentieri della bruma',experience:graph}});
  const validation=await query(base+'/engine/validate',dm,'POST',{graph});
  assert.deepEqual(validation.value.issues,[]);
  for(let n=0;n<trials;n++){
    const current=await get('/program',dm);
    const started=performance.now(),delivered=watch(a);
    const run=await post('/engine/runs',dm,{documentId:doc.id,revision:doc.revision,source:'draft',recipients,expectedProgramRevision:current.programRevision,notice:{mode:'silent'}});
    record('startHttp',started);
    const url='/engine/runs/'+run.id;
    await delivered;
    const one=await get(url,a);
    assert.equal(one.interaction.kind,'vote');assert.ok(!JSON.stringify(one).includes('CORVUS'));
    record('startToPlayerProjection',started);
    const two=await get(url,b);
    const received=watch(co),responseStart=performance.now();
    await post(url,a,{action:'respond',activationId:one.interaction.activationId,value:'riva',expectedRevision:one.revision},'PUT');
    record('responseHttp',responseStart);
    await received;
    const monitor=await get(url,co);
    assert.ok(JSON.stringify(monitor.paths).includes('riva'));
    record('responseToCoDmProjection',responseStart);
    const privateOther=await get(url,b);
    assert.ok(privateOther.interaction.response==null);
    assert.ok(!privateOther.interaction.responses);
    await post(url,b,{action:'respond',activationId:two.interaction.activationId,value:'valico',expectedRevision:two.revision},'PUT');
    const beforeClose=await get(url,dm);
    const closeStart=performance.now(),changed=watch(a);
    await post(url,dm,{action:'close',activationId:one.interaction.activationId,expectedRevision:beforeClose.revision,value:'riva'},'PUT');
    await changed;
    const sealed=await get(url,a);
    assert.equal(sealed.interaction.type,'reveal');
    record('closeVoteToNextBlock',closeStart);
    const revealStart=performance.now(),revealNotice=watch(a);
    await post(url,a,{action:'reveal',expectedRevision:sealed.revision,activationId:sealed.interaction.activationId},'PUT');
    await revealNotice;
    const revealed=await get(url,a);
    assert.equal(revealed.reveals[0].secret,'CORVUS');record('revealToPlayerProjection',revealStart);
    const redacted=await get(url,b);
    assert.ok(!JSON.stringify(redacted).includes('CORVUS'));
    await post(url,b,{action:'reveal',expectedRevision:redacted.revision,activationId:redacted.interaction.activationId},'PUT');
    if(n%4===0){
      const start=performance.now();
      a.socket.disconnect();await connect(a);
      assert.equal((await get(url,a)).status,'completed');record('reconnectAndRecover',start);
    }
  }
  const output={conditions:{clients:4,transport:'HTTP and Socket.IO, loopback',trials},milliseconds:Object.fromEntries(Object.entries(stats).map(([k,v])=>[k,distribution(v)]))};
  await writeFile(join(out,'engine-measurements.json'),JSON.stringify(output,null,2)+'\n');
  console.log(JSON.stringify(output));
}finally{for(const socket of peers)socket.disconnect();}
