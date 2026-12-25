// Resume an existing, isolated real APK session. CLI reads only; ADB controls
// navigation in the verified QA activity. No WebView injection or input text.
import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import { createHash } from 'node:crypto'
import { spawnSync } from 'node:child_process'
import { setTimeout as sleep } from 'node:timers/promises'

export async function readback({cli,config,corePort,root,output,ownedEnv,adbCommand,captureForeground,
  foregroundState,inspectAndroidWindow,captureGate,manifest,processes,checkPriorGroup}) {
  const parent=path.dirname(output)
  const json=file=>JSON.parse(fs.readFileSync(file,'utf8'))
  const original=json(path.join(parent,'stage4-mix-network','stage4-group.json'))
  const resumed=json(path.join(parent,'stage5-resume-readback','stage5-group.json'))
  for(const prior of [original,resumed]) assert.equal(fs.realpathSync(prior.dataRoot),fs.realpathSync(root))
  const log=entry=>fs.appendFileSync(path.join(output,'readback.jsonl'),JSON.stringify({at:new Date().toISOString(),...entry,evidenceSource:'isolated-android-fixture',productAcceptance:false})+'\n')
  const digest=bytes=>createHash('sha256').update(bytes).digest('hex')
  const {pid}=await inspectAndroidWindow()
  assert(pid>0)
  log({manifest,processes,apkPid:pid,root:path.basename(path.dirname(root))+'/data'})
  function query(method,params) {
    const result=spawnSync(cli,['--profile','test','--port',String(corePort),'--config',config,'call',method],
      {env:ownedEnv,input:JSON.stringify(params),timeout:15000,windowsHide:true,maxBuffer:4194304})
    log({method,params,pid:result.pid,exit:result.status,responseSha256:digest(result.stdout??'')})
    if(result.status!==0) {
      fs.writeFileSync(path.join(output,'failed-cli-'+method+'.log'),result.stderr??String(result.error),{flag:'wx'})
      throw new Error('CLI failed at '+method)
    }
    return JSON.parse(result.stdout)
  }
  if (checkPriorGroup) {
    const proof=json(path.join(parent,'stage5-android-body','browser-proof.json'))
    const {groupId,clientSendId,seq}=proof
    assert.equal(proof.root,path.basename(path.dirname(root))+'/data')
    const task=query('group.task.get',{groupId,clientSendId})
    assert.equal(task.status,'completed')
    assert.equal(task.userSeq,seq)
    assert(task.publicMessages.some(m=>m.content.includes('AA-5027')))
    log({groupId,clientSendId,seq,status:task.status,verified:'AA-5027'})
    fs.writeFileSync(path.join(output,'stage4-group.json'),JSON.stringify({evidenceSource:'isolated-android-fixture',productAcceptance:false,groupId,dataRoot:root,
      turns:{A:{clientSendId,triggerSeq:seq}},build:{manifestSha256:manifest}}),{flag:'wx'})
  } else {
    checkHistory()
  }
  function checkHistory() {
    const single=original.single
    const send=query('send.status',{sessionId:single.sessionId,clientSendId:single.clientSendId})
    assert.equal(send.status,'completed')
    const {messages}=query('message.query',{sessionId:single.sessionId,pageSize:30})
    assert(messages.some(m=>JSON.stringify(m.toolCalls??[]).includes('read_file')))
    assert(messages.some(m=>m.attachments?.length))
    log({session:single.title,seq:send.userSeq,attachment:single.attachmentSha256,tool:single.tool})
    for(const g of [original,resumed]) {
      const last=g.sends.at(-1)
      const task=query('group.task.get',{groupId:g.groupId,clientSendId:last.clientSendId})
      assert.equal(task.status,'completed')
      assert.equal(task.userSeq,last.userSeq)
      const view=query('group.view',{groupId:g.groupId,memberId:g.speaker})
      log({title:g.title,seq:last.userSeq,receipt:task.status,member:g.speaker,hasSnapshot:!!view.snapshot})
    }
  }
  const deadline=Date.now()+12*60*1000
  const capture=async label=>{
    const file=path.join(output,label+'.png')
    assert.equal(await captureForeground(()=>file),'captured')
    log({label,apkPid:pid,sha256:digest(fs.readFileSync(file))})
  }
  await capture('start')
  for(let i=1;Date.now()<deadline;i++){
    const file=path.join(output,'step-'+i+'.json')
    while(!fs.existsSync(file) && Date.now()<deadline)await sleep(250)
    assert(fs.existsSync(file),'Readback expired')
    const {label,input}=json(file)
    if(label==='done'){log({finished:true});return}
    assert(/^[a-z][a-z0-9-]{1,35}$/.test(label))
    assert(/^(tap \d{1,4} \d{1,4}|swipe \d{1,4} \d{1,4} \d{1,4} \d{1,4} \d{2,4}|keyevent 4)$/.test(input))
    assert.equal(await foregroundState(),'acceptance-apk')
    const {state}=await inspectAndroidWindow()
    assert.equal(state.apkPid,pid)
    assert.equal(captureGate(state,pid,false),null)
    log({i,input,label})
    await adbCommand('shell','input',...input.split(' '))
    await sleep(1000)
    await capture(label)
  }
  throw new Error('Readback expired')
}
