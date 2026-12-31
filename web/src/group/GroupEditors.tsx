import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { userErrorMessage } from '../chat/userError';
import type { CoreClient, GroupSummary, GroupWorkspaceReclaimResult, GroupWorkspaceStatus, InstanceOverrides, SharedFragmentRef, TemplateListResult, TemplateSummary } from '../protocol';
import { TemplatesPage } from '../components/TemplatesPage';
import { permissionSummary, suggestName } from '../components/memberChoice';
import { RpcNotSentError } from '../protocol';
import { GroupSharedFragmentsEditor, InstancePromptFields, type InstancePromptDraft } from '../components/PromptLibrary';

const field = 'block w-full rounded-card border border-line bg-bg px-2 py-2';
const secondary = 'rounded-card border border-line px-3 py-2';
const primary = 'rounded-card bg-accent px-3 py-2 text-bg disabled:opacity-50';

export function templateMemberTools(
  summaries: TemplateSummary[] | undefined,
  template: string,
  catalog: string[],
): string[] | undefined {
  const authorized = summaries?.find(item => item.name === template)?.tools;
  return authorized && [...new Set(authorized)].filter(tool => catalog.includes(tool));
}

export function projectMemberToolSubset(
  tools: string[] | undefined,
  subset: string[] | undefined,
): string[] | undefined {
  if (tools === undefined || subset === undefined) return subset;
  return tools.filter(tool => subset.includes(tool));
}

export function MemberToolSubset({ tools, subset, disabled = false, unavailable = false, memberId, onChange }: {
  tools: string[];
  subset: string[] | undefined;
  unavailable?: boolean;
  disabled?: boolean;
  memberId?: string;
  onChange: (subset: string[] | undefined) => void;
}) {
  const selected = projectMemberToolSubset(tools, subset) ?? tools;
  return <>
    <label className="block py-1">
      <input type="checkbox" checked={subset !== undefined} disabled={disabled}
        onChange={e => onChange(e.target.checked ? [...tools] : undefined)} /> 只允许使用指定工具
    </label>
    <p className="text-xs text-muted">
      {unavailable ? '无法读取工具权限' : subset === undefined ? '跟随模板，模板修改后也会更新' :
        selected.length ? '只允许下方勾选的工具' : '不允许使用任何模板工具'}
      {!unavailable && selected.length > 0 && ' · ' + permissionSummary(selected)}
    </p>
    {tools.map(tool => <label key={tool} className="flex items-center gap-1">
      <input type="checkbox" checked={selected.includes(tool)} disabled={disabled}
        data-testid={memberId && `tool-${memberId}-${tool}`}
        onChange={e => onChange(e.target.checked
          ? [...selected, tool]
          : selected.filter(value => value !== tool))} />
      <span>{tool}</span>
    </label>)}
  </>;
}

export function Editor({ title, testId, action, onSave, onClose, children, blocked, invite }: {
  invite?: { client: CoreClient; id: string; dirty: boolean; pending: boolean };
  title: string; testId: string; action: string; onSave: () => Promise<void | false>;
  onClose: () => void; children: ReactNode; blocked?: boolean;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const lock = useRef(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  useEffect(() => {
    const node = dialog.current!;
    if (node.showModal) node.showModal();
    else node.setAttribute('open', ''); // DOM test environments without native dialogs
    node.querySelector<HTMLElement>('[data-initial-focus]')?.focus();
    return () => { if (node.open && node.close) node.close(); };
  }, []);
  useEffect(() => {
    if (import.meta.env.MODE !== 'paired-acceptance' || !invite || invite.dirty || invite.pending) return;
    return invite.client.onPairedAction?.((action, id) => {
      if (action === 'joinMember' && id === invite.id) void submit();
    });
  });
  async function submit() {
    if (lock.current || blocked) return;
    lock.current = true;
    setSaving(true);
    setError('');
    try {
      if (await onSave() !== false && dialog.current) onClose();
    } catch (err) {
      setError(userErrorMessage(err));
    } finally {
      lock.current = false;
      setSaving(false);
    }
  }
  return <dialog ref={dialog} data-testid={testId} aria-label={title} aria-modal="true"
    data-workspace-editor={invite && 'groupInvite'} data-workspace-id={invite?.id}
    data-dirty={invite?.dirty} data-pending={saving || invite?.pending}
    onCancel={e => { e.preventDefault(); if (!lock.current) onClose(); }}
    onKeyDown={e => {
      if (e.key !== 'Escape') return;
      e.stopPropagation();
      if (e.nativeEvent.isComposing) return;
      e.preventDefault();
      if (!lock.current) onClose();
    }}
    className="fixed inset-0 m-auto group-editor-dialog overflow-y-auto rounded-panel border border-line bg-surface p-4 text-sm text-fg backdrop:bg-black/60">
    <h2 className="mb-3 text-base font-semibold">{title}</h2>
    <form onSubmit={e => { e.preventDefault(); void submit(); }}>
      <fieldset className="min-w-0 space-y-3" disabled={saving}>{children}</fieldset>
      {error && <p role="alert" className="mt-3 text-danger">{error}</p>}
      <footer className="mt-4 flex justify-end gap-2">
        <button type="button" data-workspace-cancel disabled={saving} className={secondary} onClick={onClose}>取消</button>
        <button type="submit" data-workspace-save disabled={saving || blocked} data-testid={testId === 'member-add-dialog' ? 'member-add' : 'group-announcement-save'} className={primary}>{action}</button>
      </footer>
    </form>
  </dialog>;
}

export function GroupSettingsDialog({ groupId, dirty, onClose, children }: { groupId:string; dirty:boolean; onClose: () => void; children: ReactNode }) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const node = dialog.current!;
    if (node.showModal) node.showModal();
    else node.setAttribute('open', '');
    return () => { if (node.open && node.close) node.close(); };
  }, []);
  return <dialog ref={dialog} data-testid="group-settings-dialog" data-workspace-editor="groupSettings" data-workspace-id={groupId} data-dirty={dirty} aria-label="群设置" aria-modal="true"
    onCancel={event => { event.preventDefault(); onClose(); }}
    className="fixed inset-0 m-auto group-editor-dialog overflow-y-auto rounded-panel border border-line bg-surface p-4 text-sm text-fg backdrop:bg-black/60">
    <h2 className="mb-3 text-base font-semibold">群设置</h2>
    {children}
    <div className="mt-4 flex justify-end">
      <button type="button" data-testid="group-settings-close" className={secondary} onClick={onClose}>关闭</button>
    </div>
  </dialog>;
}

/**
 * 群设置里的「隔离工作区」区块（change `add-group-workspace-isolation` G1a）。
 *
 * 桌面本机可读取只读分支状态并安全回收隔离工作区（脏树需勾选二次确认才传 `force: true`）；
 * 配对移动端仅展示只读分支/回收状态与「仅电脑端可管理」提示，不渲染回收按钮。
 */
export function GroupWorkspaceSettings({ client, group, remote, onReload }: {
  client: CoreClient;
  group: GroupSummary;
  remote?: boolean;
  onReload?: () => Promise<unknown> | void;
}) {
  const isolation = group.workspaceIsolation ?? null;
  const [status, setStatus] = useState<GroupWorkspaceStatus | null>(null);
  const [loading, setLoading] = useState(false);
  const [reclaiming, setReclaiming] = useState(false);
  const [error, setError] = useState('');
  const [archiveGroup, setArchiveGroup] = useState(false);
  const [deleteBranch, setDeleteBranch] = useState(false);
  const [forceConfirm, setForceConfirm] = useState(false);
  const [result, setResult] = useState<GroupWorkspaceReclaimResult | null>(null);
  if (!isolation) return null;
  const reclaimed = isolation.state === 'reclaimed';
  const active = isolation.state === 'active';
  const dirty = status?.dirty === true;
  const loadStatus = async () => {
    if (loading) return;
    setLoading(true);
    setError('');
    try {
      const next = await client.request<GroupWorkspaceStatus>('group.workspace.status', { groupId: group.id });
      setStatus(next);
      if (!next.dirty) setForceConfirm(false);
    } catch (failure) {
      setError('读取分支状态失败：' + userErrorMessage(failure));
    } finally {
      setLoading(false);
    }
  };
  const reclaim = async () => {
    if (remote || reclaiming || !active) return;
    if (dirty && !forceConfirm) return;
    setReclaiming(true);
    setError('');
    try {
      const next = await client.request<GroupWorkspaceReclaimResult>('group.workspace.reclaim', {
        groupId: group.id,
        force: dirty && forceConfirm,
        deleteBranch,
        archiveGroup,
      });
      setResult(next);
      setForceConfirm(false);
      try {
        await onReload?.();
      } catch (reloadFailure) {
        setError('工作区已回收，但刷新群数据失败：' + userErrorMessage(reloadFailure));
      }
    } catch (failure) {
      setError('回收工作区失败：' + userErrorMessage(failure));
    } finally {
      setReclaiming(false);
    }
  };
  return <section data-testid="group-workspace-isolation" data-state={isolation.state}
    className="mt-3 space-y-2 rounded-panel border border-line bg-surface p-3">
    <h3 className="text-sm font-semibold">隔离工作区</h3>
    <p className="text-xs text-muted" data-testid="workspace-isolation-summary">
      {reclaimed
        ? '工作区已回收（只读历史）'
        : isolation.branch
          ? `隔离分支 · ${isolation.branch}`
          : '隔离工作区（活跃）'}
    </p>
    <button type="button" data-testid="workspace-status-refresh" className={secondary}
      disabled={loading} onClick={() => void loadStatus()}>
      {loading ? '正在读取分支状态…' : '查看分支状态'}
    </button>
    {status && <div data-testid="workspace-status" className="space-y-1 rounded-card border border-line bg-bg p-2 text-xs">
      <p>当前分支：{status.currentBranch ?? status.branch ?? '（未知）'}{status.exists ? '' : ' · 工作区目录已不存在'}</p>
      <p>领先 {status.ahead} 个提交 · 落后 {status.behind} 个提交</p>
      {status.branchDiffStat && <pre data-testid="workspace-branch-diff" className="whitespace-pre-wrap text-muted">{status.branchDiffStat}</pre>}
      <p data-testid="workspace-dirty-summary">未提交改动：{status.dirtyCount} 个文件{status.dirty ? '（存在未提交或未跟踪改动）' : '（工作树干净）'}</p>
      {status.dirtyFiles.length > 0 && <ul data-testid="workspace-dirty-files" className="space-y-1 text-warn">
        {status.dirtyFiles.map(file => <li key={file} className="truncate" title={file}>{file}</li>)}
      </ul>}
    </div>}
    {remote
      ? <p className="text-xs text-muted" data-testid="workspace-isolation-remote">移动端仅只读查看分支与回收状态，仅电脑端可管理。</p>
      : active
        ? <div className="space-y-2 border-t border-line pt-2" data-testid="workspace-reclaim-controls">
          <label className="flex flex-wrap items-center gap-2 text-xs text-muted">
            <input type="checkbox" data-testid="workspace-reclaim-archive" checked={archiveGroup}
              disabled={reclaiming} onChange={event => setArchiveGroup(event.target.checked)} />
            同时归档此群（保留聊天与历史）
          </label>
          <label className="flex flex-wrap items-center gap-2 text-xs text-muted">
            <input type="checkbox" data-testid="workspace-reclaim-delete-branch" checked={deleteBranch}
              disabled={reclaiming} onChange={event => setDeleteBranch(event.target.checked)} />
            删除已合并分支
          </label>
          {status?.dirty && <div data-testid="workspace-dirty-warning" className="space-y-1 rounded-card border border-warn/40 bg-warn/10 px-2 py-1 text-xs text-warn">
            <p>存在 {status.dirtyCount} 个未提交改动，回收会永久丢弃这些改动。请先提交或清理；如确需放弃，请勾选下方确认。</p>
            <label className="flex flex-wrap items-center gap-2">
              <input type="checkbox" data-testid="workspace-force-confirm" checked={forceConfirm}
                disabled={reclaiming} onChange={event => setForceConfirm(event.target.checked)} />
              确认放弃未提交改动并强制回收
            </label>
          </div>}
          <button type="button" data-testid="workspace-reclaim" className={secondary + ' text-danger'}
            disabled={reclaiming || (dirty && !forceConfirm)} onClick={() => void reclaim()}>
            {reclaiming ? '正在回收工作区…' : '安全回收工作区'}
          </button>
          <p className="text-xs text-muted">回收后移除工作区目录，聊天记录与历史完整保留；该群变为只读，可重新绑定工作目录恢复写入。</p>
        </div>
        : <p className="text-xs text-muted" data-testid="workspace-isolation-reclaimed-note">工作区已回收，当前仅保留只读历史；如需继续，请在工作目录点击「切换」重新绑定可用目录。</p>}
    {result && <div data-testid="workspace-reclaim-result" className="space-y-1 text-xs text-muted">
      <p>{result.alreadyReclaimed ? '工作区此前已回收。' : '工作区已回收，聊天与历史完整保留。'}{result.archived ? ' 群已同时归档。' : ''}{result.branchDeleted ? ' 已删除分支。' : ''}</p>
      {result.branchDeleteWarning && <p role="status" data-testid="workspace-branch-warning" className="text-warn">{result.branchDeleteWarning}</p>}
    </div>}
    {error && <p role="alert" data-testid="workspace-isolation-error" className="text-danger">{error}</p>}
  </section>;
}

/**
 * 群设置里的「群共享片段」气泡组装区与「自动加载工作区规则」开关。
 *
 * 写入走 `group.update` 的 `sharedFragments`（省略保留 / `[]` 清空）与
 * `loadWorkspaceInstructions`；已归档群全部控件 `disabled`，本地草稿变化上报 dirty。
 */
export function GroupAssemblySettings({ client, groupId, fragments: initial, loadWorkspace, disabled, onDirtyChange, onSaved }: {
  client: CoreClient;
  groupId: string;
  fragments: SharedFragmentRef[];
  loadWorkspace: boolean;
  disabled?: boolean;
  onDirtyChange?: (dirty: boolean) => void;
  onSaved?: () => Promise<unknown> | void;
}) {
  const [fragments, setFragments] = useState<SharedFragmentRef[]>(initial);
  const [workspace, setWorkspace] = useState(loadWorkspace);
  const [baseline, setBaseline] = useState({ fragments: initial, workspace: loadWorkspace });
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const dirty = JSON.stringify(fragments) !== JSON.stringify(baseline.fragments) || workspace !== baseline.workspace;
  // 上游传的是 setState（引用稳定），加上依赖不会循环；同值上报由 React 自己去重。
  useEffect(() => { onDirtyChange?.(dirty); }, [dirty, onDirtyChange]);
  const save = async () => {
    if (disabled || busy || !dirty) return;
    setBusy(true);
    setError('');
    try {
      await client.request('group.update', {
        groupId,
        sharedFragments: fragments.map(({ sceneId, id, revision }) => ({ sceneId, id, revision })),
        loadWorkspaceInstructions: workspace,
      });
      setBaseline({ fragments, workspace });
      await onSaved?.();
    } catch (failure) {
      setError(userErrorMessage(failure));
    } finally {
      setBusy(false);
    }
  };
  return <section className="mt-3 space-y-2 rounded-panel border border-line bg-surface p-3" data-testid="group-assembly-settings">
    <h3 className="text-sm font-semibold">群共享片段与工作区规则</h3>
    <label className="flex flex-wrap items-center gap-2 text-xs text-muted">
      <input type="checkbox" data-testid="group-workspace-rules" checked={workspace}
        disabled={disabled || busy} onChange={(e) => setWorkspace(e.target.checked)} />
      自动加载工作区规则（AGENTS.md / CLAUDE.md）
    </label>
    <p className="text-xs text-muted">按 L0 全局规则 → L1 工作区规则 → L2 群共享片段 → L3 模板与公告 → L4 运行时协议注入；外部执行器（Codex/Antigravity）由自己的发现机制加载工作区规则，不重复写入。</p>
    <GroupSharedFragmentsEditor client={client} value={fragments} onChange={setFragments} disabled={disabled || busy} />
    {error && <p role="alert" className="text-danger">{error}</p>}
    <div className="flex flex-wrap items-center gap-2">
      <button type="button" data-testid="group-assembly-save" className={secondary}
        disabled={disabled || busy || !dirty} onClick={() => void save()}>保存片段与规则</button>
      {dirty && <span className="text-xs text-warn">有未保存的改动</span>}
    </div>
  </section>;
}

export function AnnouncementEditor({ value, onSave, onClose }: {
  value: string; onSave: (value: string) => Promise<void>; onClose: () => void;
}) {
  const [draft, setDraft] = useState(value);
  return <Editor title="群公告" testId="group-announcement-dialog" action="保存" onSave={() => onSave(draft)} onClose={onClose}>
    <label className="block">公告内容<textarea data-testid="group-announcement-input" data-initial-focus
      value={draft} onChange={e => setDraft(e.target.value)} rows={7} className={field} /></label>
    <p className="text-xs text-muted">所有成员从下一次模型调用起使用新公告。留空保存可清空公告。</p>
  </Editor>;
}

export function AddMemberDialog({ client, groupId, commonNotes, templates: suppliedNames, summaries: suppliedSummaries, toolNames: suppliedTools, onSaved, onClose, existingNames, memberIds, offline, onTemplatesChanged }: {
  client: CoreClient; groupId: string; commonNotes?: string | null; templates: string[]; summaries?: TemplateSummary[];
  existingNames: string[]; memberIds: string[]; offline: boolean; onTemplatesChanged?: () => void;
  toolNames: string[]; onSaved: () => void | Promise<void>; onClose: () => void;
}) {
  const [snapshot, setSnapshot] = useState<TemplateListResult>();
  const summaries = snapshot?.templates ?? suppliedSummaries;
  const templates = snapshot?.templates.map(t => t.name) ?? suppliedNames;
  const toolNames = snapshot?.tools ?? suppliedTools;
  const before = useRef<Set<string>>(new Set());
  const [needsRefresh, setNeedsRefresh] = useState(offline);
  const [template, setTemplate] = useState(templates[0] ?? '');
  const [name, setName] = useState(() => suggestName(template,existingNames));
  const [creating, setCreating] = useState(false);
  const [unknown, setUnknown] = useState(false);
  const [checking, setChecking] = useState(false);
  const [checkStatus, setCheckStatus] = useState('');
  const rosterRequest = useRef<symbol | null>(null);
  const active = useRef(true);
  useLayoutEffect(() => {
    active.current = true;
    return () => { active.current = false; };
  }, []);
  useLayoutEffect(() => {
    setChecking(false);
    if (offline) setNeedsRefresh(true);
    else if (needsRefresh) void checkRoster();
    return () => { rosterRequest.current = null; };
  }, [client, groupId, offline]);
  async function checkRoster() {
    if (rosterRequest.current || offline) return;
    const request = Symbol();
    rosterRequest.current = request;
    setChecking(true);
    setCheckStatus('');
    try {
      const {groups} = await client.request<{groups:GroupSummary[]}>('group.list');
      if (rosterRequest.current !== request) return;
      const found = groups.find(item => item.id === groupId);
      if (!found) throw new Error('无法读取原群，请稍后重试。');
      const existing = found.members.find(m => m.removedAt === null && m.name === name.trim());
      if (unknown && existing) {
        onSaved();
        if (before.current.has(existing.id)) {
          setCheckStatus('这个名字在提交前已存在，请核对原群成员。');
          return;
        }
        setCheckStatus(existing.template === template
          ? '群里已有「' + existing.name + '」 · ' + existing.template + '，请关闭后核对，无需重复加入。'
          : '群里有同名成员「' + existing.name + '」，使用了不同的模板「' + existing.template + '」。请先核对，未重复提交。');
      } else {
        if (found.members.some(m => m.removedAt === null) && !found.ownerMemberId) {
          throw new Error('群主已变更，请先核对群主。');
        }
        const current = await client.request<TemplateListResult>('template.list');
        if (rosterRequest.current !== request) return;
        const refreshed = current.templates.find(t => t.name === template);
        setSnapshot(current);
        setNeedsRefresh(false);
        setUnknown(false);
        if (!refreshed) setCheckStatus('原模板已不可用，请重新选择。');
        else if (JSON.stringify(refreshed.tools) !== JSON.stringify(selected?.tools))
          setCheckStatus('模板工具已变化，请核对权限后再加入。');
        else setCheckStatus(unknown ? '最新名单暂无该成员，确认后可手动重试。' : '已恢复连接，请确认后加入。');
      }
    } catch (e) {
      if (rosterRequest.current === request) setCheckStatus('核对失败，请重试。' + userErrorMessage(e));
    } finally {
      if (rosterRequest.current === request) {
        rosterRequest.current = null;
        setChecking(false);
      }
    }
  }
  const changeTemplate = (value:string) => {
    setCheckStatus('');
    setTemplate(value);
    if (!named) setName(suggestName(value,existingNames));
    setDraft(({ promptComposition: _, ...rest }) => rest);
  };
  const [named, setNamed] = useState(false);
  const [expanded, setExpanded] = useState(false);
  const [draft, setDraft] = useState<InstancePromptDraft>({});
  const [subset, setSubset] = useState<string[] | undefined>();
  // 可选群内同伴协作备注覆盖（`overrides.peerNotes`）；留空不提交，沿用模板值。
  const [peerNotes, setPeerNotes] = useState('');
  const initial = useRef({template, name});
  const submitted = useRef(false);
  // The default name follows the latest roster while the user has not typed a
  // name and the add has not been submitted yet: consecutive quick adds then get
  // a de-duplicated suggestion instead of colliding with a stale one. Syncing
  // initial.current.name keeps an untouched default from counting as dirty.
  const suggested = suggestName(template, existingNames);
  useEffect(() => {
    if (named || submitted.current || name === suggested) return;
    setName(suggested);
    initial.current.name = suggested;
  }, [suggested, named]);
  const selected = summaries?.find(item => item.name === template);
  const tools = templateMemberTools(summaries, template, toolNames);
  const projected = projectMemberToolSubset(tools, subset);
  async function add(): Promise<void | false> {
    setCheckStatus('');
    if (!template) throw new Error('请选择 Agent 模板');
    if (!name.trim()) throw new Error('请输入成员显示名');
    if (tools === undefined && subset !== undefined) throw new Error('无法读取目标模板的工具清单，请刷新后重试');
    const overrides: InstanceOverrides = {};
    if (draft.systemPromptAppend) overrides.systemPromptAppend = draft.systemPromptAppend;
    if (projected !== undefined) overrides.toolsSubset = projected;
    if (peerNotes.trim()) overrides.peerNotes = peerNotes.trim();
    try {
      before.current = new Set(memberIds);
      await client.request('group.member.add', {
        groupId, name: name.trim(), templateName: template,
        ...(draft.promptComposition !== undefined && { promptComposition: draft.promptComposition }),
        ...(draft.privateNotes !== undefined && { privateNotes: draft.privateNotes }),
        ...(Object.keys(overrides).length > 0 && { overrides }),
      });
    } catch (err) {
      if (!active.current) return false;
      if (err instanceof RpcNotSentError) {
        setCheckStatus('未发送，连接恢复后可以继续。');
        return false;
      }
      if (err instanceof Error && /^\[-?\d+\]/.test(err.message)) throw err;
      setUnknown(true);
      return false;
    }
    // The member is in: freeze the suggestion (no flicker while the roster
    // refreshes) and wait for the refresh before the dialog closes.
    submitted.current = true;
    if (active.current) await onSaved();
  }
  if (creating) return <dialog open className="group-editor-dialog fixed inset-0 z-50 m-auto h-group-create w-group-create bg-bg text-fg">
    <TemplatesPage client={client} onChanged={() => onTemplatesChanged?.()} onClose={() => setCreating(false)}
      onCreated={name => { setSnapshot(undefined); changeTemplate(name); setCreating(false); }} />
  </dialog>;
  return <Editor title="添加成员" action="加入" testId="member-add-dialog" onSave={add} onClose={onClose}
    invite={{client, id: groupId, pending: unknown || checking || needsRefresh,
      dirty: template !== initial.current.template || name !== initial.current.name || subset !== undefined || !!Object.keys(draft).length || peerNotes !== ''}}
    blocked={offline || checking || needsRefresh || unknown || !templates.includes(template)}>
    {offline && <p role="status">已断线，保留当前选择。恢复后再加入。</p>}
    {(unknown || (needsRefresh && !offline)) && <button type="button" disabled={checking || offline} className={secondary} onClick={() => void checkRoster()}>
      {checking ? '正在核对…' : '核对名单'}
    </button>}
    {checkStatus ? <p role="status">{checkStatus}</p> :
      unknown && !checking && <p role="status">加入结果未确认，请先核对本群成员名单。</p>}
    {!templates.includes(template) && <button type="button" className={secondary} disabled={offline || checking} onClick={() => void checkRoster()}>刷新模板</button>}
    <fieldset className="min-w-0 space-y-2" disabled={unknown || checking}>
    <label className="block">Agent 模板<select data-initial-focus data-workspace-field="template" data-testid="member-template-select" className={field} value={template}
      onChange={e => changeTemplate(e.target.value)}>
      {!templates.includes(template) && <option value={template} disabled>请重新选择模板</option>}
      {templates.map(value => <option key={value}>{value}</option>)}</select></label>
    <button type="button" disabled={offline} className={secondary} onClick={() => setCreating(true)}>新增模板</button>
    <p className="text-xs text-muted">{selected?.model} · {permissionSummary(projected ?? tools)}。新成员看不到加入前的聊天，可见群公告和共享工作目录。</p>
    <details><summary className="cursor-pointer">{name} · 改名</summary>
    <label className="block">显示名<input data-workspace-field="name" data-testid="member-name-input" value={name} className={field}
      onFocus={e => e.target.select()} onChange={e => { setName(e.target.value); setNamed(true); }} /></label></details>
    <button type="button" aria-expanded={expanded} className={secondary} onClick={() => setExpanded(!expanded)}>
      {expanded ? '收起成员提示词' : '配置成员提示词'}
    </button>
    {expanded && <InstancePromptFields key={template} client={client} groupId={groupId} groupCommonNotes={commonNotes}
      template={selected} tools={projected} draft={draft} onChange={setDraft} />}
    {((tools?.length ?? 0) > 0 || subset !== undefined) && <details><summary>配置成员工具</summary>
      <MemberToolSubset tools={tools ?? []} subset={subset} disabled={tools === undefined} unavailable={tools === undefined} onChange={setSubset} />
    </details>}
    <details><summary>配置群内同伴协作备注（可选）</summary>
      <label className="block">同伴协作备注覆盖（仅同群其他成员可见）
        <textarea data-testid="member-add-peer-notes" value={peerNotes} rows={2}
          placeholder="留空沿用模板设置；填写则在当前群内覆盖" className={field}
          onChange={e => setPeerNotes(e.target.value)} /></label>
    </details>
    </fieldset>
  </Editor>;
}
