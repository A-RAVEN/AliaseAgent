# Design: 群成员实时活动归属与清晰可见的工作状态指示

## Context

当前 `App.tsx` 已经把实时活动全集传入 `GroupView`：
- `streamingMembers: string[]`（流式输出成员）
- `memberPhases: Record<string, string>`（成员细粒度阶段，如「正在启动外部执行器…」「思考中」）
- `runningSteps: RunningStep[]`（活跃模型执行步）
- `backgroundJobs: BackgroundJob[]`（在途后台命令与后台视频作业）
- `chain: GroupChainSnapshot | null`（含 `status`、`runningMemberIds`、`runningSteps`、`backgroundJobs`）
- `group: GroupSummary`（含 `busy`、`parallelEnabled`、`runningMemberId`、`runningMemberIds`）

但 `GroupView.tsx` 与 `cards.ts` 只消费了其中一部分，并且视觉实现存在两处核心失配：
1. **归属断层**：`memberRunState()`、顶部 `reactionText` 与成员视图状态均忽略了 `backgroundJobs`、`runningSteps` 和活跃 `chain.runningMemberIds`，且顶栏仅在 `chainRunning` 时显示（群重载失败清掉 `busy`/`chain` 但保留 `backgroundJobs`/`runningSteps` 时顶栏彻底消失），导致成员在跑后台命令时全员显空闲、顶栏仅显示笼统的「正在处理…」或不渲染。
2. **视觉不可辨**：成员卡仅渲染 `h-2 w-2 bg-ok animate-pulse` 绿点，把真正可读的阶段文案放进了 `className="sr-only"`；侧栏 `SessionList` 也仅渲染 `h-2 w-2 animate-pulse`。

## Goals / Non-Goals

- **Goals**:
  1. 在不改动 Rust RPC/协议的前提下，让群内任一正在执行模型步或后台作业的成员，在**成员卡**、**成员视图**与**群顶栏**都有准确、即时的归属展示。
  2. 彻底替换 8px 呼吸灯与隐藏 `sr-only` 状态文案，用**等高常驻状态槽位 + 高亮卡片态 + 清晰旋转指示器 + 肉眼直接可见的状态胶囊**表达工作状态，一眼区分谁在工作、在干什么，同时保持成员卡行高完全稳定。
  3. 严格遵守 `web/src/tokens.test.ts` 的设计令牌守卫（禁止 Tailwind 任意值，间距仅用 `0/1/2/3/4/6/8/12/16`、字号仅用五档字阶），保持全部既有 `data-testid`、`data-state`、无障碍属性、桌面 36px / 触控 48px 侧栏行高、手机端 20px 顶栏次行高度及 `prefers-reduced-motion` 兼容。
- **Non-Goals**:
  - 不修改 Rust 核心调度器、SQLite 表结构或 `group.list`/`group.chain` 协议格式。
  - 不修改 `GroupProcessRow` 里已有的后台作业详情行与仅桌面「停止命令」按钮交互，也不改变「停止本轮」按钮的 `cancelEnabled` 判定逻辑。

## Decisions

### Decision 1: 全部状态判定与文案拼装收口到纯函数 `web/src/group/cards.ts`

遵循本仓「所有判定逻辑写入 `cards.ts`，组件只消费、不把判定写进 JSX」的规范：

1. **扩展 `memberRunState(args)`（向后兼容既有签名）**：
   - 新增可选字段：
     - `runningStepMemberIds?: string[]`
     - `backgroundJobMemberIds?: string[]`
     - `chainRunningMemberIds?: string[]`（调用方仅在 `chain?.status === 'running' || chain?.status === 'queued'` 时传入，防止终态残带旧字段产生假运行态）
   - 判定顺序：
     1. 命中 `streamingMembers`、`runningStepMemberIds`、`backgroundJobMemberIds`、`chainRunningMemberIds` 任一集合 ⇒ `'running'`；
     2. 并行组（`runningMemberIds !== undefined`，由调用方继续按 `group.parallelEnabled ? group.runningMemberIds : undefined` 传入）：命中 `runningMemberIds` ⇒ `'running'`，否则 `'idle'`；
     3. 串行组（`runningMemberIds === undefined`）：`streamingMembers.length === 0 && runningMemberId === memberId` ⇒ `'running'`，否则 `'idle'`。
   - 不传新字段时行为与旧版 100% 一致，所有已有单元测试零破坏。

2. **新增 `memberActivityDisplay(args)`**：
   - 对 `backgroundJobs` 防御性过滤 `job.terminal !== true`，再按成员判定返回 `{ state: 'running' | 'idle' | 'unknown', kind: 'active' | 'background' | 'idle' | 'unknown', label: string }`：
     - 若成员处于模型活跃态（命中 `streamingMembers` / `runningStepMemberIds` / 活跃 `chainRunningMemberIds` / 并行 `runningMemberIds` / 串行回退 `runningMemberId`）：`state: 'running'`, `kind: 'active'`, `label: memberPhases[memberId] ?? '正在反应…'`（保持既有单测对 `'正在启动外部执行器…'` 与 `'正在反应…'` 的精确断言）；
     - 否则若成员存在未终态 `backgroundJobs`：`state: 'running'`, `kind: 'background'`，`label` 按该成员在途作业类型决定：仅 `video` 为 `'后台视频中'`，仅 `command` 为 `'后台命令中'`，混合为 `'后台作业中'`；
     - 否则若 `runningUnknown` 为 `true`：`state: 'unknown'`, `kind: 'unknown'`, `label: '状态待更新'`；
     - 否则：`state: 'idle'`, `kind: 'idle'`, `label: '空闲'`。
   - 成员视图（`GroupView.tsx` 的 `member-select-${member.id}` 与 `runningNotices`）直接复用同一份 `memberActivityDisplay()` 结果，桌面端与手机端成员视图保持完全一致。

3. **新增 `groupReactionSummary(args)`**：
   - 仅使用活跃链（`chain?.status === 'running' || chain?.status === 'queued'`）的 `chainRunningMemberIds` 与未终态（`job.terminal !== true`）的 `backgroundJobs`；
   - 合并活跃模型成员（按 `streamingMembers` → `runningSteps` → 活跃 `chainRunningMemberIds` → `group.runningMemberIds` → `group.runningMemberId` 稳定去重，优先使用 `members` 显示名，缺省回退 `step.memberName` / `memberId`；有 `memberPhases[id]` 时附 `（${phase}）`）与在途后台作业成员（按未终态 `backgroundJobs` 去重，优先 `members` 显示名回退 `job.memberName`；标签为 `（后台命令）` / `（后台视频）` / `（后台作业）`）：
     - 若存在活跃模型成员：将活跃模型成员与未重复的后台作业成员合并，输出 `回复中 · ${items.join('、')}`；
     - 否则若存在在途后台作业成员：输出 `后台运行中 · ${bgItems.join('、')}`；
     - 否则：回退 `'正在处理…'`（仅用于短暂调度间隙或无本地活跃成员的等待场景）。

### Decision 2: 视觉工作状态重构（严守 token 守卫 + 布局高度稳定 + 手机端适配）

1. **成员卡片等高常驻状态行（`GroupView.tsx`）**：
   - 卡片 `<li>` 外框：
     - `kind === 'active'`：`border-ok/60 bg-ok/10`
     - `kind === 'background'`：`border-accent/60 bg-accent/10`
     - `idle` / `unknown`：`border-line bg-bg/40`
   - 状态槽位常驻于成员名下方固定单行（**三态等高**，彻底守住主规格「成员名单在后台更新期间保持布局稳定」，不因 `idle ↔ running ↔ unknown` 切换造成卡片高度跳变与下方行位移）：
     - 容器挂 `data-testid={`member-status-${member.id}`}`、`data-state={runState}`、`data-activity={activity.kind}`、`title={statusLabel}`、`aria-label={statusLabel}`，三态均使用统一的 `inline-flex max-w-full items-center gap-1 rounded-full border px-2 py-0 text-xs` 固定高度形态：
       - `active`：`border-ok/40 bg-ok/15 font-medium text-ok`，内含 12px 旋转环（`status-spinner-running inline-block h-3 w-3 shrink-0 animate-spin rounded-full border-2 border-current border-t-transparent`，`aria-hidden="true"`）+ **直接可见** `<span className="truncate" data-testid={`member-streaming-${member.id}`}>{activity.label}</span>`（**移除 `sr-only`**）；
       - `background`：`border-accent/40 bg-accent/15 font-medium text-accent`，同款旋转环 + 可见 `<span className="truncate" data-testid={`member-streaming-${member.id}`}>{activity.label}</span>`；
       - `idle` / `unknown`：`border-transparent px-0 text-muted`，内含安静小圆点（`inline-block h-2 w-2 shrink-0 rounded-full bg-muted`）+ 静态文字 `空闲` / `状态待更新`（**不**渲染 `member-streaming-*`，完整兼容既有 E2E 选择器 `[data-testid^="member-streaming-"]`）。
   - 保持 `<li key={member.id}>`、`<MemberRing>` 与设置齿轮按钮的节点层级与复用关系不变，滚动锚点与焦点稳定。

2. **群顶栏状态指示（`GroupView.tsx` `data-testid="reaction-active"`）**：
   - **渲染条件扩展**：`showReactionIndicator = chainRunning || activeRunningSteps.length > 0 || activeBackgroundJobs.length > 0`（即使群重载失败清掉 `busy`/`chain` 但仍保留在途 `backgroundJobs`/`runningSteps`，顶栏与成员卡依然保持统一归属；`cancelEnabled` 保持原有判据不变）。
   - **严格 token 合法 + 手机端 20px 次行兼容**：外层保留 `max-sm:col-span-2 max-sm:row-start-2 max-sm:justify-self-start max-w-full`，使用 `inline-flex min-w-0 items-center gap-1 rounded-full border border-accent/40 bg-accent/10 px-2 py-0 text-xs font-medium text-accent`（高度 18px ≤ 手机端 `1.25rem = 20px`），内含 `shrink-0` 旋转环 + `<span className="min-w-0 overflow-x-auto whitespace-nowrap [scrollbar-width:none]">{reactionText}</span>`，保留外层 `title={reactionText}`。

3. **左侧会话/群列表（`SessionList.tsx`）**：
   - `agg.state === 'working'`：替换 `h-2 w-2 animate-pulse` 圆点为严守 token 守卫的紧凑可见胶囊：
     - `<span className="inline-flex items-center gap-1 rounded-full border border-accent/40 bg-accent/15 px-1 py-0 text-xs leading-none font-medium text-accent">`
     - 内含 10px 旋转环（`status-spinner-running inline-block h-2 w-2 shrink-0 animate-spin rounded-full border-2 border-current border-t-transparent`，`aria-hidden="true"`）+ `<span aria-hidden="true">{agg.runningCount > 1 ? \`${agg.runningCount} 运行中\` : '运行中'}</span>`（保持外层 `session-status-indicator` 的 `aria-label={statusText}` 供读屏播报）。
   - 保留既有 `ROW_HEIGHT`（桌面 36px / 触控 48px）分支，不撑高行高。

4. **减少动态效果（`web/src/index.css`）**：
   - 在 `@media (prefers-reduced-motion: reduce)` 中同时禁用 `.status-spinner-running` 与既有 `.status-dot-running` 的动画；文字胶囊与高亮边框保持完全可见。

## Risks / Trade-offs

- **风险 1**：长成员名或窄屏（手机 / `< xl` 成员抽屉）下，可见状态胶囊可能撑宽成员卡或顶栏。
  - **缓解**：成员卡状态胶囊放在独立等高行并用 `max-w-full` + `truncate`，顶栏采用 `shrink-0` 图标 + 内层横向滚动文本，实测桌面窄宽、宽屏与 Android 模拟器 `rustmobile` 均零横向溢出。
- **风险 2**：`tokens.test.ts` 对任意值与非档位间距执行静态扫描。
  - **缓解**：全部新增 Tailwind 类名严格使用合法档位（`text-xs`、`border-2`、`gap-1`、`px-1`/`px-2`、`py-0`、`h-2`/`h-3`、`w-2`/`w-3`），零任意值，通过 `npm --prefix web test`（含 `tokens.test.ts`）直接验证。
