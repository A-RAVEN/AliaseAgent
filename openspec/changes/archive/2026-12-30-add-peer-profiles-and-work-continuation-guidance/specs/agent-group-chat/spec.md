## ADDED Requirements

### Requirement: 多人群静态成员名录向同伴展示本人不可见的协作备注

在多人群（活跃成员数大于 1）中装配成员的 L4 静态运行时系统提示词（`group_prompts::member`，覆盖内置网关成员、外部 Codex/ACP 成员、`group.view` 与 `prompt.layers.inspect`）时，系统 SHALL 收集当前群内所有**其他活跃成员**（严格满足 `m.id != self_id`）的非空生效同伴协作备注（优先取 `overrides.peerNotes`，其次取模板 `peer_notes`），并以静态列表形式附在群成员名录之后。

该注入 MUST 严格遵守以下边界：
- **本人不可见（硬自盲）**：成员 `self_id` 自己的同伴协作备注 MUST NOT 出现在 `self_id` 自身的系统提示词、外部 `developerInstructions`、本成员 `group.view` 真实上下文或 `prompt.layers.inspect` 结果中。
- **单人群与空备注零注入**：单人群（活跃成员数为 1）或同群其他成员均无非空备注时，MUST NOT 注入同伴协作备注标题或占位行。
- **静态层零破缓存与锁安全**：同伴协作备注在加载配置后填充进 L4 静态层（不改变 `group::Member.revision` 哈希、不在持数据库锁期间获取配置锁），仅在模板或成员覆盖配置修改时经由 L4 `prompt_layers_hash` 感知变化；同一活跃工作内连续后续工具调用期间 MUST NOT 引起系统提示词前缀抖动。

#### Scenario: 多人群内同伴备注双向自盲隔离

- **WHEN** 多人群包含成员「甲」（备注“甲的备注”）与成员「乙」（备注“乙的备注”），分别检查两人的实际模型输入系统提示词（含外部成员 `developerInstructions`）、`group.view` 真实上下文与 `prompt.layers.inspect`
- **THEN** 「甲」的 L4 成员名录包含「乙：乙的备注」且绝不包含「甲的备注」；「乙」的 L4 成员名录包含「甲：甲的备注」且绝不包含「乙的备注」

#### Scenario: 单人群或同伴均未填写备注时不注入额外文本

- **WHEN** 单人群的唯一成员配置了 `peer_notes`，或多人群中所有其他成员的 `peer_notes` 均为空
- **THEN** 系统提示词中不出现「同伴协作备注」段落，与未配置该字段时保持一致

#### Scenario: 同伴备注不破坏活跃工作内 KV Cache 静态前缀

- **WHEN** 已配置同伴备注的多人群成员认领工单进入活跃态后，在同一活跃工作内连续执行多步工具调用
- **THEN** 除认领首次解锁允许的 `prefixChangeReason = "auth_state_transition"` 外，其后同一活跃工作内连续请求的 `prefixChanged` 保持为 `false`，系统提示词前缀逐字节稳定

### Requirement: 工作认领回执提供无单轮工具次数上限说明并实施单次有界防早退守卫

成员通过 `group_work(action="claim")` 成功认领工单时，系统 SHALL 在回执中返回固定静态文本字段 `executionGuidance`（不含任何动态计数或时间戳），明确告知当前工作回合没有单轮工具调用次数上限、鼓励同轮并行调用只读工具并在完成必要修改与验证后再用 `group_react` 交卷。`dev-coder` 角色预设 SHALL 同步包含一致的简洁指引。

对于内置网关的非群主成员，系统 SHALL 在交卷路径实施**每步最多一次、独立于既有协议纠偏预算**的确定性防早退轻拉回守卫：仅当以下条件全部同时满足时触发：
1. 当前步骤尚未触发过早退轻拉回；
2. 当前成员持有活跃认领工单（`work_execution` 非空）且本轮实际可用工具清单包含文件写工具（`write_file` 或 `edit_file`，确定性排除含 `run_command` 的纯只读审查员）；
3. 本步尚未执行成功的写盘、命令或工单释放/完成/撤回操作，且未发生工具失败或处于 `closing` 收尾态；
4. 提交的 `group_react(pass=false)` 正文命中确定性的工具预算受限或“明确未完成且留待下轮继续”子串判定。

触发时，系统 SHALL 跳过 `control.accepted` 暂不公开该消息，落库持久化历史事件 `premature_stop_nudged`，并将固定静态提醒作为该次 `group_react` 调用的配对 `tool_result` 返回给模型（保持 `tool_use`/`tool_result` 协议完整、不修改静态系统前缀、不消耗原有协议纠偏次数上限）。同一成员在同一工作步骤中再次提交 `group_react` 时，系统 MUST 无条件放行，严禁形成循环拉回；纯只读成员（含拥有 `run_command` 的 `dev-reviewer`）、本步已有工具失败或已执行写盘/命令的成员 MUST NOT 被该守卫拦截。

#### Scenario: 认领工单回执包含固定静态 `executionGuidance`

- **WHEN** 群成员调用 `group_work(action="claim")` 认领工单
- **THEN** 回执 JSON 同时包含 `unlockedTools` 与固定静态字符串 `executionGuidance`（明确说明无单轮工具次数上限、鼓励完成修改与验证后再交卷），且跨不同认领调用逐字节一致

#### Scenario: 持活跃工单具备写工具却空手因预算焦虑早退仅触发一次轻拉回且二次无条件放行

- **WHEN** 已获授 `write_file`/`edit_file` 的内置编码成员持有活跃认领工单，本步仅做只读查询且无工具报错，并提交 `group_react(pass=false, message="工具预算有限，修改尚未完成，下一轮继续")`
- **THEN** 首次提交不公开，系统落库 `history_events(kind='premature_stop_nudged')` 并返回配对 `tool_result` 静态提醒明确无单轮工具次数上限（不消耗原有协议纠偏预算）；若成员随后仍再次提交 `group_react`（例如说明真实阻塞），系统无条件放行公开，不会再次拦截

#### Scenario: 仅只读工具成员（含 `dev-reviewer`）、已报错成员与已执行修改成员不受早退守卫拦截

- **WHEN** 仅获授只读工具与 `run_command`（无 `write_file`/`edit_file`）的审查员、本步已有工具报错的成员、或本步已执行过 `edit_file`/`run_command` 的编码员提交 `group_react(pass=false, message="部分项尚未完成，下一轮继续")`
- **THEN** 系统不触发早退轻拉回，直接按正常流程公开提交
