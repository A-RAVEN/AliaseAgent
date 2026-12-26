## Purpose

> **禁止额外采集对话数据。** 涉及真实对话时，只用现有 CLI 逐一核对原群相关成员的「真实上下文」与已有记录。禁止另开监听、轮询抓取、埋点、另存快照、导出正文或复制数据库。截图只验界面，禁止只凭前端消息或截图判断对话过程。

约束冒烟入口：依赖检查、步骤顺序、失败即停并报出卡在哪一步。验证流程依次检查构建、静态分析、已有检查点、应用启动、sidecar 日志和数据库，并在结束后清理进程。
## Requirements
### Requirement: Dependency verification
The system SHALL verify that all required tools (`旧界面框架`, `旧核心`, `powershell`, `sqlite3`) are available on PATH before executing any verification steps.

#### Scenario: All dependencies present
- **WHEN** `check_deps()` is called
- **AND** all required tools are found on PATH
- **THEN** the function exits with code 0

#### Scenario: Missing dependency
- **WHEN** any required tool is not found on PATH
- **THEN** the function prints the missing tool name to stderr
- **AND** exits with code 1
- **AND** the smoke test run aborts before any verification steps

### Requirement: Unified smoke test entry point
The system SHALL provide a single script `test/smoke/run_all.sh` that executes all verification steps in sequence and reports pass/fail for each step.

#### Scenario: All steps pass
- **WHEN** `bash test/smoke/run_all.sh` is executed
- **AND** all verification steps succeed
- **THEN** the script exits with code 0
- **AND** outputs "ALL_PASS" as final status

#### Scenario: One step fails
- **WHEN** any verification step returns non-zero exit code
- **THEN** the script continues to remaining steps
- **AND** exits with code 1 at the end
- **AND** reports which step(s) failed

### Requirement: Build verification step
The system SHALL verify the application compiles successfully by running `run.bat -BuildOnly`.

#### Scenario: Build succeeds
- **WHEN** source code has no compile errors
- **THEN** the step exits with code 0

#### Scenario: Build fails
- **WHEN** source code has compile errors
- **THEN** the step exits with code 1
- **AND** build error output is preserved in the run log

### Requirement: Static analysis step
The system SHALL verify the native entry points and RPC documentation are consistent by running `python scripts/check_native_sources.py`.

#### Scenario: Analysis clean
- **WHEN** the native source check reports no issues
- **THEN** the step exits with code 0

### Requirement: Existing checkpoint integration
The system SHALL execute all existing `test/checkpoint_X_verify` scripts and report their aggregate status.

#### Scenario: All checkpoints pass
- **WHEN** every checkpoint script exits with code 0
- **THEN** the step exits with code 0

#### Scenario: Checkpoint fails
- **WHEN** any checkpoint script exits with non-zero code
- **THEN** the step continues to remaining checkpoints
- **AND** exits with code 1 after all complete
- **AND** the failing checkpoint name is recorded in the run log

### Requirement: Application launch verification
The system SHALL launch the built executable, wait for the window to appear, and confirm the process is alive.

#### Scenario: App launches successfully
- **WHEN** `alias_agent.exe` is started
- **THEN** the process is detected in `tasklist` within 10 seconds
- **AND** the main window title is confirmed via PowerShell

#### Scenario: Launch times out
- **WHEN** `alias_agent.exe` is started but the window does not appear within the timeout
- **THEN** the step exits with code 1
- **AND** the timeout duration and process status are recorded in the run log

### Requirement: Sidecar log verification
The system SHALL check the sidecar log file for ERROR and unrecognized event entries, scoped to the current session only (lines added after the app was launched, not the entire log history).

#### Scenario: No errors in current session
- **WHEN** sidecar.log has been written during the current session
- **THEN** lines added after the pre-launch log position are checked for "ERROR" or "unrecognized"
- **AND** zero matches results in exit code 0

#### Scenario: Errors found in current session
- **WHEN** the current session's log lines contain ERROR entries
- **THEN** the matching lines are printed to the run log
- **AND** the step exits with code 1

### Requirement: Database state verification
The system SHALL verify the SQLite database has expected tables and at least one session exists.

#### Scenario: Database is valid
- **WHEN** the app has been launched before
- **THEN** `sessions` and `messages` tables exist
- **AND** at least one session row exists

#### Scenario: Database tables missing
- **WHEN** the expected tables do not exist in the database
- **THEN** the step exits with code 1
- **AND** the missing table names are recorded in the run log

### Requirement: Process cleanup after verification
The system SHALL kill the launched application process and all its child processes after verification completes, leaving no orphan processes.

#### Scenario: Clean shutdown
- **WHEN** all verification steps complete (pass or fail)
- **THEN** `taskkill /IM alias_agent.exe /F /T` is executed to kill the process tree
- **AND** no alias_agent processes remain in tasklist

### Requirement: 执行范围与证据来源决定检查结论

群聊和管理检查入口 MUST 报告执行模式、实际制品、覆盖、遗漏及最终结果。产品证据 SHALL 按当前仓库规定绑定唯一开发版与真实操作。

#### Scenario: 全量入口受到过滤

- **WHEN** 筛选未命中、只命中部分用例或换用未经核实的制品
- **THEN** 零命中不能成功，部分覆盖不可报全量通过。定向结果明确范围并保留原始失败

#### Scenario: 清理保留的服务

- **WHEN** 用例已有失败后进入保留服务模式再收到可处理的终止信号，或执行未完成就停止
- **THEN** 保留真实失败或中断结果，清理不能把它改成成功。已完成且全通过的正常收尾仍可成功

#### Scenario: 检查夹具不能证明日常使用

- **WHEN** 现有命令在临时根、配对夹具、模拟服务或不同制品上执行
- **THEN** 报告限定证据来源，指南和调度入口均不得把该结果算作开发版用户路径。真实路径缺证时保留缺口
