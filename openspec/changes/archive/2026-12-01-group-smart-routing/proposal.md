## Why

群聊现在的发言调度是「全员对每条公开消息反应、成员自己决定 PASS」。实测痛点（2026-12-01 新闻并行群观察）：无关成员对每条消息起跑表态烧预算、成员在公开频道花回合协商分工。用户先提出「隐藏的编排 agent」，随即拍板更好的形态（2026-12-01）：**定一个「群主」概念——群主负责编排，群主身份可以指定给任意 agent**。这比隐藏选择器更好：编排者有了明确身份与可配置的大脑（编排用哪个模型、什么人格 = 把职责指派给哪个成员、配什么模板），且给后续编排档（任务分解、依赖排序）留了天然落点。业界对照（外部类比，本地文档未验证）：AutoGen GroupChat 的 `auto` 发言者选择器是同形态设计（LLM 选择器决定下一个谁发言）。

本 change 落编排的**第一档：群主 + 发言路由**——群主是普通成员（照常参与讨论），额外承担「每条触发该由哪些成员反应」的路由职责；不发言的隐藏调用以其生效模型与人格执行。任务分解/依赖排序是后续档。

## What Changes

- **群主概念**：组新增 `owner_member_id`（`sessions` 表新列，schema v13→v14，可空）。**指定群主 = 开启编排**；`null`（无群主，含全部迁移组与默认新建组）= 无编排 = 现状逐字不变。群主必须是该组**未移除成员**；任何成员都可被指定（换模板/覆盖层即换编排大脑）。
- **发言路由（群主职责 v1）**：自发反应开启且有群主时，每条公开消息触发先经一次**无状态路由调用**——以**群主的生效 provider/model + 模板人格**执行（系统提示 = 群主模板语境 + 路由指令），输入 = 触发消息 + 成员名单（**只含显示名**，与「成员自我身份锚」一致，模板名不进模型请求）+ 最近若干条公开行（实现起点 5 条，live 校准回填），输出 = 应反应成员的有序子集（可空 = 无人需要反应，链 `all_passed` 收尾）。无关成员零调用零预算。
- **群主是普通成员**：照常进成员名单、照常对消息反应（它自己也走路由筛选；被选中可 PASS，被 `@` 点名则按 mention 强制口径）、其起跑按各模式既有口径计预算；**只有路由调用本身不耗预算**（外部类比：AutoGen selector 不计入 max_round，本地文档未验证）。
- **硬约束**：首个反应轮的 `@mention` 点名成员无条件并入候选且排最前（作用域与主 spec 一致：mention 强制只作用首个反应轮、消费一次即清空），群主无权否决点名；`speaker` 定向轮与安静态 mention 定向轮不经过路由；并行模式的规划同样从已收窄候选取子集（优先级条款覆盖 parallel 的规划规则）；路由输出非法按既有纠正重试先例（最多 2 次）后**可见降级**为全员反应（记 `fallback` + `reason`）；路由调用失败同样降级，链永不因路由阻塞。
- **群主生命周期**：移除群主成员 ⇒ `owner_member_id` 在成员软删（`softRemove`）的同一事务内清空（覆盖全部软删路径）+ 可见提示 + 回退全员反应；指定/取消群主用**原子条件写入**（写时复核目标仍未移除，防并发 TOCTOU 悬空）；群主换模板/覆盖层 = 链中编辑成员，走既有「先停链再执行」级联，下一条链按新配置路由（编排风格可配）。
- **可归因**：`group.chain` 新增 additive 字段 `routingDecisions`（`{triggerSeq, ownerMemberId, selectedMemberIds, fallback, model, inputTokens, outputTokens}`）；界面链活动指示显示「群主路由：乙、丙」/「群主路由：全员（降级）」。
- **优先级条款**：有群主时「公开消息触发反应轮」的成员选择规则收窄为「群主路由子集 + mention 强制」；不 MODIFIED 该要求（它正被未归档的 `group-parallel-reactions` 修改；归档顺序 parallel 先、本 change 后）。
- **BREAKING（仅指定了群主的组）**：未被群主路由选中的成员不再对触发消息起跑（现状是全员起跑各自 PASS）。

## Capabilities

### New Capabilities

（无——群主是 `agent-group-chat` 既有成员/调度能力的角色扩展。）

### Modified Capabilities

- `agent-group-chat`: ADDED「群主与发言路由」——群主概念（指定即开启、必须是未移除成员、普通成员身份）、路由调用形态（群主模型+人格、输入/输出、无状态）、mention 与定向轮优先、纠正重试与可见降级、预算口径、`routingDecisions` 可归因、群主生命周期（移除清空/换模板随动）；含对「公开消息触发反应轮」成员选择规则的优先级条款（避免与 `group-parallel-reactions` 双重 MODIFIED）。
- `session-persistence`: ADDED schema v13→v14（`sessions.owner_member_id` 可空列，无回填——NULL 即无群主）。
- `user-documentation`: ADDED 群主与发言路由的用户文档（概念、怎么指定/取消、行为差异、成本、降级、已知限制）。

## Impact

- **代码**：`lib/services/database_service.dart`（v14 迁移）、`lib/models/session.dart` + `session_repository.dart`（`ownerMemberId`）、`lib/core/headless_core.dart`（`group.update {ownerMemberId}`、`group.list`/`group.chain` 字段）、`lib/services/group_service.dart`（触发点接路由、候选收窄、mention 覆盖、群主移除级联）、新增 `lib/services/group_router.dart`（群主路由调用：人格化提示词、解析、重试、降级、计量）。
- **测试**：`test/unit`（迁移/指定与取消/解析/重试/降级/移除级联）、`test/integration`（路由收窄、mention 覆盖、定向豁免、fallback、预算口径、群主自反应、串并行两态）、web vitest + e2e（设为群主、徽标、路由显示）、`integration_test` live（真模型路由 + 截图）。
- **文档**：`Docs/user-guide/group-chat.md`。
- **不动**：成员自决 PASS、并行/串行执行器机制、quiescent、预算机制、失败隔离、`group.send` 永不 busy、单执行器。
- **依赖**：无新增依赖；无 `config.json` 新键（群主是 `sessions` 列）。
- **前置**：`group-parallel-reactions` 已实现待归档（DB 基线 v13）；归档顺序 parallel → 本 change。