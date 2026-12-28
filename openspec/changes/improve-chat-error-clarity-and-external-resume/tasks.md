## 1. 实施前审查与准备

- [x] 1.1 启动独立只读子 Agent（`bd94b68a`）对本 change 执行前审并逐项修订工件（已修复 `emit_phase("recovered")` 首轮不被 `"sending"` 覆写与 Codex catalog 重试累积 `is_recovered`、`recovery_bootstrap` 补齐 `visibilitySeq`/实际 `trigger_msg_seq`/单群聊显式分支/UTF-8 字符边界截断与 `MODIFIED Requirements` 对齐、精确标注 Web 错误接入点及 3 处原始错误串守卫与 `GroupView.test.tsx:1190,1202` 更新、补齐回归手册同步步骤，已交回 `bd94b68a` 复核并获 `VERDICT: PASS`）。

## 2. 后端外部重建恢复与 Web 错误归口实现（优先交由 AliasAgent `1.8.3` 开发群执行；按序在 K2 之后串行实施）

- [ ] 2.1 在 `rust/core-host/src/native/chat/external.rs`、`external/acp.rs` 与 `external/delivery.rs` 区分首次建会话与旧会话失效重建（`ThreadOpen { id, fresh, recovered }`，并在 Codex catalog 重试循环累积 `is_recovered |= opened.recovered`）；在 `turns()` 首轮当 `recovered == true` 时发送瞬态 `emit_phase(turn, "recovered", ...)` 并跳过该首轮 `"sending"` 覆盖；在 `deliver()` 中仅当 `recovered == true` 时按需调用 `recovery_bootstrap`，按 16 KiB UTF-8 字符安全预算、显式区分群聊（`visibility='public'`、`m.seq > history_after_seq`、`m.seq < trigger_msg_seq`、`visibilitySeq` 上界、`history_labels`、外部参与者标注、自身公开回复标注、`format_public` 零本地路径）与单聊（非空公开 `user`/`assistant` 正文），同时保留「更早的 native 历史不在本 thread 里 / 不可恢复」边界声明。
- [ ] 2.2 新增 `web/src/chat/userError.ts` 纯函数错误格式化层，统一剥离 `[-32xxx]` JSON-RPC 前缀并映射已知内部错误码/外部协议错误为清晰中文说明（保留原始 `detail`）；接入 `App.tsx`（含 `:151 errorText` 与 `:1082-1084 turn.failed`）、`SendProgress.tsx`（保留 `:48-55` 原始去重匹配）、`ContextSources.tsx`（保留 `:79 context_retention_budget` 原始匹配）、`GroupEditors.tsx`（严守 `:259 /^\[-?\d+\]/` 不改，仅格式化 `:89`/`215` 展示层）、`GroupView.tsx` 与 `GroupCorrectionNotice.tsx`（`:66` 改为 `'群主路由同步'`，保留 `:113` `<details>` 原始 `step.error`），并同步更新 `GroupView.test.tsx:1190,1202` 断言。
- [ ] 2.3 同步更新 `Docs/known-bugs.md`，关闭已解决的「外部 `thread/resume` 失败重建后缺少上下文恢复点标记」与「内部错误/协议术语偶发直达聊天流」条目。

## 3. 确定性单测与全量回归

- [ ] 3.1 在 Rust 新增单测验证：Codex `thread/resume` 缺失（含 catalog 重试保留 `recovered`）与 ACP `session/resume` `-32002` 触发 `recovered=true` 与首轮 `emit_phase("recovered")`（不被 `"sending"` 覆写）、`recovery_bootstrap` 群聊严格排除他人 `private-to-author` 行 / `<= history_after_seq` / `> visibilitySeq` / 本地附件路径及单聊 `triggerSeq=None` / 跳过空工具行 / UTF-8 多字节截断；在 Web 新增 Vitest 单测覆盖 `userError.ts` 全部映射、3 处原始串守卫、`GroupCorrectionNotice`（含 `<details>` 保留原文）及 `external.phase="recovered"` 渲染与清除。
- [ ] 3.2 运行全量 Rust 6-crate workspace 测试（`cargo test --workspace`）与 Web `tsc --noEmit && npm run build && npm test`，确认全部通过、0 警告且 `compaction_plan.rs` 零修改。

## 4. 唯一开发版真实路径验收与独立复审

- [ ] 4.1 原地重建唯一开发版（`E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe`），在 `%USERPROFILE%/.aliasagent-dev` 下持续监控 stderr `desktop.alert`（须 `ALERTS=0`）：① 验证真实 Web 界面与开发版核心交互正常，并通过一次无副作用真实错误路径核对错误展示无 `[-32602]` / `group_route` 泄露；② 使用修好的 `scripts/capture_windows_release_window.ps1` 在 Windows PowerShell 5.1 下截存实窗 GUI 截图并保留原群聊天不删；③ 如实记录本机 `codex.auth.status` 状态与真实外部账号实跑边界（不发起登录）。
- [ ] 4.2 运行 `python scripts/sync_regression_cases.py` 同步回归手册并核对新增/修订场景，再运行 `python scripts/sync_regression_cases.py --check`、`python scripts/check_native_sources.py` 与 `openspec validate improve-chat-error-clarity-and-external-resume --strict`，由未参与实施的独立子 Agent 完成交付复审并获 `VERDICT: PASS`。
