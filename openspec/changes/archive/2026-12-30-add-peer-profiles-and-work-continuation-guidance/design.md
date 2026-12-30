## Context

2026-12-30 在唯一开发版混合开发群（Codex 群主/审查员 + DeepSeek 编码员）实战中，通过原群真实上下文核查确认两类结构性协作摩擦：

1. **同伴协作特征无处沉淀，且不能让本人看到**：不同模型/模板有显著不同的稳定行为习惯（例如部分网关模型在长任务里倾向保守停工、部分外部模型擅长架构评审）。目前 `rust/core-host/src/native/chat/model/group_prompts.rs:17-36` 的群成员名录仅列出显示名，成员无法提前获知同伴的协作注意事项；而如果把评价写进公开群公告或本人系统提示词，不仅本人会看到、易引发角色表演，还难以按模板跨群复用。
2. **工作回合“工具预算焦虑”导致空手早退**：原群真实思考与输出记录证实，DeepSeek 编码员在认领工单后，在没有任何系统限制的情况下自行臆测 `"I likely have ~2-4 tool calls"`，仅做几次只读检索便提交 `group_react` 宣称“尚未完成，下轮继续”，白白打断任务流。若在系统提示词注入动态剩余计数/轮次会直接击穿阶段 N 好不容易稳住的 96%+ KV Cache 前缀，因此必须采用**零破坏静态前缀**的静态事实声明 + 严格单次有界的配对 `tool_result` 轻拉回守卫。

## Goals / Non-Goals

**Goals:**
- 新增模板级可选字段 `peerNotes`（`agent_types.<name>.peer_notes`）及可选群成员级覆盖 `overrides.peerNotes`；新建与派生模板默认留空，绝不继承 `general` 或源模板。
- 在多人群 L4 静态成员名录装配路径中，严格按 `m.id != self_id` 过滤，实现**本人不可见、仅同群其他成员可见**的同伴协作备注注入（覆盖内置网关成员、外部 Codex/ACP 成员、`group.view` 与 `prompt.layers.inspect`），且单人群与空备注不产生任何多余文本，保持 KV Cache 前缀 0 破坏、锁序零退化。
- 提供只读、人工确认的草稿生成 RPC `template.peerNotes.draft`（CLI + Web 按钮 + `methods.json` + 移动端白名单），基于真实落库的本地协作统计生成可编辑草稿，严禁任何 Agent 静默写回正式备注。
- 在 `group_work(claim)` 回执提供固定静态无单轮工具次数上限说明（`executionGuidance`）并同步 `dev-coder` 预设，且在 `model.rs` 提供每步最多 1 次、不破 `tool_use`/`tool_result` 配对、独立于协议纠偏预算、可落库追溯、绝不误伤只读审查员或受阻成员的早退轻拉回守卫。

**Non-Goals:**
- 不自动采集额外遥测数据或新增独立监控库（`template.peerNotes.draft` 只读既有 SQLite 持久化表）。
- 不允许任何 Agent 通过工具自动修改或写入模板 `peer_notes` 或成员 `overrides.peerNotes`（写入权完全归属用户通过管理 RPC/CLI/Web 显式保存）。
- 不在系统提示词或摘要中注入动态变化的剩余上下文百分比、已用调用次数或时间戳（严守阶段 N 静态前缀不变量）。
- 不改动 `rust/core-host/src/compaction_plan.rs`、`sidecar/`、`shell/`、`android/`；不引入无限自动重试循环。

## Decisions

### D1. 模板 `peerNotes` 与成员 `overrides.peerNotes` 的存储、四态语义与路由契约

- **配置键与校验（`templates.rs` + `template_fields.json` + `config.rs`）**：
  - 模板配置键：`agent_types.<name>.peer_notes`（API/CLI 字段名 `peerNotes`；`template.list` 与 `config.get` 输出 `peer_notes`，`template_fields.json` 登记 `fields.peerNotes`）。核心不存在 `template.get` / `group.member.list`，查询统一沿用 `template.list` / `config.get` 与 `group.list`。
  - 四态校验规则（对齐 `avatarPath` 并针对 `template.derive` 显式区分）：
    - 省略或 `null`：**仅当修改既有模板（`template.save` 非新建 / `template.patch`）时保留源 `peer_notes`**（代码显式写为 `else if method != "template.derive" && !source["peer_notes"].is_null()`）；新建模板与 `template.derive` 省略/`null` 一律不写入，绝不继承 `general` 或源模板的 `peer_notes`；
    - 空字符串或纯空白：清除并移除 `peer_notes` 键；
    - 非空字符串：去除首尾空白后校验 Unicode 字符数 `<= 1000`，拒绝除 `\n`/`\t` 外的控制字符（`c.is_control() && !matches!(c, '\n' | '\t')`）；
    - 非字符串类型：返回 `-32602` 并点名 `peerNotes`。
  - `config.rs::normalize()`：同步为 `peer_notes` 增加类型校验（非字符串拒绝加载）与 `trim_optional`（空串归一化移除），确保手工编辑 `config.json` 与 RPC 行为一致。
  - **严格防泄漏出口**：`templates::caller_summary` 与 `templates::effective` 均**不得**携带 `peer_notes`，避免泄露给受限独立调用者或混入 `effective.systemPrompt`。
- **群成员覆盖（`templates.rs::overrides` + `members.rs`）**：
  - `overrides.peerNotes` 支持可选字符串（同 1000 字符与控制字符校验）；传入空串或纯空白时**不向 `out` 插入 `"peerNotes"` 键**（避免残留空键），从而清除覆盖并回退模板 `peer_notes`；非空 trim 后写入 `out["peerNotes"]`。
  - **生效解析函数**：`effective_peer_notes(cfg, template_name, overrides_json) -> Option<String>`：优先取非空 `overrides.peerNotes`，否则取模板 `peer_notes`，均为空返回 `None`。
- **路由契约与移动端白名单（`store.rs` + `config.rs` + `rpc.rs` + `methods.json`）**：
  - `store.rs::handle` 路由 `template.peerNotes.draft` 至 `config::change`；
  - `config.rs::change` 将 `template.peerNotes.draft` 纳入 `needs_db = true`（严格遵守 `lock_config_and_db` 锁序防止 AB-BA 死锁），并在 `match method` 分支中**显式 `return templates::peer_notes_draft(...)` 提前返回**，绝不落入末尾 `write(&core.config, &cfg)` 或广播 `config.changed`；
  - `rust/core-host/src/bin/aliasagent/methods.json` 登记 `template.peerNotes.draft` 并更新 `template.list/save/patch/derive`、`group.member.add/update` 说明，确保 `route_contract.rs` 契约校验 100% 通过；
  - `rpc.rs::check_mobile` 放行只读、无正文、无本机路径的 `template.peerNotes.draft`，使配对移动端打开模板编辑器时草稿按钮行为一致且不报 `-32601`。

### D2. 本人不可见的 L4 静态成员名录注入（零破坏 KV Cache、零锁序风险）

- **锁安全的数据装配（`group.rs` + `model.rs` + `group_prompts.rs`）**：
  - **绝不修改 `group::Member.revision` 哈希，也绝不在 `group::roster(conn, sid)` 内获取 `core.config_guard`**（避免破坏在途步骤的 `Turn::validate_scope` 与 `members.rs` `configRevision` 一致性，更彻底杜绝 `db → config_guard` AB-BA 死锁！）。
  - `group::Member` 新增 `pub template_name: String`、`pub overrides_json: Option<String>`、`pub peer_notes: Option<String>`（`group::roster` 已查询 `template_name` 和 `overrides_json`，直接保留两列并将 `peer_notes` 置 `None`）。
  - 在 `model.rs::Config::load_from` **释放 `db` 锁并加载 `global = store::load_config(core)?` 之后**（复用同一份 `global`，无额外锁），逐项调用 `templates::effective_peer_notes(&global, &m.template_name, m.overrides_json.as_deref())` 填充 `members[*].peer_notes`。
  - `prompt_layers_hash`（`usage.rs:268-274`、`prompt_layers.rs:106-111`）直接对 L0–L4 全文本哈希，因此任何模板或成员 `peer_notes` 变动都会自动更新 `cfg.prompt_layers_hash` 并产生预期的 `prompt_layers_changed`，完全不需要动 `Member.revision`；而 `overrides.peerNotes` 本身在 `overrides_json` 里，已天然参与成员级 `configRevision`。
- **自盲名录拼装（`group_prompts::member`）**：
  - 当 `members.len() > 1` 时，收集所有满足 `m.id != self_id` 且 `m.peer_notes.as_deref().is_some_and(|s| !s.is_empty())` 的同伴条目；**只要非空**，追加一段静态文本：
    ```text
    同伴协作备注（仅供参考，帮助你合理分工与沟通）：
    - <同伴显示名>：<生效 peer_notes>
    ```
  - **硬自盲不变量**：`m.id != self_id` 由程序硬过滤，`self_id` 自己的备注绝不会进入本人系统提示词、外部 `developerInstructions`、`group.view` 或 `prompt.layers.inspect`。
  - **零冗余不变量**：单人群（`members.len() <= 1`）或所有其他成员备注均为空时，不追加任何标题或空行，输出逐字节不变。
- **全路径一致性核查**：
  - 内置网关成员（`model.rs::Config::load`）与 `prompt.layers.inspect` 共用同一 L4 装配逻辑；
  - 外部成员已核实复用 `cfg.system`：Codex 在 `external.rs:233,274`（`thread/start` 与 `thread/resume`）透传 `developerInstructions: system`；Antigravity 在 `acp_group.rs:43-49` / `acp.rs:367-382` 经角色文件与 `systemPrompt` 使用 `system`；`delivery.rs:134-142` 的 bootstrap 仅列纯显示名 `【群成员】{names}`，既不重复拼备注也不泄密。测试中覆盖 Codex `codex_thread_params` 与 Antigravity `Role::create` 双向自盲断言。

### D3. 只读、人工确认的草稿生成 `template.peerNotes.draft`（基于真实落库表）

- **RPC 契约**：
  - 方法：`template.peerNotes.draft`，参数：`{ templateName: string, groupId?: string, memberId?: string }`（校验 `templateName` 存在；若提供 `groupId`/`memberId` 则限定统计范围；绝不写盘）。
- **真实持久化数据源（零虚构表、零额外采集）**：
  1. `group_members(id, group_session_id, template_name)`（`schema.sql:55-68`）：按 `template_name`（及可选 `groupId`/`memberId`）定位所有匹配的历史成员 ID（含已移除成员的历史贡献）。
  2. `group_task_evidence`（`schema.sql:198-205`，`kind = 'steps'`，按 `id DESC` 有界取最近 50 步）：解析 `detail` JSON 中 `memberId` 匹配的记录，统计 `sampleSteps`、`failedSteps`（`status == "failed"`）、`skippedSteps`（`reasonCode == "user_skipped"`）以及 `correctionsUsed > 0` 的步骤。
  3. `gateway_attempts`（`schema.sql:357-368`）：按匹配成员的 `(session_id, member_id)`（限定与样本步关联的 `run_id` 或最近 200 条记录）统计 `json_extract(record, '$.purpose') = 'correction'` 并按 `run_id` 去重，补足历史已完成步骤的纠偏步数统计（同时在 `group.rs:1027` 顺手对所有 `used > 0` 的步骤持久化 `step["correctionsUsed"]`，让后续步骤直接可查）。
  4. `group_activities`（`schema.sql:117-130`）：按匹配成员统计 `control = 0` 的工具调用总数（同时覆盖内置网关与外部 Codex/ACP 成员），除以 `sampleSteps` 得到 `avgToolsPerStep`。
- **输出结构与空样本处理**：
  ```json
  {
    "templateName": "dev-coder",
    "sampleSteps": 12,
    "stats": {
      "avgToolsPerStep": 4.2,
      "correctionSteps": 2,
      "skippedSteps": 1,
      "failedSteps": 0
    },
    "draft": "近期协作 12 步，平均每步调用 4.2 次工具，出现 2 次交卷纠正与 1 次人工跳过；派工时建议一次写清验收边界与自测命令，并提醒其在同轮完成修改与验证后再交卷。",
    "note": "草稿仅基于近期本地协作统计生成，不会自动保存；请按实际体验删改后手动保存。"
  }
  ```
  - 当 `sampleSteps == 0` 时返回 `draft: ""` 及明确说明 `"暂无该模板的群协作历史记录，请先积累几轮真实协作后再生成草稿，或直接手动填写。"`。
  - 规则化确定性模板生成零额外 token 成本、离线秒返、可追溯到真实统计，杜绝模型编造评价。

### D4. 工作回合静态续做事实与每步最多一次早退轻拉回（协议安全、零误伤）

- **静态运行事实（`work.rs` + `templates.rs`）**：
  - 在 `work.rs` 的 `if action == "claim"` 块内（紧邻 `unlockedTools`；已核实 `fingerprint` 仅哈希入参 `input`，不影响重放与幂等），附加固定静态常量字段：
    `result["executionGuidance"] = json!("当前工作回合没有单轮工具调用次数上限；鼓励同轮并行调用多个只读工具，完成必要修改与验证后再用 group_react 交卷，不要因猜测工具预算不足而提前停工。");`
  - 该字段仅随 `group_work(claim)` 的工具结果一次性进入对话尾部且内容恒定，**对 KV Cache 静态前缀影响为 0**。
  - 同步优化 `templates.rs::role_presets()` 中 `dev-coder` 的 `systemPrompt`，加一句简洁指引“当前工作回合无单轮工具次数上限，尽量在同轮完成修改与验证后再汇报”。
- **严格单次有界的早退轻拉回守卫（`model.rs`）**：
  - 在 `model.rs` 成员步循环中维护两个独立局部变量：
    - `let mut premature_stop_nudged = false;`（**独立于 `corrections` 协议纠偏计数器**，绝不消耗原有 4 次协议纠偏预算！）
    - `let mut had_mutating_or_release = false;`（在非控制工具结果落入 `saved` 后检查：当 `record["status"] == "done" || record["background"] == true` 且 `name` 为 `"write_file"` / `"edit_file"` / `"run_command"`，或 `name == "group_work"` 且 `input["action"]` 为 `"release"` / `"complete"` / `"withdraw"` 时置 `true`）。
  - **六重确定性触发守卫**（在 `model.rs:2368` `group_react` 校验返回 `Ok(decision)` 时检查，**全部同时满足**才触发，宁漏勿误）：
    1. `!premature_stop_nudged`（每步硬上限 **1 次**，绝不循环）；
    2. `turn.mode() != "owner"`（仅针对内置非群主执行成员）；
    3. `turn.work_execution.is_some()`（当前成员真实持有活跃认领工单）；
    4. `defs` 本轮实际可用工具清单包含 `"write_file"` 或 `"edit_file"`（**专门检查文件写工具，确定性排除拥有 `run_command` 的纯只读审查员 `dev-reviewer`！**）；
    5. `!had_mutating_or_release && !attempt.recovery.had_error && !attempt.recovery.pending && !closing`（本步零写盘/命令/释放，且未发生任何工具报错或收尾态，绝不强拉真实受阻成员）；
    6. `!decision.pass && looks_like_premature_budget_stop(&decision.text)`：纯确定性子串集合判定——满足（A. 显式工具预算/次数上限词，如 `工具预算` / `调用次数上限` / `工具调用次数` / `tool call budget` / `tool budget` / `tool limit`）或（B. 未完成词如 `尚未完成` / `还没完成` / `未完成` 与留待后续词如 `下一轮` / `下轮` / `后续轮次` / `下一次继续` 同时出现）两类之一。
  - **触发后控制流（严格保持 `tool_use` / `tool_result` 配对并落库可追溯）**：
    - 置 `premature_stop_nudged = true`；
    - 跳过 `control.accepted` 与 `return Ok(decision)`；
    - 写入持久化历史事件：`history::event(turn, "premature_stop_nudged", &json!({"callId": call["id"], "workExecution": turn.work_execution}))?;`（确保步骤结束后在原群真实记录中 100% 可追溯，且**不**增加协议违规 `corrections` 计数）；
    - 将静态提醒作为该次 `group_react` 工具调用的 `Err(invalid(PREMATURE_STOP_NUDGE))` 返回，由既有 `saved.push(deliver(turn, call, output)?)` 与 `render_row` 正常产出配对的 `tool_result` 写入 `attempt.messages`（绝不破坏 Anthropic/网关的 `tool_use`/`tool_result` 配对要求，且不修改静态 `system` 前缀！）；提醒原文：
      `"当前工作回合没有工具调用次数上限，你也尚未释放当前工作。如果还能继续完成修改或验证，请直接继续调用工具；如确实受阻或已完成全部必要工作，请再次调用 group_react 说明具体结果或阻塞原因。"`
    - 在同一工作步骤中，成员下一次调用 `group_react` 时因 `premature_stop_nudged == true`，无论正文内容如何一律无条件放行公开。

### D5. Web 表单布局、派生重置与真实文件路径

- **模板编辑器（`web/src/components/TemplatesPage.tsx` + `web/src/manage/logic.ts` + `web/src/protocol.ts`）**：
  - 将「同伴协作备注（仅同群其他成员可见）」多行输入框（`data-testid="template-form-peer-notes"`）与「基于协作记录生成草稿」按钮（`data-testid="template-peer-notes-draft"`）放置在**主表单区域（紧邻「系统提示词」下方，不藏进 `<details>高级设置</details>`）**，确保默认打开即可见、可操作且实窗验收首屏可截。
  - `TemplateFormState` 新增 `peerNotes: string`：新建初值 `""`，编辑初值 `template.peer_notes ?? ""`，**点击「派生」时必须显式重置 `peerNotes: ""`**（杜绝 `TemplatesPage.tsx:1007` 展开 `formFromTemplate(template)` 导致派生意外继承源模板 `peer_notes`！）。
  - `templateSavePayload` 全量提交 `peerNotes: form.peerNotes.trim()`（空串触发清除、非空保存；CLI `template.patch` 省略则保留原值）。
  - 点击草稿按钮调用 `template.peerNotes.draft`：若返回非空 `draft` 则回填 `form.peerNotes`（自然触发未保存 `dirty` 态、绝不自动保存），并在按钮旁显示只读统计/中性提示（零样本或报错时清晰提示）。
- **群成员编辑面（`web/src/group/GroupView.tsx` + `web/src/group/GroupEditors.tsx` + `web/src/group/cards.ts`）**：
  - 已有成员齿轮编辑面板在 `web/src/group/GroupView.tsx`（约 L706–760 与 L1985–2085）：新增 `peerNotes` 草稿态与输入框（placeholder 提示留空沿用模板），保存 `group.member.update` 时传入 `overrides.peerNotes`（空串清除覆盖）；同步检查 `web/src/group/cards.ts` 的 `kMemberPanelFields` 及 `cards.test.ts`。
  - `web/src/group/GroupEditors.tsx` 的 `AddMemberDialog`（添加成员对话框）：可选透传 `overrides.peerNotes`（保持简洁不增加必填负担）。

## 交互与分层视角

- **普通用户看到什么**：
  - 模板编辑器主表单直接呈现「同伴协作备注（仅同群其他成员可见）」与「基于协作记录生成草稿」按钮（草稿回填后需手动点保存；新建与派生模板默认留空）。
  - 群成员编辑面板可按群覆盖该成员的同伴协作备注（留空沿用模板）。
  - 群聊默认界面零新增杂乱元素；编码员在活跃工作回合中更少出现半途停手。
- **Agent 怎样协作**：
  - 群主与同群同伴在系统 L4 名录中看到除自己以外成员的协作备注，据此更合理地拆任务、给清晰验收标准或安排交叉审查；被评价成员本人完全看不到自己的备注。
  - 编码员认领工单拿到 `executionGuidance` 后大胆并行只读并一气呵成完成编辑与自测。
- **开发者在哪里查证**：
  - 同伴备注自盲与 L4 注入：`group.view`（按成员对比真实上下文）、`prompt.layers.inspect`、及 `group_prompts.rs` / `external.rs` / `acp.rs` 单测。
  - 缓存前缀稳定：`group.task.get` / `dev-group status` 的 `prefixChanged`、`prefixChangeReason` 与 `cacheHitRatio`。
  - 早退轻拉回触发与放行：`history_events(kind='premature_stop_nudged')`、`group.view` 私有过程记录与 `model.rs` 单测。

## Risks / Trade-offs

- **[Risk] 早退轻拉回误拦纯只读审查员或确实遇到工具/环境阻塞的编码员** → Mitigation：守卫限定“持有活跃工单 + 本轮实际获授 `write_file`/`edit_file` + 本步零写盘/命令/释放 + 无工具错误/非 closing + 命中确定性预算/下轮待续短语”，确定性排除 `dev-reviewer` 与报错成员；且每步硬限 1 次、不占 4 次纠偏预算、二次 `group_react` 无条件放行。
- **[Risk] 同伴备注意外泄漏给成员本人或受限调用者** → Mitigation：`peer_notes` 独立存储、绝不进入 `system_prompt` / `prompt_composition` / `caller_summary` / `templates::effective`，仅在 `group_prompts::member` 中按 `m.id != self_id` 硬过滤注入 L4，并为内置成员、Codex/ACP 外部成员及 `prompt.layers.inspect` 补齐自盲单测。
- **[Risk] `template.peerNotes.draft` 误落入 `config::change` 末尾写盘或引发锁序死锁** → Mitigation：在 `config::change` 纳入 `needs_db = true`（走 `lock_config_and_db`）并在匹配分支显式 `return` 提前返回，配合单测校验调用前后 `config.json` 字节与 DB 数据零变更。

## 验证策略

- **单元测试（自动化）**：
  - Rust `store/tests.rs` & `rpc.rs` & `route_contract.rs`：`peerNotes` 四态保存/清空/非法类型/超长拒绝/新建与派生不继承 `general` 或源模板、`config.rs::normalize`、`caller_summary`/`effective` 零泄漏、`overrides.peerNotes` 校验与空串清除、`template.peerNotes.draft` 基于真实 SQLite 表有样本与零样本只读返回（核对 `config.json` 与 DB 零变更）、`methods.json` 契约与 `check_mobile` 白名单。
  - Rust `group_prompts.rs` / `model.rs` / `external.rs` / `acp.rs` / `chat/tests.rs`：多人群双向自盲、成员覆盖优先于模板、单人群零注入、`prompt.layers.inspect` 自盲一致、外部成员 `developerInstructions`/`Role::create` 自盲一致、`group_work(claim)` 含静态 `executionGuidance`、`premature_stop_nudged` 产出合法 `tool_result` 配对 + 持久化 `history_events` + 独立于 4 次纠偏预算 + 仅触发一次且二次无条件放行、含 `run_command` 的 `dev-reviewer` 及已有工具报错成员均不触发。
  - Web Vitest (`TemplatesPage.test.tsx` / `manage/logic.test.ts` / `GroupView.test.tsx` / `cards.test.ts`)：主表单 `peerNotes` 读写/清空、派生重置为空、草稿按钮回填但不自动保存、零样本提示、成员覆盖字段透传。
- **唯一开发版真实验收（`%USERPROFILE%\.aliasagent-dev`，复用真实网关 `deepseek/deepseek-flash` 与纯 CLI）**：
  - 用纯 CLI 核对 `template.peerNotes.draft` 只读返回（零写盘）；配置两个含不同 `peerNotes` 的模板并创建真实多人群，先验 `prompt.layers.inspect` 双向自盲隔离；再向真实网关发派工请求让编码成员认领工单并连续调用工具，通过 `group.view` 与 `message.query(privateMemberId=...)` 核对原群真实上下文（双向自盲、`claim` 回执含静态 `executionGuidance`、认领首次 `auth_state_transition` 之后同一活跃工作内连续工具调用 `prefixChanged=false` 高缓存命中）；在真实可见桌面窗口通过 `workspace.show` 打开模板编辑器核对主表单区「同伴协作备注」与草稿按钮并采集非交互截图（`ALERTS=0`）。早退守卫由确定性单测验证，不把诱导真实模型产生预算焦虑作为必验项。
