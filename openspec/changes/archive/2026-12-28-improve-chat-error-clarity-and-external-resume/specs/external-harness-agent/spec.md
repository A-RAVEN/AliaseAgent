## MODIFIED Requirements

### Requirement: 取消、进程回收与 thread 丢失恢复

取消一个在途外部 turn SHALL 优先调用外部 harness 的中断 RPC（Codex 为 `turn/interrupt`；本机 `codex-cli 0.171.0-alpha.13.2` 的 v2 schema 已核实 `TurnInterruptParams` / `TurnInterruptResponse` 存在），并在 `shutdown_timeout_ms` 内等待该 turn 以 `interrupted` 状态收尾（等待上界复用同一个配置键，不另造数）；中断 RPC 无响应、报错或超时 SHALL 兜底终止进程树。取消 SHALL 返回取消结果、MUST NOT 挂起，MUST NOT 写公开成功行。

进程被终止后若 rollout 里留下未完成的 turn，下一次起跑 SHALL 先尝试 `thread/resume`（或 ACP `session/resume`/`session/load`）；resume 成功则只发水位之后的增量、并在 resume 请求里重新供给当前 `developerInstructions`。resume 失败（rollout 被删、损坏、thread/session id 失效）SHALL 走恢复路径：区分首次建会话与失效重建会话（并在 Codex catalog 重试中保留重建标记），开新会话（`thread/start` / `session/new` 带当前人格），在首轮发请求前推送瞬态 `external.phase` 恢复提示（`phase="recovered"`，不落入 `messages` 持久化表，且首轮 MUST NOT 被 `"sending"` 阶段覆写），按需经有界字节预算（按 UTF-8 字符边界安全截断）向新会话补喂该成员严格有权查看的近期公开对话片段（群聊遵守 `visibility='public'`、`m.seq > history_after_seq`、`m.seq < trigger_msg_seq`、`visibilitySeq` 上界、`history_labels` 与外部参与者防伪造标注且绝不泄露他人私有行或本地附件路径；单聊仅取非空公开用户/助手正文），更新持久化的 thread/session id 与水位，并打一行点名旧 id 与失败原因的可归因日志。恢复 MUST NOT 假装旧历史仍存在；bootstrap 与 UI/文档 SHALL 明确说明「更早的 native 历史不在本 thread 里 / 不可恢复」。

系统 MUST NOT 为恢复发明自动重试次数或退避间隔：每次恢复由一次用户轮触发，失败就如实失败，下一轮再试。

#### Scenario: 取消优先走中断 RPC

- **WHEN** 一个外部 turn 在途时用户取消
- **THEN** 适配器发出中断 RPC；收到 `interrupted` 后该轮以 cancelled 结束，没有公开回复行

#### Scenario: 中断失败兜底杀进程

- **WHEN** 中断 RPC 超时或报错
- **THEN** 适配器终止该进程树，该轮以 cancelled 结束；后续再次起跑会重新启动进程

#### Scenario: thread 丢失后新 thread 恢复并发出不被覆写的瞬态恢复提示

- **WHEN** 持久化的 thread/session id 已失效，下一次 `thread/resume`（或 ACP `session/resume`）返回缺失错误
- **THEN** 系统开新会话、在首轮发请求前发出瞬态 `external.phase`（`phase="recovered"`，不被首轮 `"sending"` 覆写）、向新会话发送含恢复点声明与权限内有界近期公开对话片段的 bootstrap、把新 id 与水位置回数据库；日志点名旧 id 与失败原因，该轮正常完成而不是失败，且不泄露他人私有行、早于 `history_after_seq` 行或超出 `visibilitySeq` 的消息

#### Scenario: 恢复不伪造历史

- **WHEN** thread 丢失后恢复并再次提问
- **THEN** bootstrap/文档明确说明更早的 native 历史不在新 thread 里且不可恢复、所附片段仅为近期可见公开对话；MUST NOT 声称「已恢复全部历史」
