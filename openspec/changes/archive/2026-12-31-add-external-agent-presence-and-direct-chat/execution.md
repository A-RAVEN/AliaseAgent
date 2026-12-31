# Execution Record: `add-external-agent-presence-and-direct-chat`

## 1. 交付摘要

已完整实现并验收外部 Agent 在线态（`participant listen` + WebSocket Ping/Pong 保活 + 内存引用计数注册表 + `caller.presence` 实时广播）、零内部成员 1 对 1 外部直聊房（`external_direct_rooms` + `caller.direct.open` + 文本/图片/通用文件零模型直传 + 固定边界守卫 + `participant read` 附件元数据隔离）、普通多人群仅 `@外部Agent` 短路唤醒与混合 `@` 双生效、桌面壳无正文 `external_message` 气泡，以及 Web 前端直聊房/在线点/一键直聊入口/`@` 外部参与者候选弹层。

## 2. 离线测试与静态门禁证据

| 门禁项 | 命令 | 结果 |
| --- | --- | --- |
| Rust 工作区（`-D warnings`） | `RUSTFLAGS=-D warnings cargo test --locked --manifest-path rust\Cargo.toml --workspace -- --test-threads=8` | **全部通过**：CLI 42/42（含 `participant_listen_args_help_and_external_guide`、`offline_discovery_matches_the_frozen_public_contract`、`route_contract::*`）、Core 648/648（含 `direct_room_*`、`normal_group_external_only_mention_*`、`participant_listen_*`（含移动端 `rpc::route` `group.list`/`session.list` 保留 `online` + `avatarSeed` 并剥离 `callerId` 与 `caller.presence.directGroupId`）、`multi_listener_broadcast_wakes_second_group_filtered_listener_immediately`、`bridge::tests::participant_ping_timeout_closes_unresponsive_socket`）、0 warnings |
| 桌面壳测试 | `dotnet test shell/test/AliasAgent.Desktop.Tests/AliasAgent.Desktop.Tests.csproj` | **全部通过**：224/224（含 `ExternalMessageNoticeParsesDeduplicatesSuppressesActiveRoomAndRoutesClick`） |
| Web 构建与 Vitest | `cd web && npm run build && npx vitest run --maxWorkers=4` | **全部通过**：`tsc --noEmit` + `vite build` 成功；75/75 文件、897/897 用例通过（含 `directExternal.test.tsx` 6/6、`tokens.test.ts` 0 违规） |
| 回归手册与原生源码校验 | `python scripts/sync_regression_cases.py --check && python scripts/check_native_sources.py` | **全部通过**：3070 场景同步一致，4884 文件通过原生源码校验 |

## 3. 本机唯一开发版实路径与真实窗口验收（独立于离线测试）

- **实例与数据根**：唯一开发版 `E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe --profile dev`，数据根 `C:\Users\76956\.aliasagent-dev`，端口 `16706`；全程零触碰日常正式版（端口 `16705`）。
- **实时告警监控**：全程重定向标准错误流监控 `desktop.alert`，结果 **`DESKTOP_ALERT_COUNT=0`**。
- **验收 A（在线态与 1 对 1 直聊房全链路）**：
  - 调用者：`DirectAcceptAgent`（`callerId = 54f3a1e5-df21-40aa-8030-0140cabe78cc`）。
  - 直聊房：`groupId = 8f418ecd-55ae-431f-a4d1-79cbc9d5890b`（`participantId = b5412aed-1f32-4970-8aa8-9dfad628d067`、`directExternal = true`、`ownerKind = "none"`），二次调用 `caller.direct.open` 幂等返回 `created = false`。
  - 真实 `aliasagent --profile dev participant listen --caller-id 54f3a1e5-df21-40aa-8030-0140cabe78cc` 输出首行 NDJSON `{"callerId":"...","cursor":"caller:...:0","listening":true,"online":true}`；`caller.list` 报告 `online = true`。
  - 实窗只读截图（在线态）：`build/history-review/direct-chat-online-accept.png`（顶栏绿点「在线」、左侧栏绿点、底部「外部 AGENT 直聊」入口、零「成员视图」/零缺主提示/零右栏）。
  - 上传 `accept-preview.png`（`image/png`）与 `accept-notes.txt`（`text/plain`）均经 `attachment.upload(allowAnyFile=true)` 落入开发根 `attachments/`；`group.send` 返回 `status = "delivered", triggerSeq = 10212`；监听进程即时收到 `event = "mention", eventId = 87, directExternal = true`；`core.ping(activityCounts=true)` 的 `gatewayAttempts` 增量 **`0`**；`message.query` 与 `participant read` 均返回正文及 2 个附件元数据（`mime0 = image/png, mime1 = text/plain`）。
  - 外部调用者经 `participant post` 回复（`status = "published"`），实窗只读截图：`build/history-review/direct-chat-reply-accept.png`（用户消息内联渲染 PNG 缩略图与 TXT 文件芯片，外部回复以「DirectAcceptAgent · 外部参与者（应用外）」气泡呈现）；切到普通群 B 后再次 `participant post` 验证非前台同群通知路径，无 `desktop.alert`。
  - 终止监听进程后，`caller.list` 自动切回 `online = false`，实窗只读截图：`build/history-review/direct-chat-offline-accept.png`（顶栏灰点「离线」+ 轻量离线提示条 + 侧栏灰点）。
- **验收 B（普通多人群仅 `@外部Agent` 短路唤醒）**：
  - 真实普通双成员群：`groupId = 0ec7470e-1d4f-45dc-b3cb-a47be3a33776`（`实路径验收 B：普通群仅@外部短路`，群主 `48e9b998-1ccb-4df9-8480-36758724dd7d`，外部参与者 `fda12d48-4f55-4cf2-abd1-54520b08f02a`）。
  - 发送 `@DirectAcceptAgent 实路径验收 B：仅外部点名短路，不应触发内部成员回复。`：`group.send` 返回 `status = "delivered"`，监听进程即时收到 `event = "mention", eventId = 88, directExternal = false`，`core.ping(activityCounts=true)` `gatewayAttempts` 增量为 **`0`**，原群 `group.view`（`snapshot = null`）与 `message.query`（`internalReplies = 0`）核实零内部模型回复。
- **清理与范围限制**：
  - 经 `core.shutdown` 优雅关闭开发实例，`AFTER_PORT_16706 = 0`、`PORT_16705 = 1`；全部真实测试会话保留在开发版 `%USERPROFILE%\.aliasagent-dev` 供用户直接查看。
  - **范围限制**：本次验收不包含实体手机真机测试（移动端 `caller.presence` / `group.list` / `session.list` / `session.rename` 递归剥离 `callerId` 与保留 `online`/`avatarSeed` 由 4.1 协议单测覆盖）。

## 4. 独立复审记录

- **前审**：`External Direct Chat Pre-Reviewer`（`920ac879-f91e-4608-b217-5a1026072c14`）— 修复全部 7 项阻断与 6 项非阻断后复核 **`VERDICT: PASS`**。
- **后审**：`External Direct Chat Independent Post-Reviewer`（`f09fdd62-b0c2-4981-a3f1-cb38b1fd614e`）— 首轮发现 4 项真实阻断（`notify_caller_presence` 误查 `s.archived_at`、移动端 `filter_group_links` 早剥离 `callerId` 影响 `online`/`avatarSeed`、`wake_caller` 用 `notify_one` 导致多连接丢唤醒、普通群 `@` 弹层混入 `sourceKind='member'`）及 4 项打磨；全部修复并重跑全量 Rust（CLI 42/42、Core 648/648）、Shell（224/224）、Web（75 文件 / 897 用例）全绿后交回原复审者复核通过，最终结论 **`VERDICT: PASS`**。
