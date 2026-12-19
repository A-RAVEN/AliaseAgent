// 相邻工具的「执行过程」入口。
//
// 默认收起为一行（24px）：运行中露出当前动作与调用数，完成后露出总数与失败数；
// 展开后逐项列出组内工具（名称 / 状态 / 输入摘要 / 详情）。展开状态由
// `MessageList` 持有，虚拟滚动卸载及上翻分页时保留。
import { ChevronDown, ChevronRight } from 'lucide-react';

import type { ToolCardModel } from '../chat/model';
import type { BrowserScreenshotParams } from '../browser/panel';
import { effectiveToolStatus, unwrapMcpResult } from '../chat/toolResult';
import { GeneratedToolImage } from './GeneratedImage';
import { ToolCard, type ReadToolImage } from './ToolCard';

/** 运行中优先报“仍在执行”的那一个；工具都结束后报“正在生成答复”。 */
function currentTool(tools: ToolCardModel[]): ToolCardModel | null {
  for (let index = tools.length - 1; index >= 0; index -= 1) {
    if (tools[index].status === 'executing') return tools[index];
  }
  return null;
}

export interface ToolTurnGroupProps {
  turnKey: string;
  tools: ToolCardModel[];
  running: boolean;
  expanded: boolean;
  onToggle: () => void;
  /** 单项展开状态（键 = `${turnKey}:${tool.id}`）。 */
  expandedTools: Record<string, boolean>;
  onToggleTool: (key: string) => void;
  readToolImage?: ReadToolImage;
  onViewBrowserPage?: (params: BrowserScreenshotParams) => void;
}

export function ToolTurnGroup({
  turnKey,
  tools,
  running,
  expanded,
  onToggle,
  expandedTools,
  onToggleTool,
  readToolImage,
  onViewBrowserPage,
}: ToolTurnGroupProps) {
  // 失败判定与单卡共用同一份终态（`effectiveToolStatus`）：命令的非零退出 /
  // 超时 / 无标记失败、MCP isError 都算失败；执行中不提前计入。
  const failed = tools.filter((tool) => effectiveToolStatus(tool) === 'error').length;
  const active = currentTool(tools);
  const images = tools.flatMap(tool => {
    if (!tool.sessionId || !tool.result || effectiveToolStatus(tool) !== 'done'
        || !['generate_image', 'mcp:aliasagent/generate_image', 'imageGeneration'].includes(tool.toolName)) return [];
    try {
      const { attachment_id: id } = JSON.parse(unwrapMcpResult(tool.result).text);
      return typeof id === 'string' ? [<GeneratedToolImage key={tool.id} id={id}
        scope={{ sessionId: tool.sessionId, memberId: tool.memberId }} />] : [];
    } catch { return []; }
  });
  const headline = running
    ? active === null
      ? '正在生成答复'
      : `正在执行：${active.toolName}`
    : '执行过程';

  return (
    <div
      data-testid="tool-group"
      data-turn-key={turnKey}
      data-count={tools.length}
      data-failed={failed}
      data-running={running ? 'true' : 'false'}
      data-expanded={expanded ? 'true' : 'false'}
    >
      <button
        type="button"
        data-testid="tool-group-toggle"
        aria-expanded={expanded}
        onClick={onToggle}
        className={
          expanded
            ? 'flex w-full items-center gap-2 rounded-card bg-surface-2 px-2 py-1 text-left'
            : 'flex h-6 w-full items-center gap-2 overflow-hidden rounded-card px-2 text-left hover:bg-surface-2'
        }
      >
        {expanded ? (
          <ChevronDown size={12} className="shrink-0 text-muted" aria-hidden="true" />
        ) : (
          <ChevronRight size={12} className="shrink-0 text-muted" aria-hidden="true" />
        )}
        <span className="shrink-0 text-sm font-semibold text-fg">{headline}</span>
        <span data-testid="tool-group-count" className="shrink-0 text-sm text-muted">
          {tools.length} 次调用
        </span>
        {failed > 0 && (
          <span data-testid="tool-group-failures" className="shrink-0 text-sm text-muted">
            · {failed} 次未成功
          </span>
        )}
      </button>
      {expanded && (
        <div
          data-testid="tool-group-details"
          className="mt-1 space-y-1 rounded-card border border-line/60 bg-surface px-1 py-1"
        >
          {tools.map((tool) => {
            const key = `${turnKey}:${tool.id}`;
            return (
              <ToolCard
                key={tool.id}
                tool={tool}
                expanded={expandedTools[key] === true}
                onToggle={() => onToggleTool(key)}
                readToolImage={readToolImage}
                onViewBrowserPage={onViewBrowserPage}
              />
            );
          })}
        </div>
      )}
      {images}
    </div>
  );
}
