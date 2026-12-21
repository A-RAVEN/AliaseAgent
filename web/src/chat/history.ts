import type { CoreClient } from '../protocol';
import type { RequestFn } from './paging';

const capable = new WeakSet<CoreClient>();
export function historyCapability(client: CoreClient, enabled: boolean) {
  if (enabled) capable.add(client); else capable.delete(client);
}
export function hasHistoryPages(client: CoreClient) { return capable.has(client); }

type Chunk = {jsonChunk:string; offset:number; nextOffset:number|null; version:string; totalBytes:number};
const chunk = (v:unknown): v is Chunk => !!v && typeof v === 'object' && 'jsonChunk' in v;
const invalid = () => new Error('记录已变化或分页不连续，请重新加载');

export function historyReader(client:CoreClient, publicOnly = false):RequestFn {
  return async <T,>(method:string, params: Record<string,unknown> = {}):Promise<T> => {
    const modern = hasHistoryPages(client);
    const list = method === 'message.query';
    const query = modern ? {...params,bytePaging:true,...(list && {compact:true}),...(publicOnly && {publicOnly:true})} : params;
    let result:unknown;
    try {
      result = await client.request(method, query);
    } catch (e) {
      if (modern || !list || !/too large|oversize|过大|超过.*限制/i.test(String(e))) throw e;
      const size = Number(params.pageSize);
      if (!(size>1)) throw new Error('当前核心无法读取这条大消息，请更新核心');
      return historyReader(client,publicOnly)<T>(method,{...params,pageSize: Math.ceil(size/2),compact:true});
    }
    if (!chunk(result)) {
      if (publicOnly && modern && !params.omitActivity) await attachQuestions(client,params,result);
      return result as T;
    }
    const {version,totalBytes} = result;
    if (!modern || !version || !Number.isSafeInteger(totalBytes)) throw invalid();
    let offset = 0;
    const parts:string[] = [];
    for (;;) {
      if (!chunk(result) || result.offset!==offset || result.version!==version || result.totalBytes!==totalBytes ||
        typeof result.jsonChunk!=='string' || !result.jsonChunk) throw invalid();
      offset+=new TextEncoder().encode(result.jsonChunk).length;
      parts.push(result.jsonChunk);
      if (result.nextOffset===null) {
        if (offset!==totalBytes) throw invalid();
        const page = JSON.parse(parts.join(''));
        if (publicOnly && modern && !params.omitActivity) await attachQuestions(client,params,page);
        return page as T;
      }
      if (offset>=totalBytes || result.nextOffset!==offset) throw invalid();
      result = await client.request(method,{...query,version,offset});
    }
  };
}

import type { Message } from '../protocol';

// Associated questions are sparse lookups. Never advance the contiguous cursor
// over an unloaded interval or infer which question was answered by adjacency.
async function attachQuestions(client:CoreClient,params:Record<string,unknown>,data:unknown){
  const page=data as {messages: Message[]};
  if (!Array.isArray(page?.messages)) return;
  const have=new Set(page.messages.map(m=>m.seq));
  const missing=new Set(page.messages.flatMap(m=>{
    const seq=m.presentation?.questionSeq;
    return seq && !have.has(seq) ? [seq]:[];
  }));
  for (const seq of missing) {
    const question=await historyReader(client,true)<{messages:Message[]}>('message.query',{
      sessionId:params.sessionId,before:seq+1,pageSize:1,omitActivity:true,
    });
    const row=question.messages.find(m=>m.seq===seq && m.visibility==='public');
    if(row)page.messages.push(row);
  }
  if(missing.size)page.messages.sort((a,b)=>(a.seq??0)-(b.seq??0));
}
