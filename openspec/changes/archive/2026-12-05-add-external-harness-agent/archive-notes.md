# 归档注意事项（change `add-external-harness-agent`）

> 本文件给**归档那一步**用；归档动作本身需用户单独发话，不在本 change 的 apply 内执行。

## 前置关系

- 本 change **无前置 change**。
- 与 `add-background-command-jobs` 只参考了进程管理模式（懒启动、显式终止、完成等待、可观察状态），**不依赖**它先落地；外部进程全在 Dart 侧用 `dart:io` 管理，不改 C++ 异步 subprocess / job 登记处。
- 与 `add-agent-mcp-registration` **无交集**（那个是「我们当 MCP client 接外部工具」，本 change 是「我们当 MCP server 给外部 harness 提供 `group_react`」）。

## 归档时必须做的事

1. **先同步 delta，再移动目录**（CLAUDE.md 的归档规矩）。
2. 新建主 spec `openspec/specs/external-harness-agent/spec.md`，**必须带 `## Purpose`**，写明：
   > 外部 harness 是 provider 的一种特殊类型，首接 Codex；Gemini 后续、Claude Code 不做。
   然后把本 change `specs/external-harness-agent/spec.md` 的 ADDED 要求并入。
3. 其余八份 delta 按 `## ADDED / ## MODIFIED / ## REMOVED` 规则同步进主 spec：
   - `agent-config`
   - `provider-model-discovery`
   - `agent-runtime`
   - `agent-group-chat`
   - `session-persistence`
   - `agent-template-management`
   - `web-management-ui`
   - `user-documentation`
4. 同步后跑 `openspec validate --specs`，把**同步前 / 同步后**的总数写进归档报告。

## 归档报告要写

- live 是否真跑：
  - 跑了：贴 `test/live_visual/external-harness-live.png` 的 `read_image` 结论与真实 Codex 版本；
  - 没跑：写「本机无 codex CLI，已留跳过证据」并贴 `test/live_visual/external-harness-skip.txt`。
- `openspec validate --specs` 同步前后总数。
- design「待实测 / Open Questions」里哪些已回填（逐条写「已核实 = 什么」），哪些仍是已知限制/未验证。
- 已知限制：只支持 Codex、不做本产品压缩/占用环、不转发图片、无沙箱/审批/撤销、MCP 令牌 loopback 信任边界。**注意**：归档必须在 14.x 返工批（完整工具面 + 外部群主，2026-12-05 用户裁定）完成之后进行；「外部成员不能当群主」是被用户否决的废案（台账 #30），归档报告 MUST NOT 再把它列为限制。
