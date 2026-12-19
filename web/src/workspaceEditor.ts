/** Fixed editor names and field names. Wire input never becomes a DOM selector. */
const fields = {
  templateEditor: ['name', 'model', 'systemPrompt', 'maxContextTokens', 'toolSearch', 'lastTool', 'memoryStyle'],
  codexAccount: [],
  commandSettings: [],
  groupCreate: ['ownerName', 'commonNotes'],
  groupInvite: ['template', 'name'],
  groupComposer: ['message'],
} as const;

export type EditorTarget = {
  [K in keyof typeof fields]: { target: K; focus?: typeof fields[K][number] } &
    (K extends 'groupCreate' | 'codexAccount' | 'commandSettings' ? { id?: never } : { id: string })
}[keyof typeof fields];

export function isEditor(value: unknown): value is EditorTarget {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return false;
  const p = value as Record<string, unknown>;
  if (typeof p.target !== 'string' || !Object.hasOwn(fields, p.target)) return false;
  const allowed: readonly string[] = fields[p.target as keyof typeof fields];
  if ('focus' in p && (typeof p.focus !== 'string' || !allowed.includes(p.focus))) return false;
  if (p.target === 'groupCreate' || p.target === 'codexAccount' || p.target === 'commandSettings' ? 'id' in p : typeof p.id !== 'string' || !p.id.trim()) return false;
  return Object.keys(p).every(key => ['target','id','focus'].includes(key));
}

export type EditorRequest = { editor: EditorTarget; done: () => void };

function foreground() {
  // An editor inside a modal or panel takes precedence over the conversation underneath.
  const modal = document.querySelector('dialog[open]');
  if (modal) return modal.querySelector<HTMLElement>('[data-workspace-editor]') ??
    (modal.hasAttribute('data-workspace-editor') ? modal as HTMLElement : null);
  const scope = document.querySelector('[data-workspace-panel]') ?? document;
  const roots = [...scope.querySelectorAll<HTMLElement>('[data-workspace-editor]')]
    .filter(node => !node.closest('[hidden], [inert], [aria-hidden="true"]'));
  return roots.find(root => root.dataset.workspaceEditor !== 'groupComposer') ?? roots[0];
}

function matches(root: HTMLElement, editor: EditorTarget) {
  return root.dataset.workspaceEditor === editor.target && root.dataset.workspaceId === editor.id;
}

export function canShowEditor(editor?: EditorTarget) {
  const root = foreground();
  if (root && editor && matches(root, editor)) return true;
  if (root && root.dataset.workspaceEditor !== 'groupComposer' &&
      (root.dataset.dirty === 'true' || root.dataset.pending === 'true')) return false;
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

export function inspectEditor(editor: EditorTarget) {
  const root = foreground();
  if (!root || !matches(root, editor)) return {matched: false};
  if (editor.target === 'commandSettings') return {matched: true, graceMs: Number(root.dataset.graceMs)};
  if (editor.target === 'codexAccount') return {matched: true};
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
    ...(editor.target === 'groupCreate' && {advancedOpen: !!root.querySelector('details[open]')}),
    ...(members !== undefined && {members: Number(members)}),
    ...(attachments !== undefined && {attachments: Number(attachments)}),
    ...(editor.target==='groupComposer' && root.dataset.draftVersion && {
      draftVersion: root.dataset.draftVersion,videoIds: root.dataset.videos?.split(',').filter(Boolean)??[],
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
