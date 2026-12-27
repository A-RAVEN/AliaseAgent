## Context

- Stage F2（`improve-dev-group-roles-and-tool-grants`）已在核心 `template.list` 响应中增加了只读字段 `rolePresets`（`dev-owner`、`dev-coder`、`dev-reviewer`），每项提供 `name`、`label`、`description`、`systemPrompt` 与基于当前运行时可用工具过滤后的 `tools` 列表。
- Stage F3（`streamline-external-agent-dev-workflow`）在 `aliasagent` CLI 中新增了客户端组合命令 `dev-group open`（[dev_group.rs](../../../rust/core-host/src/bin/aliasagent/dev_group.rs)）以及本地 stdio MCP 工具 `aliasagent_dev_group_open`（[mcp_server.rs](../../../rust/core-host/src/bin/aliasagent/mcp_server.rs)）。
- 核实核心 `group.create`（[sessions.rs](../../../rust/core-host/src/native/store/sessions.rs) + [members.rs](../../../rust/core-host/src/native/store/members.rs) + [templates.rs](../../../rust/core-host/src/native/store/templates.rs)）的既有契约：
  - `group.create` 的 `owner` 与 `members[]` 元素本就支持原子传入 `overrides: { toolsSubset?: string[], systemPromptAppend?: string }`；
  - 核心 `templates::overrides` 强制校验 `toolsSubset` 中的每项工具都必须存在于目标模板的有效 `tools` 中且无重复（即成员覆盖只能收紧、绝不能越过模板授权）。
- 当前 `dev-group open` 仅接受 `--owner <名称>:<模板>` 与 `--member <名称>:<模板>`，不生成 `overrides`，导致外部 Agent 无法在单条建群命令中直接套用 `rolePresets` 落地“群主 / 编码员 / 只读审查员”职责与工具边界。

## Goals / Non-Goals

**Goals:**
- 在 `aliasagent dev-group open` 支持向后兼容的 `<名称>:<模板>[:<角色预设>]` 成员规格；
- 在本地 stdio MCP 工具 `aliasagent_dev_group_open` 的 `owner` 与 `members[]` 中增加可选字符串字段 `rolePreset`；
- 复用 `template.list` 返回的实时 `rolePresets` 与各模板 `tools` 目录，将预设解析为 `overrides: { toolsSubset, systemPromptAppend }` 并原子嵌入 `group.create` 请求（保持 `clientRequestId` 幂等与零额外写 RPC）；
- 保证只收紧不越权（`toolsSubset = preset.tools ∩ template.tools`），并在响应 JSON 中回传结构化 `appliedPresets`（含 `omittedTools`）供外部调用方核实；
- 未指定任何预设时，不额外调用 `template.list`，保持既有调用路径与输出 100% 兼容。

**Non-Goals:**
- 不新增或修改核心 RPC 方法、数据库表结构、`template.list` 契约或 `rolePresets` 内容；
- 不新增任何 Web GUI 按钮、建群表单或弹窗；
- 不放宽 `?chat=participant` 或 `mcp-server --participant-only` 的非管理权限边界；
- 不支持在建群时通过预设扩展超出原模板授权的工具。

## Decisions

### D1：成员语法与解析规则（CLI + MCP）
- **CLI**：`parse_member_spec` 从 `split_once(':')` 演进为最多 3 段解析：
  - 2 段 `<名称>:<模板>` → `role_preset: None`；
  - 3 段 `<名称>:<模板>:<角色预设>` → `role_preset: Some(preset)`；
  - 若段数 `< 2`、`> 3` 或任一段 `trim()` 为空，返回 `Error::Input`（退出码 `2`），提示 `<名称>:<模板>[:<角色预设>]` 格式。
- **MCP**：`aliasagent_dev_group_open` 的 `owner` 与 `members.items` 新增可选属性 `"rolePreset": { "type": "string" }`；`parse_member_obj` 在缺省或 `null` 时置 `None`，若传入非字符串或空白字符串则返回 `Error::Input`。
- **备选方案对比**：曾考虑新增独立 `--owner-preset` / `--member-preset` 参数，但 `--member` 可重复多次，并行位置参数极易错位；三段式 `<名称>:<模板>[:<角色预设>]` 与成员一一绑定且完全向后兼容。

### D2：预设解析与原子嵌入 `group.create`
- 当 `args.owner.role_preset.is_none() && args.members.iter().all(|m| m.role_preset.is_none())` 时，直接沿用当前路径，不调用 `template.list`。
- 当至少一位成员指定了 `role_preset` 时，`run_open` 在 `group.create` 之前调用一次 `template.list`（`{}`）：
  1. 在 `rolePresets` 数组中按 `name` 查找对应预设；若不存在，直接返回 `Error::Input` 并列出当前核心支持的预设名，**绝不发起 `group.create`**；
  2. 在 `templates` 数组中按 `name` 查找该成员的 `templateName`；若模板不存在，直接返回 `Error::Input`（同样在建群前拦截）；同时校验命中的预设与模板对象的 `tools` 字段均为数组，若缺失或非数组则返回明确错误，不静默产出 `toolsSubset: []`；
  3. 计算 `toolsSubset`：遍历 `preset.tools`，保留同时存在于该模板 `tools` 数组中且尚未加入的工具名（保持预设顺序、天然去重）；将不在该模板 `tools` 中的预设工具记入 `omittedTools`；
  4. 计算 `systemPromptAppend`：取 `preset.systemPrompt`（非空字符串时写入）；
  5. 为该成员写入 `overrides: { "toolsSubset": [...], "systemPromptAppend": "..." }` 并直接放进 `group.create` 的 `owner` / `members[i]` 对象中。
- **关于外部模板与空交集的处理**：若目标模板本身是受限/外部模板导致 `preset.tools ∩ template.tools` 为空，仍如实写入 `toolsSubset: []`（符合只收紧不越权语义），同时在 `appliedPresets` 的 `omittedTools` 中显式列出未命中的预设工具，外部调用方立即可见、不静默隐瞒。
- **为何不走建群后补 `group.member.update`**：`group.create` 本身带 `clientRequestId` 事务与幂等去重；若拆分多步写入，中途失败会留下半配好的群，且重放同一 `clientRequestId` 时会破坏一致性。

### D3：返回结构与向后兼容
- `run_open` 保留现有顶层字段（`groupId`、`title`、`workspace`、`ownerMemberId`、`members`、`callerId`、`participantId`、`clientRequestId`）。
- 当本次请求至少有一位成员指定了预设时，在返回 JSON 中增加 `appliedPresets` 数组（仅包含指定了预设的成员，按 `owner` 优先、其余按 `members` 传入顺序排列），每项包含：
  ```json
  {
    "name": "代码审查员",
    "templateName": "general",
    "rolePreset": "dev-reviewer",
    "toolsSubset": ["read_file", "list_dir", "..."],
    "omittedTools": []
  }
  ```
- 未指定任何预设时，可省略 `appliedPresets`（或保持原字段不变），确保旧调用方零破坏。

## 交互与验收视角

- **普通用户看到什么**：在开发版 GUI 打开该群后，群聊主区与平时一致（无新增按钮/弹窗）；点击右侧成员齿轮打开成员设置时，可直观看到 `dev-owner` / `dev-reviewer` 已勾选对应只读+命令工具子集（未勾选 `write_file` / `edit_file`）且附加了角色职责提示词，`dev-coder` 已勾选 12 项开发工具。
- **Agent 如何协作**：外部编程 Agent 只需一条 `dev-group open`（或 MCP `aliasagent_dev_group_open`）即可拉起职责清晰、权限收紧的开发群，随后直接走 `dev-group delegate-wait` 派工与验收。
- **开发者在哪查证**：
  - 单元测试：纯函数覆盖 `parse_member_spec`、`resolve_preset_overrides`、`build_create_params` 与 MCP `tools/list` / `parse_member_obj`（含未知预设、未知模板、部分交集、重复/空段、`--participant-only` 边界）；
  - 真实产品验收：原地构建开发版配套 `aliasagent.exe`，连唯一开发版（`shell/dist/AliasAgent.Desktop.exe` + `%USERPROFILE%\.aliasagent-dev`），执行真实 `dev-group open --owner ...:general:dev-owner --member ...:general:dev-coder --member ...:general:dev-reviewer`（复用已有 `caller.list` 身份或按需省略 `--caller-id`，并验证未知预设拦截负例），用 `group.list` 按新建 `groupId` 读回三名成员持久化的 `overrides` 与 `effective.tools` / `effective.systemPrompt`（重点核对 `dev-reviewer` 与 `dev-owner` 不含 `write_file`/`edit_file`），再经 `workspace.show` + `workspace.inspect` 定位并在唯一开发版可见窗口截取只读 GUI 证据。

## Risks / Trade-offs

- **[Risk] 核心旧版本 `template.list` 不含 `rolePresets` 字段** → Mitigation：解析时若 `rolePresets` 缺失或为空数组，返回清晰 `Error::Input` 提示核心未提供角色预设，不静默忽略预设直接建出未收紧权限的群。
- **[Risk] 用户传入含多个冒号的模板名** → Mitigation：AliasAgent 模板名实务中不含冒号；解析严格限制 2 或 3 段并在非法段数时给出明确语法提示；MCP 路径使用独立 `rolePreset` 字段，完全不受分隔符影响。
- **[Risk] `group.create` 幂等重放时若模板工具后续变更导致 `digest` 改变** → Mitigation：同一 `clientRequestId` 重放本就要求请求内容一致；核心会返回 `request_conflict` 明确暴露差异，而不是静默改写已建群的权限。
