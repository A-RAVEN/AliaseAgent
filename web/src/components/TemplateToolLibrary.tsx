import { useState } from 'react';

import type { TemplateToolGroup } from '../protocol';

interface TemplateToolLibraryProps {
  groups: TemplateToolGroup[];
  selected: string[];
  codex: boolean;
  runtime?: string;
  onChange: (tools: string[]) => void;
}

export function TemplateToolLibrary({ groups, selected, codex, runtime = 'Codex', onChange }: TemplateToolLibraryProps) {
  const [search, setSearch] = useState('');
  const [collapsed, setCollapsed] = useState<string[]>([]);
  const query = search.trim().toLowerCase();
  const selection = new Set(selected);
  const available = new Set(groups.flatMap((group) => group.tools.map((tool) => tool.name)));
  const unavailable = [...selection].filter((name) => !available.has(name));
  const visible = groups.map((group) => ({
    ...group,
    matches: group.tools.filter(({ name, summary }) =>
      name.toLowerCase().includes(query) || summary.toLowerCase().includes(query)),
  })).filter((group) => group.matches.length > 0);

  const lastTool = visible.flatMap(group => collapsed.includes(group.id) ? [] : group.matches)
    .filter(tool => codex || tool.name !== 'load_skill').at(-1);

  function choose(names: string[], checked: boolean) {
    const next = new Set(selected);
    for (const name of names) {
      if (!codex && name === 'load_skill') continue;
      if (checked) next.add(name);
      else next.delete(name);
    }
    onChange([...next]);
  }

  return (
    <fieldset data-testid="template-form-tools" className="col-span-full min-w-0 space-y-2 text-sm">
      <legend className="font-semibold">
        {codex ? `提供给 ${runtime} 的 AliasAgent 工具` : 'AliasAgent 工具库'}
      </legend>
      <p className="text-xs text-muted">
        {codex
          ? `勾选的工具通过 MCP 桥提供给 ${runtime}，可按需勾选或取消。群聊中 ${runtime} 在只读沙箱运行，认领工作后才能经 AliasAgent 工具桥修改文件与执行命令；${runtime} 自带的工具由外部运行时提供。`
          : '网关自动提供 load_skill · 必带工具'}
      </p>
      <div className="flex flex-wrap items-center gap-2">
        <input
          type="search"
          data-workspace-field="toolSearch"
          aria-label="搜索工具名称或用途"
          placeholder="搜索工具名称或用途"
          value={search}
          onChange={(event) => {
            setSearch(event.target.value);
            if (event.target.value.trim()) setCollapsed([]);
          }}
          className="h-8 rounded-card border border-line bg-surface px-2"
        />
        <span className="text-xs text-muted">已选 {selection.size} 项</span>
        <button
          type="button"
          disabled={selection.size === 0}
          onClick={() => onChange([])}
          className="rounded-card border border-line px-2 py-1 text-xs disabled:opacity-40"
        >
          清空所有选择
        </button>
      </div>
      {query && <p className="text-xs text-muted">搜索时，各组批量勾选仅调整匹配的工具。</p>}
      {visible.length === 0 && <p className="text-xs text-muted">{query ? '没有匹配的工具' : '当前没有可选工具'}</p>}
      {visible.map(({ id, label, tools, matches }) => {
        const expanded = !collapsed.includes(id);
        const totalSelected = tools.filter(({ name }) => selection.has(name)).length;
        const matchingSelected = matches.filter(({ name }) => selection.has(name)).length;
        return (
          <div key={id} className="rounded-card border border-line bg-surface">
            <div className="flex flex-wrap items-center gap-3 px-2 py-1">
              <button
                type="button"
                aria-expanded={expanded}
                onClick={() => setCollapsed((previous) => expanded
                  ? [...previous, id]
                  : previous.filter((value) => value !== id))}
                className="font-medium"
              >
                <span aria-hidden="true">{expanded ? '▾' : '▸'} </span>
                {label}（{totalSelected}/{tools.length}）
              </button>
              <label className="flex items-center gap-1 text-xs text-muted">
                <input
                  type="checkbox"
                  aria-label={query ? `${label}，选择匹配项` : `${label}，选择整组`}
                  ref={(input) => {
                    if (input) input.indeterminate = matchingSelected > 0 && matchingSelected < matches.length;
                  }}
                  checked={matchingSelected === matches.length}
                  onChange={(event) => choose(matches.map(({ name }) => name), event.target.checked)}
                />
                {query ? '选择匹配项' : '选择整组'}
              </label>
            </div>
            {expanded && (
              <div className="space-y-1 border-t border-line px-2 py-1">
                {matches.map(({ name, summary }) => (
                  <label key={name} className="flex items-center gap-2 text-xs">
                    <input
                      type="checkbox"
                      data-testid={`template-tool-${name}`}
                      data-workspace-field={name === lastTool?.name ? 'lastTool' : undefined}
                      checked={(!codex && name === 'load_skill') || selection.has(name)}
                      disabled={!codex && name === 'load_skill'}
                      onChange={(event) => choose([name], event.target.checked)}
                    />
                    <span className="font-mono">{name}</span>
                    {summary && <span className="text-muted">{summary}</span>}
                  </label>
                ))}
              </div>
            )}
          </div>
        );
      })}
      {unavailable.length > 0 && (
        <div className="space-y-1 rounded-card border border-line px-2 py-1">
          <p className="text-xs text-danger">以下已选工具当前不可用。移除后可保存。</p>
          {unavailable.map((name) => (
            <div key={name} className="flex items-center gap-2 text-xs">
              <code>{name}</code>
              <button type="button" aria-label={`移除 ${name}`} onClick={() => choose([name], false)}>
                移除
              </button>
            </div>
          ))}
        </div>
      )}
    </fieldset>
  );
}
