// Controlled watchdog fault in a fresh, temporary developer profile.
import assert from 'node:assert/strict'
import path from 'node:path'
import fs from 'node:fs'
import {setTimeout as delay} from 'node:timers/promises'
import {createHash} from 'node:crypto'
const hash=bytes=>createHash('sha256').update(bytes).digest('hex')
export function verify(file,pid) {
  const data=fs.readFileSync(file)
  assert.equal(data.toString('ascii',0,4),'MDMP')
  const count=data.readUInt32LE(8),dir=data.readUInt32LE(12)
  assert(count>0 && dir>=32 && dir+12*count<=data.length)
  let threads, processId
  for(let i=0;i<count;i++){
    const index=dir+i*12
    const type=data.readUInt32LE(index), size=data.readUInt32LE(index+4), offset=data.readUInt32LE(index+8)
    assert(size+offset<=data.length)
    if(type===3&&size>=4)threads=data.readUInt32LE(offset)
    if(type===15&&size>=12&&(data.readUInt32LE(offset+4)&1))processId=data.readUInt32LE(offset+8)
  }
  assert(threads>0)
  assert.equal(processId,pid)
  return {bytes:data.length,threads,processId,sha256:hash(data)}
}
export async function exercise({rpc,initial,root,data,shell,attempt,save,program,ps,native}){
  const log=path.join(data,'logs','desktop-shell.log')
  const check=async predicate=>{
    const start=Date.now()
    while(Date.now()-start<65000){
      assert.equal(shell.exitCode,null,'watchdog shell exited')
      const value=await predicate()
      if(value)return value
      await delay(300)
    }
    throw new Error('Health deadline at '+attempt.healthStage)
  }
  const stage=name=>{attempt.healthStage=name;save();console.log('health',name)}
  stage('heartbeat and window')
  await check(()=>fs.existsSync(log)&&fs.readFileSync(log,'utf8').includes('watchdog 启动'))
  const beat=await check(()=>{
    try{return JSON.parse(fs.readFileSync(path.join(data,'core.heartbeat')))}catch{}
  })
  assert.equal(beat.pid,initial.pid)
  stage('single injected stall')
  const fault=rpc('debug.stall',{seconds:14}).then(result=>({result}),e=>({exit:e.exit,error:e.message.slice(0,100)}))
  stage('wait for Windows dump')
  const dir=path.join(data,'logs','incidents')
  const record=await check(()=>{
    if(!fs.existsSync(dir))return
    for(const name of fs.readdirSync(dir)){
      const folder=path.join(dir,name)
      const json=path.join(folder,'incident.json')
      if(fs.existsSync(json)){
        const bytes=fs.readFileSync(json,'utf8').replace(/^\uFEFF/,'')
        if(bytes.trim().endsWith('}'))return {folder,incident:JSON.parse(bytes)}
      }
    }
  })
  stage('read worker dump')
  const {incident,folder}=record
  assert.equal(incident.core.pid,initial.pid)
  if(native)assert.equal(incident.core.nativePidSource,'native-worker-job')
  assert(incident.steps.minidump.ok)
  const dump=verify(path.join(folder,'core.dmp'),initial.pid)
  stage('same desktop recovered')
  const next=await check(async()=>{
    try{
      const live=await rpc('core.ping')
      return live.ok && live.launchId!==initial.launchId && live
    }catch(e){if(e.exit!==3)throw e}
  })
  assert.equal(next.dataRoot,initial.dataRoot)
  assert.notEqual(next.pid,initial.pid)
  assert.throws(()=>process.kill(initial.pid,0))
  const stopped=await fault
  const after=await check(()=>{
    try{
      const current=JSON.parse(fs.readFileSync(path.join(data,'core.heartbeat')))
      return current.pid===next.pid&&current
    }catch{}
  })
  // The new worker may answer the CLI before the shell's first handshake.
  // Let the actual shell complete recovery before the harness may shut down.
  stage('shell health supervisor completed restart')
  await check(()=>{
    const text=fs.readFileSync(log,'utf8')
    assert(!text.includes('假死恢复：重启结果=失败'),'shell rejected the replacement core')
    return text.includes('假死恢复：重启结果=成功')
  })
  await delay(1500)
  assert.equal((await rpc('core.ping')).pid,next.pid)
  const screenshot=path.join(root,'recovered.png')
  ps('capture_windows_release_window.ps1',['-WindowPid',String(shell.pid),
    '-ShellPath',path.join(program,'AliasAgent.Desktop.exe'),'-Dest',screenshot])
  stage('verified')
  return {shell:shell.pid,worker:initial.pid,next:after.pid,signals:incident.signals,
    core:incident.core,dump,cliExit:stopped.exit??0,screenshot:hash(fs.readFileSync(screenshot))}
}
