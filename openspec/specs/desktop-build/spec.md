# Desktop Build — Spec

## Purpose

规定 Windows 开发入口如何构建 Rust 核心、CLI、原生库、Web 客户端与桌面壳，如何报告构建故障并在启动前验证制品。开发版按指针切换本地动态库，独立发布目录只加载本版本随包交付的依赖。
## Requirements
### Requirement: Real build error surfaced and classified

开发脚本 SHALL 保留失败步骤的实际工具输出，指出缺失前置，非零退出时停止后续步骤。

#### Scenario: 工具链或编译失败
- **WHEN** 缺少 Cargo、VCPKG_ROOT、rg 或编译命令失败
- **THEN** 可区分缺件与构建错误，保留命令或依赖名，不启动旧产物

### Requirement: Consistent sidecar build (no cross-configuration overwrite)

开发入口 SHALL 直接构建指定配置的 sidecar，将相同输出目录的依赖作为一组原子切换。发布目录 MUST NOT 跟随开发指针。

#### Scenario: 切换 DLL
- **WHEN** 新版本的 DLL 和依赖全部就绪
- **THEN** 开发入口读取新内容目录，旧目录和发布包保持原样

### Requirement: Build output verification before launch

开发构建 SHALL 依次检查核心、CLI、原生库、Web 构建。桌面入口还须校验壳与 WebView2 加载器。

#### Scenario: 开发产物不全
- **WHEN** 其中一个关键步骤失败
- **THEN** 失败中止，不使用其他安装目录或旧 SDK 补件

### Requirement: Smoke test exercises the freshly built library

开发脚本 SHALL 在切换版本前以本次部署目录解析 sidecar 与网关导出，测试不得退回项目根遗留 DLL。

#### Scenario: 当前库缺失导出
- **WHEN** 开发 DLL 缺少必需的网关入口或依赖
- **THEN** 脚本报错，不更新当前指针

### Requirement: 桌面壳的构建脚本与产物校验

桌面壳 SHALL 由独立脚本构建（`scripts/build_desktop_shell.ps1`），产出可直接双击的产物目录，并在成功之前校验产物齐备：壳可执行文件与 WebView2 加载器（`WebView2Loader.dll`）都必须在产物目录里，缺任一即判定失败。发布形态 SHALL 是自包含的（用户不需要另外安装 .NET 桌面运行时）；首次构建需要还原依赖，这一步的失败 SHALL 被分类成网络/依赖还原因而不是含糊的「构建失败」。

构建命令 SHALL 遵循既有构建流程的「关键命令失败即中止」纪律：任一关键步骤非零退出即停止并以非零码退出，MUST NOT 继续后续步骤、MUST NOT 产出半份后宣称成功。成功后脚本 SHALL 打印产物路径与「双击哪个文件」。

#### Scenario: 构建成功产出可双击目录

- **WHEN** 用户在装好 .NET SDK、可访问依赖源的机器上运行壳构建脚本
- **THEN** 产物目录里同时存在壳可执行文件与 `WebView2Loader.dll`，脚本以 0 退出并打印双击哪个文件

#### Scenario: 产物缺失即失败

- **WHEN** 发布命令返回 0，但产物目录缺少壳可执行文件或 `WebView2Loader.dll`
- **THEN** 脚本点明缺的是哪一个并以非零码退出，MUST NOT 打印成功

#### Scenario: 依赖还原失败按网络原因归类

- **WHEN** 依赖还原失败（离线、源不可达、超时）
- **THEN** 脚本给出可归因提示并说明这是网络/依赖源原因（不是代码错误），以非零码退出

### Requirement: 依赖版本钉死与构建入口可复现

壳与测试工程的包引用 SHALL 全部写死版本号，MUST NOT 使用浮动版本（`*`、版本区间）——不写版本会让 NuGet 以 `NU1015` 直接拒绝还原。测试工程 SHALL 同时引用 `Microsoft.NET.Test.Sdk` 与 `xunit.runner.visualstudio`，缺任一条时 `dotnet test` 发现不了用例（会呈现为「0 个测试也退出 0」的假绿）。版本取值 SHALL 有可核出处（本机缓存实读或包源索引实查并注明日期）。

构建入口 SHALL 可复现：仓库 SHALL 用**仓库根**的 `global.json` 钉住构建壳所用的 .NET SDK 版本（`dotnet` 只从当前工作目录向上找 `global.json`；放仓库根才能让 `dotnet publish` 与 `dotnet test shell/AliasAgent.Desktop.sln` 都从仓库根直接跑就吃到同一个钉住的 SDK，放 `shell/` 则两条命令都要先切目录）。构建脚本 SHALL 从仓库根执行发布命令，并 SHALL 打印实际使用的 SDK 版本以便与 `global.json` 对照。自包含发布需要下载 `Microsoft.NETCore.App.Runtime.win-x64` 与 `Microsoft.WindowsDesktop.App.Runtime.win-x64` 两个运行时包（首次上百 MB），这一步的网络失败 SHALL 与代码错误区分开。

#### Scenario: 缺版本号时还原被拒

- **WHEN** 某个包引用没有写版本号
- **THEN** 还原以 `NU1015` 失败，脚本以非零码中止并点名缺版本的那个包，MUST NOT 打印「构建成功」

#### Scenario: 测试工程能被 `dotnet test` 发现

- **WHEN** 从仓库根执行 `dotnet test shell/AliasAgent.Desktop.sln`
- **THEN** 测试工程被发现并至少执行一条用例（输出里有用例计数），不是「0 个测试、退出 0」

#### Scenario: 运行时包下载失败按网络归类

- **WHEN** 自包含发布需要下载的运行时包因离线或源不可达而失败
- **THEN** 脚本提示这是网络/包源原因并说明首次发布需要下载运行时包（上百 MB），以非零码退出

#### Scenario: 构建与测试都用钉住的 SDK

- **WHEN** 用户运行壳构建脚本，或从仓库根执行 `dotnet test shell/AliasAgent.Desktop.sln`
- **THEN** 两条命令都在仓库根执行、都读到仓库根 `global.json` 钉住的同一个 SDK 版本；构建脚本打印的实际 SDK 版本与 `global.json` 一致

### Requirement: 壳构建与既有构建流程互不影响

壳脚本 SHALL 可单独构建，开发入口复用同一脚本。开发输出不入库且 MUST NOT 写入已发布目录。

#### Scenario: 只构建开发版
- **WHEN** 运行 `run.bat -BuildOnly`
- **THEN** 开发壳和其余依赖齐备，未启动窗口或后台核心

### Requirement: Unified Rust workspace, Visual Studio auto-detection, and Windows PowerShell fallback
The repository SHALL define a unified Cargo workspace at `rust/Cargo.toml` covering all Rust crates while preserving desktop build binary resolution. Windows native build scripts (`scripts/build_windows_release.ps1` and `scripts/rebuild_sidecar.ps1`) SHALL auto-detect the installed Visual Studio CMake generator via `vswhere.exe` unless overridden explicitly. Development scripts and automated tests SHALL fall back from `pwsh` to Windows PowerShell (`powershell.exe`) when PowerShell 7 is not installed.

#### Scenario: Native build detects Visual Studio without hardcoded generator version
- **WHEN** `scripts/rebuild_sidecar.ps1` or `scripts/build_windows_release.ps1` is invoked without `-VisualStudioGenerator` on a machine with Visual Studio C++ tools installed
- **THEN** the script resolves the matching Visual Studio generator via `vswhere.exe` instead of failing on a hardcoded Visual Studio version string.

#### Scenario: Tests and scripts run on hosts without PowerShell 7
- **WHEN** `ReleaseLaunchLayoutTests` or `acp_host_pipes_cancel_and_reap` runs on a Windows host where `pwsh.exe` is absent and `powershell.exe` is present
- **THEN** the harness resolves `powershell.exe` and completes without failing on missing `pwsh`.

