## Why

2026-11-29 晚，核心发生**假死**：进程活着、端口在听，但 Dart 事件循环从 22:07:32 起完全停摆（0 CPU、零日志、HTTP 接受不应答、WS 不应答），网关往 socket 里灌的 22KB 流式数据无人读取。壳的崩溃检测只看进程存活，对这种「活着但死了」完全失明；机器上没有 dump 工具，最终只定位到机制层（两个候选：同步 FFI 等锁 / stdout 管道背压），没能给出根因。用户明令（2026-11-29）：**诊断不该指望用户操作，扣子要在设计时留好；这套系统必须有足够鲁棒性，在绝大多数崩溃情况下都能立刻定位异常**。

现有兜底各管一段：进程死亡有壳的崩溃可归因（desktop-shell）、C++ 崩溃有 minidump（crash-diagnostics）、启动失败有预检+就绪门（desktop-shell）。**缺口在「进程活着但核心不工作」的整个家族**：事件循环假死、模型流停滞、stdout 背压、WebView2 渲染进程失败——这些今天要么无探测、要么无证据、要么无恢复。

## What Changes

- **核心心跳**（core 侧）：核心每 `core.health.heartbeat_interval_ms`（默认 5000）写一次心跳文件（`~/.aliasagent/core.heartbeat`）；事件循环停摆 ⇒ 心跳停更。与 WS ping 互为独立信号。
- **假死探测**（壳侧）：壳在就绪后周期性 WS `core.ping`（间隔/超时/连续失败次数走配置键），ping 连续失败 **且** 心跳停更 ⇒ 判定「假死」（双信号防误报）。
- **证据阶梯**（核心鲁棒性论证）：判定假死后按阶梯抓证据，每级独立于已失效层——① VM service 全 isolate 栈（核心以 `--enable-vm-service=0` 启动、URI 写 `~/.aliasagent/core.vmuri`，主 isolate 阻塞不影响 service 线程）；② VM service 也无响应 ⇒ 壳经 dbghelp `MiniDumpWriteDump`（P/Invoke，无需外部工具）写全 dump，原生栈能区分「等锁 / 等管道写 / 等 socket」；③ 壳侧快照（netstat、线程态、core/sidecar 日志尾部）任何情况下都可得。
- **事件包**：每次事件落 `~/.aliasagent/logs/incidents/<时间戳>/`（incident.json 含判定类别/信号/时间线、stacks.txt 或 dump、心跳、netstat、日志尾部），按 `core.health.incident_keep`（默认 20）轮转。**用户全程零操作**。
- **限频自动恢复**：抓完证据自动重启核心并托盘气泡告知（「检测到核心无响应，已抓现场并重启」）；`core.health.auto_restart_cooldown_ms`（默认 10 分钟）内第二次假死 ⇒ 不再自动重启，退化为现有的显式重启路径（防止重启循环掩盖原因——与 desktop-shell「MUST NOT 自动重启」的既有裁定兼容，见 design D4）。
- **模型流停滞归因**（core 侧）：每个在途模型请求记录 last-byte 时间；超过 `core.health.model_stall_ms`（默认 60000）无数据 ⇒ WARN 日志点名 provider/model/已等待时长/已收字节（v1 只归因、不中止）。事件循环活着时它先说话，事件循环死了由假死探测接管。
- **stdout 排水加固**（壳侧）：核心 stdout/stderr 的读取与写日志在专用后台线程，不经 UI 线程、永不阻塞；消费跟不上时有界队列 + 丢最旧 + **丢弃计数可见**（写壳日志），从结构上消除「壳排水停滞 → 核心 print 堵死」这一类假死嫌疑。
- **WebView2 渲染失败恢复**：处理 `CoreWebView2.ProcessFailed` ⇒ 记日志 + 自动重载页面（今天渲染进程死掉就是一块白屏，无人知晓）。
- **故障注入证明矩阵**：每类失效配一个诱导测试（杀进程 / debug.stall 阻塞主 isolate / stdout 洪峰+慢消费 / 假网关不应答 / ProcessFailed），逐个断言「有界时间内发现 + 证据正确归因 + 恢复动作发生」——这是「绝大多数崩溃情况都能立刻定位」的**可执行证明**，不是一句承诺。`debug.stall` 钩子由 `core.debug_hooks`（默认 false）门控。
- **BREAKING（行为新增，非接口破坏）**：核心启动命令行新增 `--enable-vm-service=0`（localhost 自动端口，URI 落文件）；配置新增 `core.health.*` 与 `core.debug_hooks` 键（全部有缺省，旧配置行为不变——除假死自动恢复这一新行为本身）。

## Capabilities

### New Capabilities

- `core-health-monitoring`: 核心健康监控——心跳、假死双信号探测、证据阶梯（VM service 栈 → MiniDump → 壳侧快照）、事件包与轮转、限频自动恢复、模型流停滞归因、debug 故障注入钩子、以及配套的故障注入验证矩阵。

### Modified Capabilities

- `desktop-shell`: 「核心崩溃可归因且可显式重启」修订——进程死亡维持显式重启不变；**确认假死**走「先抓证据、限频自动重启」新路径（含 cooldown 与退化条件）。新增 stdout/stderr 排水加固要求（专用线程、有界队列、丢弃计数可见）与 WebView2 `ProcessFailed` 处理要求。
- `user-documentation`: `configuration.md` 新增 `core.health.*` / `core.debug_hooks` 键表（默认值/范围/出处）；troubleshooting 新增「核心假死/无响应」条目（事件包在哪、怎么读、自动恢复行为）。

## Impact

- **代码**：`shell/AliasAgent.Desktop/`（watchdog 服务、证据采集、MiniDump P/Invoke、排水加固、ProcessFailed、限频重启）、`bin/alias_agent_core.dart` + `lib/core/headless_core.dart`（心跳、VM service URI 落盘、模型停滞探测器、debug.stall 钩子）、`lib/services/model_gateway*` 或 agent 调用点（last-byte 时间戳）、`lib/models/app_config.dart`（`core.health.*` / `core.debug_hooks` 解析）。
- **测试**：shell xunit（watchdog 状态机、证据阶梯、排水、ProcessFailed、限频）、`test/unit`（配置键、停滞探测器）、`test/integration`（心跳、debug.stall 门控）、**故障注入 e2e**（真核心 + debug.stall → 全链路断言）。
- **文档**：`Docs/user-guide/configuration.md`（键表）、`Docs/user-guide/troubleshooting.md`（假死条目）、`Docs/user-guide/web-management.md` 或壳文档（自动恢复行为说明）。
- **依赖**：不新增 NuGet / Dart / npm 依赖（dbghelp 是 Windows 系统 DLL，P/Invoke；VM service 是 Dart SDK 内建）。
- **不动**：C++ sidecar（crash-diagnostics 已覆盖进程内崩溃）、模型网关协议、web 前端（除无需改动的状态展示）。
- **与既有裁定的关系**：desktop-shell「MUST NOT 自动重启核心」针对**进程死亡**（防掩盖），维持不变；假死自动恢复是新增类别，先抓证据再重启 + cooldown 退化，理由写进 design D4 供用户否决。