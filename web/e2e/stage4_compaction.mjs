// CLI-only controlled comparison. The fixture supplies model responses; it
// never writes conversation rows. Checkpoints allow interrupted sends to resume.
import assert from 'node:assert/strict';
import { createHash, randomUUID } from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { gatewayAcceptance } from './edit_heartbeat_stage2_gateway.mjs';
import { startRealCore, waitFor } from './real_core.mjs';

const [program, operation, restart] = process.argv.slice(2);
assert(['baseline','candidate','rollback'].includes(operation));
const prefix = 'stage4-compaction-';
const programRoot = fs.realpathSync.native(program);
const sha = data => createHash('sha256').update(data).digest('hex');
const manifest = fs.readFileSync(path.join(programRoot,'release-manifest.json'));
const release = JSON.parse(manifest);
function artifact(key) {
  const file = path.join(programRoot, release[key]);
  assert.equal(sha(fs.readFileSync(file)), release.files.find(f => f.path===release[key]).sha256.toLowerCase());
  return file;
}
const host = artifact('host'), worker = artifact('worker');
const {call} = gatewayAcceptance(artifact('cli'), programRoot);
const build = {manifestSha256:sha(manifest), version:release.version};
const names = ['阿岚','小林'];
const roles = ['整理方案','复核数据'];
const privacy = ['PRIVATE_LEAD','PRIVATE_PEER'];
const quotes = '原话「你[小林]先等等」';
const checkpoint = 'stage4-checkpoint.json';
let root = restart && fs.realpathSync.native(restart);
if (root) {
  assert.equal(path.dirname(root), fs.realpathSync.native(os.tmpdir()));
  assert(path.basename(root).startsWith(prefix));
}
let state = root ? JSON.parse(fs.readFileSync(path.join(root,checkpoint),'utf8')) :
  {build, operation, members:[], turns:{}, responses:[], launches:[], published:0};
if (operation==='rollback') assert.equal(state.operation,'candidate');
else if (root) assert.equal(state.operation,operation);
const save = () => fs.writeFileSync(path.join(root,checkpoint),JSON.stringify(state,null,2)+'\n');
let core, step, modelError;
const rpc = (method,params) => call(core,method,params);
function fixture(body) {
  const system = Array.isArray(body.system)?body.system.map(b=>b.text).join('\n'):body.system??'';
  const input = body.messages.flatMap(m=>typeof m.content==='string'?[m.content]:
    m.content.map(b=>b.text??JSON.stringify(b))).join('\n');
  if (system.includes('seams') || input.includes('{"seams":[')) {
    state.responses.push({type:'seam'});
    return ['{"seams":[]}',5];
  }
  const identity = system.match(/视角身份由程序提供：(\{[^\n]+?\})。/);
  const actor = identity ? JSON.parse(identity[1]).name : system.match(/你是「(.+?)」/u)?.[1];
  const idx = names.indexOf(actor);
  assert(idx>=0,'Unknown fixture role');
  assert(!input.includes(privacy[1-idx]),'Another member’s private marker reached the model');
  if (identity) {
    const level = system.includes('每个子摘要含带名正文')?2:1;
    const self = level===1 ? input.includes('"speaker":"view member"') : input.includes('"self"');
    const parts = self ? [privacy[idx]+' 🌲', {self:'你'},'负责'+roles[idx]+'，待确认。'+quotes]
      : ['群主整理方案，小林复核数据，待确认。'];
    state.responses.push({type:'summary',idx,level,self});
    return [JSON.stringify(parts),level===1?116:74];
  }
  const own = input.includes(privacy[idx]);
  if (own) {
    assert(input.includes('🌲你负责'+roles[idx]+'，待确认。'+quotes),'Incorrect action perspective');
    assert(!input.includes('🌲你['),'Unstripped typed self');
  }
  state.responses.push({type:'action', idx, own, turn:step});
  const tail = step<7?' 对照资料。'.repeat(72):'';
  return ['第'+step+'轮，'+actor+'负责'+roles[idx]+'，待确认。'+tail,100];
}
const provider = http.createServer(async(req,res)=>{
  try {
    const chunks=[];
    for await (const c of req) chunks.push(c);
    const body=JSON.parse(Buffer.concat(chunks));
    const [text,tokens]=fixture(body);
    res.writeHead(200,{'content-type':'text/event-stream'});
    function send(type,data={}) {res.write('event: '+type+'\ndata: '+JSON.stringify({type,...data})+'\n\n');}
    send('message_start',{message:{id:'fixture',type:'message',role:'assistant',model:'e2e-model',content:[],usage:{input_tokens:10,output_tokens:0}}});
    send('content_block_start',{index:0,content_block:{type:'text',text:''}});
    send('content_block_delta',{index:0,delta:{type:'text_delta',text}});
    send('content_block_stop',{index:0});
    send('message_delta',{delta:{stop_reason:'end_turn'},usage:{output_tokens:tokens}});
    send('message_stop');
    res.end();
  } catch(error) {
    modelError ??= error;
    res.writeHead(500).end();
  }
});
async function listen(server,port=0) {
  await new Promise((resolve,reject)=>server.once('error',reject).listen(port,'127.0.0.1',resolve));
  return server.address().port;
}
async function launch() {
  const probe=net.createServer();
  const port=await listen(probe);
  await new Promise(r=>probe.close(r));
  core=await startRealCore({tempPrefix:prefix,restartRoot:root,retainOnFailure:true,
    providerBaseUrl:'http://127.0.0.1:'+state.providerPort,
    coreCommand:{executable:host,args: ['--worker', worker, '--worker-arg=--native-worker'],
      programRoot,webRoot:path.join(programRoot,'web','dist'),port},
    prepareConfig(file) {
      const c=JSON.parse(fs.readFileSync(file));
      Object.assign(c.agent_types.general,{max_context_tokens:20000,
        compaction_threshold_percent:1,compaction_wait_threshold_percent:1});
      fs.writeFileSync(file,JSON.stringify(c));
    }});
  root=core.tempRoot;
  state.launches.push({build,port,pid:core.child.pid,launchId:core.launchId});
  save();
}
async function stop() {
  if(!core) return;
  const run=core;
  try {
    await core.stop({keepData:true,requestShutdown:()=>rpc('core.shutdown')});
    const log=fs.readFileSync(run.logPath,'utf8');
    const current=state.launches.at(-1);
    current.exit=run.child.exitCode;
    current.published=(log.match(/host_execution=v1 compaction_published/g)??[]).length;
    state.published+=current.published;
    fs.copyFileSync(run.logPath,path.join(root,run.launchId+'.log'));
    const probe=net.createServer();
    await listen(probe,current.port);
    await new Promise(r=>probe.close(r));
    current.portReleased=true;
    save();
    assert.equal(current.exit,0);
  } finally { core=null; }
}
async function task(turn) {
  return rpc('group.task.get',{groupId:state.groupId,clientSendId:turn.clientSendId,pageSize:20});
}
async function send(i) {
  const key=String.fromCharCode(64+i);
  if(state.turns[key]?.completed) return;
  step=i;
  const idx=(i-1)%2;
  if (!state.turns[key]) {
    const text='第'+i+'轮，群主整理方案，小林复核数据，仍待确认。'+
      (i<7?'保留原始依据。'.repeat(74):'请简述未办事项。');
    const turn=state.turns[key]={clientSendId:randomUUID(),textHash:sha(text),idx};
    save();
    const result=await rpc('group.send',{groupId:state.groupId,speaker:state.members[idx],text,clientSendId:turn.clientSendId});
    turn.triggerSeq=result.triggerSeq;
    save();
  }
  const turn=state.turns[key];
  let record;
  await waitFor(async()=>{
    record=await task(turn);
    return ['completed','failed','interrupted','cancelled','superseded'].includes(record.status)||modelError;
  },'terminal group task '+key,30000,200);
  if(modelError) throw modelError;
  assert.equal(record.status,'completed');
  assert.equal(record.publicMessages.length,1);
  turn.completed=true;
  save();
}
function inspect() {
  const db=new DatabaseSync(path.join(root,'data','aliasagent.db'),{readOnly:true});
  try {
    const rows=db.prepare('SELECT member_id,level,covered_min_seq lo,covered_max_seq hi,token_cost cost,summary_json,source_proof FROM summary_nodes WHERE session_id=? ORDER BY member_id,level,lo').all(state.groupId);
    return rows.map(({member_id,level,lo,hi,cost,summary_json,source_proof})=>{
      const idx=state.members.indexOf(member_id);
      assert(idx>=0 && source_proof);
      const doc=JSON.parse(summary_json);
      assert.equal(doc.perspective.memberId,member_id);
      const text=doc.content[0].text;
      assert(!text.includes(privacy[1-idx]));
      const self=text.includes(privacy[idx]);
      if(self) assert(text.includes('🌲你['+names[idx]+']负责'+roles[idx]+'，待确认。'+quotes));
      return {idx,level,lo,hi,cost,self,bodySha256:sha(text)};
    }).sort((a,b)=>a.idx-b.idx||a.level-b.level||a.lo-b.lo);
  } finally {db.close();}
}
try {
  state.providerPort=await listen(provider,state.providerPort);
  await launch();
  if(!state.groupId) {
    const {group}=await rpc('group.create',{title:'压缩验收 · 分工与待办',owner:{name:names[0],templateName:'general'},reactionsEnabled:false});
    state.groupId=group.id;
    state.members=[group.ownerMemberId];
    save();
  }
  if(operation==='rollback') {
    const count=state.responses.length;
    const record=await task(state.turns.H);
    assert.equal(record.userSeq,state.turns.H.triggerSeq);
    assert.equal(record.status,'completed');
    assert.equal(state.responses.length,count);
    state.rollback=true;
  } else {
    for(const name of names.slice(state.members.length)) {
      state.members.push((await rpc('group.member.add',{groupId:state.groupId,name,templateName:'general'})).member.id);
      save();
    }
    if(!state.owner) {
      await rpc('group.update',{groupId:state.groupId,ownerMemberId:state.members[0]});
      state.owner=true;
      save();
    }
    for(let i=1;i<=6;i++) await send(i);
    if(!state.restarted) {
      await stop();
      state.beforeRestart=inspect();
      await launch();
      assert.equal((await task(state.turns.A)).userSeq,state.turns.A.triggerSeq);
      state.restarted=true;
      save();
    }
    await send(7);
    await send(8);
  }
  await stop();
  const rows=inspect();
  if(operation==='rollback') assert.deepEqual(rows,state.rows);
  state.rows=rows;
  save();
  for(const idx of [0,1]) {
    assert(rows.some(n=>n.idx===idx && n.level===2 && n.self),'Missing L2 for member '+idx);
    assert(state.responses.some(r=>r.turn>=7&&r.idx===idx&&r.own),'Missing restored self '+idx);
  }
  if(operation==='candidate') assert(state.published>0);
  console.log(JSON.stringify({operation,root,nodes:rows.length,published:state.published,steps:Object.keys(state.turns).length}));
} catch(error) {
  console.error(JSON.stringify({root:root??error.testRoot,step,message:error.message,source:error.stack.split('\n').filter(s=>s.includes('stage4_compaction')).slice(0,3)}));
  process.exitCode=1;
} finally {
  try {await stop();} finally {provider.closeAllConnections();provider.close();}
}
