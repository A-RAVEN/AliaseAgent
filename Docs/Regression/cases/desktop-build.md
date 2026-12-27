# desktop-build

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-b79ffd946292f5a4.252abb1dda9058c2 工具链或编译失败

**Real build error surfaced and classified** · 主规格

- **WHEN** 缺少 Cargo、VCPKG_ROOT、rg 或编译命令失败
- **THEN** 可区分缺件与构建错误，保留命令或依赖名，不启动旧产物

### S-73f120c13c2e4916.7a6108a239e7e82a 切换 DLL

**Consistent sidecar build (no cross-configuration overwrite)** · 主规格

- **WHEN** 新版本的 DLL 和依赖全部就绪
- **THEN** 开发入口读取新内容目录，旧目录和发布包保持原样

### S-e75885b5f9812dea.885367db8e155398 开发产物不全

**Build output verification before launch** · 主规格

- **WHEN** 其中一个关键步骤失败
- **THEN** 失败中止，不使用其他安装目录或旧 SDK 补件

### S-c0a3959cd63b08d9.ffc492a3c841128f 当前库缺失导出

**Smoke test exercises the freshly built library** · 主规格

- **WHEN** 开发 DLL 缺少必需的网关入口或依赖
- **THEN** 脚本报错，不更新当前指针

### S-2656b66f2fb19dfb.e3341b775f562a51 构建成功产出可双击目录

**桌面壳的构建脚本与产物校验** · 主规格

- **WHEN** 用户在装好 .NET SDK、可访问依赖源的机器上运行壳构建脚本
- **THEN** 产物目录里同时存在壳可执行文件与 `WebView2Loader.dll`，脚本以 0 退出并打印双击哪个文件

### S-55cd54758a8a0dc7.8b79699fff393260 产物缺失即失败

**桌面壳的构建脚本与产物校验** · 主规格

- **WHEN** 发布命令返回 0，但产物目录缺少壳可执行文件或 `WebView2Loader.dll`
- **THEN** 脚本点明缺的是哪一个并以非零码退出，MUST NOT 打印成功

### S-f70b389dd46cb3e2.92f64e4fdd19e3ab 依赖还原失败按网络原因归类

**桌面壳的构建脚本与产物校验** · 主规格

- **WHEN** 依赖还原失败（离线、源不可达、超时）
- **THEN** 脚本给出可归因提示并说明这是网络/依赖源原因（不是代码错误），以非零码退出

### S-cf905da4d98c05b7.9ce13ac85d61912f 缺版本号时还原被拒

**依赖版本钉死与构建入口可复现** · 主规格

- **WHEN** 某个包引用没有写版本号
- **THEN** 还原以 `NU1015` 失败，脚本以非零码中止并点名缺版本的那个包，MUST NOT 打印「构建成功」

### S-9b1c780d0d58190c.12fe28de10d51e03 测试工程能被 `dotnet test` 发现

**依赖版本钉死与构建入口可复现** · 主规格

- **WHEN** 从仓库根执行 `dotnet test shell/AliasAgent.Desktop.sln`
- **THEN** 测试工程被发现并至少执行一条用例（输出里有用例计数），不是「0 个测试、退出 0」

### S-614d54585990e462.172a84279d8edf5d 运行时包下载失败按网络归类

**依赖版本钉死与构建入口可复现** · 主规格

- **WHEN** 自包含发布需要下载的运行时包因离线或源不可达而失败
- **THEN** 脚本提示这是网络/包源原因并说明首次发布需要下载运行时包（上百 MB），以非零码退出

### S-028d0f4c3b83f074.baf151eb5a3bff94 构建与测试都用钉住的 SDK

**依赖版本钉死与构建入口可复现** · 主规格

- **WHEN** 用户运行壳构建脚本，或从仓库根执行 `dotnet test shell/AliasAgent.Desktop.sln`
- **THEN** 两条命令都在仓库根执行、都读到仓库根 `global.json` 钉住的同一个 SDK 版本；构建脚本打印的实际 SDK 版本与 `global.json` 一致

### S-e42298687287407f.504689c9a9baba6b 只构建开发版

**壳构建与既有构建流程互不影响** · 主规格

- **WHEN** 运行 `run.bat -BuildOnly`
- **THEN** 开发壳和其余依赖齐备，未启动窗口或后台核心

### S-6bac45dba96e990f.68db1774c81c7a02 Native build detects Visual Studio without hardcoded generator version

**Unified Rust workspace, Visual Studio auto-detection, and Windows PowerShell fallback** · 主规格

- **WHEN** `scripts/rebuild_sidecar.ps1` or `scripts/build_windows_release.ps1` is invoked without `-VisualStudioGenerator` on a machine with Visual Studio C++ tools installed
- **THEN** the script resolves the matching Visual Studio generator via `vswhere.exe` instead of failing on a hardcoded Visual Studio version string.

### S-d5b6493edaec732f.c698a238eb882a32 Tests and scripts run on hosts without PowerShell 7

**Unified Rust workspace, Visual Studio auto-detection, and Windows PowerShell fallback** · 主规格

- **WHEN** `ReleaseLaunchLayoutTests` or `acp_host_pipes_cancel_and_reap` runs on a Windows host where `pwsh.exe` is absent and `powershell.exe` is present
- **THEN** the harness resolves `powershell.exe` and completes without failing on missing `pwsh`.
