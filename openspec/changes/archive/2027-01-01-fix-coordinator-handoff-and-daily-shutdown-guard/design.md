# Design: 统筹群阶段交接、同父群只读定向查阅与日常版关停护栏

## 1. 设计目标与最小改动原则

本变更严格聚焦三个已确认事实问题，不引入新表、新 RPC、新前端组件或新配置项：

1. **修复 Issue #2（`work_turn_conflict` 仅单向阻止同轮「发布后认领」）**
2. **修复 Issue #3（`cross.rs::public_read` 支持同父群只读参与者按 `requestId` 定向读取子群公开交付）**
3. **将方案 B 试跑已验通的 `daily core.shutdown` CLI 护栏与 G1c 接入指南精准合回主仓**

## 2. 关键技术方案

### 2.1 `work_turn_conflict` 单向化（`rust/core-host/src/native/chat/work.rs`）

- **现状**：`work.rs:354-367` 对 `host == actor && matches!(action, "publish" | "claim")` 对称查询相反动作，导致群主在合法 `claim` 既有工单 A 后，无法在同一步骤内为他人或下一阶段 `publish` 新工单 B。
- **修改**：将互斥判断收窄为**仅在 `action == "claim"` 时检查本 `turn_key` 内是否已存在 `action = 'publish'`**：
  ```rust
  if host.as_deref() == Some(actor) && action == "claim" {
      let conflict: bool = c.query_row(
          "SELECT EXISTS(SELECT 1 FROM work_events WHERE sid=? AND actor=? AND turn_key=? AND action='publish')",
          params![sid, actor, a.turn_key],
          |row| row.get(0),
      )?;
      if conflict {
          return Err(invalid("work_turn_conflict"));
      }
  }
  ```
- **安全不变量复核**：
  - `publish(W1) → claim(W1)` 同步：仍返回 `work_turn_conflict`；
  - `publish(W1) → claim(W2)` 跨任务/重试同步：仍返回 `work_turn_conflict`；
  - `claim(W1) → publish(W2) → claim(W2)` 同步：第三步 `claim` 命中本步 `publish` 记录，仍返回 `work_turn_conflict`；
  - `claim(W1) → publish(W2)`（带 `inviteMember` 或用于下一波 Q2 自动自领续轮）：放行，`W2` 保持 `open`（`runner = null`），不授予当前步骤任何新执行权；
  - 既有单测 `tests.rs:894-899`（原在 `work_authorization_owner_and_stale_calls` 的 `next-step` 中断言 `claim → publish` 报 `work_turn_conflict`）：直接移除该过时逆向断言以完整保留 `next-step` 后续 `member_busy` / `list len=2` / `release → re-claim` 断言不受污染，并另在独立单测函数（或独立 `stepId`）中覆盖 `claim(W1) → publish(W2)` 放行及 `claim(W1) → publish(W2) → claim(W2)` 仍返回 `work_turn_conflict`。

### 2.2 同父群只读成员按 `requestId` 定向读子群（`rust/core-host/src/native/chat/cross.rs`）

- **现状**：`public_read`（`cross.rs:399-407`）仅执行 `SELECT status FROM delegations WHERE id=? AND participant=? AND operation='send'`，同父群的只读审查员（不同 `participant` ID）传入同父群群主发出的 `requestId` 时报 `invalid_reference`。
- **修改**：将 `requestId` 归属查询改为明确校验目标群一致、调用方未撤销，并放行「发起者即调用方本人」或「同父群（非 `@caller`）内未撤销参与者发起」两种情形：
  ```sql
  SELECT d.status
  FROM delegations d
  JOIN external_participants caller
    ON caller.id = ?2 AND caller.target = ?3 AND caller.revoked IS NULL
  WHERE d.id = ?1
    AND d.target = ?3
    AND d.operation = 'send'
    AND (
      d.participant = caller.id
      OR (
        caller.source <> '@caller'
        AND d.source = caller.source
        AND EXISTS (
          SELECT 1
          FROM external_participants sender
          WHERE sender.id = d.participant
            AND sender.target = ?3
            AND sender.source = caller.source
            AND sender.revoked IS NULL
        )
      )
    )
  ```
- **边界保持不变**：
  - 独立外部调用者（`source = '@caller'`）绝不互通，仍只能查自己发起的 `requestId`；
  - 跨父群、已撤销调用方、已撤销发起方、或 `d.target != sid` 一律返回 `invalid_reference`；
  - `jobs`（`work::external_list`）仍严格要求 `a["delegate"] == true && owner == a["id"]`，只读审查员不会获得工单管理或验收权；
  - 公开消息读取仍严格遵守 `m.seq > after`（`historyAfterSeq`）与 `visibility = 'public'`。

### 2.3 CLI 日常版关停保护与 G1c 工作流接入指南合回

- 直接采用方案 B 试跑中已在 `E:\Projects\AliasAgent-Work\AliasAgent` 验证通过的两笔最小实现（不额外发明新抽象，不引入 `Docs/trial-plan-parallel-workflow.md` 临时规划文件）：
  - **CLI 关停守卫**（源提交 `063388a4`）：
    - 在 `rust/core-host/src/bin/aliasagent.rs` 解析全局/调用开关 `--allow-daily-shutdown`，在 `call` 进入读 stdin 或连核心前，若目标 profile 解析为 `daily` 且方法为 `core.shutdown` 且未显式传入 `--allow-daily-shutdown`，立即返回 `Error::Input`（退出码 `2`），提示日常正式版仅允许人类用户通过桌面窗口或托盘关闭；
    - `--profile dev`、`--profile test` 及桌面壳 `CoreShutdownSender.cs` WebSocket 调用完全不受影响；
    - `scripts/install_windows_release.ps1` 第 263、265 行两处日常版升级停服调用补传 `--allow-daily-shutdown`；
    - `rust/core-host/src/bin/aliasagent/usage.txt` 与 `rust/core-host/src/external_guide.rs` 同步说明该保护与禁止外部 Agent 关闭/重启运行中实例的约定；
    - `rust/core-host/src/bin/aliasagent/tests.rs` 补齐正反例单测（不连接实时端口 `16705`/`16706`）。
  - **G1c 工作流接入指南**（源提交 `7b8f8310`）：合入 `Docs/user-guide/workflow-onboarding.md` 时**同步删除第 179 行指向已排除临时文件 `../trial-plan-parallel-workflow.md` 的交叉引用条目**（确保主仓零断链），并通过 `python scripts/check_native_sources.py`。

## 3. 验证策略

1. **离线单测门禁**：Rust Core（`work_authorization`、`cross`、`workspace_isolation`、`mobile`）与 Rust CLI（`--bin aliasagent` 全部 48+ 用例）在 `RUSTFLAGS='-D warnings'` 下全绿；`python scripts/sync_regression_cases.py --check` 与 `python scripts/check_native_sources.py` 通过。
2. **唯一开发版真实验收（`16706`，`%USERPROFILE%/.aliasagent-dev`）**：
   - 原地重编唯一开发版（`run.bat -BuildOnly`），在实窗监控（`desktop_alerts.ps1`）下验证：
     - 新编 `aliasagent.exe --profile daily call core.shutdown --empty` 在连接前直接退出码 `2`（零触碰日常正式版 `16705`），而 `--profile dev call core.shutdown --empty` 正常礼停；
     - 统筹群真实模型端到端复验：统筹群主在认领并推进工单的同轮内直接发布审查/合入新工单不再触发 `work_turn_conflict`，且同父群只读审查员用 `group_external_read(groupId, requestId)` 成功按 `requestId` 定向读回子群公开交付（非 `invalid_reference`），从原群 `group.view` / `message.query` 核实真实工具调用与返回原件并交付实窗只读截图。
3. **Android 端影响评估**：本变更零 Web/Android 源码改动（`web/`、`android/` 与 `rpc.rs` `check_mobile` 均不变），无需重编 APK；在验收报告中如实说明影响范围。
