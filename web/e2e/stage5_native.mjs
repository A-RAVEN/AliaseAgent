// Single visible desktop instance. Only the packaged CLI issues product
// requests. The loopback fixture speaks the model API and never writes rows.
import assert from 'node:assert/strict'
import fs from 'node:fs'
import net from 'node:net'
import http from 'node:http'
import os from 'node:os'
import path from 'node:path'
import {fileURLToPath} from 'node:url'
import {setTimeout as sleep} from 'node:timers/promises'
import {spawn,execFileSync} from 'node:child_process'
import {once} from 'node:events'
import {createHash,randomUUID} from 'node:crypto'
import {management} from './stage5_management.mjs'
import {exitDesktop} from './desktop_exit.mjs'
import {DatabaseSync} from 'node:sqlite'
import {crc32} from 'node:zlib'
import {findPowerShell} from './edge.mjs'
const [directory,mode,source,existing]=process.argv.slice(2)
const program=fs.realpathSync.native(directory)
const repo=fileURLToPath(new URL('../../',import.meta.url))
const manifest=fs.readFileSync(path.join(program,'release-manifest.json'))
const release=JSON.parse(manifest)
const sha=v=>createHash('sha256').update(v).digest('hex')
const hash=sha(manifest)
assert(['candidate','rollback','retry','boundary','remaining','health','upgrade'].includes(mode))
assert(release.transport==='rust' && release.nativeRust === true && release.worker)
const root=existing?fs.realpathSync.native(existing):fs.mkdtempSync(path.join(os.tmpdir(),'stage5-native-'))
assert.equal(path.dirname(root),fs.realpathSync.native(os.tmpdir()))
assert(path.basename(root).startsWith('stage5-native-'))
const data=path.join(root,'.aliasagent-dev')
const workspace=path.join(data,'workspace')
const checkpoint=path.join(root,'stage5-checkpoint.json')
const state=existing?JSON.parse(fs.readFileSync(checkpoint)):{steps:{},launches:[],calls:[],events:[]}
const save=()=>{
  fs.writeFileSync(checkpoint+'.tmp',JSON.stringify(state,null,2)+'\n')
  fs.renameSync(checkpoint+'.tmp',checkpoint)
}
const attempt={mode,version:release.version,hash,at:new Date().toISOString(),pid:null}
state.launches.push(attempt)
console.log(JSON.stringify({root,mode,version:release.version,hash}))
const step=async(key,fn)=>{
  if(Object.hasOwn(state.steps,key))return state.steps[key]
  state.pending=key;save()
  const result=await fn()
  state.steps[key]=result??true
  delete state.pending;save()
  console.log('ok',key)
  return state.steps[key]
}
const listen=async (server,port=0)=>{
  await new Promise((resolve,reject)=>server.once('error',reject).listen(port,'127.0.0.1',resolve))
  return server.address().port
}
async function free(port=0){
  const server=net.createServer()
  const selected=await listen(server,port)
  await new Promise(r=>server.close(r))
  return selected
}
const port=await free()
attempt.port=port
const exe=name=>path.join(program,name)
const config=path.join(data,'config.json')
const env={SystemRoot:process.env.SystemRoot,WINDIR:process.env.WINDIR,ComSpec:process.env.ComSpec,
  PATH:path.join(process.env.SystemRoot,'System32'),TEMP:process.env.TEMP,TMP:process.env.TMP,
  USERPROFILE:root,HOME:root,LOCALAPPDATA:root,APPDATA:root}
const ps=(name,args)=>execFileSync(findPowerShell(),['-NoProfile','-ExecutionPolicy','Bypass','-File',path.join(repo,'scripts',name),...args],
  {windowsHide:true,encoding:'utf8',timeout:45000})
const image=fs.readFileSync(path.join(repo,'assets/brand/alias-agent-icon-256.png'))
let shell,identity,fixtureError
const dump=(pid,reason)=>{
  const name=path.join(root,reason+'-'+pid+'-'+Date.now()+'.dmp')
  const script='$a=[Reflection.Assembly]::LoadFrom($env:QA_DLL);$w=[Activator]::CreateInstance($a.GetType("AliasAgent.Desktop.MiniDumpWriter",$true),[object[]]@(,$null));$w.Write([int]$env:QA_PID,$env:QA_DUMP,0x1000)|ConvertTo-Json|Set-Content -LiteralPath ($env:QA_DUMP+".json")'
  execFileSync(findPowerShell(),['-NoProfile','-Command',script],{windowsHide:true,
    env:{...process.env,QA_DLL:exe('AliasAgent.Desktop.dll'),QA_PID:String(pid),QA_DUMP:name}})
}
async function cli(command,params,timeout=30000){
  const args=['--profile','dev','--port',String(port),'--config',config,...command]
  const child=spawn(exe(release.cli),args,{cwd:root,windowsHide:true,stdio:['pipe','pipe','pipe'],
    env:{...env,ALIASAGENT_PROFILE:'dev',ALIASAGENT_DATA_ROOT:data}})
  const out=[],err=[]
  child.stdout.on('data',b=>out.push(b));child.stderr.on('data',b=>err.push(b))
  child.stdin.on('error',()=>{})
  child.stdin.end(params===undefined?undefined:JSON.stringify(params))
  const timer=setTimeout(()=>{
    try{dump(child.pid,'cli-timeout');if(identity)dump(identity.pid,'worker-timeout')}
    finally{child.kill()}
  },timeout)
  const [exit]=await once(child,'close').finally(()=>clearTimeout(timer))
  const text=Buffer.concat(out).toString().trim(), detail=Buffer.concat(err).toString().trim()
  const entry={command:command.slice(0,2),pid:child.pid,exit,at:new Date().toISOString(),
    request:sha(JSON.stringify(params??{})),response:sha(text),id:params?.groupId??params?.sessionId,send:params?.clientSendId}
  state.calls.push(entry);save()
  if(exit!==0){
    let e
    try{e=JSON.parse(detail.split(/\r?\n/).at(-1)).error}catch{}
    entry.code=e?.code
    const reason=e?.message??detail.slice(-800)
    throw Object.assign(new Error(command.join(' ')+' ('+exit+') '+reason),{code:e?.code,exit,result:text&&JSON.parse(text)})
  }
  return JSON.parse(text)
}
const rpc=(name,p)=>cli(['call',name,...(p===undefined?['--empty']:[])],p,name==='agent.send'?90000:30000)
const snapshot=()=>{
  const db=new DatabaseSync(path.join(data,'aliasagent.db'),{readOnly:true})
  try{
    const rows=db.prepare('SELECT id,seq,role,author,visibility,content,attachments FROM messages WHERE session_id=? ORDER BY seq').all(state.old.groupId)
    const summaries=db.prepare('SELECT member_id,level,covered_min_seq,covered_max_seq,summary_json,source_proof FROM summary_nodes WHERE session_id=? ORDER BY member_id,level,covered_min_seq').all(state.old.groupId)
    return {messages:rows.length,summaries:summaries.length,hash:sha(JSON.stringify([rows,summaries]))}
  }finally{db.close()}
}
const marker='第五阶段合并验收'
const evidenceText='文件校验通过。'
const final='已读取验收文件并核对图片。[查看验收记录](验收.md#L1)'
const delivered='已核对工作目录中的验收文件，内容一致。'
const provider=http.createServer(async(req,res)=>{
  try{
    assert.equal(req.method,'POST')
    const raw=[];for await(const chunk of req)raw.push(chunk)
    const payload=JSON.parse(Buffer.concat(raw))
    const all=JSON.stringify(payload.messages)
    const blocks=payload.messages.flatMap(m=>Array.isArray(m.content)?m.content:[])
    const results=blocks.filter(b=>b.type==='tool_result'&&Number(b.tool_use_id?.split('-').at(-1))>(state.failedAt??0))
    const tools=payload.tools?.map(t=>t.name)??[]
    const isGroup=tools.includes('group_route')||tools.includes('group_react')
    const log={path:req.url,tools,results:results.length,group:isGroup,at:new Date().toISOString()}
    if(mode==='upgrade'){
      const expected=tools.includes('group_route')?'协调员':'复核员'
      log.identity=JSON.stringify(payload.system).includes('你就是「'+expected+'」本人')
      log.expected=expected
    }
    state.events.push(log);save()
    const event=(type,params)=>res.write('data: '+JSON.stringify({type,...params})+'\n\n')
    res.writeHead(200,{'Content-Type':'text/event-stream','Cache-Control':'no-store'})
    event('message_start',{message:{id:'native-'+state.events.length,type:'message',role:'assistant',model:'e2e-model',
      content:[],usage:{input_tokens:37,cache_read_input_tokens:1}}})
    const finish=reason=>{
      event('message_delta',{delta:{stop_reason:reason},usage:{output_tokens:8}})
      event('message_stop',{});res.end()
    }
    const tool=(name,input)=>{
      assert(tools.includes(name),'Model missing tool '+name)
      event('content_block_start',{index:0,content_block:{type:'tool_use',id:'call-'+state.events.length,name,input:{}}})
      event('content_block_delta',{index:0,delta:{type:'input_json_delta',partial_json:JSON.stringify(input)}})
      event('content_block_stop',{index:0});finish('tool_use')
    }
    if(mode==='upgrade'){
      if(tools.includes('group_route'))return tool('group_route',{pass:true,message:'',members:[]})
      assert(log.identity,'Missing named member in the actual model request')
      if(!results.length)return tool('read_file',{path:'验收.md'})
      assert(results.some(r=>!r.is_error&&JSON.stringify(r.content).includes(evidenceText)))
      return tool('group_react',{pass:false,message:'复核完成，原来的文件仍可读取，验收内容一致。'})
    }
    if(all.includes('取消验收')){log.held=true;save();res.once('close',()=>{log.closed=true;save()});return}
    if(tools.includes('group_route')){
      return tool('group_route',{pass:true,message:'',members:all.includes(delivered)?[]:['复核员']})
    }
    if(!isGroup){
      const vision=blocks.find(b=>b.type==='image')
      assert.equal(sha(Buffer.from(vision.source.data,'base64')),sha(image))
      log.vision=true
    }
    if(!results.length)return tool('read_file',{path:'验收.md'})
    log.toolResults=results.map(r=>({id:r.tool_use_id,error:r.is_error,bytes:JSON.stringify(r.content).length,hasSource:JSON.stringify(r.content).includes(evidenceText)}));save()
    assert(results.some(r=>!r.is_error&&JSON.stringify(r.content).includes(evidenceText)),'Missing scoped file result')
    log.file=true
    if(isGroup)return tool('group_react',{pass:false,message:delivered})
    event('content_block_start',{index:0,content_block:{type:'text',text:''}})
    event('content_block_delta',{index:0,delta:{type:'text_delta',text:final}})
    event('content_block_stop',{index:0});finish('end_turn')
  }catch(e){fixtureError=e;res.destroy()}
})

const capture=async(name,target,id)=>{
  const dest=path.join(root,release.version+'-'+name+'.png')
  if(fs.existsSync(dest))throw new Error('Existing screenshot '+dest)
  const shown=await rpc('workspace.show',{target,id})
  assert.equal(shown.requested,true)
  await sleep(1700)
  ps('capture_windows_release_window.ps1',['-WindowPid',String(shell.pid),'-ShellPath',exe('AliasAgent.Desktop.exe'),'-Dest',dest])
  return {id,hash:sha(fs.readFileSync(dest)),file:path.basename(dest),pid:shell.pid}
}
async function launch(){
  shell=spawn(exe('AliasAgent.Desktop.exe'),['--profile','dev','--port',String(port),'--exit-stdin'],{cwd:root,env,windowsHide:false,stdio:['pipe','ignore','ignore']})
  attempt.pid=shell.pid;save()
  let last
  for(let i=0;i<60;i++){
    assert.equal(shell.exitCode,null,'Desktop shell exited before startup')
    await sleep(500)
    try{identity=await rpc('core.ping');break}
    catch(e){last=e;if(e.exit!==3)throw e}
  }
  if(!identity)throw last
  attempt.worker=identity.pid;attempt.launchId=identity.launchId;save()
  assert.equal(identity.profile,'dev')
  assert.equal(identity.dataRoot.toLowerCase(),data.toLowerCase())
  assert.equal(identity.ok,true)
  console.log('desktop ready',JSON.stringify(attempt))
}
async function stop(){
  if(!shell?.pid)return
  try{
    if(identity&&shell.exitCode===null){
      if(mode==='health'){
        const live=await rpc('core.ping')
        assert.equal(live.dataRoot.toLowerCase(),data.toLowerCase())
        assert.equal(live.profile,'dev')
        identity=live
      }
      await exitDesktop(shell)
      for(let i=0;i<48;i++){
        await sleep(250)
        try{process.kill(identity.pid,0)}catch{break}
      }
    }
  }finally{
    if(shell.exitCode===null&&shell.signalCode===null){
      const script='$tree=@(Get-CimInstance Win32_Process -Filter ("ParentProcessId="+$env:QA_PID)|Where-Object Name -eq "aliasagent-core.exe");foreach($p in $tree){$p.ProcessId;Get-CimInstance Win32_Process -Filter ("ParentProcessId="+$p.ProcessId)|Where-Object Name -in "aliasagent-worker.exe"|ForEach-Object ProcessId}'
      const left=execFileSync(findPowerShell(),['-NoProfile','-Command',script],{windowsHide:true,
        env:{...process.env,QA_PID:String(shell.pid)},encoding:'utf8'}).trim()
      try{
        if(left){
          attempt.lingering=left.split(/\s+/).map(Number)
          for(const pid of attempt.lingering)dump(pid,'shutdown')
        }
      }finally{
        if(shell.exitCode===null&&shell.signalCode===null){const close=once(shell,'close');shell.kill();await close}
      }
    }
    await free(port)
    attempt.portReleased=true
    if(identity)assert.throws(()=>process.kill(identity.pid,0))
    attempt.workerStopped=true;save()
  }
}
async function single(){
  const id=await step('single',async()=>(await rpc('session.create',{title:'原生版 · 图片和文件核对',workspace})).session.id)
  const upload=await step('upload',async()=>await rpc('attachment.upload',{filename:'测试图.png',base64:image.toString('base64')}))
  await step('uploadRead',async()=>{
    const result=await rpc('attachment.read',{path:upload.path})
    assert.equal(sha(Buffer.from(result.base64,'base64')),sha(image))
    return {width:upload.width,height:upload.height,hash:sha(image)}
  })
  // The failed attempt is terminal. Keep its ID and immutable receipt, then
  // continue at the failed send with a fresh ID on the same session.
  if(state.steps.sent?.status==='failed'&&attempt.hash!==state.launches.at(-2)?.hash){
    state.failedAt=state.events.length
    ;(state.failedSends??=[]).push({key:state.single,receipt:state.steps.sent})
    delete state.steps.sent;delete state.single;save()
  }
  const key=state.single??={sessionId:id,clientSendId:randomUUID()};save()
  const params={...key,text:marker+'，请核对附件并阅读验收文件。',attachments:[upload.path],expectImagesSupported:true}
  await step('sent',async()=>await rpc('agent.send',params))
  await step('singleDetails',async()=>{
    if(fixtureError)throw fixtureError
    assert.equal(state.steps.sent.status,'completed')
    assert.equal(state.steps.sent.finalText,final)
    const status=await rpc('send.status',key)
    assert.equal(status.status,'completed')
    const history=await rpc('message.query',{sessionId:id,pageSize:30})
    const last=history.messages.find(m=>m.content===final)
    assert(last&&history.messages.some(m=>JSON.stringify(m.toolCalls??[]).includes('read_file')))
    return {seq:last.seq,contentHash:sha(JSON.stringify(history.messages)),metering:state.steps.sent.metering}
  })
  await step('preview',async()=>{
    const p={sessionId:id,seq:state.steps.singleDetails.seq,target:'验收.md#L1'}
    const preview=await rpc('reference.preview',p)
    assert.equal(preview.line,1);assert.equal(preview.kind,'markdown');assert(preview.content.includes(evidenceText))
    await assert.rejects(()=>rpc('reference.preview',{...p,target:'../config.json'}),e=>e.code===-32602)
    return {kind:preview.kind,line:preview.line,truncated:preview.truncated}
  })
  await step('singleReplay',async()=>{
    const before=state.events.length
    const replay=await rpc('agent.send',params)
    assert.equal(replay.status,'completed');assert.equal(state.events.length,before)
  })
  await step('singleVisible',()=>capture('single','session',id))
}
async function group(){
  const groupId=await step('group',async()=>(await rpc('group.create',{title:'原生版 · 群主派工与复核',workspace,owner:{name:'协调员',templateName:'general'},
    reactionsEnabled:true,parallelEnabled:true})).group.id)
  await step('owner',async()=>(await rpc('group.list')).groups.find(g=>g.id===groupId).ownerMemberId)
  await step('member',async()=>(await rpc('group.member.add',{groupId,name:'复核员',templateName:'general'})).member.id)
  await step('designate',async()=>{await rpc('group.update',{groupId,ownerMemberId:state.steps.owner})})
  const key=state.group??={groupId,clientSendId:randomUUID()};save()
  const params={...key,text:'请群主安排复核员阅读验收文件，返回结论。'}
  await step('dispatched',async()=>await rpc('group.send',params))
  await step('delivered',async()=>{
    const record=await cli(['task','wait','--group',groupId,'--send-id',key.clientSendId,'--timeout','35'],undefined,48000)
    assert.equal(record.status,'completed')
    assert.equal(record.evidenceCompleteness,'complete')
    assert(JSON.stringify(record.publicMessages).includes(delivered))
    assert.equal(record.userSeq,state.steps.dispatched.triggerSeq)
    return record
  })
  await step('groupReplay',async()=>{
    const before=state.events.length
    const result=await rpc('group.send',params)
    assert.equal(result.triggerSeq,state.steps.dispatched.triggerSeq)
    assert.equal(state.events.length,before)
    const privateView=await rpc('group.view',{groupId,memberId:state.steps.member})
    assert(JSON.stringify(privateView).includes('read_file'))
  })
  await step('groupVisible',()=>capture('group','group',groupId))
}
async function cancel(){
  const sessionId=await step('cancelSession',async()=>(await rpc('session.create',{title:'中止验收',workspace})).session.id)
  const key=state.cancel??={sessionId,clientSendId:randomUUID()};save()
  await step('cancel',async()=>{
    const active=rpc('agent.send',{...key,text:'取消验收'}).catch(e=>({error:e.message}))
    const started=Date.now()
    while(!state.events.at(-1)?.held&&Date.now()-started<10000)await sleep(100)
    assert(state.events.at(-1)?.held)
    const response=await rpc('agent.cancel',{sessionId})
    const result=await active
    const receipt=await rpc('send.status',key)
    assert.equal(receipt.status,'completed')
    assert.equal(response.cancelled,true)
    assert.equal(result.status,'cancelled')
    assert.equal(receipt.result.status,'cancelled')
    return {response,result,receipt}
  })
}
async function candidate(){
  await step('methods',()=>cli(['methods']))
  await step('oldTask',async()=>{
    assert.deepEqual(snapshot(),state.before)
    const task=await rpc('group.task.get',state.old)
    assert.equal(task.status,'completed')
    assert.equal(task.userSeq,state.oldSeq)
    return {status:task.status,userSeq:task.userSeq}
  })
  await step('mobile',async()=>{
    const status=await cli(['mobile','status'])
    assert.equal(status.enabled,false);assert.deepEqual(status.devices,[])
    return status
  })
  await step('management',async()=>{await management(rpc,state);return Object.keys(state.management).length})
  await single()
  await group()
  await cancel()
  assert.deepEqual(snapshot(),state.before)
}
async function rollback(){
  assert(state.steps.delivered&&state.steps.singleDetails)
  await step('rollback',async()=>{
    const receipt=await rpc('send.status',state.single)
    assert.equal(receipt.status,'completed')
    const task=await rpc('group.task.get',state.group)
    assert.equal(task.userSeq,state.steps.dispatched.triggerSeq)
    assert.equal(task.status,'completed')
    assert(JSON.stringify(task.publicMessages).includes(delivered))
    assert.deepEqual(snapshot(),state.before)
    return {version:release.version,receipt:receipt.status,task:task.status,publicSeq:task.userSeq}
  })
}
async function boundary(){
  assert(existing&&state.steps.retryVerified)
  assert(program.includes(' ')&&/[\u4e00-\u9fff]/.test(program)&&!program.startsWith(repo))
  const denied=async dir=>{
    const file=path.join(dir,'.qa-write-'+randomUUID())
    try{await fs.promises.writeFile(file,'',{flag:'wx'})}
    catch(e){if(['EACCES','EPERM'].includes(e.code))return true;throw e}
    fs.unlinkSync(file)
    throw new Error('Program directory was writable')
  }
  await step('programDenied',()=>denied(program))
  await step('coreDenied',()=>denied(exe('core')))
  const size=32*1024*1024
  const chunk=Buffer.alloc(size-image.length,97)
  chunk.writeUInt32BE(chunk.length-12)
  chunk.write('tEXtComment\0',4)
  chunk.writeUInt32BE(crc32(chunk.subarray(4,-4)),chunk.length-4)
  const full=Buffer.concat([image.subarray(0,-12),chunk,image.subarray(-12)])
  const upload=await step('boundaryUpload',async()=>{
    const value=await rpc('attachment.upload',{filename:'边界.png',base64:full.toString('base64')})
    assert.equal(value.bytes,size)
    return {path:value.path,bytes:value.bytes,sha256:sha(full)}
  })
  await step('boundaryRead',async()=>{
    const result=await rpc('attachment.read',{path:upload.path})
    const bytes=Buffer.from(result.base64,'base64')
    assert.equal(bytes.length,size)
    assert.equal(sha(bytes),upload.sha256)
    return {bytes:size,sha256:sha(bytes),base64Length:result.base64.length}
  })
  await step('boundaryStatus',async()=>{
    const receipt=await rpc('group.task.get',state.group)
    assert.equal(receipt.status,'completed')
    return {status:receipt.status,groupId:receipt.groupId}
  })
  await step('boundaryVisible',()=>capture('readonly','group',state.group.groupId))
}
try{
  state.providerPort=await listen(provider,state.providerPort)
  if(mode==='health'){
    assert(!existing)
    fs.mkdirSync(workspace,{recursive:true})
    // Seed only a new disposable fault-injection fixture before first launch.
    fs.writeFileSync(config,JSON.stringify({version:1,core:{debug_hooks:true,health:{
      ping_interval_ms:800,ping_timeout_ms:700,ping_failures:2,heartbeat_interval_ms:1000,
      auto_restart:true,auto_restart_cooldown_ms:60000,incident_keep:5}}}),{flag:'wx'})
  }else if(!existing){
    const baseline=fs.realpathSync.native(source)
    assert.equal(path.basename(baseline).startsWith('stage4-compaction-'),true)
    const before=JSON.parse(fs.readFileSync(path.join(baseline,'stage4-checkpoint.json')))
    assert.equal(before.operation,'candidate')
    state.old={groupId:before.groupId,clientSendId:before.turns.H.clientSendId}
    state.oldSeq=before.turns.H.triggerSeq
    fs.mkdirSync(workspace,{recursive:true})
    const db=path.join(baseline,'data','aliasagent.db')
    assert(!fs.existsSync(db+'-wal'))
    fs.copyFileSync(db,path.join(data,'aliasagent.db'),fs.constants.COPYFILE_EXCL)
    state.before=snapshot()
    assert.equal(state.before.summaries,18)
    // A closed copy of the prior database, with an isolated model fixture.
    const cfg={version:1,providers:{'e2e-provider':{api_key:'e2e-fake-key',base_url:'http://127.0.0.1:'+state.providerPort}},
      agent_types:{general:{provider:'e2e-provider',model:'e2e-model',system_prompt:'',max_context_tokens:100000,
        tools:['read_file'],input_modalities:['text','image']}},core:{port:0}}
    fs.writeFileSync(config,JSON.stringify(cfg))
    fs.writeFileSync(path.join(workspace,'验收.md'),'# 文件复核\n'+evidenceText+'\n')
    save()
  }
  await launch()
  if(mode==='candidate')await candidate()
  else if(mode==='health'){
    const initial=identity
    const {exercise}=await import('./stage5_health.mjs')
    state.health=await exercise({rpc,initial,root,data,shell,attempt,ps,save,program,native:release.nativeRust===true})
    save()
  }
  else if(mode==='remaining'){
    await step('debugHookDisabled',async()=>{
      await assert.rejects(rpc('debug.stall',{seconds:1}),e=>e.code===-32602&&e.message.includes('debug_hooks'))
      return {code:-32602}
    })
    const {remaining}=await import('./stage5_remaining.mjs')
    await remaining({rpc,step,state,workspace,capture,save,cli,program,env,data,root})
  }
  else if(mode==='upgrade'){
    assert(existing && state.steps.remainingComplete)
    const {groupId}=state.group
    const speaker=state.steps.member
    const key=state.upgrade??={groupId,clientSendId:randomUUID()};save()
    await step('upgradeBefore',async()=>{
      const record=await rpc('group.task.get',state.group)
      assert.equal(record.status,'completed')
      assert.deepEqual(snapshot(),state.before)
      const db=new DatabaseSync(path.join(data,'aliasagent.db'),{readOnly:true})
      try{return {previous:record.userSeq,max:db.prepare('SELECT max(rowid) AS n FROM messages').get().n,events:state.events.length}}
      finally{db.close()}
    })
    const sent=await step('upgradeSent',()=>rpc('group.send',{...key,speaker,text:'请复核员重新核对原工作目录的验收文件。'}))
    await step('upgradeTask',async()=>{
      const result=await cli(['task','wait','--group',groupId,'--send-id',key.clientSendId,'--timeout','35'],undefined,48000)
      assert.equal(result.status,'completed')
      assert.equal(result.userSeq,sent.triggerSeq)
      assert(result.userSeq>state.steps.upgradeBefore.max)
      assert(JSON.stringify(result.publicMessages).includes('原来的文件仍可读取'))
      const {snapshot:input}=await rpc('group.view',{groupId,memberId:speaker})
      assert(JSON.stringify(input.system).includes('你就是「复核员」本人'))
      const observations=state.events.slice(state.steps.upgradeBefore.events)
      assert(observations.some(r=>r.expected==='复核员'&&r.results>0&&r.identity))
      return {userSeq:result.userSeq,status:result.status,observations}
    })
    await step('upgradeVisible',()=>capture('upgrade','group',groupId))
  }
  else if(mode==='boundary')await boundary()
  else if(mode==='retry')await import('./stage5_retry.mjs').then(m=>m.retry({rpc,workspace,step,state,save,capture}))
  else await rollback()
  if(fixtureError)throw fixtureError
  attempt.ok=true
}catch(error){
  const failure=fixtureError??error
  attempt.error=failure.message
  if(error.result)attempt.failureResult=error.result
  console.error(state.pending,state.management?.pending,failure.stack?.slice(0,1400))
  process.exitCode=1
}finally{
  try{
    if(identity&&['candidate','boundary','remaining','upgrade'].includes(mode)&&!state.modulesByHash?.[hash]){
      const file=path.join(root,'modules-'+shell.pid+'.json')
      ps('read_windows_native_release.ps1',['-ProgramRoot',program,'-ShellPid',String(shell.pid),'-Port',String(port),'-OutputFile',file])
      ;(state.modulesByHash??={})[hash]=file
    }
  }finally{
    try{await stop()}finally{provider.closeAllConnections();provider.close();save()}
    console.log(JSON.stringify({attempt,steps:Object.keys(state.steps),requests:state.calls.length,models:state.events.length}))
  }
}
