// One new gateway task for a running, isolated paired QA core. Serve a static
// page to the product's browser tool. No direct GUI control or page scripts.
import fs from 'node:fs'
import path from 'node:path'
import http from 'node:http'
import {execFile} from 'node:child_process'
import {promisify} from 'node:util'
import {createHash,randomUUID} from 'node:crypto'
import assert from 'node:assert/strict'
import {setTimeout as delay} from 'node:timers/promises'
const [program,dir]=process.argv.slice(2)
const log=JSON.parse(fs.readFileSync(path.join(dir,'readback.jsonl'),'utf8').split('\n')[0])
const sha=data=>createHash('sha256').update(data).digest('hex')
const root=path.resolve(process.env.TEMP,log.root)
assert.equal(path.dirname(path.dirname(root)),path.resolve(process.env.TEMP))
assert(path.basename(path.dirname(root)).startsWith('aliasagent-advanced-preview-'))
assert.equal(sha(fs.readFileSync(path.join(program,'release-manifest.json'))),log.manifest)
const cli=path.resolve(program,'aliasagent.exe')
const file=path.join(dir,'browser-proof.json')
assert(!fs.existsSync(file))
const proof={manifest:log.manifest,root:log.root,calls:[],responses:[]}
const save=()=>fs.writeFileSync(file,JSON.stringify(proof,null,2)+'\n')
async function rpc(method,params) {
  const request={method,params,at:new Date().toISOString()}
  proof.calls.push(request);save()
  const exec=promisify(execFile)(cli,['--profile','test','--port','55224','--config',path.join(root,'config.json'),'call',method,...(params?[]:['--empty'])],
    {windowsHide:true,env:{...process.env,ALIASAGENT_PROFILE:'test',ALIASAGENT_DATA_ROOT:root},maxBuffer:4*1024*1024,timeout:45000})
  request.pid=exec.child.pid
  exec.child.stdin.end(params&&JSON.stringify(params))
  const {stdout}=await exec.catch(e=>{request.errorCode=e.code;save();throw e})
  request.sha256=sha(stdout);save()
  return JSON.parse(stdout)
}
const ping=await rpc('core.ping')
assert.equal(ping.pid,log.processes.worker)
assert.equal(ping.profile,'test')
assert.equal(fs.realpathSync.native(ping.dataRoot),fs.realpathSync.native(root))
const config=await rpc('config.get')
const endpoint=new URL(config.providers['e2e-provider'].baseUrl)
assert.equal(endpoint.hostname,'127.0.0.1')
assert(config.tools.includes('browser_navigate'))
const url=endpoint.origin+'/check'
const server=http.createServer(async(req,res)=>{
  if(req.method==='GET'&&req.url==='/check'){
    proof.opened=true;save()
    res.writeHead(200,{'Content-Type':'text/html; charset=utf-8'})
    return res.end('<!doctype html><title>交付核对</title><style>body{margin:10%;background:#111923;color:#b0c9e5;font:26px sans-serif}h1{color:#f5fafa}strong{color:#56d7b0}</style>AliasAgent · 本机验收<h1>浏览器会话核对</h1><p>本次核对编号 <strong>AA-5027</strong></p><p>验收范围　群内页面读取与截图</p>')
  }
  if(req.method!=='POST'||req.url!=='/v1/messages'){res.writeHead(404);return res.end()}
  try{
    const chunks=[];for await(const c of req)chunks.push(c)
    const data=JSON.parse(Buffer.concat(chunks))
    const owner=data.tools.some(t=>t.name==='group_route')
    const rows=data.messages.flatMap(m=>Array.isArray(m.content)?m.content:[])
    const result=rows.find(m=>m.type==='tool_result')
    const seen=result&&!result.is_error&&JSON.stringify(result.content).includes('AA-5027')
    const name=owner?'group_route':result?'group_react':'browser_navigate'
    const input=owner?{pass:true,members:[],message:''}:result?{pass:false,message:seen?'页面核对完成，编号是 AA-5027。':'页面未能核对，请查看工具详情。'}:{url}
    if(result)proof.numberVerified=!!seen
    proof.responses.push({name,seen:!!seen});save()
    const event=(type,p={})=>res.write('data: '+JSON.stringify({type,...p})+'\n\n')
    res.writeHead(200,{'Content-Type':'text/event-stream'})
    event('message_start',{message:{id:randomUUID(),type:'message',role:'assistant',model:data.model,content:[],usage:{input_tokens:25}}})
    event('content_block_start',{index:0,content_block:{type:'tool_use',id:randomUUID(),name,input:{}}})
    event('content_block_delta',{index:0,delta:{type:'input_json_delta',partial_json:JSON.stringify(input)}})
    event('content_block_stop',{index:0});event('message_delta',{delta:{stop_reason:'tool_use'},usage:{output_tokens:12}})
    event('message_stop');res.end()
  }catch(e){res.destroy();console.error(e.message)}
})
await new Promise((resolve,reject)=>server.once('error',reject).listen(Number(endpoint.port),endpoint.hostname,resolve))
try{
  const groupId=(await rpc('group.create',{title:'页面核对 · ADB 验收',reactionsEnabled:true,parallelEnabled:true})).group.id
  const owner=(await rpc('group.member.add',{groupId,name:'协调员',templateName:'general'})).member.id
  const memberId=(await rpc('group.member.add',{groupId,name:'核对员',templateName:'qa-browser'})).member.id
  await rpc('group.update',{groupId,ownerMemberId:owner})
  const clientSendId=randomUUID()
  Object.assign(proof,{groupId,owner,memberId,clientSendId});save()
  const receipt=await rpc('group.send',{groupId,speaker:memberId,clientSendId,text:'请核对本机验收页面上的编号。'})
  proof.seq=receipt.triggerSeq;save()
  for(let i=0;i<18;i++){
    await delay(500+i*150)
    const task=await rpc('group.task.get',{groupId,clientSendId})
    proof.status=task.status
    if(['completed','failed','paused','interrupted'].includes(task.status)){
      proof.tools=task.toolSummaries.map(t=>({name:t.toolName,status:t.status,member:t.memberId}))
      proof.delivered=JSON.stringify(task.publicMessages).includes('AA-5027')
      save();break
    }
  }
  const shot=await rpc('browser.screenshot',{sessionId:groupId,groupId,memberId})
  const image=Buffer.from(shot.image,'base64')
  proof.image={width:shot.width,height:shot.height,mime:shot.mime,sha256:sha(image),bytes:image.length,title:shot.title}
  fs.writeFileSync(path.join(dir,'browser.jpg'),image,{flag:'wx'});save()
  assert(shot.ok&&shot.url===url&&shot.title==='交付核对'&&shot.byteLength===image.length)
  assert(proof.status==='completed'&&proof.delivered&&proof.numberVerified&&proof.opened)
  console.log(proof.groupId,proof.status,proof.image)
}finally{server.closeAllConnections();await new Promise(r=>server.close(r));proof.closed=true;save()}
