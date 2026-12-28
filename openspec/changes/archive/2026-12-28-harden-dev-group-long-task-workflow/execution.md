# Stage K1 (`harden-dev-group-long-task-workflow`) 执行与验收记录

> 仅经官方 CLI / 只读 SQLite 核对原群原件，不另采/复制库，保留全部原群聊天不删；`database.rs` 零修改（严格遵守 `work_restart_never_resurrects_grants` 重启安全不变量）。

## 1. 实施前审查与修订
- 独立前审子 Agent `b92f188d` 提出 5 项阻断与若干实现细节（补齐 `MODIFIED Requirements` 对齐 6 子命令/12 工具、修正 `group.delegation.get` `@caller` 回退与 `group.task.get` 分页、同行 `executions[]` 判定 `restartBlocked`/`hasUnknownOperation` 与真实 `group.work.resolve` `{groupId, id, requestId}` 模板、MCP `aliasagent_dev_group_wait`/`aliasagent_participant_receipt` 双 ID 与 `clientSendId` 统一、真实 SQLite 重启集成测试与原群实证），全部修订后复核 **`VERDICT: PASS`**。

## 2. AliasAgent 开发群实施与全量单测回归
- 经唯一开发版外部调用者 `92476551-7d34-473d-af25-a3423fda9f28` 打开开发群 `实战·阶段K1 dev-group长任务稳健化`（`df46b329-d47c-4874-8142-e4c77c6affb1`，套用 `dev-owner` / `dev-coder` / `dev-reviewer` 预设），完成全部实现与文档同步：
  - `W7086dd0b`（`done`，任务 `2.1`）：`rust/core-host/src/native/chat/independent.rs` 白名单改 `"clientRequestId requestId"`，支持 `clientRequestId` / `requestId` 双 ID 查询（返回表内真实 `r.client_key`，所有分支强制 `r.participant = ?1`），`independent/tests.rs` 补齐正负例（6/6 通过）；
  - `Wd18ed7d9`（`done`，任务 `2.2 + 2.3`）：`rust/core-host/src/bin/aliasagent/{dev_group.rs,mcp_server.rs,usage.txt,tests.rs}` 实现 `--text-file` / `--text -`（先剥离前导 UTF-8 BOM 再判空，错误统一 `Error::Input` 退出码 `2`）、`wait` 精确 `-32602` +「找不到这条回执」回退按 `requestId` 查询并回填规范双 ID、纯只读 `dev-group status` 与 MCP `aliasagent_dev_group_status`（12/6 目录、`--participant-only` 严守 6 工具）、以及 `aliasagent_dev_group_wait` / `aliasagent_participant_receipt` 双 ID 校验；
  - `Wec15494b`（任务 `2.4`）：同步更新 `Docs/user-guide/external-dev-workflow.md` 与 `Docs/user-guide/agent-management-cli.md`（并修正后者旧 9 工具描述为 6 子命令 / 12 工具）。
- 外部主 Agent 补齐 `rust/core-host/src/native/store/tests.rs` 中的真实 SQLite 重启集成测试 `work_restart_status_rpc_reports_same_row_core_restarted_and_avoids_false_positive`（验证 `w1` 重启后同行 `decision=started && live=false && endReason=core_restarted`、`w3` 视频 `decision=unknown`、以及 `w4` 历史核销 + 新 `live=true` 执行不误报）。
- 确定性回归结果：
  - `git diff -- rust/core-host/src/native/store/database.rs` 为空；
  - Rust 6-crate workspace 全量测试 **523 通过 / 0 失败 / 0 警告**（含 `aliasagent` CLI **26/26**、`independent::tests` **6/6**、`work_restart_*` **3/3**）。

## 3. 唯一开发版真实路径验收（`4.1`）
- 原地重建唯一开发版（`scripts/start_development.ps1 -BuildOnly` → `E:\Projects\AliasAgent\shell\dist\AliasAgent.Desktop.exe`，`%USERPROFILE%\.aliasagent-dev`，持续监控 stderr `desktop.alert`，全程 `ALERTS=0`）。
- 隔离实测群 `验收·阶段K1 dev-group长任务稳健化`（`groupId=9a1aa91b-43bb-4c4f-b3dd-9447e448dadb`，`ownerMemberId=b68b4aac-c07b-4004-92ce-405953c879a2`）：
  - **① `--text-file`（UTF-8 BOM + 多行中文 + 英文双引号 `"quoted-marker-K1"`）→ 短超时 `exit=5` → 服务端 `requestId` 续等 `exit=0`**：
    - `delegate-wait --timeout-ms 500` 返回 `exit=5`（`clientRequestId=k1-file-f579abe2`、`requestId=21e9fc0f-989a-48c0-ae9c-26755bbd6291`）；
    - `dev-group wait --group 9a1aa91b... --request-id 21e9fc0f-989a-48c0-ae9c-26755bbd6291` 返回 `exit=0`、`status=completed` 且规范回填双 ID；
    - 经 `message.query`（`seq=4408`）与 `group.view` 核实原群正文无前导 BOM（`startsWithBom=False`）且双引号 `"quoted-marker-K1"` 原样保留；
  - **② `--text -`（stdin 派发）**：返回 `exit=0`（`clientRequestId=k1-stdin-f253c4f3`、`requestId=f9c5752d-e221-49ad-bc73-2e702be4f054`、`status=completed`，回复 `K1-STDIN-OK`）；
  - **③ 只读 `dev-group status`**：对新群分别传 `clientRequestId` 与服务端 `requestId` 均返回 `chain=completed, delegationStatus=completed, taskPub=1`；经 `dev-group list` 只读扫描现有 dev 群命中真实重启残留群 `ad53128d-c3e0-4534-9c51-2eb0b446c2f7` 工单 `Wdee99df1-eb0f-4b62-abea-ce22e2715a2b`，精确返回 `restartBlocked=true` 与标准核销模板 `group.work.resolve`（键 `groupId,id,requestId`）；
  - **④ 本机 stdio `mcp-server`**：完整模式返回 **12 工具**、`stderrLen=0`，实调 `aliasagent_dev_group_status`、`aliasagent_dev_group_wait`（传 `requestId`）、`aliasagent_participant_receipt`（传 `requestId`）均成功（`isError=False`）；`--participant-only` 返回 **6 工具**且调用 `aliasagent_dev_group_status` 被 `-32601` 拒绝；
  - **⑤ 同窗只读 GUI 截图**：`build/history-review/stage-k1-dev-accept.png`（`2578×1558`，158,437 字节），亲眼确认 `AliasAgent 开发版` 窗口显示该群 2 笔委托（含 `"quoted-marker-K1"` 与 `K1-STDIN-OK`）；
  - 原群聊天全部保留，本组开发版进程通过 `core.shutdown` 礼停（`exitCode=0, alerts=0`）并释放端口 `16706`。

## 4. 独立后审（`4.2`）
- 独立后审子 Agent `6a930e88` 核查全部 diff 与 `database.rs` 零修改、复跑 `aliasagent` CLI 26/26（0 警告）、`independent::tests` 6/6、`work_restart_` 3/3、只读核查 `%USERPROFILE%\.aliasagent-dev\aliasagent.db` 原群 `9a1aa91b`（`seq=4408` 无 BOM 含 `"quoted-marker-K1"`、`seq=4410` stdin 两笔 `completed`）及 `ad53128d` `Wdee99df1`（`core_restarted` + `started` 原件完好）、亲眼查验实窗截图 `build/history-review/stage-k1-dev-accept.png` 及全部静态校验，返回 **`VERDICT: PASS`**。
