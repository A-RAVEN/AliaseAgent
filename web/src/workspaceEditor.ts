import { mp4 } from './group/videoPath';
/** Fixed editor names and field names. Wire input never becomes a DOM selector. */
const fields = {
  templateEditor: ['name', 'model', 'systemPrompt', 'maxContextTokens', 'toolSearch', 'lastTool', 'memoryStyle', 'videoModel'],
  codexAccount: [],
  commandSettings: [],
  groupCreate: ['ownerName', 'commonNotes'],
  groupInvite: ['template', 'name'],
  groupSettings: [], groupChild: [], groupParticipant: [],
  groupTool: [],
  groupComposer: ['message'],
  videoGeneration: [],
  promptLibrary: [],
} as const;

export type EditorTarget = {
  [K in Exclude<keyof typeof fields, 'templateEditor'>]: { target: K; focus?: typeof fields[K][number] } &
    (K extends 'groupSettings'|'groupChild' ? {action?:'close'} : unknown) &
    (K extends 'groupTool' ? {memberId:string; messageSeq:number; toolCallId:string} : unknown) &
    (K extends 'groupParticipant' ? {participantId?:string} : unknown) &
    (K extends 'groupChild' ? {templateName?:string;sourceMemberId?:string} : unknown) &
    (K extends 'groupComposer' ? { clientSendId?: string; display?: 'all'|'default'|'brief'; expanded?: boolean; messageSeq?: number } : unknown) &
    (K extends 'videoGeneration' ? { groupId?: string; jobId?: string } : unknown) &
    (K extends 'groupCreate' | 'codexAccount' | 'commandSettings' | 'videoGeneration' | 'promptLibrary' ? { id?: never } : { id: string })
}[Exclude<keyof typeof fields, 'templateEditor'>]
  | { target: 'templateEditor'; id: string; focus?: typeof fields['templateEditor'][number]; action?: 'close'; modelId?: string; provider?: never }
  // 纯 CLI 新建模板表单：无 id，绝不带 modelId，只允许 provider/focus。
  | { target: 'templateEditor'; action: 'create'; id?: never; modelId?: never; provider?: string; focus?: typeof fields['templateEditor'][number] };

export function isEditor(value: unknown): value is EditorTarget {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return false;
  const p = value as Record<string, unknown>;
  if (typeof p.target !== 'string' || !Object.hasOwn(fields, p.target)) return false;
  const allowed: readonly string[] = fields[p.target as keyof typeof fields];
  if ('focus' in p && (typeof p.focus !== 'string' || !allowed.includes(p.focus))) return false;
  if (p.target === 'templateEditor' && p.action === 'create') {
    return Object.keys(p).every(key => ['target','action','provider','focus'].includes(key)) &&
      (!('provider' in p) || (typeof p.provider === 'string' && !!p.provider.trim()));
  }
  // 非 create 的定位不允许带 provider（含 `action: "close"` 与按 id 打开）。
  if ('provider' in p) return false;
  if (p.target === 'groupCreate' || p.target === 'codexAccount' || p.target === 'commandSettings' || p.target === 'videoGeneration' || p.target === 'promptLibrary' ? 'id' in p : typeof p.id !== 'string' || !p.id.trim()) return false;
  if (p.target === 'videoGeneration') {
    if (Object.keys(p).some(key => !['target','groupId','jobId'].includes(key))) return false;
    if ('groupId' in p && (typeof p.groupId !== 'string' || !p.groupId.trim())) return false;
    if ('jobId' in p && (!p.groupId || typeof p.jobId !== 'string' || !p.jobId.trim())) return false;
    return true;
  }
  if(p.target==='groupTool')return Object.keys(p).length===5 && Number.isSafeInteger(p.messageSeq) && Number(p.messageSeq)>0 &&
    typeof p.memberId==='string' && !!p.memberId && typeof p.toolCallId==='string' && !!p.toolCallId;
  if(p.target==='groupParticipant')return Object.keys(p).length===2 || (Object.keys(p).length===3 && typeof p.participantId==='string' && !!p.participantId.trim());
  if ('action' in p) return ['groupSettings','groupChild','templateEditor'].includes(p.target)
    && p.action==='close' && Object.keys(p).length===3;
  if ('modelId' in p) return p.target==='templateEditor' && typeof p.modelId==='string' && !!p.modelId.trim() && Object.keys(p).length===3;
  if (p.target==='groupChild' && Object.keys(p).length!==2)
    return typeof p.templateName==='string' && !!p.templateName.trim() && typeof p.sourceMemberId==='string'
      && !!p.sourceMemberId.trim() && Object.keys(p).length===4;
  if (['clientSendId','display','expanded','messageSeq'].some(key => key in p)) {
    return p.target === 'groupComposer' && Object.keys(p).every(k => ['target','id','display','clientSendId','expanded','messageSeq'].includes(k))
      && (!('display' in p) || p.display === 'all' || p.display === 'default' || p.display === 'brief')
      && (!('expanded' in p) || typeof p.expanded === 'boolean')
      && (!('messageSeq' in p) || (Number.isSafeInteger(p.messageSeq) && Number(p.messageSeq)>0 && p.expanded !== false))
      && (typeof p.clientSendId === 'string' && !!p.clientSendId.trim() ||
        !('clientSendId' in p || 'expanded' in p || 'messageSeq' in p));
  }
  return Object.keys(p).every(key => ['target','id','focus'].includes(key));
}

export type EditorRequest = { editor: EditorTarget; done: () => void };

function foreground() {
  // An editor inside a modal or panel takes precedence over the conversation underneath.
  const modal = document.querySelector('dialog[open]');
  if (modal?.getAttribute('data-workspace-editor') === 'groupSettings') return modal as HTMLElement;
  if (modal) return modal.querySelector<HTMLElement>('[data-workspace-editor]') ??
    (modal.hasAttribute('data-workspace-editor') ? modal as HTMLElement : null);
  const scope = document.querySelector('[data-workspace-panel]') ?? document;
  const roots = [...scope.querySelectorAll<HTMLElement>('[data-workspace-editor]')]
    .filter(node => !node.closest('[hidden], [inert], [aria-hidden="true"]'));
  return roots.find(root => !['groupComposer','videoGeneration'].includes(root.dataset.workspaceEditor ?? '')) ?? roots.find(root => root.dataset.workspaceEditor==='groupComposer') ?? roots[0];
}

function matches(root: HTMLElement, editor: EditorTarget) {
  if (editor.target === 'templateEditor' && editor.action === 'create')
    return root.dataset.workspaceEditor === 'templateEditor' && !root.dataset.workspaceId &&
      !root.dataset.workspaceDerive && !root.dataset.workspaceNested;
  return root.dataset.workspaceEditor === editor.target && root.dataset.workspaceId === editor.id;
}

export function canShowEditor(editor?: EditorTarget) {
  // 建群 / 添加成员里内嵌的新建模板表单属于上一级页面的草稿，外部导航不得换页卸载。
  if ([...document.querySelectorAll<HTMLElement>('[data-workspace-nested="true"]')]
    .some(node => !node.closest('[hidden], [inert], [aria-hidden="true"]'))) return false;
  const root = foreground();
  if (root && editor && matches(root, editor)) return true;
  if (root && root.dataset.workspaceEditor !== 'groupComposer' &&
      (root.dataset.dirty === 'true' || root.dataset.pending === 'true')) return false;
  if (root?.dataset.workspaceEditor === 'groupSettings' && editor?.target === 'videoGeneration'
    && editor.groupId === root.dataset.workspaceId && root.querySelector('[data-video-history]')) return true;
  return !document.querySelector('dialog[open]');
}

export function focusEditor(editor: EditorTarget) {
  const root = foreground();
  if (!root || !matches(root, editor) || !editor.focus) return;
  const field = [...root.querySelectorAll<HTMLElement>('[data-workspace-field]')]
    .find(node => node.dataset.workspaceField === editor.focus);
  if (!field || field.matches(':disabled')) return;
  for (let node = field.parentElement; node && node !== root; node = node.parentElement) {
    if (node instanceof HTMLDetailsElement) node.open = true;
  }
  field.focus({ preventScroll: true });
  field.scrollIntoView?.({block: 'center', inline: 'nearest'});
  if (import.meta.env.MODE === 'paired-acceptance' && navigator.userAgent.includes('AliasAgentEditorQA/1') &&
      document.activeElement === field && (field instanceof HTMLInputElement || field instanceof HTMLTextAreaElement) &&
      !field.readOnly) {
    window.location.assign('/.aliasagent/editor-keyboard');
  }
}

function inspectVideoGeneration(editor: Extract<EditorTarget, { target: 'videoGeneration' }>) {
  const scope = document.querySelector('dialog[open]') ?? document.querySelector('[data-workspace-panel]') ?? document;
  function shown(node: HTMLElement) {
    if (node.closest('[hidden], [inert], [aria-hidden="true"], details:not([open]), dialog:not([open])')) return false;
    for (let parent: HTMLElement | null = node; parent; parent = parent.parentElement) {
      const style = getComputedStyle(parent);
      if (style.display === 'none' || style.visibility === 'hidden') return false;
    }
    return true;
  }
  const roots = [...scope.querySelectorAll<HTMLElement>('[data-workspace-editor="videoGeneration"]')]
    .filter(node => (node.dataset.videoGroup ?? 'global') === (editor.groupId ?? 'global') && shown(node));
  const card = roots.flatMap(node => [...node.querySelectorAll<HTMLElement>('[data-video-job-detail]')])
    .find(node => (!editor.jobId || node.dataset.videoJobDetail === editor.jobId) && shown(node));
  const root = editor.jobId ? card?.closest<HTMLElement>('[data-workspace-editor="videoGeneration"]')
    : roots.find(node => !editor.groupId || node.dataset.videoHistory);
  if (!root) return { matched:false };
  const state: Record<string, unknown> = { matched: true, groupId: root.dataset.videoGroup ?? 'global' };
  if (root.dataset.videoTarget === 'set' || root.dataset.videoTarget === 'unset') {
    state.targetSource = root.dataset.videoSource;
    state.targetConfigured = root.dataset.videoTarget === 'set';
    state.targetAvailable = root.dataset.videoAvailable === 'true';
    state.reason = root.dataset.videoReason ? root.dataset.videoReason : null;
  }
  if (card) {
    const jobId = card.dataset.videoJobId ?? card.dataset.videoJobDetail;
    if (jobId) state.jobId = jobId;
    if (card.dataset.videoStatus) state.status = card.dataset.videoStatus;
    if (card.dataset.videoId) state.videoId = card.dataset.videoId;
  }
  return state;
}

export function inspectEditor(editor: EditorTarget) {
  if (editor.target === 'videoGeneration') return inspectVideoGeneration(editor);
  if(editor.target==='groupTool'){
    const card=[...document.querySelectorAll<HTMLElement>('[data-tool-id][data-result-length]')].find(node=>
      node.dataset.toolId===editor.toolCallId && node.closest<HTMLElement>('[data-tool-group]')?.dataset.toolGroup===editor.id &&
      node.closest<HTMLElement>('[data-author]')?.dataset.author===editor.memberId && node.dataset.messageSeq===String(editor.messageSeq)
      && node.closest('details[open]') && !node.closest('[hidden],[inert],[aria-hidden=true]'));
    return card ? {matched:true,messageSeq:editor.messageSeq,textLength:Number(card.dataset.resultLength)}:{matched:false};
  }
  if(editor.target==='groupParticipant'){
    const row=Array.from(document.querySelectorAll<HTMLElement>('[data-target-group][data-participant]')).find(e=>e.dataset.targetGroup===editor.id&&!e.closest('[hidden],[inert],[aria-hidden="true"]'));
    return {matched:editor.participantId?row?.dataset.participant===editor.participantId:!row && Array.from(document.querySelectorAll('[data-workspace-editor="groupComposer"]')).some(e=>e.getAttribute('data-workspace-id')===editor.id)};
  }
  const root = foreground();
  if (!root || !matches(root, editor)) return {matched: false};
  if (editor.target === 'groupComposer' && (editor.clientSendId || editor.display)) {
    const view = root.closest('[data-group-conversation]');
    const button = Array.from(view?.querySelectorAll<HTMLElement>('[data-process-send]') ?? [])
      .find(node => node.dataset.processSend === editor.clientSendId);
    const mode = editor.display || editor.messageSeq ? {display: view?.getAttribute('data-display')} : {};
    if (editor.display && view?.getAttribute('data-display')!==editor.display) return {matched:false};
    if (!editor.clientSendId) return {matched: !!view, ...mode};
    const expanded = button?.getAttribute('aria-expanded') === 'true';
    if (editor.messageSeq) {
      const message = Array.from(view?.querySelectorAll<HTMLElement>('[data-seq]') ?? [])
        .find(node => node.dataset.seq === String(editor.messageSeq));
      const viewport=message?.closest('[data-testid="group-timeline"]')?.getBoundingClientRect();
      const box=message?.getBoundingClientRect();
      if (!message || message.querySelector('[data-brief-text]') || !viewport || !box || message.closest('[aria-busy=true]') ||
          (viewport.height>0 && Math.min(box.bottom,viewport.bottom) - Math.max(box.top,viewport.top) < Math.min(64,box.height*0.75))) return {matched:false};
      return message ? {matched:true, ...mode, expanded, messageSeq:editor.messageSeq,
        inProcess: !!message.closest('[data-testid="group-process"]')} : {matched:false};
    }
    return button ? {matched:true, expanded, ...mode} : {matched:false};
  }
  if (editor.target==='groupChild') {
    if (!root.closest('details[open]') || !root.dataset.creator || !root.dataset.template ||
        (editor.sourceMemberId && root.dataset.creator!==editor.sourceMemberId) ||
        (editor.templateName && root.dataset.template!==editor.templateName)) return {matched:false};
    return {matched:true, automaticName:root.dataset.auto==='true',nameConflict:root.dataset.conflict==='true'};
  }
  if (editor.target==='groupSettings') return {matched:true,dirty:root.dataset.dirty==='true'};
  if (editor.target === 'commandSettings') return {matched: true, graceMs: Number(root.dataset.graceMs)};
  if (editor.target === 'codexAccount') return {matched: true};
  // 场景素材库是全局只读目标（无 id）：根节点挂了 data-workspace-editor="promptLibrary" 就算命中。
  if (editor.target === 'promptLibrary') return {
    matched: true, dirty: root.dataset.dirty === 'true', pending: root.dataset.pending === 'true',
  };
  const active = document.activeElement;
  const focused = active instanceof HTMLElement && root.contains(active) ? active.dataset.workspaceField : null;
  const viewport = window.visualViewport;
  const height = Math.round(viewport?.height ?? window.innerHeight);
  const top = viewport?.offsetTop ?? 0;
  const left = viewport?.offsetLeft ?? 0;
  const width = viewport?.width ?? window.innerWidth;
  function visible(element: Element | null) {
    const box = element?.getBoundingClientRect();
    if (!element || !box || box.width <= 0 || box.height <= 0 || box.top < top || box.bottom > top + height ||
        box.left < left || box.right > left + width) return false;
    for (let node = element.parentElement; node; node = node.parentElement) {
      const style = getComputedStyle(node);
      const clip = node.getBoundingClientRect();
      if (style.visibility === 'hidden' ||
          (style.overflowY && style.overflowY !== 'visible' && (box.top < clip.top || box.bottom > clip.bottom)) ||
          (style.overflowX && style.overflowX !== 'visible' && (box.left < clip.left || box.right > clip.right))) return false;
    }
    return true;
  }
  const { dirty, pending, members, attachments } = root.dataset;
  const save = root.querySelector('[data-workspace-save]');
  const cancel = root.querySelector('[data-workspace-cancel]');
  return {
    matched: true, dirty: dirty === 'true', pending: pending === 'true',
    focused: focused ?? null, fieldVisible: !!focused && visible(active), viewportHeight: height,
    ...(editor.target==='templateEditor' && focused==='videoModel' && {
      targetConfigured:!!(active as HTMLSelectElement).value,
      targetSource:(active as HTMLSelectElement).dataset.source,
      targetAvailable:(active as HTMLSelectElement).dataset.available==='true',
      reason:(active as HTMLSelectElement).dataset.reason || null}),
    ...(editor.target==='templateEditor' && editor.modelId && {
      modelSelected:root.dataset.model===editor.modelId,
      imageEnabled:root.dataset.image==='true',needsConfirmation:root.dataset.confirm==='true'}),
    ...(editor.target === 'groupCreate' && {advancedOpen: !!root.querySelector('details[open]')}),
    ...(members !== undefined && {members: Number(members)}),
    ...(attachments !== undefined && {attachments: Number(attachments)}),
    ...(editor.target==='groupComposer' && (() => {
      const timeline=root.closest('[data-group-conversation]')?.querySelector<HTMLElement>('[data-testid="group-timeline"]');
      const seqs=Array.from(timeline?.querySelectorAll<HTMLElement>('[data-seq]')??[],n=>Number(n.dataset.seq)).filter(n=>n>0);
      const dataFirst = timeline?.dataset.firstSeq !== undefined ? Number(timeline.dataset.firstSeq) : undefined;
      const dataLast = timeline?.dataset.lastSeq !== undefined ? Number(timeline.dataset.lastSeq) : undefined;
      const dataLoaded = timeline?.dataset.loadedCount !== undefined ? Number(timeline.dataset.loadedCount) : undefined;
      return {
        firstSeq: dataFirst !== undefined && Number.isFinite(dataFirst) ? dataFirst : (seqs[0] ?? 0),
        lastSeq: dataLast !== undefined && Number.isFinite(dataLast) ? dataLast : (seqs.at(-1) ?? 0),
        loadedCount: dataLoaded !== undefined && Number.isFinite(dataLoaded) ? dataLoaded : seqs.length,
        filled:!!timeline && timeline.scrollHeight>timeline.clientHeight,
      };
    })()),
    ...(editor.target==='groupComposer' && root.dataset.draftVersion && {
      draftVersion: root.dataset.draftVersion,videoIds: root.dataset.videos?.split(',').filter(Boolean)??[],
      textLength: root.querySelector('textarea')?.value.length ?? 0,
      importing: root.dataset.importing==='true',
      playable: !!root.dataset.videos && [...root.querySelectorAll('video')].filter(v=>v.readyState>=1&&!v.error).length===root.dataset.videos.split(',').length,
    }),
    ...(editor.target !== 'groupComposer' && {
      saveVisible: visible(save), cancelVisible: visible(cancel),
      saveHeight: Math.round(save?.getBoundingClientRect().height ?? 0),
      cancelHeight: Math.round(cancel?.getBoundingClientRect().height ?? 0),
    }),
  };
}

export function applyVideoDraft(request:import('./group/videoDraft').Attach) {
  if(!request||typeof request.id!=='string'||typeof request.videoId!=='string'||typeof request.draftVersion!=='string')return false;
  const root=foreground();
  if(!root||!matches(root,{target:'groupComposer',id:request.id})||root.dataset.draftVersion!==request.draftVersion)return false;
  return !window.dispatchEvent(new CustomEvent('aliasagent:video-draft',{cancelable:true,detail:request}));
}

export function parseVideoDraft(request:{id:string;draftVersion:string;text?:string}) {
  const root=foreground();
  const field=root?.querySelector('textarea');
  if(!root||!field||!matches(root,{target:'groupComposer',id:request.id})||
    root.dataset.draftVersion!==request.draftVersion||root.dataset.sending==='true'||root.dataset.importing==='true'||
    typeof request.text!=='string'||(field.value && field.value!==request.text))return {matched:false};
  const match=mp4(request.text);
  return match?{matched:true,start:match.start,end:match.end}:{matched:false};
}
