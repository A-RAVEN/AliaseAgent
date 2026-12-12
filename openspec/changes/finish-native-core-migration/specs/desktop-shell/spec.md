## MODIFIED Requirements

### Requirement: 双击启动一次得到界面窗口

系统 SHALL 提供一个 Windows 桌面壳可执行文件：双击即完成「解析启动布局、环境与端口 → 预检 → 启动核心子进程或连接已验证的独立开发核心 → 等待就绪 → 打开窗口」整条链路，无需用户先开终端、先起核心或先开浏览器。窗口 SHALL 是壳自己的独立窗口（内嵌 WebView2 渲染核心 serve 的 web 客户端），MUST NOT 拉起外部浏览器进程，MUST NOT 出现地址栏或浏览器标签页。源码启动使用仓库根，发布启动使用程序目录中的清单及核心入口。资源解析 SHALL 独立于调用者当前目录。

预检 SHALL 在启动核心之前完成并在失败时给出可操作原因、MUST NOT 带着已知缺失继续启动：源码模式下 web 客户端构建产物（`web/dist/index.html`）不存在、Rust 核心缺失、仓库根不可定位——三类都必须点名缺什么、怎么补。发布模式须按程序清单检查，仅提示修复缺失的发布组件，不能回退到源码探测。

**启动失败的资源回收**：任一启动步骤失败（含 WebView2 初始化失败：运行时缺失、用户数据目录不可写等）SHALL 先停止壳自己启动的核心、释放壳的单实例锁，再给出可归因提示并以非零码退出。MUST NOT 留下一个占着固定端口、没有窗口的孤儿核心——那会让下一次启动显示「已有核心在运行」，把一个可修的环境问题伪装成壳坏了。

#### Scenario: 双击得到窗口

- **WHEN** 用户在已构建壳的环境里双击壳可执行文件
- **THEN** 壳启动核心子进程、等到 `core.ping` 通过后弹出窗口，窗口里显示 web 聊天界面（不是空白页、不是错误页、不是外部浏览器窗口）

#### Scenario: 缺 web 产物时拒绝启动并说明

- **WHEN** 源码模式下 `web/dist/index.html` 不存在，用户双击壳
- **THEN** 壳显示可操作提示（先构建 web 产物：`cd web && npm install && npm run build`）并以非零码退出，MUST NOT 弹出一个只会显示 503 文本的窗口

#### Scenario: 缺少原生核心时说明恢复方法

- **WHEN** 源码开发环境的本机 Rust 核心不存在
- **THEN** 壳提示构建核心并退出，不解析旧 SDK 或回退其他核心

#### Scenario: WebView2 初始化失败不留孤儿核心

- **WHEN** WebView2 运行时缺失（或用户数据目录不可写），核心已经起来、窗口初始化抛错
- **THEN** 壳先停掉核心、释放单实例锁，再显示可归因提示（「缺 WebView2 运行时」或目录与原因）并以非零码退出；此后再次启动不会报「已有核心在运行」，固定端口也没有被占用

### Requirement: 品牌程序图标（Windows 程序产物与壳）

**图标来源**：产品程序图标 SHALL 由产品自己的 identicon 算法生成（与 `web/src/avatars/identicon.ts` 同一套：FNV-1a 32 位哈希 → 位 0..14 决定 5×5 横向镜像网格的 15 个独立格 → `(hash >>> 0) % 3` 取档），种子 SHALL 是原样字符串 `'Alias Agent'`（不 trim、不改大小写）。该种子的 golden 值 SHALL 是：哈希 `0x4411BCF6`、颜色索引 `0`、网格 `.###.` / `.###.` / `##.##` / `.###.` / `##.##`。MUST NOT 使用外部美术资源，MUST NOT 另画一个与身份图案无关的图形。

**几何与颜色**：图标 SHALL 在 48×48 设计画布上定义，颜色与几何 SHALL 取自具名常量并与 `web/src/tokens.ts` 同值（由测试逐值比对）：深色圆角底取 `appIconBackground`（`#0F172A`，用户拍板的图标深色底，登记在 `web/src/tokens.ts` 并注明出处）、圆角取 `radii.panel`（48 画布上的 12）、网格内容区四周内缩取 `spacingScale[1]`（8）、填充色取 `avatarTints[hash % 3]`（本种子即 `avatarTints[0]` = 产品 accent）；生成器与集成点里 MUST NOT 出现裸 hex 或任意间距数字。圆角外 SHALL 透明（alpha=0），16px 缩放下 5×5 网格 SHALL 仍可辨。

**产物**：SHALL 入库 SVG 源、16/32/48/256 四档 PNG 与同一组尺寸的 `.ico`。`.ico` SHALL 使用 32bpp BMP 帧（含 AND 掩码），MUST NOT 依赖 PNG-in-ICO 的运行时支持（`System.Drawing.Icon`、Win32 资源编译器需能直接读取）。

**生成**：SHALL 由一个零依赖的仓库脚本生成（`scripts/generate_app_icon.mjs`，只用 Node 内置模块），可重复执行且结果确定：同一输入连跑两次，产物逐字节不变。MUST NOT 为此新增 npm / NuGet 依赖。

**壳集成**：csproj SHALL 用 `<ApplicationIcon>` 把品牌 ICO 作为 exe 的 Win32 图标，并把同一份 ICO 内嵌为程序集资源；托盘图标（`NotifyIcon.Icon`）与窗口图标（`MainForm.Icon`）SHALL 经同一个加载器读取该内嵌资源，MUST NOT 落到 `SystemIcons.Application` 或其它系统默认图标。内嵌资源缺失时加载器 SHALL 显式失败并点名资源名，MUST NOT 静默回退成系统默认图标。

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

#### Scenario: 壳 exe 的 ApplicationIcon 指向品牌 ICO

- **WHEN** 读壳的 csproj
- **THEN** `ApplicationIcon` 指向存在的品牌 ICO（相对 csproj 路径可解析），且同一文件被声明为内嵌资源；构建出的 exe 关联图标不是系统默认图

### Requirement: 壳的构建产物可核且与既有构建流程互不影响

壳 SHALL 由独立脚本构建出可直接双击的产物目录，并 SHALL 在构建后校验产物齐备（可执行文件与 WebView2 加载器都在）。构建 SHALL 失败即中止并给出可归因原因（依赖还原失败要区分成网络原因），MUST NOT 产出半份并宣称成功。开发构建 SHALL 复用独立壳脚本。`run.bat -BuildOnly`、壳构建脚本与自检 MUST NOT 隐式起窗。

#### Scenario: 构建产物可双击

- **WHEN** 用户运行壳构建脚本并成功
- **THEN** 产物目录里存在壳可执行文件与 WebView2 加载器，脚本打印「双击哪个文件」；双击该文件即可启动（不需要用户先装 .NET 桌面运行时）

#### Scenario: 构建失败不产出半份

- **WHEN** 依赖还原失败（例如离线）或产物校验缺失
- **THEN** 脚本以非零码中止并给出可归因原因（网络原因与代码原因分开），MUST NOT 让用户拿一个缺件目录去双击
