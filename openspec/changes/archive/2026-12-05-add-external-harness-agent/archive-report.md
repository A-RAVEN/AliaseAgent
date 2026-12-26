# 归档报告（change `add-external-harness-agent`）

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

> 归档动作已由用户 2026-12-05 明确授权。本报告是**归档执行记录**：按 CLAUDE.md 的规矩先同步 9 份 delta 进 `openspec/specs/`，再移动目录；文中数字均为实测，没跑的写明没跑。

## live 是否真跑

**真跑，通过。** 命令：

```
历史窗口测试 --tags live --run-skipped integration_test/live_external_harness_test -d windows
```

- 实测环境：MSIX `OpenAI.Codex_26.1120.6357.0_x64__2p2nqsd0c76g0` 的 `codex.exe`，`codex-cli 0.171.0-alpha.13.2`（`source=msix`），ChatGPT 登录态。
- 结果：`All tests passed`（6m27s）。
- `read_image` 结论（`test/live_visual/external-harness-live.png`）：发现链命中 MSIX、握手成功、`model/list` 返回 8 个模型与 low/medium/high/xhigh/max/ultra 档位、真实 Codex 在工作区写出 `live_external_probe.txt`（内容 `EXTERNAL_HARNESS_OK`）、`turn/interrupt` 后状态 `interrupted`、非 git 工作区被接受、dispose 后 `thread/resume` 成功、token usage 通知到达、群聊经 MCP `group_react` 落公开行「外部 live 回复」、取消状态 `cancelled`。截图是真实读取数列成的一张卡片，不是伪造的 UI 截图。
- 唯一的环境边界：本机代理环境变量会让 Codex 的 MCP HTTP 客户端把 127.0.0.1 也走代理（`HTTP 502`）。已在 `ExternalMcpInjection.environment` 自动为子进程注入合并后的 `NO_PROXY`（含 127.0.0.1 / localhost / ::1），并补了 MCP server 的 GET SSE；修复后 `mcpServerStatus/list` 显示 `aliasagent tools=[group_react], toolsError=null`。

## delta 同步（先同步，再归档）

| 能力 | 落点 | 说明 |
|---|---|---|
| `external-harness-agent` | **新建** `openspec/specs/external-harness-agent/spec.md` | 带 `## Purpose`（外部 harness = provider 特殊类型；首接 Codex；Gemini 只留接口；Claude Code 不做；外部成员权限与内置完全对齐——全工具面经 MCP 桥、可任群主）；9 条 ADDED 要求全并入 `## Requirements`。正文与 delta 的 ADDED 部分逐行比对 **322 行、0 差异**。 |
| `agent-config` | **替换**「Provider definition」整块（含全部场景） | 加入 `kind` 分流、Codex provider 的 `command` / 两个超时、模板 provider 仍必填/已定义、HTTP provider 专属键忽略口径。 |
| `provider-model-discovery` | **追加**「Codex 型 Provider 的模型与档位发现」 | 主 spec 原有 7 条要求未动。 |
| `agent-runtime` | **替换**「统一创建、注册与销毁 Agent」整块 + **追加**「Codex provider 的执行分流」 | 统一运行接口、外部实例不建投影/压缩上下文；模板 `tools` 照常做 `ToolCatalog` 校验并经桥暴露。 |
| `agent-group-chat` | **追加**「外部 harness 成员」 | 调度/mention/并行/群主路由同语义；增量投递；成员卡无环 +「外部」徽标；覆盖层三项；**外部成员可任群主**。 |
| `session-persistence` | **追加**「外部线程列（schema v14→v15）」 | 四列可空无回填、唯一行写、切模板/重建清空。 |
| `agent-template-management` | **替换**「模板字段在保存前校验」整块 + **追加**「Codex provider 模板的桌面端只读呈现」 | Codex 分支保留工具名校验、不套五档白名单/窗口校验；桌面端只读提示。 |
| `user-documentation` | **追加**「外部 harness agent 的用户文档」 | 新文档、README 索引、`configuration.md` 键表、可失败守卫；写明可任群主/全工具面。 |
| `web-management-ui` | **追加**「Codex 型 Provider 的管理与探测」+「模板编辑器的 provider 驱动模型与档位」 | Providers 页类型与探测；模板编辑器模型/档位下拉 + 工具子集勾选保留；无「种类」下拉。 |

- 同步前（2026-12-05，归档前实测）：**69 passed, 0 failed (69 items)**。
- 同步后（9 份落地后实测）：**70 passed, 0 failed (70 items)**。
- `openspec validate add-external-harness-agent --strict` 同步后仍输出 `Change 'add-external-harness-agent' is valid`。
- 新建/改写的 9 份主 spec 全部 UTF-8 **无 BOM**（文件头无 `EF BB BF`）。

## 14.x 返工批（2026-12-05 用户裁定：原始需求未交齐，不是新需求）

- tasks.md：**71/71 已勾选**，无未勾选项；14.1–14.7（通用工具桥、工具执行上下文、单聊注入、外部群主、模板工具勾选恢复、文档同步、全量回归+真机验收）全部完成。
- 14.7 全量回归：原版命令（见迁移前记录） 实际输出 `+1737 ~7: All tests passed!`（1737 通过、7 跳过；日志 `E:\Temp\full_final_14.log`）。
- 真机两轮验收（真实应用 `http://127.0.0.1:16705/`、真 Edge、真核心、真 Codex CLI 0.171.0-alpha.13.2、用户真实 ChatGPT 登录态；脚本 `E:\Temp\gui_accept3.mjs`，逐次轮询 OBS、失败截图）：
  1. **外部群主路由**：外部成员「小柯」被设为群主，用户发消息后群主合并轮经 MCP `group_route` 交卷，内置成员「小析」按名单收窄起跑并回复；截图 `E:\Temp\accept3_owner.png`。视觉验收：成员卡同时有「群主」「外部」徽标、无占用环；生效结果 `provider=codex, 模型=gpt-6.2-sol, 思考=/low, 工具经 MCP 桥暴露（受模板勾选与工具子集约束）`；时间线为「小柯」路由后「小析」公开回复。
  2. **外部成员经桥用浏览器工具**：单聊切到同一 Codex 模板，Codex 经 `mcp__aliasagent__browser_navigate` 打开 `https://example.com`，最终文本给出页面标题 `Example Domain` 与首行正文；截图 `E:\Temp\accept3_browser.png`。视觉验收：工具卡 `mcp__aliasagent__browser_navigate` 状态为完成，最终文本与工具返回的页面文字一致（不是模型背诵）。
- 14.x 消灭的旧口径：外部成员**可担任群主**、可经 MCP 桥使用模板勾选的**全部应用工具**、成员覆盖层 `tools` 子集照常生效；「不能当群主」「工具不适用」「v1 缩水」不再作为限制（旧「不能担任群主」条目已按用户裁定标为废案，本报告不再把它列为已知限制）。

## MCP 键名缺陷：根因与修复

- **症状（2026-12-05 真机抓包）**：真实 Codex 的 rmcp 客户端调用 `tools/list` 时整份清单反序列化失败，所有应用工具对模型不可见（不是某一个工具不可见）。
- **根因**：桥出口直接透传 `ToolCatalog` / Anthropic 形态的工具定义——schema 键名是 snake_case `input_schema`，且带 Anthropic 专属键。MCP Tool 规范要求 `name` / `description` / `inputSchema`（camelCase）；rmcp 对键名严格，一颗坏键让**整份** `tools/list` 失败。
- **修复**：`ExternalMcpServer._toolsFor` 出口统一经 `_asMcpTool` 归一化——只保留 `name` / `description` / `inputSchema`，schema 同时接受 `inputSchema` 与 `input_schema` 两种来源；其它键丢弃，并按「工具名+键集合」每个组合只打一行日志（`tools/list` 会被频繁轮询，不刷屏）。应用工具与 `group_react` / `group_route` 走同一出口。
- **回归证据**：`test/integration/external_mcp_server_test` 断言工具对象键集合恰为 `{name, description, inputSchema}`、序列化结果不含 `input_schema`、丢弃键有日志。修复前该文件 **7 passed / 2 failed**（`E:\Temp\red_14_7_mcp_keys.log`），修复后 **9 passed**（`E:\Temp\green_14_7_mcp_keys.log`）；单文件复跑 **7 passed**（`E:\Temp\mcp_keys_extra.log`）。

## design「待实测」回填情况

已回填到 `design.md` 的「live 实测回填（2026-12-05）」一节，摘要：

- 已核实：中断 → `turn/completed interrupted`；非 git 工作区不要求 git；MSIX 发现与真实模型目录；真实 turn 建文件；`thread/resume` 成功；token usage 通知到达；临时 `CODEX_HOME` 复制 `auth.json` 可复用登录；真实 MCP 客户端需绕过代理且 `group_react` 可交卷。
- 部分核实：`developerInstructions` 字段被接受，但未用行为实验证明人格生效/覆盖；usage 字段到本产品计数的映射未逐字段断言；MCP 是否强制 `Mcp-Session-Id` 未单独隔离。
- 仍未知（未测）：`ThreadStartParams.config` 覆盖范围；杀进程留半个 turn 后 resume；rollout 删除/损坏时 resume 的错误形状；真实 `taskkill /T` 的进程树孤儿检查；`daemon`/`proxy`；`model/list` 无网络/未登录路径。

## 旧口径残留自检

- 在 9 份已同步主 spec 里 grep `不能担任群主|不能当群主|工具不适用|工具对 Codex provider 不适用|外部成员暂不能|v1 不能|v1 只|tools 忽略|群主选择入口对外部成员禁用`：命中仅出现在**显式禁止句/废案说明**（`external-harness-agent` 的 Purpose、`agent-group-chat` 的「旧『不能当群主』为已否决废案」、`user-documentation` 的「MUST NOT 再出现……」），**没有一条把旧口径当正面规范**。
- 另有 `user-documentation` 群主一章的 `v1 只做「谁回应」不做任务分解` 是 `persistent-group-owner` 既有条文（与本 change 无关，早于本次同步存在），未改动；它不是外部 harness 的旧口径。

## 已知限制（不因本 change 消失）

- 仅支持 Codex；Claude Code 不做，Gemini 后续。
- 外部 harness **自带**的工具由外部程序执行，工作区边界对自带工具无效（经桥转发的应用工具仍由本产品 sidecar 执行）；**没有沙箱、没有审批提示、不可撤销**。
- 不转发图片附件（界面提示「图片未发送」）。
- turn 失败后下一轮可能重复投递同一批公开行。
- thread 丢失后更早的 native 历史不可恢复。
- 仅保存模板不重建实例，不会热更新运行中的外部成员。
- 每个外部成员一个 Codex 进程；MCP 令牌走 loopback，本机其它进程拿到令牌可冒充该成员。
- Codex 版本/协议变化可能导致适配失败（真实版本已额外发出若干未识别通知，适配器只记录一次、不崩）。
