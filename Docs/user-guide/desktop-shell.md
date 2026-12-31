# Windows 桌面壳（双击启动 / 托盘常驻）

> Windows 桌面壳负责启动、监控和关闭 Rust 核心，在 WebView2 窗口中显示聊天界面。

## 这是什么

`AliasAgent.Desktop.exe` 把原来三步（开终端 → 起无头核心 → 开浏览器）收成**一次双击**：

1. 壳检查当前版本的程序文件，读取本环境的配置和端口；
2. **先建托盘图标**（冷启动期间你就看得见它在跑），再按版本清单启动核心；
3. 等 `core.ping` 通，然后在自己的窗口（WebView2）里加载
   `http://127.0.0.1:<port>/`。

关窗会隐藏到右下角通知区域（托盘），核心继续常驻。要停止核心和桌面程序，请从托盘菜单选择「退出」。
新版桌面壳也会识别本机 CLI 对本次启动的核心发出的 `core.shutdown` 请求。核心接受请求并正常退出后，桌面壳随之退出。旧版 1.7.0 请使用托盘退出，以免误报核心异常。

Windows 开始菜单里，**AliasAgent 正式版**使用深色底和蓝色图案，**AliasAgent 开发版**使用亮绿底和深色图案。两个图标都由同一份 `Alias Agent` 像素图案生成。网页标签继续使用蓝色图标。

窗口和托盘按实际使用的数据环境显示。日常环境显示“AliasAgent”，开发环境显示“AliasAgent 开发版”，测试环境显示“AliasAgent 测试版”。例如，用新版开发壳显式传入 `--profile daily` 时，窗口会切换到蓝色图标。更换开发壳后，从托盘选择“退出”再启动，已经运行的窗口才会换上新图标。

## 日常使用和开发并行

日常使用时复制整个 Windows x64 版本目录，在其中双击 `AliasAgent.Desktop.exe`。可以移动整个目录。程序文件可设为只读，聊天和设置保存在用户目录。目标机需要 WebView2 Evergreen Runtime，Rust 核心已内置 SQLite。Python、浏览器工作进程所需的包、Codex CLI 和自配 MCP 服务按使用的功能另行准备。

| 启动方式 | 数据位置 | 默认端口 |
|---|---|---|
| 版本目录中的壳，默认 `daily` | `%USERPROFILE%\.aliasagent`，沿用历史记录 | 16705 |
| 仓库构建的壳，默认 `dev` | `%USERPROFILE%\.aliasagent-dev` | 16706 |
| `--selftest` | 每次新建专属临时目录，关闭后清理 | 为本次选取可用端口 |

开发和测试的默认文件工作区是各自数据目录下的 `workspace`。同一环境再次打开会激活已有窗口。可以同时启动日常版和开发版，分别打开配置、会话和工具记录。想在源码入口继续旧会话时，先退出日常版，再显式传入 `--profile daily`。

### 构建完整版本目录

Windows 发布目录在桌面程序旁提供 `aliasagent.exe`。在版本目录打开 PowerShell，运行 `.\aliasagent.exe methods` 可离线列出方法。打开桌面应用后，运行 `.\aliasagent.exe call core.ping --empty` 核对日常核心身份，或用 `.\aliasagent.exe --profile dev call core.ping --empty` 连接开发版。也可以在其他目录使用可执行文件的完整路径。

在 Windows x64 构建机上准备 Rust MSVC 工具链、.NET SDK、Node/npm、CMake、MSVC 和 vcpkg。将 `VCPKG_ROOT` 指向已安装 x64 `curl[schannel]` 和 `zlib` 的 vcpkg 目录，将 Windows x64 版 ripgrep 放到 `tools/rg.exe`。默认使用 Visual Studio 2026 的 CMake 生成器，可用 `-VisualStudioGenerator` 指定其他已安装版本。

```powershell
$version = '1.6.0-rc.6'  # 示例，替换为本次发布的新版本号
./scripts/build_windows_release.ps1 -Version $version -OutputRoot ./build/release-candidates
$candidate = "./build/release-candidates/AliasAgent-$version-win-x64"
$manifestHash = (Get-FileHash -Algorithm SHA256 "$candidate/release-manifest.json").Hash
$cliHash = (Get-FileHash -Algorithm SHA256 "$candidate/aliasagent.exe").Hash
./scripts/test_windows_release.ps1 -ProgramRoot $candidate
```

将版本、源提交、构建时工作树状态和上面两个哈希保存在候选目录外的验收记录中。完成仓库外运行及真实群聊验收后，把同一候选目录完整复制到新的正式版本路径，用验收记录中的哈希校验最终副本。目录有变动时，重新验收新候选。在同一 PowerShell 会话中可这样校验：

```powershell
$release = "./build/windows-release/AliasAgent-$version-win-x64"
./scripts/test_windows_release.ps1 -ProgramRoot $release -ExpectedManifestSha256 $manifestHash -ExpectedCliSha256 $cliHash
```

需要把已通过校验的发布目录打成分发压缩包时，运行独立归档脚本（输出目录必须位于版本目录之外；目标文件已存在时默认拒绝覆盖，需显式传 `-Force`）：

```powershell
./scripts/package_windows_release_zip.ps1 -ProgramRoot $release -OutputDirectory ./build/release-packages -VerifyRoundTrip
```

脚本先运行 `scripts/test_windows_release.ps1` 门禁，再原子产出保留顶层 `AliasAgent-<version>-win-x64/` 正斜杠路径的 `AliasAgent-<version>-win-x64.zip`、UTF-8 无 BOM 的 `.zip.sha256` 与 `-hashes.json`（含 `zipSha256`、`manifestSha256`、`cliSha256`、`fileCount`）；启用 `-VerifyRoundTrip` 时会在临时目录解压并复用 `test_windows_release.ps1 -ExpectedManifestSha256 ... -ExpectedCliSha256 ...` 复核，全程不修改源发布目录。

### 本机正式版原地安装与升级

本机正式版统一安装到固定目录 `%LOCALAPPDATA%\Programs\AliasAgent\app\`（`app\AliasAgent.Desktop.exe` 与 `app\aliasagent.exe` 路径永久不变），由 `scripts/install_windows_release.ps1` 完成安全升级与清理：

```powershell
./scripts/install_windows_release.ps1 `
  -SourceRoot "./build/windows-release/AliasAgent-$version-win-x64" `
  -ExpectedManifestSha256 $manifestHash `
  -ExpectedCliSha256 $cliHash `
  -StopRunning -UpdateUserPath -PruneBuildOutputs -PruneBackupsKeep 2
```

脚本会在动程序目录前自动备份 `%USERPROFILE%\.aliasagent\aliasagent.db` 和 `config.json`，先复制到 `app.staging` 完成包校验与独立 `--selftest` 后再原子替换 `app\`（失败自动还原 `app.old`）；替换成功后清理旧版带版本号目录、同步更新开始菜单与任务栏正式版快捷方式并维护用户 `PATH`。日常数据与开发版（`shell\dist`、`%USERPROFILE%\.aliasagent-dev`、端口 `16706`）不受影响。可使用 `-WhatIf` 先预览改动清单。

#### GitHub Actions 手动草稿发布

仓库提供仅支持手动触发的 `.github/workflows/windows-release.yml`（`Windows Release`，不开启 `push` / `tag` 自动发布）：

1. 将已审代码推送到 GitHub 后，在仓库 **Actions → Windows Release → Run workflow** 填入 semver `version`（例如 `1.8.3`），保持默认的 `draft: true`（草稿）与 `prerelease: false`；
2. 工作流在 `windows-latest`（`pwsh`）依次准备 `global.json` .NET、Node 22、Rust、vcpkg（`curl[schannel]:x64-windows` 与 `zlib:x64-windows`）及固定 SHA-256 校验的 `tools/rg.exe`，随后串联 `scripts/build_windows_release.ps1`、同步等待的 `AliasAgent.Desktop.exe --selftest`、`aliasagent.exe --help`、`scripts/package_windows_release_zip.ps1 -VerifyRoundTrip` 与 `gh release create`，把三件归档产物上传为 Release 草稿；
3. **草稿发布核对项**：下载草稿中的三件产物，核对 `.zip.sha256` 与 `-hashes.json` 中的 `zipSha256`、`manifestSha256`、`cliSha256`，解压后运行 `scripts/test_windows_release.ps1 -ProgramRoot <解压目录> -ExpectedManifestSha256 <manifestSha256> -ExpectedCliSha256 <cliSha256>` 并完成独立验收，确认无误后再手动对外发布草稿。
4. **本机与云端验证边界**：在本机可运行 `scripts/test_windows_release_packaging.ps1` 验证工作流 YAML 安全/前置契约以及对已校验只读发布目录的端到端 ZIP 归档与往返复核；GitHub 云端 runner 实际构建执行依赖推送远端后手动触发 `workflow_dispatch`，本机测试不替代云端首跑验证。

版本已存在时选择新的版本号。升级时退出旧壳并从新目录启动。数据库需要迁移时，核心先在数据根的 `backups/v<旧版本>-*/aliasagent.db` 创建并校验快照。需要恢复时退出使用该环境的全部进程，把数据根里的 `aliasagent.db` 及同名 `-wal`、`-shm` 文件一起移到留存目录，再把快照复制为数据根的 `aliasagent.db`，使用支持该版本的程序打开。保留原有附件文件夹和配置；SQLite 快照只包含数据库。程序提示数据版本过高时，改用写入该库的新版打开。

如果 Web 和 sidecar 没有变化，可向构建命令追加 `-ReuseAssetsFrom <已验版本目录>`。脚本先校验旧清单及全部文件，再复制 `web/dist/` 和 `native/` 并核对哈希。新清单的 `reusedManifestSha256` 记录来源。若只更新 sidecar 本体，可同时传入 `-SidecarDll ./sidecar/build/windows/Release/sidecar.dll`，清单会另记本地构建的 `sidecarOverrideSha256`。壳、宿主、业务进程与管理 CLI 都按当前源码构建。

清单声明 `nativeRust=true`。壳启动 `core/aliasagent-core.exe`，宿主通过 `--worker <路径> --worker-arg=--native-worker` 启动同一构建的 `core/aliasagent-worker.exe`。发布包从 `native/` 加载 `sidecar.dll` 及其依赖。根目录的 `aliasagent.exe` 是管理 CLI。壳和检查脚本会拒绝不匹配的清单或额外文件。

目录检查只验证文件。正式发布前，需另存该候选的实际进程和依赖记录，用包内 CLI 校验同一数据根的身份、历史数据、聊天与回退，分别记录桌面及已配对 Android 的真实界面结果。缺少的验收项保持待验，继续使用上一版正式目录。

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
| 开发核心与工具 | Rust MSVC、Node/npm、CMake、MSVC 和 vcpkg | 缺少开发构建产物时，用下方构建命令补齐 |
| 运行壳 | `web/dist/index.html` | 预检失败，提示先 `cd web && npm install && npm run build` |

运行发布壳**不需要**另装 .NET 桌面运行时（自包含发布）。

## 启动或构建开发版

请准备 PowerShell 7.3 或更新版本、上述构建依赖和 `tools/rg.exe`。在仓库根运行 `.\run.bat` 即可构建并启动开发版。只构建时运行以下命令。

```powershell
pwsh -File scripts/start_development.ps1 -BuildOnly
```

开发壳位于 `shell/dist/AliasAgent.Desktop.exe`。它使用 `rust/core-host/target/debug/aliasagent-core.exe` 作为宿主和带 `--native-worker` 参数的业务进程。`scripts/aliasagent.cmd` 调用同目录下的 `aliasagent.exe`。开发版的 `build/dev-native/current.txt` 指向同步好的 DLL 目录，单独更新工具库可运行 `./scripts/rebuild_sidecar.ps1`。请不要从发布目录手工复制 DLL 覆盖开发版。

## 怎么启动

双击即可。也可以带参数：

```text
AliasAgent.Desktop.exe [--profile daily|dev|test] [--data-root <测试父目录>] [--config <path>] [--port <n>] [--repo-root <path>] [--selftest] [--background] [--exit-stdin]
```

| 参数 | 作用 |
|---|---|
| `--config <path>` | 指定配置文件（默认取当前环境的 `config.json`）。壳读它取端口，并把同一份显式传给核心 |
| `--port <n>` | 显式端口（1–65535）。**壳不接受 `--port 0`**：0 只用于核心侧调试/测试 |
| `--profile <name>` | 指定 daily、dev 或 test。每个环境的默认路径和端口见上表 |
| `--data-root <path>` | 指定 test 模式的临时父目录，每次启动创建并清理自己的子目录 |
| `--repo-root <path>` | 源码壳可显式指定仓库根。发布壳从自身目录读取版本清单 |
| `--selftest` | 无窗口自检（见下）；与 `--background` 互斥 |
| `--background` | 后台托盘模式：仅创建托盘图标并静默启动核心，不弹出主窗口、不抢焦点、延迟初始化 WebView2；首次就绪后在右下角弹一次轻量气泡提示；失败时同样不弹阻塞模态对话框（仅写日志、`desktop.alert` 并回收退出）。重复以 `--background` 启动同环境第二实例时直接静默退出 `0`，不把已有窗口唤起；双击托盘图标、正常无 `--background` 再次启动或点击委托提示气泡时再按需创建并打开窗口。 |
| `--exit-stdin` | 仅限显式指定 `--profile dev` 或 `--profile test` 的验收（可与 `--background` 组合）。启动方重定向标准输入并写入一行 `exit <壳 PID>`，走托盘退出流程。启动失败直接报告原因并非零退出，不等待人工关闭对话框。 |

### 调用方接收异常通知

启动时就持续读取桌面壳的 UTF-8 标准错误流。壳在显示启动失败对话框、错误或警告气泡前，先写出并刷新一行 `desktop.alert` JSON。按事件的 `pid` 和 `profile` 关联本次启动，按 `phase` 区分预检、启动和运行期。`pause` 为真时立即暂停手头工作，记录中断点，优先修复 `detail` 描述的问题。按原触发条件验证通过后，调用方应立即从中断点继续原任务，无需用户再次确认。预检阶段可能尚无数据目录、日志路径和核心启动标识。普通的最小化到托盘提示不会触发故障通知。

PowerShell 调用方可复用 `scripts/desktop_alerts.ps1`。点载脚本后用 `[AliasAgent.DesktopMonitor]::new($start)` 创建监视器，传入原来的 `ProcessStartInfo`。监视器从启动时就转发标准错误，用 `$monitor.Shell` 访问进程，在下一次操作前调用 `$monitor.Check()`，遇到异常会抛出首条通知。清理和保存证据仍应在 finally 块执行。历史版本未提供此事件。

### 隔离构建桌面壳

使用独立构建目录时，将程序根放在仓库的 `build` 下，准备仓库标记和调试核心。调用 `scripts/build_desktop_shell.ps1 -ProgramRoot <程序根> -WebBuild <本次 Web 构建目录>`，构建脚本自动同步已选版本的原生组件和依赖，校验哈希并把 Web 产物复制到程序根内。已有链接只有在明确指向指定输入时才会被替换。正式包通过发布清单校验自身文件，独立于开发目录。可用 `scripts/test_desktop_assets.ps1 -CoreBuild <核心目录> -WebBuild <Web 目录>` 回归缺少原生组件和 Web 目录越界的组合条件。

## 双击后看到什么

1. **通知区域先出现托盘图标**，提示「AliasAgent 正在启动核心」，右键菜单此时只有「退出」；
2. 等待 Rust 宿主与业务进程就绪时，托盘图标保持可见。
3. `core.ping` 通之后窗口弹出（首次即最大化），里面是 web 聊天界面。

## 托盘怎么用

- **关窗口**：窗口消失、托盘图标还在、核心继续跑（此时访问固定端口仍返回 200）。
  第一次关窗会弹一次气泡说明「仍在后台运行」。
- **外部委托右下角托盘提示**：应用外独立调用者（`@caller`）通过 `dev-group` / `participant delegate` 派发或结算委托时，核心仅向本机桌面推送无正文的瞬态 `delegation.notice`（不含正文、工具细节与凭据，不落 `messages` 表）。桌面壳在主窗口未处于前台焦点时，在右下角弹出托盘气泡（「收到外部委托」「外部委托已完成」「外部委托未完成」等；业务委托失败不触发 `desktop.alert`），**点击气泡即可直接打开主窗口并切换到对应群**。
- **群对话与正式任务完成右下角托盘提示**：任意群聊一轮对话产生新公开回复、本轮失败需关注或正式 `group_work` 任务标记完成时，若主窗口缩在托盘、处于后台或前台正在查看**其他群**，右下角会弹出简洁托盘气泡（「群对话已完成」「群任务需要关注」「群任务已完成」），点击即可直接打开并切换到该群；若前台正停留在同一群则自动免打扰，且与 `@caller` 外部委托提示严格去重（不重复弹两条，也不触发 `desktop.alert`）。
- **双击托盘图标**：窗口回来并获得焦点（后台模式首次打开时按需初始化 WebView2；不用重新起核心）。
- **右键托盘菜单**：
  - 「打开窗口」——同双击；
  - 「退出」——真正退出（见下）；
  - 「重启核心」——核心意外退出或假死后需要手动恢复时可用。
    重启**失败**（端口仍被占 / 核心仍起不来 / 就绪前退出等）时壳**不会退出**：窗口显示
    「重启核心失败」错误页、托盘弹气泡、日志点名原因与日志路径，菜单里的「重启核心」仍然
    可用，修好原因后可以直接再点一次。

## 手机连接不稳定时

从「连接手机」查看入口。恢复期间暂时不能生成邀请，原地址通过复核后可继续使用。展开「最近一次连接异常」可查看耗时和重启次数。临时地址变更时，使用旧地址的手机需要重新扫码。有预留域名时可在入口管理中设置。详见[移动访问诊断](agent-management-cli.md#管理移动访问)。

需要回退时，先保留数据根中 `logs/mobile-tunnel.jsonl` 及其轮转文件，正常退出当前程序。先核对上一版是否支持当前数据库版本。兼容时才直接打开原环境。若已升级到不兼容的数据库版本，先保留当前数据，按上文的快照恢复步骤使用配套旧版核对会话、群主、成员、地址和设备名单。快照不包含升级后的新写入。若没有匹配的快照，请保留现状并使用支持当前库的新版。不要删除设备记录来排查短暂断线。

## 怎么真退出

从托盘菜单点「退出」，壳通知自己启动的核心停止，等待最多 5 秒。超时时先保存进程、端口、锁和转储证据到 `%TEMP%\AliasAgent-shutdown-<随机串>\`，再终止进程树。若终止也失败，托盘会提示进程号。日常版日志见 `%USERPROFILE%\.aliasagent\logs\desktop-shell.log`。

新版壳会核对本次启动的正常关停信号及退出码。CLI 调用 `core.shutdown` 后收到匹配信号且退出码为零，壳就会正常退出。旧版 1.7.0 请从托盘退出。启动方也可在启动时指定 `--exit-stdin`，之后通过标准输入通知壳退出。

## 固定端口怎么改

端口按优先级决定：**`--port` > 配置 `core.port` > 当前环境默认值（日常 `16705`、开发 `16706`）**。

```jsonc
// %USERPROFILE%\.aliasagent\config.json
{ "version": 1, "core": { "port": 9000 }, ... }
```

- 改 `core.port` 要重启壳（壳启动时读一次）。
- 配置项非法（字符串、0、负数、大于 65535）→ **回落默认值并留一行日志**，不拒绝启动。
- 先用 `pwsh -File scripts/start_development.ps1 -Headless` 启动独立开发核心，再打开同一仓库的开发版时，窗口会显示「AliasAgent · 已连接独立核心」。这时从托盘点「退出」只关闭桌面程序，CLI 和移动端可继续使用原来的核心。
- 如果占用端口的服务无法通过身份校验，启动提示会显示冲突端口。可检查正在运行的程序，或用 `core.port`、`--port` 指定端口。
- 低端口（`<1024`）：**只是容易与系统服务相撞、不推荐**。Windows 没有 Unix 式特权端口，
  非提权绑定低端口是可行的（不需要「管理员权限」）。
- 同一台机器多用户 / 多登录会话同时用：回环端口是**机器级**资源，壳的单实例互斥体只管
  当前登录会话；第二个会话会得到可归因的「端口被占」，其中一个要改 `core.port`。

## `--selftest`：无窗口自检

```powershell
shell\dist\AliasAgent.Desktop.exe --selftest
```

自检使用临时环境与当场选取的空闲端口。它启动核心、检查就绪与静态页面、停止核心，再次启动以验证锁已释放。整个过程不开窗、不建托盘。自检也会启动实际核心，请在其他实例退出后运行。

每步打印 `[SELFTEST] <步骤> <结果>`，任一步失败就打印原因并以非零码退出。
**端口竞态**：从「释放端口」到「核心 bind」之间理论上可能被抢（TOCTOU），被抢时会得到
可归因的绑定失败——自检因此不是「保证成功」，也**不做换端口重试**（那会把真实占用掩盖成偶发）。

自检通过**不等于**窗口与托盘外观正确：外观只由视觉验收判定。

## 出错时会看到什么

| 现象 | 原因 | 怎么办 |
|---|---|---|
| 源码壳提示找不到仓库根 | 可执行文件不在完整源码树内 | 确认 `rust/core-host/Cargo.toml` 和 `web/package.json` 等文件齐全，或用 `--repo-root <仓库根>` 指定 |
| 对话框「启动失败：环境不满足」+ 缺 web 产物 | `web/dist/index.html` 不存在 | `cd web && npm install && npm run build` |
| 缺少 Rust 核心或 sidecar | 开发版尚未构建，或发布目录不完整 | 开发版执行 `pwsh -File scripts/start_development.ps1 -BuildOnly`。发布版恢复整份已校验的版本目录 |
| 对话框「启动失败：核心在就绪前退出」 | 常见：已有核心在运行（单实例锁被占）、端口被占、配置损坏 | 对话框里有退出码、最后一行输出、日志路径；按提示处理后重试 |
| 对话框「启动失败：核心没有就绪」 | 核心活着但在 30000 毫秒内没回 `core.ping` | 看 `desktop-shell.log`；半死的核心会被停掉，不留占端口的进程 |
| 对话框「停 WebView2 初始化失败：缺 WebView2 运行时…」 | Windows 缺 Evergreen 运行时 | 装 WebView2 Evergreen 版；壳已经先停核心并放锁，不会留下孤儿核心 |
| 对话框「初始化 WebView2 失败：用户数据目录不可用（…）」 | `%LOCALAPPDATA%\AliasAgent\WebView2` 不可写 | 修权限或换目录后重试 |
| 窗口里「界面加载失败」错误页 | 导航失败（核心刚重启、web 产物不完整等） | 从托盘关掉窗口再打开可重试（会重新导航） |
| 气泡「AliasAgent 核心已退出」+ 菜单「重启核心」 | 核心非预期退出 | 看日志与退出码，点「重启核心」重试 |
| 气泡「AliasAgent 重启核心失败」+ 窗口「重启核心失败」错误页 | 重启时核心仍起不来（端口仍被占 / 配置仍损坏 / 就绪前退出） | 壳保持运行、菜单仍有「重启核心」；按错误页与日志修好原因后再点，或点「退出」 |
| 服务已恢复 | 已经可以连接服务，之前的工作可能中断 | 回到对话核对回复，涉及付款、写入或外发时先确认结果，避免重复执行 |
| 核心无响应，自动重启已关闭 | 当前需要手动恢复 | 右键点击托盘图标，选择「重启核心」 |
| 核心短时间内再次无响应 | 为避免连续重启，本次等待手动操作 | 右键点击托盘图标，选择「重启核心」 |
| 自动重启失败，服务尚未恢复 | 旧进程未确认退出或新核心未就绪 | 右键点击托盘图标，选择「重启核心」重试。仍失败时见[排障指南](troubleshooting.md) |
| 日志里一行「排水丢弃计数：本次丢 N 行」 | 核心输出太快、写日志跟不上，壳的排水链路按「丢最旧」降级（日志可能缺行） | 不影响核心运行（专用线程 + 有界队列）；若频繁出现说明磁盘很慢 |
| 日志里一行「WebView2 渲染进程失败（kind=…）」 | 浏览器渲染进程崩了，壳已自动重载页面 | 重载失败时窗口会显示「界面渲染进程失败」错误页（含日志路径） |
| 双击后直接退出、无窗口 | 已有另一个壳实例在跑（第二次双击会把「打开窗口」转给它） | 去托盘找已有窗口；这是单实例行为，不是失败 |

## 核心健康监控（假死探测与自动恢复）

壳在核心就绪后启动一个监控循环，**只读两路信号**（都是轻量操作，不干扰正常请求）：

1. 每 `core.health.ping_interval_ms`（默认 5 秒）发一次 WS `core.ping`，单次超时 `core.health.ping_timeout_ms`（默认 3 秒）；
2. 读 `~/.aliasagent/core.heartbeat` 的修改时间（核心每 `core.health.heartbeat_interval_ms` 默认 5 秒写一次；停更阈值 = 3 × 周期）。

**两路同时异常**才判假死。单路异常不会触发自动重启，心跳正常但本地连接持续失败时会另行提示，发现时间受探测间隔影响，不能据此预估恢复时间。判定后：

- **先抓证据**，根据本次进程归属定位业务进程，尝试保存 MiniDump 并记录壳侧快照到 `~/.aliasagent/logs/incidents/<时间戳>/`，
- 再礼停旧核心（超时则终止进程树）、重新启动、等就绪、窗口重新加载，
- 托盘气泡告知；`core.health.auto_restart=false` 或冷却窗内则只抓证据 + 提示（转手动重启）。

核心进程意外退出后，壳会显示错误原因，等待用户点击「重启核心」。在开发版中，再次启动桌面快捷方式也会触发重试。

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
- **窗口位置不落盘**：本次运行内记住窗口状态，重开壳回到默认（最大化）。

## 回滚

从托盘退出当前版本，保留整份程序目录和用户数据。需要使用旧版时，请按上文的快照恢复步骤核对数据库版本。仅在确认兼容后启动先前验收过的完整目录，避免混用不同构建的二进制文件和资源。

## 测试

> **禁止另行采集对话数据。** 通过现有 CLI 直接核对原群相关成员的真实上下文和已有记录。禁止另设监听、轮询抓取、导出正文、复制数据库或另存快照。截图只核对界面，不能只凭前端消息判定对话过程。

```powershell
# 壳的纯逻辑（xunit；从仓库根跑，读仓库根 global.json 钉的 SDK）
dotnet test shell/AliasAgent.Desktop.sln

# 无窗口自检（起核心 → 就绪 → 静态页 → 停机 → 锁释放；不开窗、不建托盘）
shell\dist\AliasAgent.Desktop.exe --selftest
```

单元测试和自检不覆盖真实界面。验收时应另行记录同一数据根下 CLI 操作对应的桌面和 Android 界面截图。

## 识别异常退出

启动脚本从创建窗口起持续读取标准错误。遇到 `desktop.alert`，保留阶段、进程和原始错误，暂停后续操作，先修复并按相同条件复验。诊断流提前断开也视为故障。开发数据目录应位于程序目录之外，预检拒绝后不会启动核心。收到第一条告警后，启动脚本会继续转发诊断，直到程序退出并读完最后一条通知。即使退出码为 0，出现告警也会使本轮验收失败。
