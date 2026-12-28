## 1. 实施前审查与准备

- [x] 1.1 启动独立只读子 Agent（`b42891cc`）对本 change 执行前审并逐项修订工件（已补齐 CI `tools/rg.exe` 固定 SHA-256 预装、`VCPKG_ROOT` + `curl[schannel]`/`zlib`、`defaults.run.shell: pwsh`、真实 lockfile 路径、WinExe `--selftest` 同步等待、`gh release create` 目标提交/标题/说明与 fail-closed 草稿、双禁止 `${{ github.event.inputs.* }}` 与 `${{ inputs.* }}` 插值、PS 5.1 UTF-8 无 BOM + 正斜杠 ZIP + 原子落盘 + `test_windows_release.ps1` 双哈希参数复用，并明确文档目标为 `Docs/user-guide/desktop-shell.md` 与 `README.md`，已交回 `b42891cc` 复核）。

## 2. 归档脚本、工作流与文档实现（优先交由 AliasAgent 开发群执行）

- [x] 2.1 编写 `scripts/package_windows_release_zip.ps1`（兼容 Windows PowerShell 5.1 与 `pwsh`）：先校验源/输出目录隔离与 `-Force` 防覆盖、运行 `test_windows_release.ps1` 门禁，校验清单版本号与目录名及 semver 正则，按排序后的正斜杠路径原子生成保留顶层 `AliasAgent-<version>-win-x64/` 的 ZIP、UTF-8 无 BOM 的 `.sha256` 与 `-hashes.json`（小写 `manifestSha256`/`cliSha256`/`zipSha256`、`fileCount`），实现 `-VerifyRoundTrip` 临时解压并调用 `test_windows_release.ps1 -ExpectedManifestSha256 ... -ExpectedCliSha256 ...` 复核，绝不修改源发布目录。
- [x] 2.2 编写 `.github/workflows/windows-release.yml`：仅 `workflow_dispatch` 触发（`version`、`draft=true`、`prerelease=false`），最小权限 `contents: write`，`defaults.run.shell: pwsh`，全部用户输入经 `env:` 传递并做 semver/布尔校验（严禁 `run:` 中出现 `${{ github.event.inputs.* }}` 或 `${{ inputs.* }}`），完整准备 `global.json` .NET、Node 22（`web/package-lock.json`）、Rust >= 1.85（`rust/Cargo.lock`）、`VCPKG_ROOT` + `curl[schannel]:x64-windows` + `zlib:x64-windows` 及固定 SHA-256 校验的 `tools/rg.exe`，串联 `build_windows_release.ps1`、同步等待的 `Start-Process ... --selftest`、`aliasagent.exe --help`、`package_windows_release_zip.ps1 -VerifyRoundTrip` 与 `gh release create`（`GH_TOKEN`、`--target`、`--title`、`--notes-file`、fail-closed `--draft`）。
- [x] 2.3 编写本机验证脚本 `scripts/test_windows_release_packaging.ps1`，自动检查工作流 YAML 契约（触发器、`draft=true`、`pwsh`、禁 `${{ github.event.inputs.* }}`/`${{ inputs.* }}`、`tools/rg.exe`/`VCPKG_ROOT`/同步 `--selftest` 串联）、负例（损坏副本拒打包且零残余、输出落源目录内被拒、无 `-Force` 拒覆盖）与正例（对真实只读已校验发布目录执行 `-VerifyRoundTrip` 打包、无 BOM/正斜杠条目/双哈希比对与清理）。
- [x] 2.4 同步更新 `Docs/user-guide/desktop-shell.md`（`### 构建完整版本目录`）与 `README.md`，写明本机归档命令、GitHub Actions 手动触发步骤、草稿发布核对项与本机/云端验证边界。

## 3. 本机端到端验收与独立复审

- [x] 3.1 在本机对真实已安装且经校验的只读 Windows 发布目录（`%LOCALAPPDATA%\Programs\AliasAgent\AliasAgent-1.8.2-win-x64`，不修改源目录）运行 `scripts/test_windows_release_packaging.ps1`，核实正例（ZIP + `.sha256` + `-hashes.json` + 往返解压 `test_windows_release.ps1` 全部通过）、负例（损坏副本/嵌套目录/禁覆盖）与 YAML 契约检查全绿，并如实记录「GitHub 云端 runner 实际执行须待用户推送远端后手动触发」的客观边界。
- [x] 3.2 核对 `Docs/user-guide/desktop-shell.md` 与 `README.md` 中的命令路径、参数名与脚本实际一致；同步回归手册（`python scripts/sync_regression_cases.py --check`）、源码检查（`python scripts/check_native_sources.py`）与 `openspec validate add-github-releases-workflow --strict`，由未参与实施的独立子 Agent 完成交付复审并获 `VERDICT: PASS`。
