## 1. 消除等待刷屏与新增 `dev-group list` / `wait`（Implementation）

- [ ] 1.1 在 `rust/core-host/src/bin/aliasagent/participant.rs` 中抽取 `invoke_action_with_notice(..., emit_wait_notice: bool)` 与 `invoke_action_quiet(...)`，保持 `invoke_action` 原有单次提示行为不变。
- [ ] 1.2 在 `rust/core-host/src/bin/aliasagent/dev_group.rs` 中抽取共享只读等待函数 `wait_for_delegation`（内部调用 `participant::invoke_action_quiet`，CLI 路径最多输出 1 次等待提示，MCP 路径完全静默）：从 `participant receipt` 回填 `requestId`、遇到仅 `post` 的 `published`（`requestId == null`）回执立即返回 `Error::Input`（退出码 `2`）、扫描 `events` 的 `result` 时用 `is_some_and` 精确匹配 `request_id` 且不盲目强置 `Some(0)`，让 `run_delegate_wait` 与新增 `run_wait` 共用。
- [ ] 1.3 在 `rust/core-host/src/bin/aliasagent/dev_group.rs` 中新增 `ListArgs` / `parse_list_args` / `filter_and_sort_groups` / `run_list`（映射 `id -> groupId`、仅统计 `removedAt == null` 活跃成员、支持 Windows 盘符根/斜杠/大小写归一化的 `--workspace` 过滤并排除 `workspace: null`/空串、按 `updatedAt` 降序截断并返回 `{groups, totalMatched}`）以及 `WaitArgs` / `parse_wait_args` / `run_wait`（`--group`、`--request-id`/`--client-request-id`、`--caller-id`、`--timeout-ms`，纯只读不触发委托），并更新 `dev_group::execute` 注册 `list`/`wait` 及未知子命令提示。
- [ ] 1.4 在 `rust/core-host/src/bin/aliasagent/mcp_server.rs` 中将默认模式工具目录由 9 个扩充为 11 个（新增 `aliasagent_dev_group_list` 与 `aliasagent_dev_group_wait`，严格校验 `limit` 与 `timeoutMs`），将 `aliasagent_participant_*` 转发同样改为 `participant::invoke_action_quiet`（确保全部 MCP 工具等待期间零 stderr 提示），确认 `--participant-only` 严格只列 6 个 `aliasagent_participant_*` 并以 `-32601` 拒绝全部 5 个 `aliasagent_dev_group_*`。
- [ ] 1.5 更新 `rust/core-host/src/bin/aliasagent/usage.txt`（将 `未命中的模板工具记入 omittedTools` 修正为 `模板未开放而跳过的预设工具记入 omittedTools`，并补充 `dev-group list`/`wait` 明确 `--request-id` 为 `clientRequestId` 及 11 工具说明）及 `Docs/user-guide/external-dev-workflow.md`。

## 2. 单元与契约回归测试（Unit & Contract Regression）

- [ ] 2.1 在 `rust/core-host/src/bin/aliasagent/tests.rs` 补充单元测试覆盖：`parse_list_args`、`parse_wait_args`、`filter_and_sort_groups`（Windows 盘符根/分隔符/大小写、排除 `workspace: null`、只计未移除成员、降序截断与 `totalMatched`）；本地回环 mock WS 测试覆盖 `wait_for_delegation` 多轮等待（CLI 提示 ≤ 1、MCP 提示 = 0、`initial_request_id: None` 回填 `requestId` 并忽略其他历史 `result` 事件、`published` 非委托回执报错）；更新 `mcp_server_handshake_and_participant_only_filtering` 为 11 工具目录并断言 `--participant-only` 对 `aliasagent_dev_group_list`/`wait` 返回 `-32601` 与非法 `limit`/`timeoutMs` 报错。
- [ ] 2.2 运行 `cargo test --bin aliasagent` 与全量 Rust 6-crate workspace 测试（0 警告全绿），运行 `openspec validate polish-dev-group-workflow --strict`、`python scripts/sync_regression_cases.py` 与 `python scripts/sync_regression_cases.py --check`。

## 3. 唯一开发版真实用户路径验收（Real Dev-Instance GUI/CLI Acceptance）

- [ ] 3.1 原地构建开发版 `aliasagent.exe`，连接唯一开发版（`shell/dist/AliasAgent.Desktop.exe` + `%USERPROFILE%\.aliasagent-dev`，持续监控 stderr `desktop.alert`），执行 `dev-group list --workspace E:\Projects\AliasAgent` 核对命中真实开发群、`totalMatched` 与 `memberCount` 准确、未混入无关工作区。
- [ ] 3.2 验证三项真实路径：① 对已有完成委托（`e2476d2c-b407-4c6d-8121-e1024973ccc7`）执行 `dev-group wait`，确认退出码 `0`、`requestId`/`delivery`/`messages` 完整、原群消息数不增；② 真实多轮等待与超时续等：在开发版新建或复用验证群发起短超时 `dev-group delegate-wait --timeout-ms 4500`（跨越 ≥2 次 `2000ms` 轮询），核对退出码 `5`、`timedOut: true` 且 `stderr` 等待提示行 ≤ 1，再用 `dev-group wait --group <G> --request-id <clientRequestId>` 续等至退出 `0`（不重复委托、`stderr` 等待提示行 ≤ 1）；③ 本机 stdio `mcp-server` 验证 11 工具 + 调用 `aliasagent_dev_group_list` + 调用 `aliasagent_participant_events(waitMs=1500)` stderr 等待行 = `0`，以及 `--participant-only` 严格 6 工具并对 `aliasagent_dev_group_list`/`wait` 返回 `-32601`。
- [ ] 3.3 核对唯一开发版可见窗口只读状态（`workspace.show` + `workspace.inspect` + 非交互只读截图确认 `ALERTS=0`），保留全部 dev 聊天不动，正常礼停释放端口 `16706`。

## 4. 独立复审与归档（Independent Post-Review & Closeout）

- [ ] 4.1 派发未参与实施的独立子 agent 对照原始需求、源码 diff、单测与开发版实证复审通过后归档并同步主规格、RoadMap、TODO 与回归目录（运行 `sync_regression_cases.py`、`--check` 与 `check_native_sources.py`）。
