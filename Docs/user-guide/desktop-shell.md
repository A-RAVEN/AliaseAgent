# Windows 桌面壳（双击启动 / 托盘常驻）

> 对应 change：`windows-desktop-shell`。壳是**过渡层**：它只负责「固定地址 + 起停核心 +
> 托盘」。核心与 web 客户端不受它影响，不启动壳时「手工起核心 + 浏览器」的用法照旧。

## 这是什么

`AliasAgent.Desktop.exe` 把原来三步（开终端 → 起无头核心 → 开浏览器）收成**一次双击**：

1. 壳检查当前版本的程序文件，读取本环境的配置和端口；
2. **先建托盘图标**（冷启动期间你就看得见它在跑），再按版本清单启动核心；
3. 等 `core.ping` 通，然后在自己的窗口（WebView2）里加载
   `http://127.0.0.1:<port>/`。

关窗口 **≠** 退出：关窗只是隐藏到右下角通知区域（托盘），核心继续常驻；只有托盘菜单
的「退出」才真的停核心并结束进程。

壳的**程序图标**（exe 文件、窗口、任务栏与托盘，同一份**品牌图标**）是产品自己的图案：
与 web 标签页图标、Flutter 程序图标同一图案，由产品的身份图案算法按种子 `Alias Agent`
生成（不再是系统默认图标或 Flutter 默认 logo）。

## 日常使用和开发并行

日常使用时复制整个 Windows x64 版本目录，在其中双击 `AliasAgent.Desktop.exe`。可以移动整个目录。程序文件可设为只读，聊天和设置保存在用户目录。目标机需要 WebView2 Evergreen Runtime，Windows 自带的 SQLite 由核心直接加载。Python、浏览器工作进程所需的包、Codex CLI 和自配 MCP 服务按使用的功能另行准备。

| 启动方式 | 数据位置 | 默认端口 |
|---|---|---|
| 版本目录中的壳，默认 `daily` | `%USERPROFILE%\.aliasagent`，沿用历史记录 | 16705 |
| 仓库构建的壳，默认 `dev` | `%USERPROFILE%\.aliasagent-dev` | 16706 |
| `--selftest` | 每次新建专属临时目录，关闭后清理 | 为本次选取可用端口 |

开发和测试的默认文件工作区是各自数据目录下的 `workspace`。同一环境再次打开会激活已有窗口。可以同时启动日常版和开发版，分别打开配置、会话和工具记录。想在源码入口继续旧会话时，先退出日常版，再显式传入 `--profile daily`。

### 构建完整版本目录

带管理 CLI 的版本在桌面程序旁提供 `aliasagent.exe`。在版本目录打开 PowerShell，运行 `.\aliasagent.exe methods` 可离线列出方法。打开桌面应用后，运行 `.\aliasagent.exe call core.ping --empty` 核对日常核心身份，或用 `.\aliasagent.exe --profile dev call core.ping --empty` 连接开发版。也可以在其他目录使用可执行文件的完整路径。

在有 Flutter/Dart、.NET SDK、Node/npm、CMake、MSVC 和 vcpkg 的 Windows x64 构建机上，从仓库根运行以下命令。将 `VCPKG_ROOT` 指向已安装 x64 curl 和 zlib 的 vcpkg 目录。首次检出仓库后，将 Windows x64 版 ripgrep 的 `rg.exe` 放到 `tools/rg.exe`，构建脚本会把它复制进发布目录。本次实测的随包 Dart VM 为 3.11.5。构建脚本默认使用 Visual Studio 2026 的 CMake 生成器，使用其他已安装版本时可传 `-VisualStudioGenerator`。

```powershell
$version = '1.1.0'
./scripts/build_windows_release.ps1 -Version $version -OutputRoot ./build/release-candidates
$candidate = "./build/release-candidates/AliasAgent-$version-win-x64"
$manifestHash = (Get-FileHash -Algorithm SHA256 "$candidate/release-manifest.json").Hash
$cliHash = (Get-FileHash -Algorithm SHA256 "$candidate/aliasagent.exe").Hash
./scripts/test_windows_release.ps1 -ProgramRoot $candidate -RequireRust
```

将版本、源提交、构建时工作树状态和上面两个哈希保存在候选目录外的验收记录中。完成仓库外运行及真实群聊验收后，把同一候选目录完整复制到新的正式版本路径，用验收记录中的哈希校验最终副本。目录有变动时，重新验收新候选。在同一 PowerShell 会话中可这样校验：

```powershell
$release = "./build/windows-release/AliasAgent-$version-win-x64"
./scripts/test_windows_release.ps1 -ProgramRoot $release -ExpectedManifestSha256 $manifestHash -ExpectedCliSha256 $cliHash
```

版本已存在时选择新的版本号。升级时退出旧壳并从新目录启动。数据库需要迁移时，核心先在数据根的 `backups/v<旧版本>-*/aliasagent.db` 创建并校验快照。需要恢复时退出使用该环境的全部进程，把数据根里的 `aliasagent.db` 及同名 `-wal`、`-shm` 文件一起移到留存目录，再把快照复制为数据根的 `aliasagent.db`，使用支持该版本的程序打开。保留原有附件文件夹和配置；SQLite 快照只包含数据库。程序提示数据版本过高时，改用写入该库的新版打开。

### 构建独立的原生候选

阶段五候选需要显式传入 `-NativeRust`。默认发布仍沿用上一阶段的布局。原生构建需要 Windows x64 的 .NET SDK、MSVC、Rust 工具链和仓库的 `tools/rg.exe`。首次构建 Web 与 sidecar 还需要 Node/npm、CMake 和 vcpkg。原生路径跳过 Flutter、Dart SDK 和内核编译，使用 Rust 进程内的 SQLite。

```powershell
$version = '1.2.0-rc.1'
./scripts/build_windows_release.ps1 -NativeRust -Version $version -CargoTargetDirectory ./build/native-rust-target
$candidate = "./build/windows-native-candidates/AliasAgent-$version-win-x64"
./scripts/test_windows_release.ps1 -ProgramRoot $candidate -NativeRust
```

如果 Web 和 sidecar 没有变化，可向构建命令追加 `-ReuseAssetsFrom <已验版本目录>`。脚本先校验旧清单及全部文件，再复制 `web/dist/` 和 `native/` 并核对哈希。新清单的 `reusedManifestSha256` 记录来源。若只更新 sidecar 本体，可同时传入 `-SidecarDll ./sidecar/build/windows/Release/sidecar.dll`，清单会另记本地构建的 `sidecarOverrideSha256`。壳、宿主、业务进程与管理 CLI 都按当前源码构建。

原生清单声明 `nativeRust=true`。壳用 `core/aliasagent-core.exe` 启动同一构建的 `core/aliasagent-worker.exe --native-worker`，管理命令仍由根目录的 `aliasagent.exe` 提供。壳与检查脚本会拒绝混入的 Dart 运行时、快照或内核。发生假死时，壳按本次启动的作业与进程路径定位业务进程，保存 MiniDump 和诊断信息，跳过 VM service 采集。

目录检查只验证文件。切换默认发布前，需另存该候选的实际进程和依赖记录，用包内 CLI 校验同一数据根的身份、历史数据、聊天与回退，分别记录桌面及已配对 Android 的真实界面结果。缺少的验收项保持待验，继续使用上一版正式目录。

原生候选运行时，可在同一窗口的验收期间只读收集进程和依赖。将实际壳 PID 和端口传给以下脚本，输出文件需位于候选目录外且尚不存在。

```powershell
./scripts/read_windows_native_release.ps1 -ProgramRoot $candidate -ShellPid $shellPid -Port $port -OutputFile ./native-processes.json
```

记录包含进程树、壳与两个 Rust 进程的加载项、包内模块哈希和宿主监听归属。检查 `origin=external` 的模块是否由预期的外部运行时提供。记录仅代表采集时刻，无法证明更早已退出的进程及未加载的可选依赖。

## 源码构建的前置条件

| 什么时候要 | 要什么 | 缺了会怎样 |
|---|---|---|
| 构建壳 | .NET SDK（仓库根 `global.json` 钉住 `11.0.100`；用它构建 `net10.0-windows` 目标） | 构建脚本报「找不到 dotnet」并说明要装什么 |
| 构建壳（首次） | 网络（首次自包含发布要下载 net10 运行时包，上百 MB） | 脚本把失败归类成「网络 / 依赖源原因」，不是含糊的「构建失败」 |
| 运行壳 | WebView2 Evergreen 运行时（Windows 11 自带；本机实测 `pv=157.0.4341.60`） | 初始化失败 → **先停核心、放锁**，再弹「缺 WebView2 运行时」并退出 |
| 运行壳 | PATH 上的 dart（或用 `ALIASAGENT_DART` 指定；本机 `Get-Command dart` 指向 `E:\Flutter\flutter\bin\dart.bat`，壳会经 `cmd.exe /C` 启动它） | 预检失败并给出三种补法 |
| 运行壳 | `web/dist/index.html` | 预检失败，提示先 `cd web && npm install && npm run build` |

运行壳**不需要**另装 .NET 桌面运行时（自包含发布）。

## 怎么构建

从仓库根执行（脚本自己会切到仓库根，因为 dotnet 只从当前目录向上找 `global.json`）：

```powershell
powershell -NoProfile -File scripts\build_desktop_shell.ps1
```

脚本会：打印实际 SDK 版本并与 `global.json` 对照 → `dotnet publish`（Release / win-x64 /
自包含）→ 校验 `AliasAgent.Desktop.exe` 与 `WebView2Loader.dll` 都在 → 打印双击哪个文件。
任一关键步骤非零即中止（不产出半份）。

产物目录是 `shell/dist/`（已 gitignore，绝不入库）。双击这个文件启动：

```text
shell\dist\AliasAgent.Desktop.exe
```

## 怎么启动

双击即可。也可以带参数：

```text
AliasAgent.Desktop.exe [--profile daily|dev|test] [--data-root <测试父目录>] [--config <path>] [--port <n>] [--repo-root <path>] [--selftest]
```

| 参数 | 作用 |
|---|---|
| `--config <path>` | 指定配置文件（默认取当前环境的 `config.json`）。壳读它取端口，并把同一份显式传给核心 |
| `--port <n>` | 显式端口（1–65535）。**壳不接受 `--port 0`**：0 只用于核心侧调试/测试 |
| `--profile <name>` | 指定 daily、dev 或 test。每个环境的默认路径和端口见上表 |
| `--data-root <path>` | 指定 test 模式的临时父目录，每次启动创建并清理自己的子目录 |
| `--repo-root <path>` | 源码壳可显式指定仓库根。发布壳从自身目录读取版本清单 |
| `--selftest` | 无窗口自检（见下） |

## 双击后看到什么

1. **通知区域先出现托盘图标**，提示「AliasAgent 正在启动核心」，右键菜单此时只有「退出」；
2. 冷却期（首次 `dart run` 要编译内核，实测见 change 报告的冷启动读数）里窗口还没出现，
   但你能看到托盘图标 —— 不会「双击了像没反应」；
3. `core.ping` 通之后窗口弹出（首次即最大化），里面是 web 聊天界面。

## 托盘怎么用

- **关窗口**：窗口消失、托盘图标还在、核心继续跑（此时访问固定端口仍返回 200）。
  第一次关窗会弹一次气泡说明「仍在后台运行」。
- **双击托盘图标**：窗口回来并获得焦点（不用重新起核心）。
- **右键托盘菜单**：
  - 「打开窗口」——同双击；
  - 「退出」——真正退出（见下）；
  - 「重启核心」——**只在核心崩溃后出现**（不自动重启，避免把崩溃原因掩盖成反复闪烁）。
    重启**失败**（端口仍被占 / 核心仍起不来 / 就绪前退出等）时壳**不会退出**：窗口显示
    「重启核心失败」错误页、托盘弹气泡、日志点名原因与日志路径，菜单里的「重启核心」仍然
    可用，修好原因后可以直接再点一次。

## 怎么真退出

托盘菜单点「退出」：壳先经 `core.shutdown` 礼停核心（上限 5000 毫秒），超时才终止核心
进程树；随后隐藏并释放托盘图标，进程以 0 退出。

极端异常（礼停与杀树**都**失败）时会先弹托盘气泡点名 pid 与「未能终止核心」，再释放图标退出
——这是异常兜底，不是正常路径。细节看日志
`%USERPROFILE%\.aliasagent\logs\desktop-shell.log`。

## 固定端口怎么改

端口按优先级决定：**`--port` > 配置 `core.port` > 当前环境默认值（日常 `16705`、开发 `16706`）**。

```jsonc
// %USERPROFILE%\.aliasagent\config.json
{ "version": 1, "core": { "port": 9000 }, ... }
```

- 改 `core.port` 要重启壳（壳启动时读一次）。
- 配置项非法（字符串、0、负数、大于 65535）→ **回落默认值并留一行日志**，不拒绝启动。
- 先用 CLI 启动开发核心，再打开同一仓库的开发版时，窗口会显示「AliasAgent · 已连接独立核心」。这时从托盘点「退出」只关闭桌面程序，CLI 和移动端可继续使用原来的核心。
- 如果占用端口的服务无法通过身份校验，启动提示会显示冲突端口。可检查正在运行的程序，或用 `core.port`、`--port` 指定端口。
- 低端口（`<1024`）：**只是容易与系统服务相撞、不推荐**。Windows 没有 Unix 式特权端口，
  非提权绑定低端口是可行的（不需要「管理员权限」）。
- 同一台机器多用户 / 多登录会话同时用：回环端口是**机器级**资源，壳的单实例互斥体只管
  当前登录会话；第二个会话会得到可归因的「端口被占」，其中一个要改 `core.port`。

## `--selftest`：无窗口自检

```powershell
shell\dist\AliasAgent.Desktop.exe --selftest
```

它验的是「起核心 → 就绪 → 静态页 → 停机 → 锁释放」整条链路，**不开窗、不建托盘图标**，
并且能与「你此刻正开着壳」并存：

- 不取壳的单实例互斥体（分流发生在取互斥体之前）；
- 用临时 `--config`、临时 `USERPROFILE`、临时 `--lock`，自检日志也写临时目录；
- 端口是**当场取的空闲端口**（绑 0 → 立刻释放 → 显式传给核心）。

每步打印 `[SELFTEST] <步骤> <结果>`，任一步失败就打印原因并以非零码退出。
**端口竞态**：从「释放端口」到「核心 bind」之间理论上可能被抢（TOCTOU），被抢时会得到
可归因的绑定失败——自检因此不是「保证成功」，也**不做换端口重试**（那会把真实占用掩盖成偶发）。

自检通过**不等于**窗口与托盘外观正确：外观只由视觉验收判定。

## 出错时会看到什么

| 现象 | 原因 | 怎么办 |
|---|---|---|
| 对话框「启动失败：找不到仓库根」 | 从可执行文件目录向上找不到 `pubspec.yaml` + `bin/alias_agent_core.dart` | 用 `--repo-root <仓库根>` 指定 |
| 对话框「启动失败：环境不满足」+ 缺 web 产物 | `web/dist/index.html` 不存在 | `cd web && npm install && npm run build` |
| 对话框「启动失败：环境不满足」+ dart 不可解析 | `ALIASAGENT_DART` 没设、PATH 上也没有 dart | 装 Flutter SDK / 把 dart 放进 PATH / 用 `ALIASAGENT_DART` 指定 |
| 对话框「启动失败：核心在就绪前退出」 | 常见：已有核心在运行（单实例锁被占）、端口被占、配置损坏 | 对话框里有退出码、最后一行输出、日志路径；按提示处理后重试 |
| 对话框「启动失败：核心没有就绪」 | 核心活着但在 30000 毫秒内没回 `core.ping` | 看 `desktop-shell.log`；半死的核心会被停掉，不留占端口的进程 |
| 对话框「停 WebView2 初始化失败：缺 WebView2 运行时…」 | Windows 缺 Evergreen 运行时 | 装 WebView2 Evergreen 版；壳已经先停核心并放锁，不会留下孤儿核心 |
| 对话框「初始化 WebView2 失败：用户数据目录不可用（…）」 | `%LOCALAPPDATA%\AliasAgent\WebView2` 不可写 | 修权限或换目录后重试 |
| 窗口里「界面加载失败」错误页 | 导航失败（核心刚重启、web 产物不完整等） | 从托盘关掉窗口再打开可重试（会重新导航） |
| 气泡「AliasAgent 核心已退出」+ 菜单「重启核心」 | 核心非预期退出 | 看日志与退出码，点「重启核心」重试 |
| 气泡「AliasAgent 重启核心失败」+ 窗口「重启核心失败」错误页 | 重启时核心仍起不来（端口仍被占 / 配置仍损坏 / 就绪前退出） | 壳保持运行、菜单仍有「重启核心」；按错误页与日志修好原因后再点，或点「退出」 |
| 气泡「检测到核心无响应，已抓现场并重启」 | 核心**进程还活着但事件循环不工作了**（假死）。壳用两路信号（`core.ping` + 心跳文件）判定，先抓证据再自动重启 | 不需要操作。现场在 `~/.aliasagent/logs/incidents/<时间戳>/`；细节见 [常见现象与排查](troubleshooting.md) 的「核心假死 / 无响应」 |
| 气泡「检测到核心无响应，已抓现场（自动重启已关闭）」 | `core.health.auto_restart=false` | 右键托盘菜单点「重启核心」 |
| 气泡「再次检测到核心无响应，已抓现场（冷却窗内不自动重启）」 | 距上次自动重启不足 `core.health.auto_restart_cooldown_ms`（默认 10 分钟），壳故意不再自动重启（防重启循环掩盖原因） | 右键托盘菜单点「重启核心」 |
| 气泡「检测到核心无响应，已抓现场，但自动重启失败」 | 假死恢复时核心没能重新就绪（端口被占 / 配置损坏等） | 按提示点「重启核心」重试或「退出」；证据包已落盘 |
| 日志里一行「排水丢弃计数：本次丢 N 行」 | 核心输出太快、写日志跟不上，壳的排水链路按「丢最旧」降级（日志可能缺行） | 不影响核心运行（专用线程 + 有界队列）；若频繁出现说明磁盘很慢 |
| 日志里一行「WebView2 渲染进程失败（kind=…）」 | 浏览器渲染进程崩了，壳已自动重载页面 | 重载失败时窗口会显示「界面渲染进程失败」错误页（含日志路径） |
| 双击后直接退出、无窗口 | 已有另一个壳实例在跑（第二次双击会把「打开窗口」转给它） | 去托盘找已有窗口；这是单实例行为，不是失败 |

## 核心健康监控（假死探测与自动恢复）

壳在核心就绪后启动一个监控循环，**只读两路信号**（都是轻量操作，不干扰正常请求）：

1. 每 `core.health.ping_interval_ms`（默认 5 秒）发一次 WS `core.ping`，单次超时 `core.health.ping_timeout_ms`（默认 3 秒）；
2. 读 `~/.aliasagent/core.heartbeat` 的修改时间（核心每 `core.health.heartbeat_interval_ms` 默认 5 秒写一次；停更阈值 = 3 × 周期）。

**两路同时异常**才判假死（单路异常只记日志），最坏约 24 秒发现。判定后：

- **先抓证据**（VM service 栈 / MiniDump / 壳侧快照 → `~/.aliasagent/logs/incidents/<时间戳>/`），
- 再礼停旧核心（超时则终止进程树）、重新启动、等就绪、窗口重新加载，
- 托盘气泡告知；`core.health.auto_restart=false` 或冷却窗内则只抓证据 + 提示（转手动重启）。

核心进程退出后，壳会显示错误原因，等待用户点击「重启核心」。在开发版中，再次启动桌面快捷方式也会触发重试。

## 两把锁的区别

- **壳的单实例互斥体**（`Local\AliasAgent.Desktop.SingleInstance`）只管**壳**：挡双开壳、
  把第二次双击转成「打开窗口」。作用域是当前登录会话。
- **核心的单实例锁文件**（`~/.aliasagent/core.lock`）只管**核心**：挡双开核心。
  开发版可以连接同一数据目录、配置与网页目录中的独立开发核心。壳自行启动的核心由托盘「退出」一并关闭。如果核心意外退出，重新启动开发版快捷方式或点击托盘「重启核心」均可重试。

## 已知限制

- **已知端口 + 无鉴权**：核心只绑 `127.0.0.1` 且**没有鉴权**。端口从「随机」变成「已知」后，
  本机恶意网页更容易命中它；而且 `core.shutdown` 允许**任何本机进程（含本机网页）关停核心**。
  这是本 change 明确接受并披露的取舍（要鉴权得另立 change）。
- **关窗是后台常驻**：关窗后进程还在、核心还在。要真退请用托盘「退出」，否则会出现
  「以为退了其实还在跑」的困惑（第一次关窗的气泡就是为这个）。
- **多用户同机撞端口**：同一台机器多个登录会话各自起壳时，`Local\` 互斥体互不冲突，但都会去
  绑同一个默认端口 → 第二个得到「端口被占」。给其中一个改 `core.port`。
- **没有日志轮转**：`desktop-shell.log` 只追加不轮转（体积会增长）。
- **不接管手工启动的核心**：壳发现核心锁被占就报错退出，不会「探测到就开窗」。
- **窗口位置不落盘**：本次运行内记住窗口状态，重开壳回到默认（最大化）。

## 回滚

不启动壳即回到现状；要彻底删掉这个 change 的痕迹：

1. 删除 `shell/` 目录与 `scripts/build_desktop_shell.ps1`；
2. 删除 `.gitignore` 里 `shell/dist/`、`shell/**/bin/`、`shell/**/obj/` 三行；
3. **必须同时删除 `test/unit/desktop_shell_docs_test.dart`**（或与壳一起保留）：这条守卫要读
   `shell/AliasAgent.Desktop/DesktopOptions.cs` 里的 `DefaultCorePort`，只删 `shell/` 会让它
   因为读不到 C# 常量而长期红——不许只删一边让它红着。
4. 配置里的 `core` 块可以留着（旧版本保存一次配置会丢掉它，与 `profile` 块同一类降级边界）。

核心侧不受影响：`core.shutdown` 是新增方法，不调用就无影响；`core.port` 是新增可缺省块。

## 测试

```powershell
# 壳的纯逻辑（xunit；从仓库根跑，读仓库根 global.json 钉的 SDK）
dotnet test shell/AliasAgent.Desktop.sln

# 无窗口自检（起核心 → 就绪 → 静态页 → 停机 → 锁释放；不开窗、不建托盘）
shell\dist\AliasAgent.Desktop.exe --selftest

# 冒烟（单独跑；不进 run_all.sh 聚合链，因为那条链的 04/05 会起窗）
bash test/smoke/06_desktop_shell.sh
```

窗口与托盘的外观**不能**自动测：那部分由视觉验收（本 change 的任务 6.2，需用户当场许可开窗）
判定。策略类（关窗策略 / 菜单模型 / 状态机 / WebView2 失败映射）都有 xunit 用例。
