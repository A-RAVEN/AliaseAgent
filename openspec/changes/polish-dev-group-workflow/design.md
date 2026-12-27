## Context

- `rust/core-host/src/bin/aliasagent/participant.rs::invoke_action` 在进入长轮询等待分支时，只要局部变量 `waiting == false` 就会打印 `eprintln!("正在等待新事件，按 Ctrl+C 可停止等待")`。
- `dev_group.rs::run_delegate_wait` 在等待终态期间以 `2000ms` 步长循环调用 `participant::invoke_action(endpoint, &caller_id, "events", ...)`，导致每次循环都是全新调用、`waiting` 重新从 `false` 起步，每 2 秒向 stderr 重复打印一次提示；同时 `mcp_server.rs` 调用 `aliasagent_participant_events` 也经由 `participant::invoke_action` 触发相同 stderr 输出。
- 当前 `dev-group` 仅有 `open`、`delegate-wait`、`summary` 三项子命令；当 `delegate-wait` 因长编码任务超时返回退出码 `5` 时，调用方只能改用管理侧 `task wait`，且无法用 `dev-group` 列出已有开发群。

## Goals / Non-Goals

**Goals:**
- 消除 `dev-group delegate-wait`、`dev-group wait` 与 `mcp-server`（全部 11/6 工具）等待期间的重复/多余 stderr 刷屏，同时保持直接调用 `aliasagent participant events` 的单次交互提示不变；
- 提供纯只读 `dev-group list` 与 `dev-group wait` 子命令及对应 MCP 工具 `aliasagent_dev_group_list` / `aliasagent_dev_group_wait`；
- 严格维持 `mcp-server --participant-only` 仅 6 个 `aliasagent_participant_*` 工具及以 `-32601` 拒绝一切 `aliasagent_dev_group_*` 的边界；
- 修正 `usage.txt` 中 `omittedTools` 离线说明措辞。

**Non-Goals:**
- 不新增或修改核心 RPC 方法、不改 `?chat=participant` 协议、不改 SQLite schema；
- 不新增任何 Web GUI 元素。

## Decisions

### D1：静默等待控制（CLI + MCP 全路径）
- 将 `participant.rs::invoke_action` 拆出内部实现 `invoke_action_with_notice(endpoint, caller_id, action, input, emit_wait_notice: bool)`：
  - 原 `invoke_action(...)` 保持默认 `emit_wait_notice = true`（确保 `aliasagent participant events` 行为 100% 不变）；
  - 新增 `invoke_action_quiet(...)` 传 `emit_wait_notice = false`；
  - `dev_group.rs` 的共享只读等待循环 `wait_for_delegation(...)` 统一使用 `invoke_action_quiet` 轮询 `events`，仅在 CLI 非静默模式下首次进入等待时至多打印 1 次提示（MCP 路径传 `emit_cli_notice = false`）；
  - `mcp_server.rs` 转发全部 `aliasagent_participant_*` 工具（含 `aliasagent_participant_events`）时也改调 `participant::invoke_action_quiet`，确保 MCP stdio 模式下零等待提示写往 stderr。

### D2：`dev-group wait` 只读续等与 `request_id` 回填（防误判终态）
- 抽取 `wait_for_delegation(endpoint, group, caller_id, client_request_id, initial_request_id, timeout_ms, emit_cli_notice)`：
  - `run_delegate_wait` 提交一次 `participant delegate` 后进入 `wait_for_delegation`；
  - `run_wait` **绝不调用 `participant delegate`**，直接以调用方传入的 `--group` 与 `--request-id`（别名 `--client-request-id`，均为 `clientRequestId`）调用 `wait_for_delegation`；
  - **关键回填与守卫**（避免 `initial_request_id == None` 时历史 `events` 误命中或漏读 `messages`）：
    1. 首次 `participant receipt` 返回后，立即计算 `request_id = initial_request_id.or_else(|| latest["requestId"].as_str().map(str::to_owned))`，且后续每次刷新 `latest` 若 `request_id` 仍为 `None` 继续回填；
    2. 若 `request_id.is_none() && latest["status"].as_str() == Some("published")`（说明该 `clientRequestId` 是普通 `post` 而非 `delegate`），立即返回 `Error::Input`（退出码 `2`），不空转至超时；
    3. 扫描 `participant events` 中的 `event == "result"` 时，必须使用 `request_id.as_deref().is_some_and(|req| ev["requestId"].as_str() == Some(req))`（严禁 `is_none_or` 误匹配同群更早的其他委托结果）；若命中事件后刷新 `latest` 仍非终态，仅当 `ev["status"]` 可映射到终态退出码时使用该退出码，不盲目强置 `Some(0)`；
    4. 到达终态后，凭借已回填的 `request_id` 调用 `participant read` 返回完整 `messages` 与 `delivery`。
  - 退出码与默认超时（`DEFAULT_WAIT_TIMEOUT_MS = 60_000` ms）与 `delegate-wait` 保持一致。

### D3：`dev-group list` 只读查询与路径归一化过滤
- 参数：`[--workspace <目录>] [--limit N]`（`limit` 默认 `20`，范围 `1..=200`）。
- 调用管理 RPC `group.list`（`{}`），对返回 `groups` 数组执行确定性纯函数 `filter_and_sort_groups`：
  - 映射 `g["id"]` → `groupId`，`memberCount` 仅计数未移除成员（`m["removedAt"].is_null()`，测试夹具缺省 `removedAt` 视为活跃）；
  - 当提供 `--workspace` 时：排除 `workspace` 为 `null` 或空字符串的群；路径归一化将所有 `\` 转为 `/`、合并连续 `/`、去掉非根路径尾随 `/`（保留 Windows 盘符根如 `e:/` 与 POSIX `/`），Windows 下做 ASCII 小写不区分大小写精确匹配；
  - 按 `updatedAt`（`i64` 毫秒，缺省按 `0`）降序稳定排序，记录过滤后总数 `totalMatched`，再截取前 `limit` 条。
- 返回单个 JSON：`{"groups": [{"groupId", "title", "workspace", "ownerMemberId", "memberCount", "updatedAt"}], "totalMatched": N}`。

### D4：MCP 目录扩展、参数校验与受限边界
- `mcp_server.rs::tools_catalog(false)` 扩充为 11 工具，新增：
  - `aliasagent_dev_group_list`（可选 `workspace` 字符串、`limit` 整数 `1..=200`，非法类型或越界直接返回输入错误，不静默回落）；
  - `aliasagent_dev_group_wait`（必填 `groupId`、`clientRequestId`，可选 `callerId`、`timeoutMs` 正整数且 `<= i64::MAX / 1000`，非法值直接返回输入错误）。
- `tools_catalog(true)` 与 `handle_rpc(..., participant_only = true, ...)` 严格维持 6 个 `aliasagent_participant_*` 工具，并对全部 5 个 `aliasagent_dev_group_*` 返回 `-32601`。
- 同步更新 `dev_group.rs` 未知子命令报错提示为 `dev-group open | list | delegate-wait | wait | summary。详见 --help。`。

## 交互与验收视角

- **普通用户看到什么**：GUI 零新增入口；用户在开发版看到的群与历史不受影响。
- **Agent 如何协作**：外部 Agent 可 `dev-group list --workspace E:\Projects\AliasAgent` 查找已有开发群，长任务超时后用 `dev-group wait` 凭原 `clientRequestId` 续等，终端与 MCP stderr 均无刷屏。
- **开发者如何查证**：
  - 单元测试覆盖 `parse_list_args`、`parse_wait_args`、`filter_and_sort_groups`（Windows 盘符根/斜杠/大小写、排除 `workspace: null`、仅计活跃成员、降序截断与 `totalMatched`）、`wait_for_delegation` 多轮等待（含本地回环 mock WS 验证 CLI 提示 ≤ 1、MCP 提示 = 0、`initial_request_id: None` 回填且不误匹配历史 `result`、`published` 报错退出 2）、MCP 11/6 目录与 `-32601` 拒绝；
  - 唯一开发版实测：`dev-group list --workspace E:\Projects\AliasAgent` 命中真实开发群；历史已完成委托 `dev-group wait` 返回 `0` 且含非空 `requestId`/`delivery`/`messages`、原群消息数不增；真实短超时多轮等待（`dev-group delegate-wait --timeout-ms 4500` 跨越 ≥2 次 `2000ms` 轮询 → `stderr` 等待行 ≤ 1 且退出 `5` → `dev-group wait` 续等至退出 `0` 且不重复委托）；本机 stdio `mcp-server` 验证 11 工具 + `aliasagent_dev_group_list` + `aliasagent_participant_events(waitMs=1500)` stderr 等待行 = `0` + `--participant-only` 6 工具及 `-32601`。

## Risks / Trade-offs

- **[Risk] 既有 `tests.rs` 单测（`mcp_server_handshake_and_participant_only_filtering`）硬编码 9 工具数组** → Mitigation：同步更新为 11 工具顺序数组，并为新增 2 个管理工具补充 `--participant-only` 的 `-32601` 拦截断言（`route_contract.rs` 仅核对桌面 RPC 路由，不受影响）。
- **[Risk] 误将服务端 `requestId` 当成 `clientRequestId` 传给 `dev-group wait --request-id`** → Mitigation：在 `usage.txt` 与 `Docs/user-guide/external-dev-workflow.md` 明确标注 `dev-group wait --request-id` 接收与 `delegate-wait --request-id` 相同的 `clientRequestId`。
