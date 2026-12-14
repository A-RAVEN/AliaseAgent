// Only the already-paired, isolated acceptance core can enter this flow.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import http from 'node:http';
import { randomUUID } from 'node:crypto';
import { waitFor } from './real_core.mjs';

export async function pairedFold(core, call, {resume, observe=()=>{}}={}) {
  const rpc = (method,params) => call(core,method,params);
  const ping = await rpc('core.ping');
  assert(ping.profile==='test' && ping.launchId===core.launchId &&
    fs.realpathSync.native(ping.dataRoot)===fs.realpathSync.native(core.configDir));
  const saved = JSON.parse(fs.readFileSync(core.configPath));
  const name='e2e-provider';
  assert.deepEqual(Object.keys(saved.providers),[name]);
  assert.equal(saved.agent_types.general.provider,name);
  const original=saved.providers[name].base_url;
  assert.equal(new URL(original).hostname,'127.0.0.1');
  let folded=0, restored=false;
  const server=http.createServer(async(req,res)=>{
    try {
      assert(req.method==='POST' && req.url==='/v1/messages');
      const chunks=[];
      for await (const c of req) chunks.push(c);
      const body=JSON.parse(Buffer.concat(chunks));
      const summary=JSON.stringify(body.system).includes('群聊摘要器');
      if(summary) folded++;
      const messages=JSON.stringify(body.messages);
      const projection=messages.includes('你负责核对清单，待确认。');
      const named=messages.includes('你[阿岚]负责核对清单，待确认。');
      const raw=messages.includes('请核对清单。保留原始依据。');
      observe({summary,projection,named,raw,count:body.messages.length});
      if(!summary && projection && !named && !raw) restored=true;
      const text=summary?JSON.stringify([{self:'你'},'负责核对清单，待确认。']):
        '我负责核对清单，待确认。'+(folded||resume?'':'核验资料。'.repeat(72));
      res.writeHead(200,{'content-type':'text/event-stream'});
      function send(type,data={}) {res.write('data: '+JSON.stringify({type,...data})+'\n\n');}
      send('message_start',{message:{id:'paired',type:'message',role:'assistant',model:body.model,content:[],usage:{input_tokens:10,output_tokens:0}}});
      send('content_block_start',{index:0,content_block:{type:'text',text:''}});
      send('content_block_delta',{index:0,delta:{type:'text_delta',text}});
      send('content_block_stop',{index:0});
      send('message_delta',{delta:{stop_reason:'end_turn'},usage:{output_tokens:24}});
      send('message_stop');
      res.end();
    } catch {res.destroy();}
  });
  const update=base_url=>rpc('config.save',{providers:{[name]:{base_url}}});
  const id=randomUUID().slice(0,8);
  const templateName='折叠验收'+id;
  const title=resume?.title??'分工与待办 '+id;
  await new Promise((resolve,reject)=>server.once('error',reject).listen(0,'127.0.0.1',resolve));
  try {
    await update('http://127.0.0.1:'+server.address().port);
    let groupId=resume?.groupId, speaker=resume?.speaker;
    if(!resume) {
      await rpc('template.derive',{source:'general',name:templateName,changes:{
        tools:[],maxContextTokens:20000,compactionThresholdPercent:1,compactionWaitThresholdPercent:1}});
      const {group}=await rpc('group.create',{title,owner:{name:'阿岚',templateName},reactionsEnabled:false});
      groupId=group.id;
      const add=async name=>(await rpc('group.member.add',{groupId,name,templateName})).member.id;
      speaker=group.ownerMemberId;
      await add('小林');
      await rpc('group.update',{groupId,ownerMemberId:speaker});
    }
    const sends=[];
    // Creating a node and replacing the source are separate decisions.
    // After turn 2 the distance is 104. Turn 3 moves it past 200.
    const prompts=['请核对清单。'+'保留原始依据。'.repeat(74),'还有哪些未办事项？',
      '请核对剩余事项。'+'保留原始依据。'.repeat(60)];
    for(const text of prompts.slice(resume?2:0)) {
      const clientSendId=randomUUID();
      const result=await rpc('group.send',{groupId,speaker,clientSendId,text});
      let task;
      await waitFor(async()=>{
        task=await rpc('group.task.get',{groupId,clientSendId});
        return ['completed','failed','interrupted','cancelled'].includes(task.status);
      },'paired CLI task',30000,200);
      assert.equal(task.status,'completed');
      assert.equal(task.userSeq,result.triggerSeq);
      sends.push({clientSendId,userSeq:task.userSeq});
    }
    assert.equal(folded,resume?0:1,'Expected one summary and no regeneration on resume');
    assert(restored,'Model request must contain the projected summary without raw source or identity marker');
    const listed=await rpc('session.list');
    assert(listed.sessions.some(s=>s.id===groupId&&s.title===title));
    return {launchId:ping.launchId,dataRoot:ping.dataRoot,groupId,title,speaker,sends,folded,restored};
  } finally {
    try {await update(original);} finally {server.closeAllConnections();server.close();}
  }
}
