## Context

2026-12-31 盘点本机正式版环境时确认：
1. `C:\Users\76956\AppData\Local\Programs\AliasAgent\` 原有 13 个带版本号目录（3.05 GB），已清理 11 个旧版，当前剩 `AliasAgent-1.7.0-win-x64`（158.1 MB）和 `AliasAgent-1.8.8-win-x64`（261.7 MB）。
2. 开始菜单有重复英文快捷方式 `AliasAgent.Desktop.lnk`；中文快捷方式 `AliasAgent 正式版.lnk`（开始菜单与任务栏固定）在 PowerShell 5.1 下直接向 `WScript.Shell.CreateShortcut()` 传中文路径会乱码，需要改为先写入纯 ASCII 临时 `.lnk` 再用 `Move-Item` 原子重命名为中文文件名。
3. 用户 `PATH` 无固定 `aliasagent.exe` 入口；`E:\Projects\AliasAgent\build\windows-release\` 有 6 个旧目录（1.45 GB）；`build\release-packages\` 有 5 个旧 ZIP（492 MB）；`C:\Users\76956\.aliasagent\backups\` 有 11 份 `pre-*` 和 2 份 schema 迁移备份（`v15-*`、`v20-*`）。

核对源码确认 `LaunchLayout.cs`、`native/mod.rs`、`dev_group.rs` 和 `test_windows_release.ps1` 均按可执行文件所在目录相对解析，不依赖目录名含版本号，可以安全放入固定目录 `app\`。

## Goals / Non-Goals

**Goals:**
- 本机正式版统一装入固定目录 `%LOCALAPPDATA%\Programs\AliasAgent\app\`，每次发版原地替换并清理旧版本目录。
- 保证切换过程安全：先备份日常库、staging 校验通过再切换、失败自动回滚、绝不碰开发版和用户非 AliasAgent 数据。
- 每次发版同步更新中文/英文正式版快捷方式与用户 `PATH`，确保桌面入口和外部 Agent 调用 `aliasagent` 始终指向最新版。
- 仓库 `build\release-packages\` 保留当前版与上一版 ZIP 供快速回退。

**Non-Goals:**
- 不改动 `scripts/build_windows_release.ps1` 和 `scripts/package_windows_release_zip.ps1` 的带版本号输出格式。
- 不改动 Rust、C++、C# 或前端源码。

## Decisions

### 1. 固定目录与原子切换流程（`scripts/install_windows_release.ps1`）
参数设计（清晰直接，不引入额外审批文件）：
- `-SourceRoot`（必填）：源发布目录（如 `E:\Projects\AliasAgent\build\windows-release\AliasAgent-1.8.8-win-x64`）
- `-InstallBase`（默认 `%LOCALAPPDATA%\Programs\AliasAgent`）
- `-DataRoot`（默认 `%USERPROFILE%\.aliasagent`）
- `-ExpectedManifestSha256` / `-ExpectedCliSha256`（可选，传入时透传给 `test_windows_release.ps1`）
- `-StopRunning`（开关）：若日常正式版正在运行，先经 `ws://127.0.0.1:<port>/ws` 发送 `core.shutdown` 优雅关停并等退出；若未传且日常实例在运行则直接报错提示先关闭
- `-UpdateUserPath`（开关）：维护 `HKCU\Environment\Path`
- `-PruneBuildOutputs`（开关）：清理 `build\windows-release\`（只留当前版）和 `build\release-packages\`（保留当前 + 上一版 ZIP）
- `-PruneBackupsKeep <int>`（默认 `0` 不删；设为 `2` 时仅保留最近 2 份 `pre-*`，绝不删 `v15-*`/`v20-*`）
- `-StartAfterInstall`（开关，默认关闭）：安装完成后启动新版桌面壳
- `-WhatIf`（可选）：只打印即将执行的改动清单，不修改任何文件或注册表

执行顺序（每步 `Set-StrictMode -Version Latest; $ErrorActionPreference = 'Stop'`）：
1. **源包校验**：检查 `$SourceRoot` 存在且与 `$InstallBase`、`$DataRoot`、`.aliasagent-dev`、`shell\dist` 互不包含；调用 `scripts/test_windows_release.ps1` 校验源包。
2. **检查/关闭日常正式版**：仅检查可执行路径位于 `$InstallBase\` 下的进程（绝不碰 `shell\dist` 开发版或端口 `16706`）。若有运行：
   - 未传 `-StopRunning`：直接报错退出；
   - 传了 `-StopRunning`：当 `$DataRoot\config.json` 存在时通过 `aliasagent.exe --profile daily --config <DataRoot>\config.json call core.shutdown --empty` 优雅关停并等待进程退出、端口释放（最多 15 秒）；若为非默认 `-DataRoot` 且不存在 `config.json` 则跳过默认 daily RPC 关停，避免误触真实日常实例；若历史 `1.7.0` 壳进程滞留则按 PID 结束该 `$InstallBase\` 下的壳进程。
3. **升级前备份日常库**：若 `$DataRoot\aliasagent.db` 存在，在 `$DataRoot\backups\pre-<version>-<yyyyMMdd>-<HHmmss>\` 使用 Python `sqlite3` 在线 backup API 备份数据库并跑 `PRAGMA quick_check`，同时复制 `config.json`。
4. **Staging 复制与自检**：
   - 清理残留 `app.staging` / `app.old`（若存在且无进程占用）；
   - 复制 `$SourceRoot` 到 `$InstallBase\app.staging`；
   - 对 `app.staging` 运行 `scripts/test_windows_release.ps1`、`app.staging\aliasagent.exe --help`（校验首行为 `AliasAgent CLI <version>`）和同步等待 `app.staging\AliasAgent.Desktop.exe --selftest --data-root <temp-dir>`（`WinExe` 需用 `[Diagnostics.Process]` 同步等待退出码 `0`，避免落到默认 temp 冲突）。
5. **原子替换与失败回滚**：
   - 若 `$InstallBase\app` 存在，先重命名为 `$InstallBase\app.old`；
   - 将 `$InstallBase\app.staging` 重命名为 `$InstallBase\app`；
   - 若重命名失败，立刻将 `$InstallBase\app.old` 还原为 `$InstallBase\app` 并报错退出。
6. **替换后清理（仅在第 5 步成功后执行）**：
   - 删除 `$InstallBase\app.old`；
   - 删除 `$InstallBase\` 下所有匹配 `^AliasAgent-\d+\.\d+\.\d+.*-win-x64$` 的旧版本目录（不碰任何其他目录或文件）。
7. **快捷方式维护（ASCII 临时 `.lnk` + `Move-Item` 重命名）**：
   - 仅更新目标原为 AliasAgent 正式版（或新创建默认中文入口）的快捷方式，将其 `TargetPath` 设为 `$InstallBase\app\AliasAgent.Desktop.exe`、`WorkingDirectory` 设为 `$InstallBase\app`、`IconLocation` 设为 `$InstallBase\app\AliasAgent.Desktop.exe,0`：
     - `%USERPROFILE%\Desktop\AliasAgent 正式版.lnk`（若存在则更新）
     - `%APPDATA%\Microsoft\Windows\Start Menu\Programs\AliasAgent 正式版.lnk`（创建或更新）
     - `%APPDATA%\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar\AliasAgent 正式版.lnk`（若存在则更新）
   - 若开始菜单存在重复的 `AliasAgent.Desktop.lnk` 且指向 `$InstallBase\`，予以删除；
   - 绝不修改任何指向 `shell\dist` 的开发版快捷方式。
8. **用户 `PATH` 维护（仅在传 `-UpdateUserPath` 时）**：
   - 从 `HKCU\Environment` 读取 `Path`（不展开 `%VAR%` 保留原值类型 `ExpandString`/`String`）；
   - 按 `;` 拆分，仅移除指向 `$InstallBase\AliasAgent-*` 或重复的 `$InstallBase\app` 条目，并在末尾追加一条 `$InstallBase\app`；其余条目原样保持顺序不变；
   - 写回后通过 `SendMessageTimeoutW` 广播 `WM_SETTINGCHANGE`（`"Environment"`）。
9. **可选仓库构建与旧备份清理**：
   - `-PruneBuildOutputs`：在确认 `build\release-packages\` 中当前版与上一版 ZIP 及其 `.sha256` 完整存在后，删除 `build\windows-release\` 下非当前版的旧目录和 `build\release-packages\` 下更早的旧 ZIP 套件；
   - `-PruneBackupsKeep N`（`N > 0`）：仅对 `$DataRoot\backups\` 下匹配 `^pre-` 的目录按时间保留最新 `N` 份，绝不删除 `v15-*`、`v20-*` 等非 `pre-*` 目录。

### 2. 修复 `scripts/test_windows_release_packaging.ps1`
将 `Resolve-InstalledReleaseRoot` 改为只扫描仓库 `build\windows-release\AliasAgent-*-win-x64` 并按版本号降序取最新，不再回退读 C 盘 `%LOCALAPPDATA%\Programs\AliasAgent`。

## Risks / Trade-offs

- **旧版数据库兼容性**：若从 `1.7.0`（schema v29）升级到 `1.8.8`（schema v37），首次启动 `1.8.8` 会正常升级库结构；安装前已自动备份到 `backups\pre-1.8.8-*\`，需要时可直接恢复。
- **中文快捷方式**：先在临时目录以纯 ASCII 文件名调用 `WScript.Shell.CreateShortcut()` 写入目标/图标后再 `Move-Item` 替换为最终中文 `.lnk` 文件名，零 `Add-Type`/P/Invoke 依赖且避免 PowerShell 5.1 中文文件名变 `???`。
- **回滚方式**：`build\release-packages\` 始终保留上一版 ZIP（`1.8.7`），随时可解压并用同一套 `install_windows_release.ps1` 装回。
