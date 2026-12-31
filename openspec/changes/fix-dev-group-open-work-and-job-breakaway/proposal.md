## Why

外部 Agent 在 Windows 11 实战使用 `aliasagent 1.8.9 dev-group` 时触发并提交了 GitHub [Issue #1](https://github.com/A-RAVEN/AliaseAgent/issues/1)，暴露出三处直接导致误判结果或打断无人值守任务的确定性可靠性缺陷：
1. 群主在首轮委托仅发布 `open` 工单、未 `@编码员` 就结束发言时，`dev-group delegate-wait` / `wait`（以及跨轮 `dev-group resume`）直接返回 `status: completed` 与退出码 `0`，容易让外部调用方误判全部交付已完成。
2. 对旧版（P1 前）Codex / Antigravity 模板套用 `:dev-owner` 时，`omittedTools` 如实列出 `read_file`/`list_dir` 等模板确实未勾选的网关桥接工具，但未向调用方解释“群聊中外部执行器运行于只读沙箱且禁用原生命令、所有文件/命令走模板勾选的 AliasAgent 工具桥”这一机制及补勾方法，导致调用方困惑。
3. Windows 下 `dev-group ... --auto-start-background` 调用 `CreateProcessW` 未带 `CREATE_BREAKAWAY_FROM_JOB`，当父命令执行器使用 `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` 并在 `delegate-wait` 超时（退出码 `5`）关闭作业时，会连带强杀后台核心，导致在途任务重启后全部变为 `interrupted`。

## What Changes

- **修复 Windows `--auto-start-background` 被父 Job Object 误杀（Issue #1 Part 2）**
  - 在 `rust/core-host/src/bin/aliasagent/dev_group.rs`（`spawn_detached_desktop`）调用 `CreateProcessW` 时优先附加 `CREATE_BREAKAWAY_FROM_JOB`；若父 Job Object 禁止 breakaway（返回 `ERROR_ACCESS_DENIED`），使用重新构造的命令缓冲与 `PROCESS_INFORMATION` 自动回退为不含该标志的常规启动，并在 `stderr` 打印一条明确警告（提醒父环境可能随 CLI 退出终止后台核心，建议先独立启动桌面端）。
- **防止未结单工单被 `dev-group delegate-wait` / `wait` / `resume` 静默判为成功（Issue #1 Part 1a）**
  - 在 `dev-group delegate-wait` 与 `dev-group wait` 的终态收敛检查中，当核心 `delegations.status == "completed"` 且回执 `delivery.works` 中存在任意非终态工单（状态不属于 `done` / `cancelled` / `withdrawn` / `rejected` / `failed`）时：
    - 保持 `status: "completed"` 如实反映核心状态，但在 stdout JSON 中新增 `incompleteWorks: true`、`unfinishedWorks: [...]` 与可读 `hint`；
    - 返回独立非零退出码 **`7`**（`incomplete_works`），并通过上层调用入口向 `stderr` 输出一行明确提示。
  - 在 `dev-group resume` 中同步纳入退出码 `7` 契约：除承接 `wait_for_delegation_with` 对本轮 `delivery.works` 的检查外，若 `wait_for_delegation_with` 返回 `0` 且原待续 `pending_works` 非空，再执行一次只读 `group.work.list` 复核原 `pending_works` ID 集合，防止前轮 `open` 工单因本轮未被认领（不在新 `requestId` 的 `delivery.works` 中）而漏检并静默退出 `0`。
  - 仅在无未结单工单（如纯问答无工单、全部工单已终态、或 `delegate-wait`/`wait` 无 `can_read` 不含 `delivery`）时保持退出码 `0`。
  - 同步在 `rust/core-host/src/native/store/templates.rs` 收紧 `dev-owner` 角色预设提示词一句：要求发布工单后在同轮明确 `@` 对应编码员或审查员接手，不得仅留未派工的 `open` 工单收尾（同时以 CLI 退出码 `7` 作为确定性程序兜底）。
- **增强外部执行器模板（`codex` / `antigravity`）套用 `rolePreset` 缺工具时的如实诊断（Issue #1 Part 1b）**
  - 严守群聊只读沙箱与“只收紧不越权”边界（不删除或伪造 `omittedTools`，不跳过 `overrides.toolsSubset`）：当 `dev-group open` 对 `providerKind` 为 `codex`/`antigravity` 的模板套用 `rolePreset` 且 `omittedTools` 非空时，保留真实 `toolsSubset` 与真实 `omittedTools`，并在 `appliedPresets` 项补充 `providerKind` 与可读 `hint`（同时在 `stderr` 输出一条提示），明确告知群聊中外部执行器运行于只读无网沙箱且文件/命令依赖模板勾选的 AliasAgent 工具桥，如为旧模板漏勾请通过模板编辑或 `template.save` 补勾。
- **同步文档与回归清单**：更新 `usage.txt`、`external_guide.rs`、`Docs/Regression/core.md`、`Docs/user-guide/external-dev-workflow.md` 并同步回归目录。

### 用户视角变化（遵守产品第一原则）

- **用户与外部 Agent 看到的结果**：
  - `dev-group delegate-wait` / `wait` / `resume` 遇到“只开 `open` 工单未派活”或“续跑后原 `open` 工单仍未推进”时不再静默退出 `0`，而是以退出码 `7` 和 `unfinishedWorks` 明示缺口。
  - 给旧版缺工具的 Codex 模板套 `:dev-owner` 时，既有真实的 `omittedTools` 清单，又有一眼看懂的沙箱桥接 `hint` 告知怎么补齐模板工具，不撒谎也不破坏只读权限收紧。
  - 在带 Job Object 的命令 runner 里用 `--auto-start-background` 跑超时（退出码 `5`）后，后台核心继续存活，`dev-group wait` 可无缝接续等待而不把在途任务打成 `interrupted`。
- **真实依赖与验收前提**：本机 Windows 11 环境、唯一开发版桌面壳/核心/CLI 与真实 Windows Job Object API 测试（零用户登录弹窗，不依赖额外实体手机）。

## Capabilities

### New Capabilities
- 无。

### Modified Capabilities
- `agent-management-cli`: 新增 `dev-group delegate-wait` / `wait` / `resume` 的未结单工单退出码 `7` 与 `incompleteWorks`/`unfinishedWorks` 诊断（含 `resume` 跨轮 `group.work.list` 复核）、`dev-group open` 对外部执行器模板缺工具时的如实沙箱桥接 `hint`，以及 Windows `--auto-start-background` 的 `CREATE_BREAKAWAY_FROM_JOB` 脱管与受限回退警告。

## Impact

- **CLI (`rust/core-host/src/bin/aliasagent/`)**：`dev_group.rs`、`usage.txt`、`external_guide.rs`、`tests.rs`。
- **Core (`rust/core-host/src/native/`)**：`store/templates.rs`（`dev-owner` 预设文案 1 句增强）。
- **文档与回归**：`Docs/Regression/core.md`、`Docs/user-guide/external-dev-workflow.md`（同步运行 `scripts/sync_regression_cases.py`）。
