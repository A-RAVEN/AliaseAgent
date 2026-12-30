## ADDED Requirements

### Requirement: 五层系统提示词确定性加载、外部执行器去重与 KV Cache 冻结

系统 SHALL 在加载成员会话配置时经单一事实源按固定顺序组装五层系统提示词：L0 全局规则文件（`{dataRoot}/AGENTS.md`）→ L1 工作区项目规则文件（按群/会话级 `loadWorkspaceInstructions` 开关默认开启，从 Git 仓根逐级向下至当前 `workspace`，无 Git 仓时仅查 `workspace`，每级优先 `AGENTS.md`、同级缺失时回退 `CLAUDE.md`）→ L2 群共享数据库片段 → L3 既有模板/成员快照、群公告（`prompt_common_notes`）、私有备注与实例追加（保持既有内部顺序）→ L4 运行时协议（身份、路由、工作目录与常驻要求，不可被 L0–L3 覆盖）。系统 SHALL 校验文件规范路径（含 Windows 扩展路径规范化与组件级前缀比对）不得经符号链接逃逸出数据根或允许仓根，复用 `fold::tokens` 按模型上下文窗口比例（10%）派生 L0+L1 文件层预算（不得使用写死的绝对 token 上限），对 Codex / Antigravity（ACP）外部执行器成员默认跳过 L1 避免与外部执行器原生加载重复，并在同一活跃轮次/工具循环内冻结已加载文本不重读磁盘；跨轮因规则文件或群片段变更导致前缀变化时，`gateway_attempts` 的 `prefixChangeReason` SHALL 归因为 `prompt_layers_changed` 且不得误触发 `CacheGuard` `unexpected_prefix_mutation` 告警；`group.view` 对所有未移除成员（含外部执行器）统一返回只读 `promptLayers` 与 `promptLayersHash`。

#### Scenario: 仓根与子目录规则按层级加载且同级回退 CLAUDE.md

- **WHEN** 会话工作区位于 Git 仓子目录 `repo/sub`，`repo/AGENTS.md` 与 `repo/sub/CLAUDE.md` 存在且 `repo/sub/AGENTS.md` 不存在
- **THEN** 内置网关成员的系统提示词按 L0 → `repo/AGENTS.md` → `repo/sub/CLAUDE.md` → L2 → L3 → L4 顺序组装；若同目录同时存在 `AGENTS.md` 与 `CLAUDE.md`，仅加载 `AGENTS.md`；当 L0、L1、L2 均为空时，组装正文与此前行为逐字节一致。

#### Scenario: Codex / Antigravity（ACP）外部执行器默认跳过 L1 工作区规则防重复

- **WHEN** 同一群内包含内置网关成员与 Codex / Antigravity（ACP）外部执行器成员且工作区存在 `AGENTS.md`
- **THEN** 内置网关成员加载该工作区 `AGENTS.md`，外部执行器成员在 L1 跳过该文件（`group.view` 与 `prompt.layers.inspect` 均标为 `status: "skipped"`、`reason: "external_harness_native_discovery"`）但仍正常接收 L0 全局规则与 L2–L4。

#### Scenario: 单轮工具循环内修改磁盘规则不击穿当前 KV Cache，跨轮变动合法归因

- **WHEN** 成员在同一活跃工作多步工具调用期间工作区 `AGENTS.md` 或群共享片段被修改
- **THEN** 该轮剩余工具调用继续复用冻结前缀保持 `prefixChanged = false`；下一轮新请求加载更新后内容时 `prefixChanged = true`、`prefixChangeReason = "prompt_layers_changed"` 且 `cacheAnomaly = null`。

#### Scenario: 超大规则文件按模型窗口比例截断并拒绝符号链接逃逸

- **WHEN** 规则文件超过模型窗口 10% 派生预算，或 `workspace/AGENTS.md` 为指向仓根外文件的符号链接
- **THEN** 超预算文件按 UTF-8 字符边界截断并附文件路径提示（元数据标 `truncated`），符号链接逃逸文件被拒绝加载（元数据标 `skipped`），会话不中断。
