// A pre-authorized QA Android device is already viewing this worker. Send
// product requests through the matching released CLI, with no emulator input.
import assert from 'node:assert/strict'
import {spawn} from 'node:child_process'
import {once} from 'node:events'
import {createHash} from 'node:crypto'
import fs from 'node:fs'
import path from 'node:path'
import {pairedFold} from './stage4_paired_fold.mjs'
import {DatabaseSync} from 'node:sqlite'

function priorTurn(root,dir,manifestSha256){
  const prior=JSON.parse(fs.readFileSync(path.join(dir,'stage5-group.json')))
  assert.equal(prior.build.manifestSha256.toLowerCase(),manifestSha256)
  assert.equal(fs.realpathSync.native(root),fs.realpathSync.native(prior.dataRoot))
  const events=fs.readFileSync(path.join(dir,'stage5-cli.jsonl'),'utf8').trim().split('\n').map(s=>JSON.parse(s))
  const singleId=events.find(e=>e.method==='session.create'&&e.exit===0).id
  assert(events.some(e=>e.method==='group.task.get'&&e.status==='completed'&&e.id===prior.groupId&&
    e.clientSendId===prior.turns.A.clientSendId))
  const db=new DatabaseSync(path.join(root,'aliasagent.db'),{readOnly:true})
  try{
    const rows=db.prepare('SELECT seq FROM messages WHERE session_id=? ORDER BY seq').all(prior.groupId)
    assert.equal(rows.length,4)
    assert.equal(rows[2].seq,prior.turns.A.triggerSeq)
    const nodes=db.prepare('SELECT member_id,summary_json FROM summary_nodes WHERE session_id=? AND covered_min_seq=? AND covered_max_seq=? AND source_proof IS NOT NULL').all(prior.groupId,rows[0].seq,rows[1].seq)
    assert.equal(nodes.length,1)
    const node=JSON.parse(nodes[0].summary_json)
    assert.equal(node.perspective.memberId,nodes[0].member_id)
    assert.equal(node.content[0].text,'你[阿岚]负责核对清单，待确认。')
    return {groupId:prior.groupId,title:prior.title,speaker:nodes[0].member_id,singleId}
  }finally{db.close()}
}

export async function paired({cli,release,root,corePort,output,ownedEnv,resumeFold}){
  const configPath=path.join(root,'config.json')
  const core={configPath,configDir:root,launchId:ownedEnv.ALIASAGENT_LAUNCH_ID}
  const log=path.join(output,'stage5-cli.jsonl')
  const call=async(_,method,params)=>{
    const child=spawn(cli,['--profile','test','--port',String(corePort),'--config',configPath,
      'call',method,...(params===undefined?['--empty']:[])],{env:ownedEnv,windowsHide:true,stdio:['pipe','pipe','pipe']})
    const stdout=[],stderr=[]
    child.stdout.on('data',b=>stdout.push(b))
    child.stderr.on('data',b=>stderr.push(b))
    child.stdin.end(params===undefined?undefined:JSON.stringify(params))
    const [exit]=await once(child,'close')
    const result=exit===0?JSON.parse(Buffer.concat(stdout)):null
    fs.appendFileSync(log,JSON.stringify({evidenceSource:'isolated-android-fixture',productAcceptance:false,method,pid:child.pid,exit,at:new Date().toISOString(),id:
      params?.groupId??result?.group?.id??result?.session?.id,clientSendId:params?.clientSendId,
      title:params?.title,status:result?.status,triggerSeq:result?.triggerSeq})+'\n')
    if(exit!==0){
      const error=Buffer.concat(stderr).toString('utf8')
      fs.writeFileSync(path.join(output,'cli-'+child.pid+'.log'),error)
      throw new Error('CLI failed at '+method+' status '+exit)
    }
    return result
  }
  const tag=core.launchId.slice(0,8)
  const manifestSha256=createHash('sha256').update(fs.readFileSync(path.join(release,'release-manifest.json'))).digest('hex')
  const resume=resumeFold?priorTurn(root,path.join(path.dirname(output),resumeFold),manifestSha256):undefined
  const singleId=resume?.singleId??(await call(core,'session.create',{title:'原生单聊核对 '+tag})).session.id
  const observe=event=>fs.appendFileSync(path.join(output,'model-observations.jsonl'),JSON.stringify({...event,evidenceSource:'isolated-android-fixture',productAcceptance:false})+'\n')
  const proof=await pairedFold(core,call,{resume,observe})
  const query=await call(core,'group.task.get',{groupId:proof.groupId,clientSendId:proof.sends.at(-1).clientSendId})
  assert.equal(query.evidenceCompleteness,'complete')
  assert.equal(query.status,'completed')
  const record={...proof,singleId,resumeFold,build:{manifestSha256},
    turns:{A:{clientSendId:query.clientSendId,triggerSeq:query.userSeq}}}
  fs.writeFileSync(path.join(output,'stage5-group.json'),JSON.stringify({...record,evidenceSource:'isolated-android-fixture',productAcceptance:false},null,2)+'\n',{flag:'wx'})
  if(resume) await call(core,'session.rename',{sessionId:singleId,title:'重连核对 '+singleId.slice(0,8)})
}
