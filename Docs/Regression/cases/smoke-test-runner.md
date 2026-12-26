# smoke-test-runner

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-7eb659b286fea7ba.ad987904273d6965 All dependencies present

**Dependency verification** · 主规格

- **WHEN** `check_deps()` is called
- **AND** all required tools are found on PATH
- **THEN** the function exits with code 0

### S-318e0c1b6e92dd3f.1eb619c904d1be90 Missing dependency

**Dependency verification** · 主规格

- **WHEN** any required tool is not found on PATH
- **THEN** the function prints the missing tool name to stderr
- **AND** exits with code 1
- **AND** the smoke test run aborts before any verification steps

### S-4dc8fc3f6545fadc.be534fba82e26508 All steps pass

**Unified smoke test entry point** · 主规格

- **WHEN** `bash test/smoke/run_all.sh` is executed
- **AND** all verification steps succeed
- **THEN** the script exits with code 0
- **AND** outputs "ALL_PASS" as final status

### S-3e5cf0dda17461bf.dec0ff2b55b0616f One step fails

**Unified smoke test entry point** · 主规格

- **WHEN** any verification step returns non-zero exit code
- **THEN** the script continues to remaining steps
- **AND** exits with code 1 at the end
- **AND** reports which step(s) failed

### S-712e9e09dae14cc8.9bc19d62f1cd7f49 Build succeeds

**Build verification step** · 主规格

- **WHEN** source code has no compile errors
- **THEN** the step exits with code 0

### S-45a6cb23c9c5b01f.7efeb89f81a8c790 Build fails

**Build verification step** · 主规格

- **WHEN** source code has compile errors
- **THEN** the step exits with code 1
- **AND** build error output is preserved in the run log

### S-372aef7040627afb.5505184936d63e13 Analysis clean

**Static analysis step** · 主规格

- **WHEN** the native source check reports no issues
- **THEN** the step exits with code 0

### S-1ef77ee3e043eeb4.9efbba747b291576 All checkpoints pass

**Existing checkpoint integration** · 主规格

- **WHEN** every checkpoint script exits with code 0
- **THEN** the step exits with code 0

### S-8e7af39e07e9ab7b.0ec87a9070020161 Checkpoint fails

**Existing checkpoint integration** · 主规格

- **WHEN** any checkpoint script exits with non-zero code
- **THEN** the step continues to remaining checkpoints
- **AND** exits with code 1 after all complete
- **AND** the failing checkpoint name is recorded in the run log

### S-d18ec226fa514199.2c276d5e938ecc02 App launches successfully

**Application launch verification** · 主规格

- **WHEN** `alias_agent.exe` is started
- **THEN** the process is detected in `tasklist` within 10 seconds
- **AND** the main window title is confirmed via PowerShell

### S-b60adf7df7d425de.2c5c186424b1cc99 Launch times out

**Application launch verification** · 主规格

- **WHEN** `alias_agent.exe` is started but the window does not appear within the timeout
- **THEN** the step exits with code 1
- **AND** the timeout duration and process status are recorded in the run log

### S-472761301661c1fe.eeab34c791a87b6b No errors in current session

**Sidecar log verification** · 主规格

- **WHEN** sidecar.log has been written during the current session
- **THEN** lines added after the pre-launch log position are checked for "ERROR" or "unrecognized"
- **AND** zero matches results in exit code 0

### S-c2cf1d767cc06e23.6bc39f44bedd5dc3 Errors found in current session

**Sidecar log verification** · 主规格

- **WHEN** the current session's log lines contain ERROR entries
- **THEN** the matching lines are printed to the run log
- **AND** the step exits with code 1

### S-9817e038b4f85f81.55402c81a24d281e Database is valid

**Database state verification** · 主规格

- **WHEN** the app has been launched before
- **THEN** `sessions` and `messages` tables exist
- **AND** at least one session row exists

### S-ce0b580675de655e.834a50f446da301f Database tables missing

**Database state verification** · 主规格

- **WHEN** the expected tables do not exist in the database
- **THEN** the step exits with code 1
- **AND** the missing table names are recorded in the run log

### S-f01ce6a80a37d4c4.58a36466726c2c40 Clean shutdown

**Process cleanup after verification** · 主规格

- **WHEN** all verification steps complete (pass or fail)
- **THEN** `taskkill /IM alias_agent.exe /F /T` is executed to kill the process tree
- **AND** no alias_agent processes remain in tasklist

### S-b7ad239535b9acb7.3de9fa27de7ae8cf 全量入口受到过滤

**执行范围与证据来源决定检查结论** · 主规格

- **WHEN** 筛选未命中、只命中部分用例或换用未经核实的制品
- **THEN** 零命中不能成功，部分覆盖不可报全量通过。定向结果明确范围并保留原始失败

### S-a361d9abfe23223b.cb198ce6aa5fb15b 清理保留的服务

**执行范围与证据来源决定检查结论** · 主规格

- **WHEN** 用例已有失败后进入保留服务模式再收到可处理的终止信号，或执行未完成就停止
- **THEN** 保留真实失败或中断结果，清理不能把它改成成功。已完成且全通过的正常收尾仍可成功

### S-776a05bfdadd9c06.48f59001d8a554fa 检查夹具不能证明日常使用

**执行范围与证据来源决定检查结论** · 主规格

- **WHEN** 现有命令在临时根、配对夹具、模拟服务或不同制品上执行
- **THEN** 报告限定证据来源，指南和调度入口均不得把该结果算作开发版用户路径。真实路径缺证时保留缺口
