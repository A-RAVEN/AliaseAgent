## ADDED Requirements

### Requirement: 纯 CLI 提供 `participant listen` 实时监听与 `caller.direct.open` 直聊房管理能力
纯 CLI（不引入 `mcp-server`）SHALL 提供以下完整外部交互命令与文档入口：
- 新增 `aliasagent participant listen` 子命令，复用 `ALIASAGENT_CALLER` 与本机凭据校验，仅通过命令行参数传参（不读取 stdin，避免无人值守挂起），支持持续流式输出（每批事件按单行 NDJSON 立即 flush 到 stdout，进程存活期间在 AliasAgent 显示「在线」，收到 Ctrl+C/SIGINT 后干净退出并切为「离线」）、单次阻塞等待（`--once` / `--wait-ms <毫秒>`）、可选游标（`--cursor <游标>`）与可选单群过滤（`--group <群名>` / `--group-id <群ID>`）。
- 管理 RPC `caller.direct.open` 与 `caller.list`（含 `online` 与 `directGroupId` 字段）在 `aliasagent call` 与离线结构化帮助目录中完整注册并可离线查询。
- `aliasagent --help` 与同源可复制外部 Agent 提示词（`external_guide`）同步包含 `participant listen` 与外部直聊房的基础用法说明。

#### Scenario: 纯 CLI 持续监听与单次等待均按约定输出结构化 JSON
- **WHEN** 外部 Agent 运行 `aliasagent participant listen` 或 `aliasagent participant listen --once --wait-ms 5000`
- **THEN** 持续模式在连接建立后保持在线并将到达的事件批次以单行 JSON（NDJSON）即时输出至 stdout；单次等待模式在收到首个事件批次或超时后输出单个 JSON 对象并以退出码 `0` 结束

#### Scenario: 离线帮助与外部 Agent 提示词包含直聊与监听入口
- **WHEN** 离线执行 `aliasagent --help`、`aliasagent guide external-agent` 或查询 `caller.direct.open` 帮助
- **THEN** 输出均包含 `participant listen` 与 `caller.direct.open` 的纯 CLI 用法，且不提及已移除的 `mcp-server`
