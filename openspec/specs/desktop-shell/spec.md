# desktop-shell Specification

## Purpose

规定 AliasAgent Windows 桌面壳（C# WinForms + WebView2 + 托盘）的行为契约：双击一次即由壳解析仓库根与固定端口、预检、拉起 Dart 无头核心子进程、等待 `core.ping` 就绪后在自己的 WebView2 窗口里加载 `http://127.0.0.1:<port>/`；关窗只隐藏到托盘，托盘菜单「退出」才真正停核心并退出。另规定启动失败一律先回收资源、单实例与前台激活、启动期可见反馈、核心崩溃可归因且只能显式重启、可与运行中的壳并存的无窗口 `--selftest` 自检，以及壳构建产物可核且与 `run.bat` 五步互不影响。核心侧的端口来源与 `core.shutdown` 契约见 `web-core-shim` 能力；构建脚本与依赖版本钉死见 `desktop-build` 能力。

## Requirements

### Requirement: 双击启动一次得到界面窗口

系统 SHALL 提供一个 Windows 桌面壳可执行文件：双击即完成「解析仓库根与端口 → 预检 → 启动 Dart 无头核心子进程 → 等待就绪 → 打开窗口」整条链路，无需用户先开终端、先起核心或先开浏览器。窗口 SHALL 是壳自己的独立窗口（内嵌 WebView2 渲染核心 serve 的 web 客户端），MUST NOT 拉起外部浏览器进程，MUST NOT 出现地址栏或浏览器标签页。子进程的工作目录 SHALL 是仓库根（sidecar 以裸名字加载的前提），MUST NOT 依赖用户当前所在目录。

预检 SHALL 在启动核心之前完成并在失败时给出可操作原因、MUST NOT 带着已知缺失继续启动：web 客户端构建产物（`web/dist/index.html`）不存在、运行期 `dart` 不可解析、仓库根不可定位——三类都必须点名缺什么、怎么补。

**启动失败的资源回收**：任一启动步骤失败（含 WebView2 初始化失败：运行时缺失、用户数据目录不可写等）SHALL 先停止已启动的核心、释放单实例锁，再给出可归因提示并以非零码退出。MUST NOT 留下一个占着固定端口、没有窗口的孤儿核心——那会让下一次启动显示「已有核心在运行」，把一个可修的环境问题伪装成壳坏了。

#### Scenario: 双击得到窗口

- **WHEN** 用户在已构建壳的环境里双击壳可执行文件
- **THEN** 壳启动核心子进程、等到 `core.ping` 通过后弹出窗口，窗口里显示 web 聊天界面（不是空白页、不是错误页、不是外部浏览器窗口）

#### Scenario: 缺 web 产物时拒绝启动并说明

- **WHEN** `web/dist/index.html` 不存在，用户双击壳
- **THEN** 壳显示可操作提示（先构建 web 产物：`cd web && npm install && npm run build`）并以非零码退出，MUST NOT 弹出一个只会显示 503 文本的窗口

#### Scenario: 找不到 dart 时点名原因

- **WHEN** 环境变量 `ALIASAGENT_DART` 未设、PATH 上也没有可用的 `dart`（`.exe` 或 `.bat` / `.cmd`）
- **THEN** 壳的提示点名「找不到 dart」并给出三种补法（装 Flutter SDK / 放进 PATH / 用 `ALIASAGENT_DART` 指定），以非零码退出

#### Scenario: WebView2 初始化失败不留孤儿核心

- **WHEN** WebView2 运行时缺失（或用户数据目录不可写），核心已经起来、窗口初始化抛错
- **THEN** 壳先停掉核心、释放单实例锁，再显示可归因提示（「缺 WebView2 运行时」或目录与原因）并以非零码退出；此后再次启动不会报「已有核心在运行」，固定端口也没有被占用

### Requirement: 固定端口且壳与核心取同一个值

壳 SHALL 按同一张优先级表决定端口：`--port` 显式参数 > 配置项 `core.port` > 具名默认常量；解析完成后 SHALL 把该值**显式**作为 `--port` 传给核心子进程，使壳导航的地址与核心实际监听的端口必然一致。配置项 `core.port` 缺席、非整数或越界时 SHALL 回落到默认常量并**留一行日志**（回落可见，不静默），MUST NOT 因此拒绝启动；`--port` 是显式输入，非法时 SHALL 报错退出，MUST NOT 猜用户意图。

**壳 MUST NOT 接受 `--port 0`**：壳的全部意义是导航到 `http://127.0.0.1:<port>/`，端口为 0 时这个地址没有意义（只会得到一个空窗口）。`0` 只保留给核心侧调试与测试；壳收到 `0` 时 SHALL 报错退出并说明「0 仅核心调试可用」。

端口 SHALL 是「固定」的：壳 MUST NOT 在端口被占用时静默改用其它端口，也 MUST NOT 把随机端口当成正常形态。窗口导航的地址 SHALL 是 `http://127.0.0.1:<port>/`，其中端口即上述解析结果。低端口（`<1024`）MUST NOT 被描述成「需要管理员权限」——Windows 上没有 Unix 式特权端口，它只是容易与系统服务相撞、不推荐。

#### Scenario: 配置驱动固定端口

- **WHEN** 配置里写 `core.port` = 9000，用户双击壳
- **THEN** 核心监听 9000，窗口加载 `http://127.0.0.1:9000/`

#### Scenario: 显式参数覆盖配置

- **WHEN** 配置里写 `core.port` = 9000，用户以 `--port 9100` 启动壳
- **THEN** 核心监听 9100、窗口加载 9100；配置里的值不生效但配置本身不被改写

#### Scenario: 拒绝 0 端口

- **WHEN** 用户以 `--port 0` 启动壳
- **THEN** 壳报错退出（说明 0 只用于核心调试），MUST NOT 打开一个指向 `http://127.0.0.1:0/` 的空窗口

#### Scenario: 端口被占用时可归因失败

- **WHEN** 目标端口已被其它进程占用，用户双击壳
- **THEN** 壳显示可归因错误（点名端口、说明「改 `core.port` 或用 `--port` 指定另一个端口」、给出核心日志路径）并以非零码退出；MUST NOT 悄悄改用其它端口、MUST NOT 显示一个连不上的窗口

#### Scenario: 配置项非法时回落默认并留日志

- **WHEN** 配置里 `core.port` 是字符串、0、负数或大于 65535
- **THEN** 壳用默认常量继续启动，并在日志里写明「取值非法已回落默认」；MUST NOT 静默回落、MUST NOT 因此拒绝启动

### Requirement: 启动期可见反馈

壳 SHALL 在拉起核心之前就创建托盘图标（提示「AliasAgent 正在启动核心」），使冷启动等待期间用户能看到壳在运行、并能从托盘退出。启动期的托盘菜单 SHALL 至少包含「退出」；「打开窗口」此时不可用（或显示为「正在启动」），MUST NOT 让用户点到一个什么都不发生的菜单项。

#### Scenario: 启动中也有托盘图标

- **WHEN** 壳已启动、核心尚未就绪（窗口还没出现）
- **THEN** 通知区域已有壳的托盘图标，右键菜单可看到「退出」，退出能正常结束启动流程

### Requirement: 关窗口不退出，隐藏到托盘

用户点窗口的关闭按钮 SHALL 只隐藏窗口：进程继续运行、核心子进程继续常驻、托盘图标继续存在。壳 MUST NOT 在关窗时停止核心、MUST NOT 结束进程。第一次隐藏时 SHALL 弹一次托盘气泡说明「仍在后台运行、双击托盘图标可重新打开、右键菜单可退出」，使「关窗 ≠ 退出」对用户可见。托盘图标双击或托盘菜单「打开窗口」SHALL 重新显示并激活窗口。

#### Scenario: 关窗后核心仍在

- **WHEN** 用户在窗口可见时点关闭按钮
- **THEN** 窗口消失，托盘图标仍在，核心进程仍在运行（此时访问固定端口仍返回 200），壳进程仍在

#### Scenario: 从托盘重新打开

- **WHEN** 窗口已隐藏，用户双击托盘图标（或点托盘菜单「打开窗口」）
- **THEN** 窗口重新出现并获得焦点，显示的还是那个固定地址的界面（不需要重新起核心）

#### Scenario: 首次隐藏给出可见提示

- **WHEN** 用户第一次关闭窗口
- **THEN** 出现一次托盘气泡，写明仍在后台运行与如何重新打开、如何退出

### Requirement: 托盘菜单与真正的退出

托盘右键菜单 SHALL 至少包含「打开窗口」与「退出」两项。点「退出」SHALL 真正结束壳进程**并停止核心子进程**：先经 `core.shutdown` 礼停，超时再终止进程树；随后隐藏并释放托盘图标、退出消息循环，进程以 0 退出。壳 MUST NOT 在核心仍在运行时先退出（留下无主核心），也 MUST NOT 只用「隐藏窗口」冒充退出。

**兜底例外（只适用于异常）**：若礼停与进程树终止**都**失败（极端异常，例如终止被系统拒绝），壳 SHALL 在日志里点名 pid 与超时、在释放托盘图标**之前**弹出托盘气泡说明「未能终止核心（pid）」，然后照常退出。这是异常兜底，不是正常路径；「正常退出必须停掉核心」这条不受影响，MUST NOT 因为存在这条兜底就把正常路径的停止逻辑省略。

#### Scenario: 托盘退出停掉核心

- **WHEN** 用户点托盘菜单「退出」
- **THEN** 壳先请求核心停机，核心进程在等待上限内退出；壳随后退出，托盘图标消失；再次双击壳可以重新启动（说明单实例锁已释放）

#### Scenario: 核心不响应礼停时兜底

- **WHEN** 核心在礼停等待上限内没有退出
- **THEN** 壳终止核心进程树并把这件事写进日志（点名 pid 与超时），MUST NOT 让壳无限等待、MUST NOT 静默忽略

#### Scenario: 终止也失败的极端兜底

- **WHEN** 礼停超时且进程树终止也失败
- **THEN** 壳先把托盘气泡（含 pid 与「未能终止核心」）发出去，再释放托盘图标并退出；日志里保有完整现场

### Requirement: 单实例

同一登录会话内同一时刻 SHALL 最多只有一个壳实例。第二次启动 SHALL 把「打开窗口」请求转给已在运行的实例（若窗口隐藏则显示并激活它），然后自己以 0 退出；MUST NOT 起第二个核心，MUST NOT 出现两个托盘图标。壳的单实例守卫与核心的单实例锁是两把**不同**的锁，两者 SHALL 都能独立生效。

**前台激活**：第一个实例 SHALL 在启动时把自己的 pid 写进命名共享内存（`Local\AliasAgent.Desktop.State`）；第二个实例 SHALL 先读该 pid、再调用 `AllowSetForegroundWindow(pid)`、然后发出「打开窗口」请求；读不到时 MAY 退化为 `AllowSetForegroundWindow(ASFW_ANY)`，但 MUST 在日志里写明「退化为 ASFW_ANY」（它的权限面更宽，只作兜底、不作默认）。第一个实例收到请求后 SHALL 用 `SetForegroundWindow` 把窗口带到前台（否则会被 Windows 前台锁挡住，看起来像「双击没反应」）。若第一个实例的窗口尚未就绪（仍在起核心），该请求 SHALL 记为待处理，并在窗口就绪时直接显示，MUST NOT 丢弃。

#### Scenario: 二次双击唤起已有窗口

- **WHEN** 壳已在托盘后台运行（窗口隐藏），用户再次双击壳可执行文件
- **THEN** 原实例的窗口显示并获得焦点；第二个进程以 0 退出；托盘图标仍然只有一个，核心进程仍然只有一个

#### Scenario: 窗口未就绪时的打开请求不丢

- **WHEN** 壳还在启动（窗口未创建），用户第二次双击
- **THEN** 该请求被记为待处理，窗口一就绪就直接显示（不是再等用户点一次）

#### Scenario: 已有核心在运行时壳不假装成功

- **WHEN** 已有核心持有单实例锁（例如用户手工起过一个核心），用户双击壳
- **THEN** 壳把「已有核心在运行」这条原因如实显示出来并以非零码退出；MUST NOT 打开一个指向别人的核心却不告诉用户的窗口，MUST NOT 在退出时停掉那个不是它启动的核心

### Requirement: 核心就绪探测

壳 SHALL 在显示窗口之前确认核心就绪：通过 WebSocket 连接 `ws://127.0.0.1:<port>/ws` 发送 JSON-RPC `core.ping`，收到 `ok = true` 才算就绪。探测间隔、单次等待上限与总预算 SHALL 复用产品既有数值（1000 / 5000 / 30000 毫秒；它们是壳自己的等待参数，数值借自 web 客户端的重连参数，语义不同），MUST NOT 另造一套等待数量级。探测与「子进程已退出」SHALL 同时监听，先到者决定结果：

- 就绪前子进程退出 ⇒ 启动失败，提示 MUST 含退出码、核心日志路径与最后一行输出；
- 总预算耗尽 ⇒ 停止核心并以「核心在预算内没有响应 `core.ping`」+ 日志路径提示失败。

#### Scenario: 未就绪不开窗

- **WHEN** 核心进程已启动但还没有开始服务（`core.ping` 尚不通）
- **THEN** 壳不显示窗口，持续探测，直到就绪才开窗

#### Scenario: 就绪前核心退出可归因

- **WHEN** 核心因为配置损坏或端口被占在就绪前退出
- **THEN** 壳显示退出码、日志路径与最后一行输出，MUST NOT 只是干等预算耗尽再给一句「超时」

#### Scenario: 预算耗尽停掉半死的核心

- **WHEN** 核心进程活着但在总预算内始终不响应 `core.ping`
- **THEN** 壳停止该核心进程并给出可归因提示，MUST NOT 留下一个半死的核心进程继续占着端口

### Requirement: 核心崩溃可归因且可显式重启

核心在运行中非预期退出时，壳 SHALL 把状态标记为「核心已崩溃」：弹出一次托盘气泡（含退出码与核心日志路径）、在托盘菜单里增加「重启核心」项、窗口可见时就地显示可归因错误页（说清核心已退出、退出码、日志路径、如何重试）。对**进程死亡**的崩溃，壳 MUST NOT 自动重启核心（没有可核的重试上限来源；自动重启会把崩溃原因掩盖成反复闪烁），重启 SHALL 只能是用户点「重启核心」的一次显式动作。重启失败 SHALL 继续给可归因提示，MUST NOT 变成静默无响应。

**例外（change `core-health-watchdog`）：「假死」不是进程死亡。** 经 `core-health-monitoring` 的双信号判定为「进程活着但事件循环停摆」时，壳 SHALL 走该能力的「先采集证据、限频自动恢复」路径（证据先于重启、cooldown 内退化为显式）。该例外只适用于双信号判定的假死；进程死亡路径的显式重启裁定逐字不变。

壳自己要求的停机（`exitRequested`）导致的退出 MUST NOT 被当成崩溃；核心因停机告警以非 0 码退出时 SHALL 记成「停机有告警」并写日志，MUST NOT 弹崩溃气泡。

#### Scenario: 崩溃时托盘可见提示

- **WHEN** 窗口隐藏在托盘、核心进程意外退出
- **THEN** 出现托盘气泡写明核心已退出（含退出码与日志路径），托盘菜单出现「重启核心」，MUST NOT 静默无声

#### Scenario: 窗口可见时显示错误页

- **WHEN** 窗口可见时核心意外退出
- **THEN** 窗口内容变成可归因错误页（核心已退出 / 退出码 / 日志路径 / 如何重试），MUST NOT 停留在一个永远加载不出来的旧页面

#### Scenario: 显式重启恢复

- **WHEN** 崩溃后用户点托盘菜单「重启核心」
- **THEN** 壳重新启动核心、重新探测就绪、成功后窗口重新加载固定地址的界面；失败则给出可归因提示并保持「重启核心」可用

#### Scenario: 假死走自动恢复而非显式路径

- **WHEN** 核心被双信号判定为假死（进程仍活着）
- **THEN** 壳按 `core-health-monitoring` 的限频自动恢复处理（先证据后重启、气泡告知），MUST NOT 套用进程死亡的「只能显式重启」，也 MUST NOT 跳过证据采集直接重启

### Requirement: 无窗口自检模式

壳 SHALL 提供 `--selftest` 自检模式：在**不显示窗口、不创建托盘图标**的前提下验证整条链路。自检 SHALL 能与「用户此刻正开着壳」并存，因此必须同时满足：

1. **不获取壳的单实例互斥体**（在取互斥体之前分流，直接走自检）；
2. **不读用户真实配置**：显式传 `--config <临时目录>\config.json`；
3. **不碰用户数据与日志**：子进程环境里 `USERPROFILE` 指向临时目录，并再显式传 `--lock <临时目录>\core.lock`；自检自己的日志也写临时目录；
4. **不抢配置里的固定端口**：当场用 `TcpListener` 绑 0 取一个空闲端口、释放后显式传给核心。

自检步骤 SHALL 是：`web/dist/index.html` 存在 → 起核心（第 1 个）→ `core.ping` → 对本次自检端口发 `HTTP GET /` 并断言 200 且正文含 `<div id="root">` → `core.shutdown` → 断言第 1 个进程以 0 退出 → 用同一把锁再启动一次（第 2 个）断言成功（锁确实释放）→ **对第 2 个也发 `core.shutdown` 并等它退出**（MUST NOT 以「只验锁释放」为由留一个孤儿核心；Job Object 只是兜底，不是收尾手段）→ 退出码 0。每步 SHALL 打印 `[SELFTEST] <步骤> <结果>`，任一步失败 SHALL 打印原因并以非零码退出。**端口取用与绑定之间存在竞态**：被抢时自检会得到可归因的绑定失败，MUST NOT 用「换端口重试」把它掩盖成偶发；该竞态 SHALL 在用户文档里如实写明。自检通过 MUST NOT 被解释为「窗口与托盘外观正确」——外观只由视觉验收判定。

#### Scenario: 自检通过

- **WHEN** 在已构建 web 产物与壳的环境里运行 `AliasAgent.Desktop.exe --selftest`
- **THEN** 逐行打印各步骤结果，进程以 0 退出，且运行期没有出现任何窗口或托盘图标；退出后没有残留的核心进程（为验证锁释放而第二次启动的那个核心也已停掉）

#### Scenario: 壳互斥体被占时自检不受影响

- **WHEN** 另一个进程先占住 `Local\AliasAgent.Desktop.SingleInstance`，此时运行 `--selftest`
- **THEN** 自检照样跑完全部步骤并通过（`[SELFTEST]` 行完整、退出码 0）；MUST NOT 把自己判成「第二个实例」提前退出，也 MUST NOT 弹窗

#### Scenario: 与正在运行的壳并存

- **WHEN** 用户此刻正开着壳（核心占着配置里的固定端口），另一个终端跑 `--selftest`
- **THEN** 自检用自己临时取到的空闲端口与临时目录跑完整条链路并通过，MUST NOT 因为固定端口被占而假红、MUST NOT 触碰用户真实数据目录与日志目录

#### Scenario: 自检失败可归因

- **WHEN** `web/dist` 缺失、或核心起不来、或 `core.ping` 不通、或 `HTTP GET /` 不是 200、或停机后锁没释放
- **THEN** 自检打印失败的那一步与原因并以非零码退出，MUST NOT 打印「通过」后仍返回失败，也 MUST NOT 用非零码掩盖通过

### Requirement: 壳的构建产物可核且与既有构建流程互不影响

壳 SHALL 由独立脚本构建出可直接双击的产物目录，并 SHALL 在构建后校验产物齐备（可执行文件与 WebView2 加载器都在）。构建 SHALL 失败即中止并给出可归因原因（依赖还原失败要区分成网络原因），MUST NOT 产出半份并宣称成功。壳的构建与运行 MUST NOT 改变既有构建流程的行为：`run.bat` 的五步流程保持原样，壳构建不进入那五步，也不得在任何自动化入口里隐式触发起窗步骤。

#### Scenario: 构建产物可双击

- **WHEN** 用户运行壳构建脚本并成功
- **THEN** 产物目录里存在壳可执行文件与 WebView2 加载器，脚本打印「双击哪个文件」；双击该文件即可启动（不需要用户先装 .NET 桌面运行时）

#### Scenario: 构建失败不产出半份

- **WHEN** 依赖还原失败（例如离线）或产物校验缺失
- **THEN** 脚本以非零码中止并给出可归因原因（网络原因与代码原因分开），MUST NOT 让用户拿一个缺件目录去双击

### Requirement: 品牌程序图标（Windows 程序产物与壳）

**图标来源**：产品程序图标 SHALL 由产品自己的 identicon 算法生成（与 `web/src/avatars/identicon.ts` 同一套：FNV-1a 32 位哈希 → 位 0..14 决定 5×5 横向镜像网格的 15 个独立格 → `(hash >>> 0) % 3` 取档），种子 SHALL 是原样字符串 `'Alias Agent'`（不 trim、不改大小写）。该种子的 golden 值 SHALL 是：哈希 `0x4411BCF6`、颜色索引 `0`、网格 `.###.` / `.###.` / `##.##` / `.###.` / `##.##`。MUST NOT 使用外部美术资源，MUST NOT 另画一个与身份图案无关的图形。

**几何与颜色**：图标 SHALL 在 48×48 设计画布上定义，颜色与几何 SHALL 取自具名常量并与 `web/src/tokens.ts` 同值（由测试逐值比对）：深色圆角底取 `appIconBackground`（`#0F172A`，用户拍板的图标深色底，登记在 `web/src/tokens.ts` 并注明出处）、圆角取 `radii.panel`（48 画布上的 12）、网格内容区四周内缩取 `spacingScale[1]`（8）、填充色取 `avatarTints[hash % 3]`（本种子即 `avatarTints[0]` = 产品 accent）；生成器与集成点里 MUST NOT 出现裸 hex 或任意间距数字。圆角外 SHALL 透明（alpha=0），16px 缩放下 5×5 网格 SHALL 仍可辨。

**产物**：SHALL 入库 SVG 源、16/32/48/256 四档 PNG 与同一组尺寸的 `.ico`。`.ico` SHALL 使用 32bpp BMP 帧（含 AND 掩码），MUST NOT 依赖 PNG-in-ICO 的运行时支持（`System.Drawing.Icon`、Win32 资源编译器与 Flutter runner 需能直接读取）。

**生成**：SHALL 由一个零依赖的仓库脚本生成（`scripts/generate_app_icon.mjs`，只用 Node 内置模块），可重复执行且结果确定：同一输入连跑两次，产物逐字节不变。MUST NOT 为此新增 npm / NuGet / Dart 依赖。

**壳集成**：csproj SHALL 用 `<ApplicationIcon>` 把品牌 ICO 作为 exe 的 Win32 图标，并把同一份 ICO 内嵌为程序集资源；托盘图标（`NotifyIcon.Icon`）与窗口图标（`MainForm.Icon`）SHALL 经同一个加载器读取该内嵌资源，MUST NOT 落到 `SystemIcons.Application` 或其它系统默认图标。内嵌资源缺失时加载器 SHALL 显式失败并点名资源名，MUST NOT 静默回退成系统默认图标。

**Flutter Windows 程序产物**：Flutter 主程序的 `windows/runner/resources/app_icon.ico` SHALL 是同一份品牌 ICO（`Runner.rc` 的 `IDI_APP_ICON` 已引用它，替换文件即决定 exe / 窗口 / 任务栏图标），MUST NOT 保留 Flutter 默认 logo。

#### Scenario: 图标可从种子复算

- **WHEN** 按 identicon 算法对 `'Alias Agent'` 计算哈希、颜色索引与 15 位掩码
- **THEN** 得到 `0x4411BCF6` / `0` / 网格 `.###./.###./##.##/.###./##.##`；入库的 SVG 的格位置与颜色与该结果逐项一致

#### Scenario: 生成器重复执行产物不变

- **WHEN** 连续运行两次生成脚本
- **THEN** `assets/brand/` 下的 SVG/PNG/ICO 与 `web/public/favicon.svg`、`windows/runner/resources/app_icon.ico` 在第二次运行后逐字节不变（工作区不出现新差异）

#### Scenario: 壳窗口与托盘用品牌图标

- **WHEN** 壳创建托盘图标与主窗口
- **THEN** 两者的 `Icon` 都来自品牌内嵌资源（`Icon.ToBitmap()` 里能取到 accent 像素、不是 `SystemIcons.Application` 的系统默认图），窗口任务栏与托盘显示同一图案

#### Scenario: 图标资源缺失显式失败

- **WHEN** 程序集里找不到品牌图标的内嵌资源
- **THEN** 加载器抛出点名资源名的可归因错误，壳不以系统默认图标继续运行（不静默回退）

#### Scenario: Flutter 程序图标是品牌资产

- **WHEN** 检查 `windows/runner/resources/app_icon.ico`
- **THEN** 它与 `assets/brand/` 的品牌 ICO 逐字节相同，含 16/32/48/256 四档帧，不是 Flutter 默认 logo

#### Scenario: 壳 exe 的 ApplicationIcon 指向品牌 ICO

- **WHEN** 读壳的 csproj
- **THEN** `ApplicationIcon` 指向存在的品牌 ICO（相对 csproj 路径可解析），且同一文件被声明为内嵌资源；构建出的 exe 关联图标不是系统默认图

### Requirement: 核心输出排水加固

壳读取核心子进程 stdout/stderr 并写日志的链路 SHALL 在专用后台线程执行：MUST NOT 经 UI 线程 marshal 才写盘，MUST NOT 因写盘慢或消费方停滞而停止读取（读取停滞会把核心 print 堵死——这是假死嫌疑类）。消费跟不上时 SHALL 用有界队列 + 丢最旧策略，并把**丢弃计数**周期性写进壳日志（可见降级，MUST NOT 静默丢行）。排水链路的任何异常 SHALL 只影响日志完整性，MUST NOT 影响核心的读取与生命周期管理。

#### Scenario: 慢消费不堵核心

- **WHEN** 核心高频输出且日志消费被人为放慢（故障注入）
- **THEN** 读取持续进行、核心 stdout 不阻塞（核心心跳保持新鲜、不被误判假死），丢弃计数 >0 且在壳日志可见

#### Scenario: 排水异常不影响生命周期

- **WHEN** 日志文件写失败（如磁盘满）
- **THEN** 壳继续读取核心输出并维持核心监控/退出监听，失败只记壳自身日志

### Requirement: WebView2 渲染失败恢复

壳 SHALL 处理 `CoreWebView2.ProcessFailed`：渲染进程失败时写壳日志（含失败类别），并自动重载页面；MUST NOT 把白屏/死页面留给用户且无一行记录。重载失败 SHALL 显示可归因错误（含日志路径）。

#### Scenario: 渲染进程失败自动重载

- **WHEN** WebView2 渲染进程失败（ProcessFailed 事件触发）
- **THEN** 壳日志记录失败类别，页面自动重载；重载成功恢复界面，失败给出可归因错误
