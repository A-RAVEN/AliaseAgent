## 1. 核心数据表、`caller.ensure` 与跨工作区硬校验

- [x] 1.1 `[主 Agent 直做：紧急隔离热修，避免与运行中 Batch 1 统筹群冲突]` 在 `rust/core-host/src/native/store/database.rs` 与 `schema.sql` 新增 `caller_workspace_bindings` 表；在 `rust/core-host/src/native/chat/independent.rs` 与 `rpc.rs` 实现本机独占 RPC `caller.ensure`（先完成全部 SQL `INSERT` 再在 `tx.commit()` 前调 `caller_key::create`、盘符根回退与碰撞去重、不入 `check_mobile` 白名单返回 `-32601`），并在 `caller.list` 返回 `boundWorkspace`。
- [x] 1.2 `[主 Agent 直做]` 在 `rust/core-host/src/native/chat/independent.rs` 实现 `enforce_caller_workspace_scope`（按 `session_id + caller_id` 放行自身直聊房、存在目录走 `canonical_dir` 消除 8.3 短路径、已回收目录走词法规范化、任一命中 `sessions.workspace`/`source_root` 即放行、兼容 `allowedWorkspaces == []`），并接入 `rust/core-host/src/native/store/cross.rs::grant`、`independent.rs::access()`（严格置于 `caller()` 与 `participation::access()` 之后，防止未授权探测泄露路径）以及 `query_caller_events`（循环推进 `raw_last_seq` 防 `LIMIT 100` 饥饿）。

## 2. 并发监听冲突硬拒与 `--takeover` 接管

- [x] 2.1 `[主 Agent 直做]` 改造 `rust/core-host/src/native/mod.rs` 的 `Presence` 与 `register_caller_listener` / `unregister_caller_listener`：保留同连接 `by_peer` 防自踢检查，按 `(caller_id, scope)` 检测冲突（全局或同群冲突、不同单群不冲突），默认返回 `caller_listener_conflict`，显式 `takeover: true` 在同锁内原子移除冲突 `peers` 与 `by_peer` 并关闭旧连接（`4008` `"taken_over"`）且保持在线无闪烁；在 `independent.rs::listen()` 接入并严校布尔 `takeover` 参数。

## 3. CLI 自动解析、文档登记与离线回归测试

- [x] 3.1 `[主 Agent 直做]` 更新 `rust/core-host/src/bin/aliasagent/dev_group.rs`（`open` 先 `group.create` 再按返回的 `workspaceIsolation.sourceRoot`/`workspace` 调 `caller.ensure`；`delegate-wait`/`wait`/`resume` 按目标群确定性解析唯一外部委托方，多委托方时同步查 `caller.list` 比对 `boundWorkspace` 与 `sourceRoot`/`workspace`，`wait` 支持 `includeArchived: true` 回退，无解/歧义退 2）、`participant.rs`（`listen --takeover` 及 `4008` 关闭帧 stderr 提示）、`usage.txt`、`methods.json`、`tests/fixtures/public_extensions_v1.json` 与 `external_guide.rs`（同步更新 `external_guide.rs:264-279` 断言）。
- [x] 3.2 `[主 Agent 直做]` 同步更新 `independent/tests.rs:1862-1870`（改用两个不同单群测引用计数），并补齐 Rust 单元测试与集成测试：覆盖 `caller.ensure` 幂等/盘符根/撤销重建、`check_mobile` 拒绝 `caller.ensure`（`-32601`）、跨工作区（含 `RepoA2` 前缀逃逸）`grant` 与运行时 `post`/`delegate`/`read` 硬拒、未授权探测仍返回统一 `DENIED`、`git_worktree`（活跃与已回收）与直聊房放行、`query_caller_events` ≥ 100 条失配群事件不饿死、同 `callerId` 并发监听冲突硬拒 / 不同单群并发放行 / `--takeover` 接管无离线抖动、`dev-group` 自动解析（含子目录 `--isolate git-worktree` 与多委托方 `boundWorkspace` 消歧/歧义退 2）。

## 4. 唯一开发版真实路径验收、独立复审与归档

- [x] 4.1 `[主 Agent 直做]` 同步 `Docs/Regression/`（`python scripts/sync_regression_cases.py`），运行全量 Rust 6-crate `-D warnings` 测试、`openspec validate --strict`、`sync_regression_cases.py --check`、`check_native_sources.py`。
- [x] 4.2 `[主 Agent 直做]` 原地更新唯一开发版（`16706`、`%USERPROFILE%\.aliasagent-dev`）完成真实路径验收（`desktop.alert = 0`）：
  - 不传 `--caller-id` 对临时目录 `RepoA` 执行两次 `dev-group open --workspace` 验证幂等绑定同一专属 `callerId`，并验证 `dev-group resume --dry-run` / `wait` 省略 `--caller-id` 自动解析；
  - 用该 `callerId` 跨目录尝试授权/操作 `RepoB` 群被服务端硬拒绝（`caller_workspace_mismatch`）；
  - 启动第一个 `participant listen` 后，第二个同 `callerId` 无 `--takeover` 被硬拒（`caller_listener_conflict`），带 `--takeover` 成功接管并断开旧连接。
- [x] 4.3 `[主 Agent 直做]` 派未参与实施的子 Agent 独立复审最终交付并归档（待本轮并行任务均完成后再另行提交推送并发布正式版）。
