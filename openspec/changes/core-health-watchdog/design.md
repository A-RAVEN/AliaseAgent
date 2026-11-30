## Context

2026-11-29 假死事故的现场证据（主循环亲测）：core（dartvm）0 CPU、日志停在 22:07:32、HTTP accept 后零字节、WS 不应答；magpie 网关 6 秒向 core socket 写入 22KB 无人读；无 browser worker 活动；壳 Responding=True。两个候选机制（同步 FFI 等锁 / stdout 背压）因无栈证据无法分辨——**缺的不是更多日志，是「事件循环死了也能拿到栈」的带外通道**。

既有兜底：`desktop-shell`（进程死亡可归因 + 显式重启、预检 + 就绪门）、`crash-diagnostics`（C++ 崩溃 minidump + 轮转）。本 change 补「进程活着但核心不工作」家族。

约束：CLAUDE.md 禁魔数（上下限→配置键 + configuration.md 登记）、砍内容必须可见（排水丢弃要有计数）、零审批全权限、不禁用户操作但**诊断不许依赖用户操作**（用户 2026-11-29 明令）、新功能必须有能失败的测试。壳是 C# WinForms（net10.0-windows），核心 `dart run bin/alias_agent_core.dart`。

## Goals / Non-Goals

**Goals:**
- 「进程活着但核心不工作」有界时间内被发现（双信号，防误报）。
- 发现即自动留证据：能区分「FFI 等锁 / stdout 背压 / socket 等读 / Dart 死循环」的证据形态，全程用户零操作。
- 限频自动恢复；恢复不掩盖原因（证据先于重启，cooldown 防循环）。
- 模型流停滞（上游无声不断连）有请求级归因日志。
- 鲁棒性**可执行证明**：故障注入矩阵逐类实测「发现 + 归因 + 恢复」。

**Non-Goals:**
- 不改进程死亡崩溃的既有路径（显式重启裁定不动）。
- 不做模型停滞的自动中止（v1 只归因；中止语义另案）。
- 不做分布式/多机监控、不接外部 APM。
- 不分析 dump 内容（采集是产品职责；分析用 WinDbg/VS，属排障动作）。
- 不动 C++ sidecar、不动 web 前端。

## Decisions

### D1 — 失效模式矩阵：每一类都有「探测器 → 证据 → 恢复 → 诱导测试」

| # | 失效类 | 探测器 | 证据（定位依据） | 恢复 | 诱导测试 |
|---|---|---|---|---|---|
| A | 核心进程死亡（含 C++ 崩溃带进） | 壳监听子进程退出（既有） | 退出码 + 末行输出（既有）+ C++ minidump（crash-diagnostics 既有） | 显式重启（既有裁定，不动） | FI-A：杀核心进程 → 可归因气泡/日志 |
| B | **假死：事件循环停摆**（FFI 等锁 / Dart 同步阻塞 / stdout 背压） | WS ping 连续失败 **且** 心跳停更（双信号） | 证据阶梯（D2）：VM service 栈 → MiniDump → 壳侧快照 | 限频自动重启（D4） | FI-B1：`debug.stall` 阻塞主 isolate → 全链路断言；FI-B2：stdout 洪峰 + 慢消费 → 丢弃计数可见且核心不被堵 |
| C | 启动失败 / 启动卡死 | 预检 + 就绪门（既有） | 退出码/末行输出/预算归因（既有） | 可归因失败（既有） | 既有测试覆盖，矩阵引用 |
| D | 模型流停滞（上游无声不断连） | core 内 last-byte 计时器 | WARN 点名 provider/model/已等待/已收字节 | v1 只归因（事件循环死则由 B 接管） | FI-D：假网关 accept 不应答 → 有界时间内 WARN 且 ping 仍通 |
| E | stdout 背压（壳排水停滞堵死核心 print） | 预防为主（D5）+ B 兜底 | 丢弃计数（>0 即可见） | 结构上消除 | FI-B2 同一条 |
| F | WebView2 渲染进程失败 | `CoreWebView2.ProcessFailed` | 壳日志（失败类别） | 自动重载页面 | FI-F：handler 单元测试 + 一次人工核（杀 renderer 属 UI 层，如实标注无自动 e2e） |

「绝大多数」的诚实边界：A–F 覆盖了本机可枚举的失效类；**整机断电/蓝屏/OS 杀进程**不在任何应用内方案的覆盖范围（如实写入用户文档）。

### D2 — 证据阶梯：每级独立于已失效的层
1. **WS ping**（需核心事件循环）——探测用，不是证据。
2. **心跳文件 mtime**（需事件循环）——第二独立信号。
3. **VM service 全 isolate 栈**：核心以 `--enable-vm-service=0`（localhost 自动端口）启动，`dart:developer` 的 `Service.getInfo()` 把 URI 写 `~/.aliasagent/core.vmuri`（**落文件不落 stdout**——stdout 可能就是故障点）。VM service 跑在独立线程，主 isolate 阻塞不直接影响它；壳经 WS JSON-RPC `getVM` → 逐 isolate `getStack`。
   - **实测结论（原「已知不确定」，已在 FI-B1 回填）**：isolate 阻塞在同步调用里时 `getStack` **不返回**（要等 safepoint），但 `getVM` 仍返回 —— 于是这一级对这类假死只贡献「VM service 活着 / isolate 级无响应」这个区分特征，栈证据由第 4 级 MiniDump 提供。失败原因**必须写进 `stacks.txt`**，不许交空文件。
4. **MiniDumpWriteDump**（壳 P/Invoke dbghelp，只需进程句柄，**任何假死都能抓**）：全内存 dump；原生栈的等待目标名（mutex / WriteFile / recv）直接区分 B 的三个子类。即使第 3 级成功也照抓（便宜且信息互补）。
5. **壳侧快照**：netstat（核心连接的 ESTABLISHED/CLOSE_WAIT 分布）、线程状态、core/sidecar 日志尾部——无条件可得。
- **安全面**：VM service 绑 localhost、无鉴权（Dart 默认），本机单用户开发机可接受；`core.health.vm_service=false` 可关（关闭则阶梯从第 4 级开始）。写进用户文档。

### D3 — 假死判定用双信号，恢复限频
- 判定：`ping 连续失败 ≥ core.health.ping_failures`（默认 3，单次超时 `ping_timeout_ms` 默认 3000、间隔 `ping_interval_ms` 默认 5000 ⇒ 最坏 ~24s 发现）**且** 心跳停更超过 3× `heartbeat_interval_ms`（派生，不另造数）。单信号不判（ping 失败可能只是瞬时 backlog；心跳停更可能只是文件 I/O 抖动）。
- 恢复：抓完证据 → `core.shutdown` 礼停 → 超时终止进程树 → 重启 + 就绪探测 + 窗口重载（复用显式重启链路）→ 托盘气泡告知。**cooldown**（`auto_restart_cooldown_ms` 默认 600000）：窗内第二次假死只抓证据 + 气泡提示，转入既有显式重启路径。
- 阈值全部是配置键（默认值出处：用户可感知恢复 <30s 的设计目标 + 与既有就绪探测 1000/5000/30000 同数量级；范围与缺省登记 configuration.md）。

### D4 — 与「MUST NOT 自动重启核心」既有裁定的关系
该裁定（desktop-shell，2026-11-25）针对**进程死亡**：自动重启会把崩溃原因掩盖成反复闪烁。本 change **不动它**。假死是新类别，三点差异使自动恢复成立：① **证据先于重启**（阶梯抓完才动进程，原因不会被掩盖——这正是裁定的立法目的）；② **cooldown 限频**（窗内第二次退化为显式，不会循环）；③ 假死时核心已不服务，「等用户来点重启」等于无限期挂死（2026-11-29 实测用户只能发现「崩了」）。仍如实标注：这是行为新增，用户可经 `core.health.auto_restart=false` 一票否决回显式路径。

### D5 — stdout 排水加固（消类，不是缓解）
- 读取与写日志放专用后台线程（不经 UI 线程 marshal）；文件写失败只记壳自身日志，绝不反压读取。
- 消费跟不上（写盘慢/队列满）：有界队列 + 丢最旧 + **丢弃计数**周期性写壳日志（可见降级，符合「砍内容必须可见」）。
- 队列容量 `CoreOutputDrain.CapacityLines = 1024` 行的出处：正常核心日志速率是每轮几条到几十条，1024 行约等于「消费彻底停摆 1 秒以上」才开始丢；单行上限实测 < 8KB（工具结果预览按 `spill.preview_chars=1000` 头尾各留），最坏内存 ≈ 8MB，与产品既有 4KB 读缓冲同一数量级。它是**内部缓冲上限**（不是用户可调阈值），所以不新增配置键；丢弃计数的上报周期**复用心跳周期**（`CoreHealthConfig.DefaultHeartbeatIntervalMs`），不另造第二个周期数。
- FI-B2 证明：注入慢消费 + 洪峰，断言 ① 丢弃计数 >0 且日志可见 ② 核心心跳始终新鲜（没被判假死）。

### D6 — 模型流停滞探测器（core 内，v1 只归因）
- 每个在途模型请求记录 last-byte 时间戳；一个周期 Timer（复用心跳间隔）扫描：超过 `core.health.model_stall_ms`（默认 60000，SSE 正常token间隔远小于此）无新字节 ⇒ WARN 一行：provider、model、已等待、已收字节、请求用途（主轮/摘要/反应轮）。
- 事件循环活着 ⇒ 它先于假死探测说话（D 类不归 B 管）；事件循环死了 ⇒ B 的双信号接管。两者不重叠、不遗漏。
- 不中止请求（中止语义——重试还是报错——另案）。

### D7 — debug 故障注入钩子
`core.debug_hooks=true`（默认 false）时注册 `debug.stall {seconds}` RPC：主 isolate 调 `sleep()` 同步阻塞（Dart 层阻塞，等价于 FFI 阻塞对事件循环的效果）。仅用于 FI-B1 与排障演练；默认关闭、写进用户文档的「调试」小节。钩子本身进 `kCoreRpcMethodNames`（门控在实现里：未开 hooks 时返回可归因错误，保持注册一致性守卫通过）。

### D8 — 异常现场的唯一规范位置（用户 2026-11-29 明令）
用户原话：「这套异常报告机制要有一个规范的输出位置，不允许出问题了你来问我问题是什么以及什么文件在哪里，只要我说有异常时你应该立刻知道去哪里找问题」。落成两条：
- **固定位置**：一切异常证据只落 `~/.aliasagent/` 下的固定路径——事件包 `logs/incidents/<时间戳>/`（本 change 新增）、壳日志 `logs/desktop-shell.log`、C++ 日志 `logs/sidecar.log`、C++ dump `crashes/`（既有）。路径是**常量**（壳 `ShellPaths` / 核心配置目录解析），不允许散落第二处、不允许时间戳以外的随机命名。
- **发现契约**：`CLAUDE.md` 的「异常现场地图」条（已随本需求落地）写明有序查找顺序与假死特征，是助手侧的唯一入口；`troubleshooting.md` 给用户同一幅图。三处（CLAUDE.md / troubleshooting / 代码常量）必须一致——落一条**能失败**的守卫：文档里写的每个现场路径都能在代码常量里找到，反之亦然。

## Risks / Trade-offs

- **[getStack 对原生阻塞 isolate 可能拿不到栈]** → 阶梯第 4 级 MiniDump 兜底；FI-B1 实测回填，两条路都有断言。
- **[自动重启误伤长任务]**（如 30 分钟模型请求被判假死）→ 双信号防误报（长任务事件循环仍响应 ping、心跳照写）；模型停滞是 D 类只归因不动进程。
- **[VM service 攻击面]** localhost 无鉴权 → 绑 127.0.0.1、可配置关闭、用户文档写明。
- **[MiniDump 含内存数据]** 全 dump 可能含 api_key（与 crash-diagnostics 的 MiniDumpNormal 不同，那个特意不含堆）→ dump 文件留在本机 `~/.aliasagent/logs/incidents/`（与用户配置同机同权限），文档写明敏感性；不上传任何地方。
- **[Trade-off] 假死自动重启 vs 现场保留** → 证据包先落盘，重启不丢根因线索；cooldown 防循环。
- **[排水丢弃]** 极端洪峰下日志缺行 → 计数可见 + 丢弃只发生在消费持续跟不上时（正常路径全量）。

## Migration Plan

- 单 change；配置全部 additive（缺省即现状 + 新行为）；`core.health.auto_restart=false` 一键回到纯显式。
- 任务序：配置键 → core 心跳 + VM service URI 落盘 → 壳 watchdog 状态机 → 证据阶梯（VM service → MiniDump → 快照）→ 事件包 → 限频重启 → 排水加固 → ProcessFailed → 模型停滞探测器 → debug 钩子 → **故障注入矩阵逐条** → 文档。
- 回退：整批 revert；壳回旧版即无 watchdog，核心多写的心跳/URI 文件无害。
- 验证分层：shell xunit、test/unit、test/integration、FI e2e（真核心 + debug.stall）、dotnet test、flutter test、文档守卫。

## Open Questions

> **以下三条已在实现期实测回填（2026-11-29，本机 Dart 3.11.5 / Windows 11）。**

- **[已答] `getStack` 对 `sleep()` 阻塞的 isolate 是否返回栈？——不返回。** 实测（独立 spike + FI-B1 真核心 e2e）：主 isolate 被同步 `sleep()` 阻塞时，VM service **仍然回答** `getVM`（拿到 2 个 isolate），但 `getIsolate` / `getStack`（isolate 级请求）**在超时内不返回**（它们要等 isolate 到 safepoint）。结论：这一类假死的**主证据是 MiniDump**（第 4 级），VM service 这一级退化为「证明 VM service 还活着、isolate 级无响应」这个区分特征 —— 事件包的 `stacks.txt` 会**写明这条失败原因**（不是空文件）。设计原已兼容此分支，无需改结构；只把「可能不返回」改成「已知不返回」。
- **[已答] `dart run --enable-vm-service=0` 的确切旗标形态。** `dart run --help` 只列 `--observe=<[port[/bind-address]]>`；`dart help -v run` 写明它隐式等价于 `--enable-vm-service=<port[/addr]>`（默认端口 8181、默认绑定 localhost）。实测三种形态**都可用**：`dart run --enable-vm-service=0 <script> …`、`dart --enable-vm-service=0 run <script> …`、`dart run --observe=0 <script> …`；本 change 采用第一种（与 `CoreCommandBuilder` 现有参数序最贴合，`cmd /C` 批处理分支也已实测）。`Service.getInfo()` 在 Dart 3.11 返回 `Future<ServiceProtocolInfo>`（要 `await`），`serverUri` 形如 `http://127.0.0.1:<port>/<token>=/`，WS 端点是它 + `ws`；**不带旗标时 `getInfo()` 返回 null**（据此删旧 `core.vmuri`，不写死端口）。
- **[已答] MiniDump 在 dartvm 上的体积。** FI-B1 实测（真核心被 `debug.stall` 阻塞时，用**核心自己写的 pid** 作目标 —— 不能抓 `cmd.exe` 包装进程，那是实现期的第一版缺陷，已由 `CorePidProbe` 修正）：`MiniDumpNormal|MiniDumpWithThreadInfo`（生产类型，`0x1000`）= 83,606 / 88,006 字节（约 82–86 KB，多次运行 36–88 KB 区间）；`MiniDumpWithFullMemory`（`0x2`）= **388,089,011 字节 ≈ 370 MB**（约 4,600 倍）。取舍：**保持线程栈 dump 为生产类型** —— 原生线程栈就足以区分「等锁 / 等管道写 / 等 socket」（D2 的用途），而 20 份事件包按全内存算要吃掉约 7.4 GB，且 dump 含密钥的风险面大得多。**不做静默降级**：类型常量集中在 `MiniDumpWriter.ProductionDumpType`，事件包的 `incident.json` 里记录实际 `type=` 与字节数。
