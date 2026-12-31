> **执行说明**：第 1–2 节仅修改仓库代码并在临时沙箱测试，**零触碰真实 C 盘、注册表与快捷方式**；第 3 节列出了本机切换 `1.8.8` 时的**全部逐字命令行与将要触及的每一个 C 盘/注册表/E 盘路径**，待用户审阅确认后再执行。

## 1. 仓库脚本与打包测试更新（仅改 E:\Projects\AliasAgent，不碰 C 盘）

- [x] 1.1 编写 `scripts/install_windows_release.ps1`（纯 ASCII 源码，实现 `design.md` 的固定目录 `app\` 安装、安全停机、SQLite 热备、staging 校验、`app.old` 原子切换与失败回滚、兼容 PS 5.1 的中文快捷方式更新、用户 `PATH` 维护、旧版安装/构建/归档/备份清理及 `-WhatIf` 预览）
- [x] 1.2 编写隔离沙箱测试 `scripts/test_windows_release_install.ps1`（使用临时目录 + 临时注册表键，测试首次安装、原地升级、staging 校验失败与替换失败回滚、中文快捷方式更新、PATH 增删与原条目保护、旧版本目录/构建包/备份清理，零碰真实 C 盘）
- [x] 1.3 修改 `scripts/test_windows_release_packaging.ps1`：`Resolve-InstalledReleaseRoot` 改为只扫描 `E:\Projects\AliasAgent\build\windows-release\` 下最新版，移除 C 盘回退逻辑
- [x] 1.4 同步更新文档：`Docs/user-guide/desktop-shell.md`、`Docs/user-guide/external-dev-workflow.md`、`Docs/Regression/ui.md`（登记 `D17`）

## 2. 仓库沙箱自测（不碰 C 盘）

- [x] 2.1 逐字运行以下沙箱与静态检查命令，确认全部通过：
  ```powershell
  Set-StrictMode -Version Latest
  $ErrorActionPreference = 'Stop'
  powershell -NoProfile -ExecutionPolicy Bypass -File E:\Projects\AliasAgent\scripts\test_windows_release_install.ps1 -CandidateRoot E:\Projects\AliasAgent\build\windows-release\AliasAgent-1.8.8-win-x64
  if ($LASTEXITCODE -ne 0) { throw "test_windows_release_install.ps1 failed ($LASTEXITCODE)" }
  powershell -NoProfile -ExecutionPolicy Bypass -File E:\Projects\AliasAgent\scripts\test_windows_release_packaging.ps1
  if ($LASTEXITCODE -ne 0) { throw "test_windows_release_packaging.ps1 failed ($LASTEXITCODE)" }
  python E:\Projects\AliasAgent\scripts\check_native_sources.py
  if ($LASTEXITCODE -ne 0) { throw "check_native_sources.py failed ($LASTEXITCODE)" }
  python E:\Projects\AliasAgent\scripts\sync_regression_cases.py
  if ($LASTEXITCODE -ne 0) { throw "sync_regression_cases.py failed ($LASTEXITCODE)" }
  python E:\Projects\AliasAgent\scripts\sync_regression_cases.py --check
  if ($LASTEXITCODE -ne 0) { throw "sync_regression_cases.py --check failed ($LASTEXITCODE)" }
  openspec validate standardize-windows-in-place-release-install --strict
  if ($LASTEXITCODE -ne 0) { throw "openspec validate failed ($LASTEXITCODE)" }
  ```

## 3. 本机 C 盘 / 快捷方式 / 注册表 / E 盘实际切换（全部逐字命令，禁止省略）

> **本节将实际改动的对象明细**：
> - **新建固定安装目录**：`C:\Users\76956\AppData\Local\Programs\AliasAgent\app\`
> - **备份日常库（只新增，不改原库）**：`C:\Users\76956\.aliasagent\backups\pre-1.8.8-<时间戳>\`
> - **删除旧版程序目录（替换成功后才删）**：
>   - `C:\Users\76956\AppData\Local\Programs\AliasAgent\AliasAgent-1.7.0-win-x64`
>   - `C:\Users\76956\AppData\Local\Programs\AliasAgent\AliasAgent-1.8.8-win-x64`
> - **更新快捷方式（指向 `app\AliasAgent.Desktop.exe`）**：
>   - `C:\Users\76956\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\AliasAgent 正式版.lnk`
>   - `C:\Users\76956\AppData\Roaming\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar\AliasAgent 正式版.lnk`（若存在）
>   - `C:\Users\76956\Desktop\AliasAgent 正式版.lnk`（若存在）
> - **删除重复英文快捷方式**：`C:\Users\76956\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\AliasAgent.Desktop.lnk`
> - **更新用户环境变量**：`HKCU\Environment\Path` 加入 `C:\Users\76956\AppData\Local\Programs\AliasAgent\app`（不改系统 PATH，不改其他条目）
> - **清理 E 盘旧构建产物**：`E:\Projects\AliasAgent\build\windows-release\` 只留 `AliasAgent-1.8.8-win-x64`；`E:\Projects\AliasAgent\build\release-packages\` 只留 `1.8.8` 和 `1.8.7` 两套 ZIP
> - **清理旧备份**：`C:\Users\76956\.aliasagent\backups\` 保留最近 2 份 `pre-*`（即本次 `pre-1.8.8-*` + `pre-1.8.7-20261230`）以及原有 `v15-8a6b0ada`、`v20-ab4ad6d8-56d7-4beb-b8c9-4aa8bdbab403`
> - **绝不触碰**：开发版（`E:\Projects\AliasAgent\shell\dist\`、`C:\Users\76956\.aliasagent-dev\`、端口 `16706` 及开发版快捷方式）、日常活动数据库与聊天记录。

- [x] 3.1 **先预览（`-WhatIf`，零写入）**：确认将要改动和删除的清单无误
  ```powershell
  Set-StrictMode -Version Latest
  $ErrorActionPreference = 'Stop'
  powershell -NoProfile -ExecutionPolicy Bypass -File E:\Projects\AliasAgent\scripts\install_windows_release.ps1 `
    -SourceRoot "E:\Projects\AliasAgent\build\windows-release\AliasAgent-1.8.8-win-x64" `
    -ExpectedManifestSha256 "8b5e99d8d7242f6d4c3edb83affa95d2439f5f5be00ee0d7f154aee54d86465b" `
    -ExpectedCliSha256 "080a31f8de4f6733add830254e9de3f0ba3674aa7a56bd74678d2f43d3de4302" `
    -StopRunning `
    -UpdateUserPath `
    -PruneBuildOutputs `
    -PruneBackupsKeep 2 `
    -WhatIf
  if ($LASTEXITCODE -ne 0) { throw "WhatIf preview failed ($LASTEXITCODE)" }
  ```

- [x] 3.2 **执行本机 `1.8.8` 原地安装与清理**（不自动拉起日常应用窗口，避免抢占焦点；如需装完即启动则追加 `-StartAfterInstall`；后续已于 `1.8.9` 二次原地升级验证通过）
  ```powershell
  Set-StrictMode -Version Latest
  $ErrorActionPreference = 'Stop'
  powershell -NoProfile -ExecutionPolicy Bypass -File E:\Projects\AliasAgent\scripts\install_windows_release.ps1 `
    -SourceRoot "E:\Projects\AliasAgent\build\windows-release\AliasAgent-1.8.8-win-x64" `
    -ExpectedManifestSha256 "8b5e99d8d7242f6d4c3edb83affa95d2439f5f5be00ee0d7f154aee54d86465b" `
    -ExpectedCliSha256 "080a31f8de4f6733add830254e9de3f0ba3674aa7a56bd74678d2f43d3de4302" `
    -StopRunning `
    -UpdateUserPath `
    -PruneBuildOutputs `
    -PruneBackupsKeep 2
  if ($LASTEXITCODE -ne 0) { throw "install_windows_release.ps1 failed ($LASTEXITCODE)" }
  ```

- [x] 3.3 **终态核对**（检查唯一目录 `app\`、双哈希、CLI 版本、新进程 `PATH` 命中 `aliasagent`、快捷方式目标、E 盘残留与备份保留；`1.8.8` 与 `1.8.9` 均实机核对通过）
  ```powershell
  Set-StrictMode -Version Latest
  $ErrorActionPreference = 'Stop'
  $installBase = "C:\Users\76956\AppData\Local\Programs\AliasAgent"
  $appDir = Join-Path $installBase "app"

  # 1. C盘安装目录仅剩 app
  $dirs = @(Get-ChildItem -LiteralPath $installBase -Force)
  if ($dirs.Count -ne 1 -or $dirs[0].Name -cne 'app') { throw "Unexpected entries in ${installBase}: $($dirs.Name -join ', ')" }

  # 2. 包完整性、双哈希与 CLI 版本
  powershell -NoProfile -ExecutionPolicy Bypass -File E:\Projects\AliasAgent\scripts\test_windows_release.ps1 `
    -ProgramRoot $appDir `
    -ExpectedManifestSha256 "8b5e99d8d7242f6d4c3edb83affa95d2439f5f5be00ee0d7f154aee54d86465b" `
    -ExpectedCliSha256 "080a31f8de4f6733add830254e9de3f0ba3674aa7a56bd74678d2f43d3de4302"
  if ($LASTEXITCODE -ne 0) { throw "Installed app failed test_windows_release.ps1 ($LASTEXITCODE)" }
  $helpOut = (& (Join-Path $appDir "aliasagent.exe") --help 2>&1 | Out-String)
  if ($LASTEXITCODE -ne 0 -or ($helpOut -split '\r?\n')[0].Trim() -cne 'AliasAgent CLI 1.8.8') { throw "Unexpected CLI help output" }

  # 3. 核对新终端 PATH 命中固定目录 aliasagent.exe
  $regKey = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $false)
  try { $userPath = [string]$regKey.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames) }
  finally { $regKey.Close() }
  $freshPath = "$([Environment]::GetEnvironmentVariable('Path', 'Machine'));$([Environment]::ExpandEnvironmentVariables($userPath))"
  $psi = New-Object System.Diagnostics.ProcessStartInfo "powershell.exe", "-NoProfile -Command `"(Get-Command aliasagent -ErrorAction Stop).Source`""
  $psi.UseShellExecute = $false
  $psi.RedirectStandardOutput = $true
  $psi.EnvironmentVariables['PATH'] = $freshPath
  $proc = [System.Diagnostics.Process]::Start($psi)
  try {
      $resolvedCli = $proc.StandardOutput.ReadToEnd().Trim()
      if (-not $proc.WaitForExit(10000) -or $proc.ExitCode -ne 0) { throw "Fresh-PATH check failed" }
      if ($resolvedCli -ine (Join-Path $appDir "aliasagent.exe")) { throw "PATH resolved wrong CLI: $resolvedCli" }
  } finally { $proc.Dispose() }

  # 4. 核对快捷方式与清理结果
  $dupLnk = "C:\Users\76956\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\AliasAgent.Desktop.lnk"
  if (Test-Path -LiteralPath $dupLnk) { throw "Duplicate shortcut still exists: $dupLnk" }
  Get-ChildItem -LiteralPath "E:\Projects\AliasAgent\build\windows-release" -Force | Select-Object -ExpandProperty Name
  Get-ChildItem -LiteralPath "E:\Projects\AliasAgent\build\release-packages" -Force | Select-Object -ExpandProperty Name
  Get-ChildItem -LiteralPath "C:\Users\76956\.aliasagent\backups" -Directory -Force | Select-Object -ExpandProperty Name
  ```

- [x] 3.4 **紧急回退命令（可选应急参考，仅在需要回退时手动执行；本轮升级正常无需回退）**
  ```powershell
  Set-StrictMode -Version Latest
  $ErrorActionPreference = 'Stop'
  $tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("aliasagent-rollback-1.8.7-" + [guid]::NewGuid().ToString('N'))
  try {
      Expand-Archive -LiteralPath "E:\Projects\AliasAgent\build\release-packages\AliasAgent-1.8.7-win-x64.zip" -DestinationPath $tmp -Force
      powershell -NoProfile -ExecutionPolicy Bypass -File E:\Projects\AliasAgent\scripts\install_windows_release.ps1 `
        -SourceRoot (Join-Path $tmp "AliasAgent-1.8.7-win-x64") `
        -ExpectedManifestSha256 "a796d5a1e182273f1471a7737be736814135d8f5154ca7f8d0a6915587fcb39d" `
        -ExpectedCliSha256 "5f80685b0acd08e27d9b8b6c379dc06502a05d567976287cb30f37d1fe70b7a0" `
        -StopRunning
      if ($LASTEXITCODE -ne 0) { throw "Rollback to 1.8.7 failed ($LASTEXITCODE)" }
  } finally {
      if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp -Recurse -Force }
  }
  ```

## 4. 复审与归档

- [x] 4.1 由独立只读子 Agent（`f96fb2ac`）复核脚本、沙箱测试与终态核对结果（`VERDICT: PASS`）；通过后运行归档并更新 `Docs/RoadMap.md` 与 `TODO.md`：
  ```powershell
  Set-StrictMode -Version Latest
  $ErrorActionPreference = 'Stop'
  openspec archive standardize-windows-in-place-release-install --yes
  if ($LASTEXITCODE -ne 0) { throw "openspec archive failed ($LASTEXITCODE)" }
  openspec validate --specs
  if ($LASTEXITCODE -ne 0) { throw "openspec validate --specs failed ($LASTEXITCODE)" }
  python E:\Projects\AliasAgent\scripts\sync_regression_cases.py --check
  if ($LASTEXITCODE -ne 0) { throw "sync_regression_cases.py --check failed ($LASTEXITCODE)" }
  ```
