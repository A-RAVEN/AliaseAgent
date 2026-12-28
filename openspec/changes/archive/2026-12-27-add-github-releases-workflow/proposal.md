## Why

当前项目已有成熟的本机 Windows 独立发布目录构建与逐文件校验脚本（`scripts/build_windows_release.ps1` 与 `scripts/test_windows_release.ps1`），但仓库根目录尚无 `.github/workflows/` 发布工作流，也没有标准化的发布包 ZIP 归档与哈希清单生成脚本。每次发版都只能在本地手工打包和抄录哈希，缺少可审计、可复现的 GitHub Releases 草稿发布入口。

## What Changes

- 新增本机可独立运行与复现的发布包归档脚本 `scripts/package_windows_release_zip.ps1`（兼容 Windows PowerShell 5.1 与 PowerShell 7+）：
  - 先对目标发布目录执行 `scripts/test_windows_release.ps1` 逐文件校验，拒绝打包未通过校验或残缺目录；
  - 使用规范化正斜杠（`/`）ZIP 路径与原子临时写入，生成保留顶层 `AliasAgent-<version>-win-x64/` 目录的 `AliasAgent-<version>-win-x64.zip`、UTF-8 无 BOM 的 `AliasAgent-<version>-win-x64.zip.sha256`（64 位小写 SHA-256）及 `AliasAgent-<version>-win-x64-hashes.json`（记录 `version`、`directoryName`、`zipFile`、`zipSha256`、`manifestSha256`、`cliSha256`、`fileCount`）；默认不覆盖已有产物（需显式 `-Force`）；
  - 支持 `-VerifyRoundTrip` 往返解压复核，解压至临时目录后直接复用 `scripts/test_windows_release.ps1 -ExpectedManifestSha256 ... -ExpectedCliSha256 ...` 逐文件核验。
- 新增仅支持手动触发（`workflow_dispatch`）的 GitHub Actions 发布工作流 `.github/workflows/windows-release.yml`：
  - 接收 `version`（严格 semver 校验）、`draft`（默认 `true`）、`prerelease`（默认 `false`），全部经 `env:` 传递并禁止在 `run:` 内直接插值 `${{ github.event.inputs.* }}` 或 `${{ inputs.* }}`；
  - 在 `windows-latest` runner（`defaults.run.shell: pwsh`）上完整准备 `build_windows_release.ps1` 全部前置（`.NET` 按 `global.json`、`Rust >= 1.85`、`Node 22`、`VCPKG_ROOT` + `curl[schannel]:x64-windows` + `zlib:x64-windows`、以及校验固定 SHA-256 的 `tools/rg.exe`），随后执行构建、清单校验、同步等待的 `AliasAgent.Desktop.exe --selftest`、`aliasagent.exe --help`、带往返复核的 ZIP 归档，并经 `gh release create`（`GH_TOKEN`、`--target`、`--title`、`--notes-file`、fail-closed `--draft`）上传三件归档产物。
- 新增本机确定性验证脚本 `scripts/test_windows_release_packaging.ps1`，校验工作流安全/前置契约并在本机对真实只读已校验 Windows 发布目录执行端到端打包、正负例校验与往返解压核验。
- 同步更新 [桌面壳用户指南](../../../Docs/user-guide/desktop-shell.md)（`### 构建完整版本目录` 小节）与 [README.md](../../../README.md)，说明如何本机归档分发包与在 GitHub Actions 手动触发 Release 草稿。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `windows-release-directory`：补充发布目录归档（ZIP + `.sha256` + 关键哈希清单）及手动触发 GitHub Releases 草稿工作流契约。

## Impact

- 新增 `.github/workflows/windows-release.yml`、`scripts/package_windows_release_zip.ps1`、`scripts/test_windows_release_packaging.ps1`，并同步更新 `Docs/user-guide/desktop-shell.md` 与 `README.md`；不修改任何运行时产品二进制行为、数据库结构或日常数据根。
- 用户/维护者体验：在 GitHub Actions 页面点击一次「Run workflow」并填入版本号，即可得到经逐文件校验与 `--selftest` 冒烟的 Release 草稿（含 ZIP、`.sha256` 与双哈希清单）；本机也可直接运行同一归档脚本生成完全一致的分发包。
- 明确验收边界：本机可完整实测归档脚本、双哈希生成、往返解压 + `test_windows_release.ps1` 与 YAML 契约检查；GitHub 云端 runner 实际执行依赖远端仓库推送与 GitHub Actions 环境，不在本机离线验收中宣称已完成云端实跑。
- 适合优先通过 AliasAgent `1.8.2` 开发群（`dev-owner` + `dev-coder` + `dev-reviewer`）完成脚本编写、工作流起草与只读安全/契约审查，再由外部主 Agent 完成本机端到端实测与独立复审。
