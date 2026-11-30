## 1. 配置键（全部阈值的可配载体）

- [x] 1.1 `lib/models/app_config.dart` 解析 `core.health.*`（ping_interval_ms/ping_timeout_ms/ping_failures/heartbeat_interval_ms/model_stall_ms/incident_keep/auto_restart/auto_restart_cooldown_ms/vm_service）与 `core.debug_hooks`：缺失/非法回落缺省并留一次日志；范围按 spec「健康监控配置键」。【test/unit】
- [x] 1.2 壳侧读取同一份配置（C# 解析 `core.health.*` 与 `core.debug_hooks`，与 Dart 侧同键同缺省）；壳侧单测覆盖有值/缺省/非法回落。【shell xunit】

## 2. Core 侧：VM service 通道

- [x] 2.1 实测 `dart run --enable-vm-service=0` 旗标形态（`dart run --help` + 实起进程验证），结论回填 design Open Questions；`bin/alias_agent_core.dart` 启动后把 `Service.getInfo()` 的 URI 写 `~/.aliasagent/core.vmuri`（`core.health.vm_service=false` 时不写且不留旧文件）。壳 `CoreLauncher` 按实测形态传旗标。【test/unit + shell xunit】
- [x] 2.2 验证 URI 文件在 stdout 不可用时仍可用（隔离 USERPROFILE 起核心，断言 core.vmuri 存在且 ws URI 可连）。【test/integration】

## 3. Core 侧：心跳

- [x] 3.1 核心启动后按 `heartbeat_interval_ms` 用 Timer 写 `core.heartbeat`（时间戳+递增序号）；写失败只记日志；shutdown 时删除或标记停止（避免停机被误判停更——就绪前/停机中的心跳语义在实现注释写清）。【test/unit】
- [x] 3.2 隔离环境起真核心：心跳持续推进；用 `debug.stall`（任务 5.1 后）阻塞时停更。【test/integration】

## 4. Core 侧：模型流停滞探测器

- [x] 4.1 在模型请求路径记录每请求 last-byte 时间与用途标签（主轮/摘要/反应轮）；周期检查（复用心跳周期）超 `model_stall_ms` 无新字节 ⇒ WARN 点名 provider/model/已等待/已收字节/用途；v1 不中止。先红：构造停滞假网关断言 WARN 缺席即红。【test/unit】
- [x] 4.2 停滞集成：假网关 accept 后静默，断言 WARN 在有界时间内出现且归因字段齐全；正常流式（假网关按小间隔吐 SSE）不误报。【test/integration】

## 5. Core 侧：debug 故障注入钩子

- [x] 5.1 `debug.stall {seconds}` RPC：`core.debug_hooks=true` 时主 isolate `sleep()` 阻塞；默认关闭时返回可归因错误（点名配置键）；方法名进 `kCoreRpcMethodNames` 与 `_registerMethods`（门控在实现内，注册一致性守卫不受影响）。【test/unit】
- [x] 5.2 门控集成：hooks 关 ⇒ 可归因错误；hooks 开 ⇒ 阻塞生效（心跳停更佐证）。【test/integration】

## 6. 壳侧：stdout/stderr 排水加固

- [x] 6.1 排水改专用后台线程：读取→有界队列→写盘，不经 UI 线程；写盘失败只记壳日志；队列满丢最旧 + 丢弃计数周期写壳日志。红先：慢消费注入下旧实现（如可复现阻塞）或丢弃计数缺失即红。【shell xunit】
- [x] 6.2 排水异常（写盘抛错）不影响核心退出监听与监控循环。【shell xunit】

## 7. 壳侧：假死 watchdog（双信号状态机）

- [x] 7.1 就绪后周期探测：WS ping（间隔/超时/失败次数取配置）+ 心跳文件新鲜度（3× 心跳周期派生阈值）；双信号齐备才判假死；单信号异常只记日志。状态机（健康/疑似/判定/恢复中/cooldown 退化）可单测：注入信号序列断言判定与时机。【shell xunit】
- [x] 7.2 探测循环自身健壮：ping 客户端异常不退出循环；核心退出（进程死亡）时 watchdog 让位给既有崩溃路径（不重复报）。【shell xunit】

## 8. 壳侧：证据阶梯与事件包

- [x] 8.1 VM service 客户端：读 core.vmuri → WS JSON-RPC getVM → 逐 isolate getStack → stacks.txt；连接/取栈失败记录原因并落下一级。【shell xunit】
- [x] 8.2 MiniDump：`MiniDumpWriteDump` P/Invoke（dbghelp）写事件包 dump；dump 类型按 design Open Question 实测定（体积 vs 信息，回填 design）；失败记原因不阻断后续级。【shell xunit】
- [x] 8.3 壳侧快照：netstat（核心连接分布）、线程状态、core/sidecar 日志尾部、心跳读数 → 事件包；`incident.json`（类别/双信号读数/各级成败/时间线）。【shell xunit】
- [x] 8.4 事件包目录与轮转：`<logs>/incidents/<时间戳>/`；超 `incident_keep` 删最旧。【shell xunit】

## 9. 壳侧：限频自动恢复

- [x] 9.1 判定假死 → 采集证据 → 礼停/终止 → 重启 → 就绪 → 窗口重载 → 托盘气泡（「检测到核心无响应，已抓现场并重启」）；`auto_restart=false` 时只证据+气泡转显式。【shell xunit】
- [x] 9.2 cooldown：`auto_restart_cooldown_ms` 内第二次假死只证据+气泡+日志退化说明，不再自动重启；进程死亡路径不受本组影响（回归既有崩溃测试）。【shell xunit】

## 10. 壳侧：WebView2 ProcessFailed

- [x] 10.1 `CoreWebView2.ProcessFailed` handler：记日志（失败类别）+ 自动重载；重载失败显示可归因错误。handler 逻辑单测（事件注入）。【shell xunit】

## 11. 故障注入验证矩阵（鲁棒性证明，逐类可失败）

- [x] 11.1 FI-A：杀核心进程 → 壳判崩溃、气泡/日志归因（退出码+日志路径）、不自动重启（既有裁定回归）。【shell xunit】
- [x] 11.2 FI-B1（真核心 e2e）：`core.debug_hooks=true` 起真核心 → `debug.stall {seconds:300}` → 断言：① 有界时间内判假死（双信号读数在日志）② 事件包完整（incident.json 类别=假死；stacks.txt 含阻塞帧 **或** getStack 失败原因 + dump 存在）③ 自动重启发生且就绪 ④ getStack 对 sleep 阻塞 isolate 的可用性结论回填 design Open Questions。【shell xunit e2e】
- [x] 11.3 FI-B2：核心高频 print + 排水慢消费注入 → 丢弃计数 >0 可见、核心心跳常新、不误判假死。【shell xunit】
- [x] 11.4 FI-D：假网关停滞 → 停滞 WARN 归因正确 + 同期 ping 正常（D 类不归 B 管）。【test/integration】
- [x] 11.5 FI-F：ProcessFailed 事件注入 → 日志 + 重载逻辑触发（renderer 真杀属人工核，任务 12.4 文档如实标注）。【shell xunit】
- [x] 11.6 矩阵汇总断言：A/B1/B2/D/F 五类各有「发现时间有界 + 归因正确 + 恢复发生」证据；任一类缺席即红（防矩阵名存实亡）。【shell xunit】

## 12. 文档同步（同 change，能失败验收）

- [x] 12.0 现场路径常量化：事件包根（`logs/incidents/`）、core.vmuri、core.heartbeat 等输出位置收进壳 `ShellPaths` / 核心路径解析的**常量**（不散落字符串拼接）；新增守卫测试：文档（CLAUDE.md 异常现场地图 + troubleshooting 假死条目）写的每个现场路径 ↔ 代码常量双向一致，缺一边即红。【shell xunit + test/unit】
- [x] 12.1 `Docs/user-guide/configuration.md`：`core.health.*` / `core.debug_hooks` 键表（默认值/范围/出处 + JSON 示例）。【test/unit user_docs_test】
- [x] 12.2 `Docs/user-guide/troubleshooting.md`：「核心假死/无响应」条目（自动恢复约半分钟、用户零操作、事件包位置与内容、dump 敏感性、关闭自动恢复方法、cooldown 退化、断电/蓝屏不在覆盖范围的诚实边界）。
- [x] 12.3 VM service localhost 无鉴权攻击面写进 troubleshooting 或 configuration 说明。
- [x] 12.4 托盘气泡/日志文案与文档描述一致性核对（grep 级）。【test/unit 或 shell xunit】

## 13. 全量验证

- [x] 13.1 `dotnet test shell/AliasAgent.Desktop.sln`（仓库根，global.json 钉 SDK）全绿。
- [x] 13.2 `scripts/sync_sidecar_dll.ps1` → `flutter analyze`（改动文件无新增）→ `flutter test -j 1` 全量绿。
- [x] 13.3 FI e2e（11.2）在真机上实跑一次并附输出；事件包实物留存路径写进报告。