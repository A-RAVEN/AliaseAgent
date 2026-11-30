## ADDED Requirements

### Requirement: 核心健康监控的配置与排障文档

`Docs/user-guide/configuration.md` SHALL 登记 `core.health.*` 与 `core.debug_hooks` 全部键（默认值/范围/出处，清单见 `core-health-monitoring` 的「健康监控配置键」要求），与代码解析路径双向一致（既有守卫 `test/unit/user_docs_test.dart` 核对）。

`Docs/user-guide/troubleshooting.md` SHALL 新增「核心假死 / 无响应」条目，写给没读过代码的人：① 现象（界面转圈/发不出消息/页面不更新，但应用没退出）；② 系统会**自动**发现并在约半分钟内自动恢复（恢复前已把现场抓进事件包），用户**不需要**做任何操作；③ 事件包在哪（`~/.aliasagent/logs/incidents/<时间戳>/`）、里面有什么（incident.json 判定与信号、stacks.txt 或 dump、快照）、反馈问题时把哪个目录发给维护者；④ dump 含进程内存（可能有密钥）的敏感性提示——只发给可信维护者；⑤ 自动恢复可用 `core.health.auto_restart=false` 关闭（关闭后假死只抓证据 + 托盘提示，需手动重启核心）；⑥ cooldown 内第二次假死不会自动重启（防循环），此时按托盘提示显式重启；⑦ 诚实边界：整机断电/蓝屏/操作系统杀进程不在应用内监控覆盖范围。托盘气泡与日志里关于自动恢复的文案 SHALL 与文档描述一致。

#### Scenario: 配置键双向一致

- **WHEN** 跑 `test/unit/user_docs_test.dart`
- **THEN** `core.health.*` / `core.debug_hooks` 每个键都在 configuration.md 键表与代码解析路径双向存在

#### Scenario: 假死排障条目可操作

- **WHEN** 通读 troubleshooting.md 的「核心假死」条目
- **THEN** 读者能回答：会不会自动恢复（会，约半分钟）、要不要自己操作（不要）、事件包在哪、发给谁、dump 敏感性、怎么关掉自动恢复；且描述与壳的实际行为（气泡文案、恢复动作、cooldown 退化）一致

#### Scenario: 诚实边界写明

- **WHEN** 检查该条目的覆盖范围说明
- **THEN** 明确写出整机断电/蓝屏/OS 杀进程不在覆盖范围，MUST NOT 暗示「任何崩溃都能自动定位」