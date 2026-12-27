import { useState } from 'react';
import type { CoreClient } from '../protocol';

type Review = {
  filesOnly:boolean;inventoryReady:boolean;scopeId:string; remaining:number; children:number; messages:number;
  sharedFiles:number; exclusiveFiles:number; unverifiedFiles:number;
  changed:number; newChildren:number; crossLinks:number; mixedAudio:number;
  unsettledSessions:number; unsettledVideos:number; residue:number; completed:boolean;
};

export function LegacyReview({client,hasDraftImages}:{client:CoreClient;hasDraftImages:()=>boolean}) {
  const [scope,setScope]=useState<Review>();
  const [busy,setBusy]=useState(false);
  const [notice,setNotice]=useState('');
  const [done,setDone]=useState(false);
  async function load(review?:Review) {
    setBusy(true);
    setNotice('');
    try {
      if (review) {
        if (hasDraftImages()) {setNotice('有尚未发送的图片，已停止清理。');return;}
        const gesture=crypto.randomUUID();
        window.open('/.aliasagent/legacy/'+gesture+'/'+review.scopeId,'_blank','noopener');
        const result=await client.request<{cancelled?:boolean;completed?:boolean;residue?:number}>(
          'context.legacy.review',{scopeId:review.scopeId,gesture});
        setScope(undefined);
        if (result.cancelled) { setNotice('已取消，未删除。'); return; }
        if (result.completed) { setDone(true); setNotice('旧会话已清理。'); return; }
        setNotice('请重新查看清理范围，核对剩余文件。');
        return;
      }
      const next=await client.request<Review>('context.legacy.preview',{});
      setScope(next);
      if (!next.remaining && !next.residue && !next.filesOnly) {setDone(true);setNotice('没有需要清理的旧会话。');}
    } catch (err) {
      setScope(undefined);
      setNotice('请重新核对范围。'+(err instanceof Error ? err.message : String(err)));
    } finally {setBusy(false);}
  }
  const blocked=scope && (!scope.inventoryReady || scope.unverifiedFiles || (!scope.filesOnly && (scope.changed || scope.newChildren || scope.crossLinks || scope.mixedAudio
    || scope.unverifiedFiles || scope.unsettledSessions || scope.unsettledVideos || scope.residue)));
  return <div className="px-3 py-1 text-sm text-muted">
    {!done && <button type="button" disabled={busy} className="hover:text-fg"
      onClick={()=>scope ? setScope(undefined) : void load()}>{scope ? '收起旧会话范围' : '查看升级前的会话范围'}</button>}
    {!done && scope && <div className="space-y-1 py-1">
      <p>仅开发版，{scope.remaining} 个旧会话，含 {scope.children} 个子群、{scope.messages} 条消息。</p>
      {blocked ? <>
        {!scope.inventoryReady && <p>原文件清单不完整，已停止清理。</p>}
        {!!scope.residue && <p>会话已处理，仍有 {scope.residue} 个文件未清理。</p>}
        {!!scope.unverifiedFiles && <p>{scope.unverifiedFiles} 个附件无法确认是否独占，已停止清理。</p>}
        {!!(scope.newChildren || scope.changed || scope.crossLinks || scope.mixedAudio) && <p>旧会话已变动或有跨群引用，已停止清理。</p>}
        {!!(scope.unsettledSessions || scope.unsettledVideos) && <p>仍有未决操作，暂时无法清理。</p>}
      </> : <>
        <p>同时清理 {scope.exclusiveFiles} 个独占文件。保留共享文件、新会话和账号。删除后无法恢复。</p>
        <button type="button" disabled={busy} className="text-danger" onClick={()=>void load(scope)}>{scope.filesOnly ? "核对上次剩余文件" : "打开本机删除确认"}</button>
      </>}
    </div>}
    {notice && <p role="status">{notice}</p>}
  </div>;
}
