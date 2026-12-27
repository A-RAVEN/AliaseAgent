# `polish-dev-group-workflow`（H1）执行与验收记录

## 1. 工程与单元测试

- `cargo test --bin aliasagent`：**20 passed / 0 failed / 0 warnings**（新增 3 组测试覆盖 `dev-group list`/`wait` 参数与 Windows 路径归一化、`wait_for_delegation_with` 多轮等待 `requestId` 回填/忽略无关历史 `result`/`published` 报错/失败退出码 6/单次等待提示，以及 MCP 11/6 工具目录与数值参数校验）
- `cargo build --bin aliasagent`：原地更新 `E:/Projects/AliasAgent/rust/core-host/target/debug/aliasagent.exe`（0 warnings）
- `cargo test --workspace --locked -- --test-threads=1`（Rust 6-crate 全量）：**506 passed / 0 failed / 29 ignored / 0 warnings**（`aliasagent` 20 + `core-host` 471 + `task_cli` 1 + 音频/音乐 5 crate 共 14）

## 2. 唯一开发版真实用户路径验收

- **环境**：唯一开发版 `E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe` + `%USERPROFILE%/.aliasagent-dev`（`PID=5208`，端口 `16706`，全程持续监听标准错误流，`DESKTOP_ALERT=0`）
- **任务 3.1（`dev-group list`）**：
  - 命令：`aliasagent --profile dev dev-group list --workspace "E:\Projects\AliasAgent" --limit 20`
  - 结果：`exit=0`，`totalMatched=20`、`returned=20`、`WRONG_WS_COUNT=0`，按 `updatedAt` 降序命中真实开发群（`6227a31b`、`e2476d2c`、`369cd25b`、`806c95e7`、`07af6374` 等），`memberCount=3` 准确。
- **任务 3.2A（历史已完成委托只读续等）**：
  - 群 `e2476d2c-b407-4c6d-8121-e1024973ccc7`、`clientRequestId=856740a3-5853-4a07-90d0-f10ab6e79fc8`
  - 结果：`exit=0`、`MSGS_BEFORE=11`、`MSGS_AFTER=11`（零重发）、`requestId=2fe7ea3e-c748-49f8-97b8-13c48012ab2f`、`delivery` 与 `messages` 完整、`STDERR_LINES=0`。
- **任务 3.2B（真实多轮等待超时 `exit 5` → `dev-group wait` 只读续等 `exit 0`）**：
  - 群 `6227a31b-7410-4171-9d04-6ab2197f2fe9`（`验收·dev-group open 角色预设`）
  - 短超时委托（`--timeout-ms 4500`，跨越 ≥2 次 `2000ms` 轮询）：`exit=5`、`timedOut=true`、`status=running`、`requestId=33911d5a-e772-4ed7-9a87-c20f800aecce`、**`STDERR_LINES=1`**（仅 1 行 `正在等待委托完成，按 Ctrl+C 可停止等待`）。
  - 凭同一 `clientRequestId` 执行 `dev-group wait --timeout-ms 180000`：`exit=0`、`status=completed`、`requestId=33911d5a-e772-4ed7-9a87-c20f800aecce`、`delivery` 与 `messages` 完整、**`STDERR_LINES=1`**，无重复委托。
- **任务 3.2C（本机 Stdio MCP 实测）**：
  - 默认模式：`exit=0`、`TOOLS=11`，调用 `aliasagent_dev_group_list` 成功（`isError=false`）；使用真实游标 `5864b062-ad52-49b2-b27c-efc787d27be5:30` 调用 `aliasagent_participant_events(waitMs=1500)` 返回 `exit=0`、`isError=false`、**`STDERR_LINES=0`**。
  - `--participant-only`：`exit=0`、`TOOLS=6`，调用 `aliasagent_dev_group_list` 与 `aliasagent_dev_group_wait` 均返回 `-32601`。
- **任务 3.3（唯一开发版可见 GUI）**：
  - `workspace.show`（`{"target":"groupComposer","id":"6227a31b-7410-4171-9d04-6ab2197f2fe9"}`）与 `workspace.inspect` 返回 `matched: true`（`firstSeq=3831, lastSeq=3858, loadedCount=3`）；
  - 非交互只读截图：`build/history-review/stage-h1-dev-accept.png`（`186,141` bytes），目视核实显示「委托·已完成」与成员交付表格，全程 `ALERTS=0`；礼停后端口 `16706` 释放，全部真实聊天保留。

## 3. 独立后审与归档

- 独立后审子 agent（`71748270`）复核全部源码 diff、单测（`cargo test --bin aliasagent` 20/20，0 警告）、静态门禁与实窗截图，返回 **`VERDICT: PASS`**（零阻断项）。

