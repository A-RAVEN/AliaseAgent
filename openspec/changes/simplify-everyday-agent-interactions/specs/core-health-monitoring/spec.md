## MODIFIED Requirements

### Requirement: 限频自动恢复

判定假死且证据采集完成后，壳 SHALL 自动恢复：`core.shutdown` 礼停 → 超时终止进程树 → 重新启动核心 → 就绪探测 → 窗口重载，并以托盘通知说明服务是否恢复及用户下一步，状态未知时不得声称任务已完成或已恢复。默认通知不呈现配置键、日志路径、堆栈或转储术语，诊断记录与给启动方的实时告警保持完整。`core.health.auto_restart`（默认 true）为 false 时 SHALL 只抓证据 + 气泡提示，转入既有显式重启路径。`core.health.auto_restart_cooldown_ms`（默认 600000，范围 60000–3600000）内第二次假死 SHALL 不再自动重启（只抓证据 + 提示），防止重启循环掩盖原因；该退化 SHALL 写日志。进程死亡的崩溃路径 MUST NOT 因本要求改变（仍显式重启）。

#### Scenario: 假死自动恢复并告知

- **WHEN** 假死判定且证据采集完成（cooldown 外）
- **THEN** 核心被重启、就绪后窗口重载、托盘通知说明已恢复并提示核对受影响的对话；事件包在重启前已完整落盘

#### Scenario: cooldown 内第二次假死退化显式

- **WHEN** cooldown 窗内发生第二次假死
- **THEN** 只采集证据并气泡提示用户显式重启，MUST NOT 再次自动重启；日志写明退化原因

#### Scenario: 进程死亡仍走显式重启

- **WHEN** 核心进程意外退出（非假死）
- **THEN** 行为与既有「核心崩溃可归因且可显式重启」一致，MUST NOT 自动重启
