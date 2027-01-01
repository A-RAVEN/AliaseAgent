# Change: 修复群后台作业成员归属丢失并重构清晰可见的工作状态指示

## Why

在日常正式版真实群聊（`Batch I RENDER-01`，`62bcb08d`）中同时暴露了两个紧耦合的真实缺陷：

1. **顶部显示「正在处理…」，但右侧全员都是空闲灰点（成员归属丢失 Bug）**：当成员（例如 `独立审查员`）启动后台命令（`backgroundJobs`）并交出模型回合等待命令结束时，核心 `runningMemberIds` 与 `runningMemberId` 为空而群 `busy=true`。尽管 `App.tsx` 已把 `backgroundJobs` 与 `runningSteps` 传入 `GroupView.tsx`，但成员卡判定（`cards.ts::memberRunState`）与顶部状态条（`GroupView.tsx` `reactionText`）均未消费 `backgroundJobs`、`runningSteps` 与 `chain.runningMemberIds`，导致顶部退回笼统的「正在处理…」、所有成员卡全显空闲，用户完全看不出谁在工作。
2. **8px 呼吸灯极不明显且状态文字被隐藏在 `sr-only` 中（UX 缺陷）**：当前成员卡工作状态仅靠一颗 `8×8px` 绿点缓慢 `animate-pulse`，卡片边框与底色无变化，可读阶段文案（`memberPhases[member.id] ?? '正在反应…'`）被套在 `className="sr-only"` 里对视觉用户完全不可见；左侧会话列表的 `working` 状态同样只有一颗 `8×8px` 呼吸点，用户需长时间盯着观察才能确认 Agent 是否仍在反应。

## What Changes

本变更纯属 Web 前端状态归属与视觉表达修复（零 Rust / Sidecar 改动，不破坏既有 RPC 契约、不改数据库、不改移动端只读边界）：

1. **统一群成员与顶栏的实时活动归属（`web/src/group/cards.ts` + `web/src/group/GroupView.tsx`）**：
   - 扩展纯函数 `memberRunState()` 并新增纯函数 `memberActivityDisplay()` 与 `groupReactionSummary()`，统一合并 `streamingMembers`、`runningSteps`、`chain.runningMemberIds`、`group.runningMemberIds`、`group.runningMemberId` 与 `backgroundJobs`。
   - 成员仅在运行后台命令或后台视频作业时，成员卡明确标为运行态（`data-state="running"`、`data-activity="background"`，显示「后台命令中」或「后台视频中」），顶部状态条点名展示 `后台运行中 · <成员名>（后台命令）`（与活跃模型成员并存时同步列出），不再在已知归属时退回笼统的「正在处理…」。
2. **彻底移除难辨认的 8px 呼吸灯与隐藏 `sr-only` 文本，改为一眼可辨的工作状态展示**：
   - **成员卡片（`GroupView.tsx`）**：运行中卡片直接高亮边框与柔和底色（区分模型反应态与后台作业态）；移除 `sr-only`，用**清晰可见的旋转指示器 + 状态胶囊文本**展示当前阶段（如「正在反应…」「思考中」「后台命令中」），空闲成员保持克制低干扰；保留全部既有 `data-testid`（`member-status-*`、`member-streaming-*`）与 `data-state` 契约，且在窄屏抽屉与移动端不产生横向溢出。
   - **群顶部状态条（`GroupView.tsx` `reaction-active`）**：升级为带旋转指示器的醒目胶囊标签，直接展示活跃成员名、阶段或后台作业归属。
   - **左侧会话/群列表（`SessionList.tsx`）**：将 `working` 态的 `8×8px` `animate-pulse` 圆点替换为适配 36px 虚拟滚动行高的**旋转指示器 + 紧凑可见文字胶囊**（单成员显示「运行中」，多成员/折叠子群聚合显示「N 运行中」），保留 `data-testid="session-status-indicator"` 与 `data-status="working"` 契约。
   - **减少动态效果兼容（`web/src/index.css`）**：`@media (prefers-reduced-motion: reduce)` 下暂停旋转动画，但高亮边框、底色与可见文字胶囊保持清晰可辨。

## Impact

- Affected specs:
  - `agent-group-chat`（新增成员活动归属含后台作业/活跃步、可见工作状态胶囊与顶栏归属汇总要求，明确优先于旧版「绿点脉冲 + 隐式文案」与仅读单一 `runningMemberId` 描述）
  - `web-management-ui`（细化左侧列表 `working` 态为清晰可见旋转指示器与紧凑状态胶囊，不再仅靠 8px 呼吸点）
- Affected code（纯 Web，与 Issue #4 / #5 生产源码零重叠）:
  - `web/src/group/cards.ts`、`web/src/group/cards.test.ts`
  - `web/src/group/GroupView.tsx`、`web/src/group/GroupView.test.tsx`
  - `web/src/components/SessionList.tsx`、`web/src/components/SessionList.test.tsx`
  - `web/src/index.css`
- Verification:
  - 离线：`npm --prefix web test`、`npm --prefix web run build`、`python scripts/sync_regression_cases.py --check`
  - 真实产品双端验收（遵循 `AGENTS.md` 硬规）：唯一开发版桌面端（`16706`）+ 本机 Android 模拟器 `rustmobile`（`16706`）交付非交互只读截图，核对后台作业成员归属、可见状态胶囊、顶栏点名与侧栏运行态，并确认移动端只读边界与零横向溢出。
