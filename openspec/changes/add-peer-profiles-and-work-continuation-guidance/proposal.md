## Why

在 2026-12-30 的多模型混合开发群（Codex 群主/审查员 + DeepSeek 编码员）实战中，通过原群真实上下文核查出两个显著拖慢交付、放大沟通轮次的问题：

1. **异构多 Agent 缺乏彼此的协作认知**：不同模型/模板在实际协作中存在稳定可复现的行为特征（例如 DeepSeek 在长链任务中易出现上下文/工具预算焦虑、倾向小步停工，而 Codex 擅长统筹与严审）。目前群成员名录仅列出显示名，群主或同伴无法提前获知协作注意事项，只能靠反复返工试错；同时这类评价如果被本人看到，容易引发自我强化或角色表演，因此必须做到**本人不可见、仅同群其他成员可见**。
2. **工作回合缺乏明确的“无单轮工具次数上限”运行事实与防空手早退保护**：真实上下文证实 DeepSeek 编码员多次在认领工单后仅做少量只读调用，便因臆测 `"I likely have ~2-4 tool calls"` 主动用 `group_react` 交出一份写着“尚未完成，待后续继续”的半成品，拖慢整条任务流。按照原则，必须以**零破坏 KV Cache 静态前缀**的方式把真实运行边界告知模型（而非注入每步变化的动态数字），并对持活跃工单的明显早退提供严格有界（最多一次、绝不无限循环）的轻拉回机制。

## What Changes

- **模板级同伴协作画像（本人不可见、仅同群同伴可见，零破坏缓存）**：
  - 在模板配置新增可选字段 `peer_notes`（API/CLI 字段名 `peerNotes`，纯文本、去除首尾空白、长度上限 1000 字符），沿用四态语义（省略/`null` 修改时保持原值、`""` 清空、非空字符串写入、非字符串 `-32602` 拒绝），**新建模板与派生模板默认留空、绝不继承 `general` 或源模板的 `peer_notes`**；不透出到 `caller_summary` 与 `templates::effective`。
  - 在群成员覆盖层支持可选 `overrides.peerNotes`（空串清除覆盖回退模板值，非空覆盖该成员在当前群的同伴备注）。
  - 在多人群（`members.len() > 1`）的 L4 静态成员名录装配路径（`group_prompts::member`，覆盖内置网关成员、外部 Codex/ACP 成员、`group.view` 与 `prompt.layers.inspect`）中，**严格过滤 `m.id != self_id`**，仅为同群**其他成员**展示非空的同伴协作备注；本人自己的备注永不出现在本人系统提示词、外部指令、`group.view` 真实上下文或 `prompt.layers.inspect` 中；单人群与空备注不注入任何占位行；因固化在 L4 静态层，同一活跃工作内连续工具调用的 KV Cache 前缀命中率保持 0 损耗（不改动 `group::Member.revision` 与 `group::roster` 锁模型）。
  - 提供只读、人工确认的草稿生成入口 `template.peerNotes.draft`（RPC / CLI + 模板编辑器按钮，同步登记至 `methods.json` 与 `rpc.rs::check_mobile`）：仅基于本地 SQLite 既有持久化表（`group_members`、`group_task_evidence(kind='steps')`、`gateway_attempts`、`group_activities`）的近期客观统计生成简短可编辑中文草稿与统计摘要供用户审核修改，绝不写盘；无足够样本时返回空草稿与明确提示；**任何 Agent 均不得静默自动写入或覆盖正式备注**，必须经人确认后走正常保存入口。
- **工作回合静态续做事实与严格有界防早退保护**：
  - 在 `group_work(claim)` 的工具回执中新增固定静态常量字段 `executionGuidance`（不含任何动态计数或时间戳），明确告知当前工作回合没有单轮工具调用次数上限、鼓励同轮并行调用多个只读工具并在完成修改与验证后再交卷；同步微调 `dev-coder` 预设文案保持一致。
  - 在 `model.rs` 的内置非群主成员交卷路径增加**严格单次有界**（每步最多 1 次，独立于原有 4 次协议纠偏预算，绝不形成无限重试循环）的早退轻拉回守卫：仅当成员在当前步骤持有活跃认领工单、本轮已获授文件写工具（`write_file` 或 `edit_file`，确定性排除含 `run_command` 的只读审查员 `dev-reviewer`）、本步未发生写盘/命令/释放工单操作且无工具失败或 `closing` 态、且提交的 `group_react(pass=false)` 正文命中确定性预算/下轮待续停工判定时，将该条 `group_react` 转为配对 `tool_result` 错误提醒（保持 `tool_use`/`tool_result` 协议完整）、落库 `history_events(kind='premature_stop_nudged')` 并不公开该半成品；成员二次交卷无论内容如何一律无条件放行公开。
- **CLI 与 Web 模板/成员编辑入口同步**：
  - `template.list` / `config.get` / `template.save` / `template.patch` / `template.derive`、`group.list` / `group.member.add` / `group.member.update` 与新增只读 `template.peerNotes.draft` 提供完整纯 CLI 等价能力（同步 `methods.json` 路由契约）。
  - Web 模板编辑器（`TemplatesPage.tsx` 主表单区，紧邻系统提示词下方）新增简洁的「同伴协作备注（仅同群其他成员可见）」文本框与「基于协作记录生成草稿」按钮（生成后填入文本框供人工修改再保存，派生按钮显式置空 `peerNotes`）；群成员编辑面板（`web/src/group/GroupView.tsx` 与 `web/src/group/GroupEditors.tsx`、`cards.ts`）支持可选群内备注覆盖。

### 用户可见结果与操作变化

- **用户要完成的事**：为团队里不同特性的 Agent 模板填写（或一键起草后人工审定）简短协作备注，让同群群主和同伴更有针对性地派工与配合；并让编码员认领任务后一气呵成做完修改与测试，而不是猜工具次数不够中途停手。
- **默认看到的结果**：
  - 模板编辑器主表单可直接填写/清空/起草同伴协作备注，并清晰标注“本成员自身不可见，仅同群其他成员可见”；新建与派生模板默认空白。
  - 多人群中其他成员能按同伴画像合理分工，本人上下文里绝不会看到关于自己的评价；单人群完全无干扰。
  - 编码员认领工单后看到无单轮工具次数上限的明确事实，并在明显因猜测预算不足空手早退时获得一次温和拉回机会，减少反复催促。
- **省掉的操作**：省去在群公告里反复写“别让编码员停一半”“记得告诉它没上限”的临时补丁，也不再需要每轮人工催促半成品编码员继续干活。
- **真实依赖与验收入口**：
  - 在唯一开发版（`%USERPROFILE%\.aliasagent-dev`，复用已配置真实网关 `deepseek/deepseek-flash` 与纯 CLI `aliasagent`）验证 `template.peerNotes.draft` 只读统计、新建多人群配置含 `peerNotes` 的模板并通过 `group.view` / `prompt.layers.inspect` 核对原群真实上下文（双向自盲、`group_work(claim)` 回执静态 `executionGuidance`、认领进入活跃态后连续后续工具调用 `prefixChanged=false` 高缓存命中），并在真实桌面窗口核对模板编辑器同伴备注与草稿按钮（非交互实窗截图）。早退轻拉回守卫由确定性单元测试覆盖，不把诱导真实模型产生预算焦虑作为必验项。

## Capabilities

### New Capabilities

（无新增顶层能力；扩展既有模板管理、群聊提示词/执行纪律、CLI 与 Web 管理面能力。）

### Modified Capabilities

- `agent-template-management`: 为模板新增四态可选字段 `peerNotes`（`peer_notes`，新建与派生默认留空不继承 `general` 或源模板）、成员覆盖 `overrides.peerNotes` 及只读统计草稿生成方法 `template.peerNotes.draft`（必须人工确认后保存）。
- `agent-group-chat`: 在多人群 L4 静态成员名录中向同群其他成员注入过滤掉本人的同伴协作备注（单人群与空值不注入、静态层零破坏前缀缓存）；在 `group_work(claim)` 回执提供固定静态无单轮工具次数上限说明，并在内置非群主持活跃工单且具备文件写工具却空手早退时提供每步最多一次的可追溯轻拉回守卫。
- `agent-management-cli`: 同步支持 `peerNotes` 模板读写（`template.list`/`save`/`patch`/`derive`）、`overrides.peerNotes` 成员覆盖（`group.list`/`group.member.add`/`update`）与只读 `template.peerNotes.draft` 调用，并更新 `methods.json` 路由契约。
- `web-management-ui`: 在模板编辑器主表单区提供同伴协作备注输入与人工确认草稿按钮（派生重置为空），在群成员编辑面（`GroupView.tsx` / `GroupEditors.tsx`）提供可选群内覆盖输入。

## Impact

- **模板存储、路由契约与覆盖校验（Rust）**：`rust/core-host/src/native/store/templates.rs`、`rust/core-host/src/native/store/template_fields.json`、`rust/core-host/src/native/store/config.rs`、`rust/core-host/src/native/store/members.rs`、`rust/core-host/src/native/store.rs`、`rust/core-host/src/native/rpc.rs`、`rust/core-host/src/bin/aliasagent/methods.json`、`rust/core-host/src/native/store/tests.rs`。
- **群提示词、外部人格与工作续做（Rust）**：`rust/core-host/src/native/chat/group.rs`、`rust/core-host/src/native/chat/model/group_prompts.rs`、`rust/core-host/src/native/chat/model.rs`、`rust/core-host/src/native/chat/work.rs`、`rust/core-host/src/native/chat/tests.rs`。
- **Web 界面与类型协议（TypeScript/React）**：`web/src/protocol.ts`、`web/src/manage/logic.ts`、`web/src/components/TemplatesPage.tsx`、`web/src/group/GroupView.tsx`、`web/src/group/GroupEditors.tsx`、`web/src/group/cards.ts` 及对应 Vitest 单测。
- **明确不改动的保护边界**：不动 `rust/core-host/src/compaction_plan.rs`、`sidecar/`、`shell/`、`android/`；不改动 `group::Member.revision` 与 `group::roster` 锁顺序；不引入任何动态 token/计数文本到静态 `system` 前缀；不自动静默写回任何 Agent 评价；不引入或恢复 `aliasagent mcp-server`。
