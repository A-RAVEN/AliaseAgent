# Change: 修复统筹群阶段交接与跨群只读审查摩擦，并合入日常版关停护栏与工作流接入指南

## Why

在 Windows `1.9.0` 正式版上完成「方案 B 多职能统筹群 + 双 Git Worktree 并行」首次真实端到端试跑时，验证了双子群 100% 墙钟重叠并行交付，但也直接暴露了两处高频协作摩擦（已分别登记为 [Issue #2](https://github.com/A-RAVEN/AliaseAgent/issues/2) 与 [Issue #3](https://github.com/A-RAVEN/AliaseAgent/issues/3)），同时试跑仓 `E:\Projects\AliasAgent-Work\AliasAgent@71a69b1` 产出的两项 RoadMap 真实成品（日常版 `core.shutdown` CLI 安全护栏与 G1c 工作流接入指南）需要合回正式主仓 `E:\Projects\AliasAgent`：

1. **Issue #2（`work_turn_conflict` 误伤统筹交接）**：`rust/core-host/src/native/chat/work.rs:354-367` 在同一 `turn_key` 内对群主的 `publish` 与 `claim` 做全群双向互斥，导致统筹群主在认领并推进既有工单 A 后，无法在同轮内为审查员发布新工单 B（或在结单 A 后发布下一阶段工单 C），流程两次被迫中断并返回退出码 `7`，需外部反复 `dev-group resume` 续推。
2. **Issue #3（同父群只读审查员无法按 `requestId` 定向读子群）**：`rust/core-host/src/native/chat/cross.rs:399-407` 的 `public_read` 仅允许发起委托的 `participant` 本人按 `requestId` 查询，导致同父群的只读 `审查员` 调用 `group_external_read(groupId, requestId)` 时被拒 `invalid_reference`，只能退而拉取整条公开时间线。
3. **试跑成品合回正式主仓**：将方案 B 试跑中已通过 48 项 CLI 单测与 4,913 文件源码检查的「`aliasagent --profile daily call core.shutdown` 默认退出码 2 拒绝 + `--allow-daily-shutdown` 显式放行（含 `install_windows_release.ps1` 与 `external_guide.rs`）」与「G1c `Docs/user-guide/workflow-onboarding.md` 工作流接入指南」合回正式主仓（不带入试跑临时文件 `Docs/trial-plan-parallel-workflow.md`）。

## What Changes

- **收窄 `work_turn_conflict` 为单向防自发自领（修复 Issue #2）**：
  - 保留「同一调度步骤（`turn_key`）内已 `publish` 后再尝试 `claim`（含跨工单与重试）严格返回 `work_turn_conflict`」的安全红线；
  - 允许群主在已 `claim` 既有工单的同一轮内合法调用 `group_work(publish)` 发布新的 `open` 工单（`runner=null`，不授予本轮新执行权；若同轮发布后再尝试 `claim` 仍返回 `work_turn_conflict`）。
- **放行同父群只读成员按 `requestId` 调用 `group_external_read`（修复 Issue #3）**：
  - 在 `cross.rs::public_read` 中，当调用方持有目标子群有效未撤销 `read` 权限，且目标 `requestId` 对应 `delegations` 记录属于同一目标子群、由同父群（`source <> '@caller'` 且 `d.source = caller.source`）内未撤销的参与者发起时，允许只读查询该委托的公开状态与公开消息（严格遵守 `historyAfterSeq`，不放宽管理/验收/工单列表权限，不开放跨父群或 `@caller` 委托）。
- **合入 CLI 日常版关停保护与 G1c 工作流接入指南**：
  - CLI `call core.shutdown` 在 `--profile daily`（含默认 `daily`）下默认在读 stdin/连核心前返回退出码 `2` 并提示仅人类用户可通过桌面窗口或托盘关闭；仅当显式传入 `--allow-daily-shutdown` 时放行（供发布脚本升级停服使用）；`--profile dev` / `--profile test` 及桌面壳 WebSocket `core.shutdown` 不受影响；
  - `scripts/install_windows_release.ps1` 两处日常版停服调用补传 `--allow-daily-shutdown`；
  - `rust/core-host/src/external_guide.rs` 明确禁止外部 Agent 关闭或重启用户运行中的 AliasAgent；
  - 新增 `Docs/user-guide/workflow-onboarding.md`（不合入临时规划文档 `Docs/trial-plan-parallel-workflow.md`）。

## Impact

- Affected specs:
  - `group-task-authorization`（MODIFIED：修订「群主发布与认领互斥」场景为单向阻止同轮先发后领、放行已领工单后同轮发布新开放工单）
  - `coordinator-group-workspace-workflow`（ADDED：同父群只读成员按委托 `requestId` 定向读取子群公开交付）
  - `agent-management-cli`（ADDED：日常正式版 CLI 关停保护 `--allow-daily-shutdown` 与外部提示词声明）
- Affected code & docs:
  - `rust/core-host/src/native/chat/work.rs`、`rust/core-host/src/native/chat/tests.rs`
  - `rust/core-host/src/native/chat/cross.rs`、`rust/core-host/src/native/store/workspace_isolation.rs`（或 `cross` 对应测试）
  - `rust/core-host/src/bin/aliasagent.rs`、`rust/core-host/src/bin/aliasagent/usage.txt`、`rust/core-host/src/bin/aliasagent/tests.rs`、`rust/core-host/src/external_guide.rs`
  - `scripts/install_windows_release.ps1`、`Docs/user-guide/workflow-onboarding.md`
- **无 Web 界面与 Android 客户端代码改动**：移动端 RPC 守卫（`check_mobile`）保持原样，不涉及 UI 改动；唯一开发版实路径验收在 `16706` 核实统筹群一次委托不中断跑通 + CLI 拦截实测。
- **关联外部追踪**：实施并验收归档后关闭 GitHub [Issue #2](https://github.com/A-RAVEN/AliaseAgent/issues/2) 与 [Issue #3](https://github.com/A-RAVEN/AliaseAgent/issues/3)。
