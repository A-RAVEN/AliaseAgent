# desktop-shell

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-249751e2799de9f1.451254964d013420 双击得到窗口

**双击启动一次得到界面窗口** · 主规格

- **WHEN** 用户在已构建壳的环境里双击壳可执行文件
- **THEN** 壳启动核心子进程、等到 `core.ping` 通过后弹出窗口，窗口里显示 web 聊天界面（不是空白页、不是错误页、不是外部浏览器窗口）

### S-408b5576b7ae3400.9805776ddba52399 缺 web 产物时拒绝启动并说明

**双击启动一次得到界面窗口** · 主规格

- **WHEN** 源码模式下 `web/dist/index.html` 不存在，用户双击壳
- **THEN** 壳显示可操作提示（先构建 web 产物：`cd web && npm install && npm run build`）并以非零码退出，MUST NOT 弹出一个只会显示 503 文本的窗口

### S-4b2853ce9409ddc7.1ffe31f3ee6943da 缺少原生核心时说明恢复方法

**双击启动一次得到界面窗口** · 主规格

- **WHEN** 源码开发环境的本机 Rust 核心不存在
- **THEN** 壳提示构建核心并退出，不解析旧 SDK 或回退其他核心

### S-5526614e57b0362d.c44a4384266b6f01 WebView2 初始化失败不留孤儿核心

**双击启动一次得到界面窗口** · 主规格

- **WHEN** WebView2 运行时缺失（或用户数据目录不可写），核心已经起来、窗口初始化抛错
- **THEN** 壳先停掉核心、释放单实例锁，再显示可归因提示（「缺 WebView2 运行时」或目录与原因）并以非零码退出；此后再次启动不会报「已有核心在运行」，固定端口也没有被占用

### S-094e44842f8aa54d.b89aa55bb174209d 配置驱动固定端口

**固定端口且壳与核心取同一个值** · 主规格

- **WHEN** 配置里写 `core.port` = 9000，用户双击壳
- **THEN** 核心监听 9000，窗口加载 `http://127.0.0.1:9000/`

### S-74f164da9f89adec.fbcce65b9c697c52 显式参数覆盖配置

**固定端口且壳与核心取同一个值** · 主规格

- **WHEN** 配置里写 `core.port` = 9000，用户以 `--port 9100` 启动壳
- **THEN** 核心监听 9100、窗口加载 9100；配置里的值不生效但配置本身不被改写

### S-e0062269fb0bd454.65f89f9dc59b9eae 拒绝 0 端口

**固定端口且壳与核心取同一个值** · 主规格

- **WHEN** 用户以 `--port 0` 启动壳
- **THEN** 壳报错退出（说明 0 只用于核心调试），MUST NOT 打开一个指向 `http://127.0.0.1:0/` 的空窗口

### S-414c402869895810.9393d497e6abf739 端口被占用时可归因失败

**固定端口且壳与核心取同一个值** · 主规格

- **WHEN** 目标端口已被占用，且无法确认该端点为同一开发环境的独立核心，用户双击壳
- **THEN** 壳显示可归因错误（点名端口、说明「改 `core.port` 或用 `--port` 指定另一个端口」、给出核心日志路径）并以非零码退出；MUST NOT 悄悄改用其它端口、MUST NOT 显示一个连不上的窗口

### S-2254814b1b583223.39269bf5fda82ef3 配置项非法时回落默认并留日志

**固定端口且壳与核心取同一个值** · 主规格

- **WHEN** 配置里 `core.port` 是字符串、0、负数或大于 65535
- **THEN** 壳用默认常量继续启动，并在日志里写明「取值非法已回落默认」；MUST NOT 静默回落、MUST NOT 因此拒绝启动

### S-fb5845218cc5e319.f618bb1ae24d6821 启动中也有托盘图标

**启动期可见反馈** · 主规格

- **WHEN** 壳已启动、核心尚未就绪（窗口还没出现）
- **THEN** 通知区域已有壳的托盘图标，右键菜单可看到「退出」，退出能正常结束启动流程

### S-6868d536cf5b4c67.2f6b112fe910ed5e 关窗后核心仍在

**关窗口不退出，隐藏到托盘** · 主规格

- **WHEN** 用户在窗口可见时点关闭按钮
- **THEN** 窗口消失，托盘图标仍在，核心进程仍在运行（此时访问固定端口仍返回 200），壳进程仍在

### S-7e1bdedc1dfbd1a6.7a6827dd2925c09e 从托盘重新打开

**关窗口不退出，隐藏到托盘** · 主规格

- **WHEN** 窗口已隐藏，用户双击托盘图标（或点托盘菜单「打开窗口」）
- **THEN** 窗口重新出现并获得焦点，显示的还是那个固定地址的界面（不需要重新起核心）

### S-57de64e43d2a342d.98943e56531f0ab5 首次隐藏给出可见提示

**关窗口不退出，隐藏到托盘** · 主规格

- **WHEN** 用户第一次关闭窗口
- **THEN** 出现一次托盘气泡，写明仍在后台运行与如何重新打开、如何退出

### S-a6e4f4dcd384015a.cfb8ae0de55a28dd 托盘退出停掉核心

**托盘菜单与真正的退出** · 主规格

- **WHEN** 用户点托盘菜单「退出」
- **THEN** 壳先请求核心停机，核心进程在等待上限内退出；壳随后退出，托盘图标消失；再次双击壳可以重新启动（说明单实例锁已释放）

### S-26e29c16cc5dd49f.66d29edd795a6fa0 核心不响应礼停时兜底

**托盘菜单与真正的退出** · 主规格

- **WHEN** 核心在礼停等待上限内没有退出
- **THEN** 壳终止核心进程树并把这件事写进日志（点名 pid 与超时），MUST NOT 让壳无限等待、MUST NOT 静默忽略

### S-f6e03bdb82305440.6fe2cc97b9335b5d 终止也失败的极端兜底

**托盘菜单与真正的退出** · 主规格

- **WHEN** 礼停超时且进程树终止也失败
- **THEN** 壳先把托盘气泡（含 pid 与「未能终止核心」）发出去，再释放托盘图标并退出；日志里保有完整现场

### S-9db07cedea946f70.09a1fb086338877c 二次双击唤起已有窗口

**单实例** · 主规格

- **WHEN** 壳已在托盘后台运行（窗口隐藏），用户再次双击壳可执行文件
- **THEN** 原实例的窗口显示并获得焦点；第二个进程以 0 退出；托盘图标仍然只有一个，核心进程仍然只有一个

### S-a661950dd9a6193c.851e8778545abc34 窗口未就绪时的打开请求不丢

**单实例** · 主规格

- **WHEN** 壳还在启动（窗口未创建），用户第二次双击
- **THEN** 该请求被记为待处理，窗口一就绪就直接显示（不是再等用户点一次）

### S-eab2222786bcde68.6debec08cf8122e6 开发版连接已验证的独立核心

**单实例** · 主规格

- **WHEN** 用户已独立启动开发核心，随后打开同一环境的开发版桌面程序
- **THEN** 壳 SHALL 核对数据根、配置、网页目录、进程、端口与实例身份，直接打开聊天窗口，并在标题显示「已连接独立核心」。退出桌面壳后独立核心继续服务。无法验证归属时壳 SHALL 报告冲突。

### S-0cf6df8f53ca5d19.ffd039a55ea55df1 各环境独立激活和退出

**单实例** · 主规格

- **WHEN** 日常和开发壳同时运行，再次打开开发版并从开发托盘退出
- **THEN** 仅开发窗口响应激活，退出只回收它启动的核心；日常进程与连接保持有效

### S-36ceb5fc1a9decb6.f6bc9964e9062935 未就绪不开窗

**核心就绪探测** · 主规格

- **WHEN** 核心进程已启动但还没有开始服务
- **THEN** 壳持续探测，确认就绪及归属后才开窗

### S-e82082d0c34d1310.c9a4bbee81e3b61b 就绪前核心退出可归因

**核心就绪探测** · 主规格

- **WHEN** 核心因为配置损坏或端口被占在就绪前退出
- **THEN** 壳立即显示退出码、日志路径与最后一行输出

### S-b6ca15b52b622367.2fa4fa053ff24a8b 预算耗尽停掉半死的核心

**核心就绪探测** · 主规格

- **WHEN** 核心进程活着但在总预算内始终不响应 `core.ping`
- **THEN** 壳停止本次启动的核心进程并给出可归因提示

### S-395d824468ca0d2a.bf301b346ef8506d 目标端口上的其他核心能够应答

**核心就绪探测** · 主规格

- **WHEN** 一个已有核心占用目标端口并对壳的探测返回 `ok = true`，但无法通过本次启动或独立开发核心的身份校验
- **THEN** 壳报告端口冲突，不导航到该端点，也不向其发取证或停机请求；已有核心仍能正常处理会话

### S-c74f79d64a6d28ad.764bfa1e6985af4f 崩溃时托盘可见提示

**核心崩溃可归因且可显式重启** · 主规格

- **WHEN** 窗口隐藏在托盘、核心进程意外退出
- **THEN** 出现托盘气泡写明核心已退出（含退出码与日志路径），托盘菜单出现「重启核心」，MUST NOT 静默无声

### S-6d2ed9bc4ec1d22c.7e4cf00bbb9fa14a 窗口可见时显示错误页

**核心崩溃可归因且可显式重启** · 主规格

- **WHEN** 窗口可见时核心意外退出
- **THEN** 窗口内容变成可归因错误页（核心已退出 / 退出码 / 日志路径 / 如何重试），MUST NOT 停留在一个永远加载不出来的旧页面

### S-ca6992d784907045.1d57dbb9e6c24a0a 显式重启恢复

**核心崩溃可归因且可显式重启** · 主规格

- **WHEN** 崩溃后用户点托盘菜单「重启核心」
- **THEN** 壳重新启动核心、重新探测就绪、成功后窗口重新加载固定地址的界面；失败则给出可归因提示并保持「重启核心」可用

### S-9025bfaa6bce8e64.1b9f22b57cb1ba08 假死走自动恢复而非显式路径

**核心崩溃可归因且可显式重启** · 主规格

- **WHEN** 核心被双信号判定为假死（进程仍活着）
- **THEN** 壳按 `core-health-monitoring` 的限频自动恢复处理（先证据后重启、气泡告知），MUST NOT 套用进程死亡的「只能显式重启」，也 MUST NOT 跳过证据采集直接重启

### S-3e2803a2ed9201b3.ff72584a4451d015 自检通过

**无窗口自检模式** · 主规格

- **WHEN** 在已构建 web 产物与壳的环境里运行 `AliasAgent.Desktop.exe --selftest`
- **THEN** 逐行打印各步骤结果，进程以 0 退出，且运行期没有出现任何窗口或托盘图标；退出后没有残留的核心进程（为验证锁释放而第二次启动的那个核心也已停掉）

### S-da39c1c931cd2aaa.c2eaf646f328d1ff 壳互斥体被占时自检不受影响

**无窗口自检模式** · 主规格

- **WHEN** 另一个进程先占住 `Local\AliasAgent.Desktop.SingleInstance`，此时运行 `--selftest`
- **THEN** 自检照样跑完全部步骤并通过（`[SELFTEST]` 行完整、退出码 0）；MUST NOT 把自己判成「第二个实例」提前退出，也 MUST NOT 弹窗

### S-de27eac78efc1489.d04b0394f583559e 与正在运行的壳并存

**无窗口自检模式** · 主规格

- **WHEN** 用户此刻正开着壳（核心占着配置里的固定端口），另一个终端跑 `--selftest`
- **THEN** 自检用自己临时取到的空闲端口与临时目录跑完整条链路并通过，MUST NOT 因为固定端口被占而假红、MUST NOT 触碰用户真实数据目录与日志目录

### S-6c415900ed9db95b.2b95b9e90e4a6d0f 自检失败可归因

**无窗口自检模式** · 主规格

- **WHEN** `web/dist` 缺失、或核心起不来、或 `core.ping` 不通、或 `HTTP GET /` 不是 200、或停机后锁没释放
- **THEN** 自检打印失败的那一步与原因并以非零码退出，MUST NOT 打印「通过」后仍返回失败，也 MUST NOT 用非零码掩盖通过

### S-2efb4a85e4b22f67.64dd06877e98ebfc 构建产物可双击

**壳的构建产物可核且与既有构建流程互不影响** · 主规格

- **WHEN** 用户运行壳构建脚本并成功
- **THEN** 产物目录里存在壳可执行文件与 WebView2 加载器，脚本打印「双击哪个文件」；双击该文件即可启动（不需要用户先装 .NET 桌面运行时）

### S-dedec8a183b6106b.66467c7648756b74 构建失败不产出半份

**壳的构建产物可核且与既有构建流程互不影响** · 主规格

- **WHEN** 依赖还原失败（例如离线）或产物校验缺失
- **THEN** 脚本以非零码中止并给出可归因原因（网络原因与代码原因分开），MUST NOT 让用户拿一个缺件目录去双击

### S-5763266d37b72b82.d8348d47aed51a8f 图标可从种子复算

**品牌程序图标（Windows 程序产物与壳）** · 主规格

- **WHEN** 按 identicon 算法对 `'Alias Agent'` 计算哈希、颜色索引与 15 位掩码
- **THEN** 得到 `0x4411BCF6` / `0` / 网格 `.###./.###./##.##/.###./##.##`；入库的 SVG 的格位置与颜色与该结果逐项一致

### S-7e9907bd29b524ac.706b3a58a0f161ea 生成器重复执行产物不变

**品牌程序图标（Windows 程序产物与壳）** · 主规格

- **WHEN** 连续运行两次生成脚本
- **THEN** `assets/brand/` 下的 SVG/PNG/ICO 与 `web/public/favicon.svg`、`windows/runner/resources/app_icon.ico` 在第二次运行后逐字节不变（工作区不出现新差异）

### S-9e2c01ca8a231bb9.19dd823c9a701845 壳窗口与托盘用品牌图标

**品牌程序图标（Windows 程序产物与壳）** · 主规格

- **WHEN** 壳创建托盘图标与主窗口
- **THEN** 两者的 `Icon` 都来自品牌内嵌资源（`Icon.ToBitmap()` 里能取到 accent 像素、不是 `SystemIcons.Application` 的系统默认图），窗口任务栏与托盘显示同一图案

### S-ea86bfc62cd97ed6.6248bdedb4ff3d33 图标资源缺失显式失败

**品牌程序图标（Windows 程序产物与壳）** · 主规格

- **WHEN** 程序集里找不到品牌图标的内嵌资源
- **THEN** 加载器抛出点名资源名的可归因错误，壳不以系统默认图标继续运行（不静默回退）

### S-c26c8c4d0629f08a.6d504354403ee113 壳 exe 的 ApplicationIcon 指向品牌 ICO

**品牌程序图标（Windows 程序产物与壳）** · 主规格

- **WHEN** 读壳的 csproj
- **THEN** `ApplicationIcon` 指向存在的品牌 ICO（相对 csproj 路径可解析），且同一文件被声明为内嵌资源；构建出的 exe 关联图标不是系统默认图

### S-dd6b1f337175f66c.432b67d0822cd3ab 慢消费不堵核心

**核心输出排水加固** · 主规格

- **WHEN** 核心高频输出且日志消费被人为放慢（故障注入）
- **THEN** 读取持续进行、核心 stdout 不阻塞（核心心跳保持新鲜、不被误判假死），丢弃计数 >0 且在壳日志可见

### S-570c5781b61da638.8dba033072a0dcd9 排水异常不影响生命周期

**核心输出排水加固** · 主规格

- **WHEN** 日志文件写失败（如磁盘满）
- **THEN** 壳继续读取核心输出并维持核心监控/退出监听，失败只记壳自身日志

### S-19bbde4ba650d194.8ef1c1eab578bb5c 渲染进程失败自动重载

**WebView2 渲染失败恢复** · 主规格

- **WHEN** WebView2 渲染进程失败（ProcessFailed 事件触发）
- **THEN** 壳日志记录失败类别，页面自动重载；重载成功恢复界面，失败给出可归因错误

### S-93bc94ca9697ca95.665cf2d7202a38c5 监听可达但业务失去响应

**发布壳区分传输与业务故障** · 主规格

- **WHEN** 已启动宿主仍能接受新握手而业务进程的请求超时
- **THEN** 诊断分别记录握手成功与 RPC 超时，恢复后清除已过期状态；若满足既有假死恢复判据，先取证，再确认原进程树和锁释放才重启同一链

### S-e26e318b4e72a4ff.a4e2c40d27abdb51 宿主或 worker 异常退出

**发布壳区分传输与业务故障** · 主规格

- **WHEN** 宿主或 worker 就绪前失败或运行中退出
- **THEN** 壳报告失败阶段与退出信息，按照既有退出规则回收所拥有的树并释放端口，不打开额外核心，不停止未获归属确认的端点

### S-f6cfa4d54afeb4ca.13c78cf18fb6a1f9 关停超时时保留仍存活的进程现场

**发布壳区分传输与业务故障** · 主规格

- **WHEN** 正常发布壳或自检的关停期限届满，所属 Rust 宿主或业务进程仍存活
- **THEN** 壳 SHALL 在强制清理前逐个采集仍存活的所属进程的 Windows MiniDump，分别记录进程身份、超时阶段和采集结果；一项采集失败时继续采集其余进程，保留系统错误和已取得的证据。日志给出证据目录，自检临时数据清理后仍可读取。

### S-976fcc071fc46784.df9b7f020b506238 Interleaved agent.event notification does not fail core.ping or core.shutdown

**JSON-RPC id-matched probing, lock-free output drain, safe handles, and async incident capture** · 主规格

- **WHEN** the core pushes one or more `agent.event` JSON-RPC notifications over WebSocket before replying with `{"jsonrpc":"2.0","id":1,"result":{"ok":true}}` (or `id:2` for `core.shutdown`)
- **THEN** `CoreReadinessProbe` and `CoreShutdownSender` skip the notifications, match the response by `id`, and report success instead of `Rpc.UnexpectedResponse`.

### S-70951ab7795aa35e.fa878e98a8c8a88f Slow drop-report sink does not block CoreOutputDrain.Enqueue

**JSON-RPC id-matched probing, lock-free output drain, safe handles, and async incident capture** · 主规格

- **WHEN** `CoreOutputDrain` triggers a periodic drop report whose `selfLog` callback blocks on slow disk I/O
- **THEN** concurrent `Enqueue()` calls return immediately without waiting for `selfLog` to finish.

### S-de0dcfb876006183.76b51554f1968b65 以 `--background` 启动后静默常驻托盘且无可见窗口

**后台托盘启动模式（`--background`）与延迟开窗** · add-background-tray-and-delegation-notifications (ADDED)

- **WHEN** 用户或外部工具运行 `AliasAgent.Desktop.exe --profile dev --background`
- **THEN** 壳完成核心启动与就绪核验并进入 `HiddenToTray`，托盘菜单包含「打开窗口」与「退出」，右下角弹出一条 `Info` 级就绪气泡，系统无该进程的可见主窗口且前台焦点不被抢占

### S-caf657818a078e39.bae3adc9c13ac01d `--background` 启动或预检失败时不弹阻塞模态框

**后台托盘启动模式（`--background`）与延迟开窗** · add-background-tray-and-delegation-notifications (ADDED)

- **WHEN** 以 `--background` 启动但目标端口冲突或缺少 Web 产物导致预检/启动失败
- **THEN** 壳写入日志与结构化告警、回收已启动资源并立即以非零码退出，不弹出阻塞式模态 `MessageBox` 对话框

### S-d32454e247769fe0.8869f5af83b34873 同环境已运行时再次以 `--background` 启动不弹窗

**后台托盘启动模式（`--background`）与延迟开窗** · add-background-tray-and-delegation-notifications (ADDED)

- **WHEN** 同一数据根的壳已在托盘运行（窗口隐藏），再次运行 `AliasAgent.Desktop.exe --background`
- **THEN** 第二个进程直接以 `0` 退出，已有实例保持 `HiddenToTray` 且不弹出窗口

### S-c5f84c27854eadb4.2be5ff5ff62de032 后台就绪后首次打开窗口按需初始化 WebView2

**后台托盘启动模式（`--background`）与延迟开窗** · add-background-tray-and-delegation-notifications (ADDED)

- **WHEN** 壳以 `--background` 处于 `HiddenToTray` 且尚未创建窗口，用户点击托盘「打开窗口」（或双击托盘图标）
- **THEN** 壳经单点创建主窗口并初始化 WebView2 导航到固定壳地址，显示并激活窗口且状态迁至 `WindowShown`

### S-5b181ec559b53294.68eecc0f78a95db0 后台收到外部委托开始与完成事件时弹出气泡且点击直达对应群

**外部委托右下角轻量气泡提示与点击直达目标群** · add-background-tray-and-delegation-notifications (ADDED)

- **WHEN** 壳处于 `HiddenToTray` 后台态，外部调用者向某开发群发起委托并最终完成
- **THEN** 壳在右下角依次弹出「收到外部委托」与「外部委托已完成」气泡（零 `desktop.alert`、不自动弹窗抢焦点）；用户点击完成气泡后，主窗口打开并直接切换到该群

### S-171d3a538367b8e8.483686d6aee73412 主窗口已在前台获焦或非委托气泡时不误弹不误跳

**外部委托右下角轻量气泡提示与点击直达目标群** · add-background-tray-and-delegation-notifications (ADDED)

- **WHEN** 用户已把主窗口放在前台查看，或系统随后弹出非委托类托盘提示（如隐藏提示或核心崩溃提示）
- **THEN** 前台获焦期间抑制重复委托气泡；非委托气泡清空最近委托目标群记录，点击非委托气泡不会跳转到旧委托群

### S-5447787a32f246ea.8ec347f79cd7956f 主窗口在看 A 群或缩在托盘时，B 群完成对话弹出右下角气泡且点击直达 B 群

**普通群聊对话与正式任务完成右下角气泡提示（承接 L1 通知与点击直达链路）** · add-sidebar-group-status-and-completion-notices (ADDED)

- **WHEN** 桌面壳窗口隐藏在托盘或前台正停留在 A 群，B 群完成一轮普通群聊回复
- **THEN** 桌面壳在右下角弹出「群聊回复已完成 · B 群」气泡（零 `desktop.alert`、不抢焦点）；用户点击该气泡后窗口激活并直接切换到 B 群

### S-4fe8c9bbab4e9aeb.26129251d7226832 前台正看同一群或属于 L1 外部委托时不重复弹窗

**普通群聊对话与正式任务完成右下角气泡提示（承接 L1 通知与点击直达链路）** · add-sidebar-group-status-and-completion-notices (ADDED)

- **WHEN** 主窗口位于前台且正停留在 B 群时 B 群完成回复，或某外部 `@caller` 委托完成同时触发 `delegation.notice` 与 `session.activity`
- **THEN** 前台同群场景抑制气泡；外部委托场景仅弹出一次 L1 委托完成气泡而不连弹两条
