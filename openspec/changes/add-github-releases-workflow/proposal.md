## Why

当前项目已有成熟的本机 Windows 独立发布目录构建与逐文件校验脚本（`scripts/build_windows_release.ps1` 与 `scripts/test_windows_release.ps1`），但仓库根目录尚无 `.github/workflows/` 发布工作流，也没有标准化的发布包 ZIP 归档与哈希清单生成脚本。每次发版都只能在本地手工打包和抄录哈希，缺少可审计、可复现的 GitHub Releases 草稿发布入口。

## What Changes

- 新增本机可独立运行与复现的发布包归档脚本 `scripts/package_windows_release_zip.ps1`：
  - 先对目标发布目录执行 `scripts/test_windows_release.ps1` 逐文件校验，拒绝打包未通过校验或残缺目录；
  - 输出 `AliasAgent-<version>-win-x64.zip`、`AliasAgent-<version>-win-x64.zip.sha256` 及 `AliasAgent-<version>-win-x64-hashes.json`（记录 `version`、`release-manifest.json` SHA-256、`aliasagent.exe` SHA-256 与 ZIP SHA-256，对齐 `windows-release-directory` 规格的双哈希验收要求）；
  - 可选开启往返解压验证（`-VerifyRoundTrip`），解压至临时目录并再次运行 `test_windows_release.ps1` 确认压缩包无损。
- 新增仅支持手动触发（`workflow_dispatch`）的 GitHub Actions 发布工作流 `.github/workflows/windows-release.yml`：
  - 接收 `version`（严格 semver 校验，与 `build_windows_release.ps1` 一致）、`draft`（默认 `true`）、`prerelease`（默认 `false`）输入，绝不在普通 `push` 上自动发版；
  - 在 `windows-latest` runner 上依次调用 `scripts/build_windows_release.ps1`、`scripts/test_windows_release.ps1`、`AliasAgent.Desktop.exe --selftest`、`aliasagent.exe --help`、`scripts/package_windows_release_zip.ps1 -VerifyRoundTrip`，最终仅上传至 GitHub Release 草稿（默认 `draft: true`）。
- 新增本机确定性验证脚本 `scripts/test_windows_release_packaging.ps1`，校验工作流契约并在本机对真实已校验 Windows 发布目录执行端到端打包、哈希比对与往返解压核验。
- 更新发布说明文档（`Docs/user-guide/` 对应发布指南或 `README.md` 索引），说明如何本机打包归档与在 GitHub Actions 手动触发 Release 草稿。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `windows-release-directory`：补充发布目录归档（ZIP + `.sha256` + 关键哈希清单）及手动触发 GitHub Releases 草稿工作流契约。

## Impact

- 新增 `.github/workflows/windows-release.yml`、`scripts/package_windows_release_zip.ps1`、`scripts/test_windows_release_packaging.ps1`，并同步更新发布说明文档；不修改任何运行时产品二进制行为、数据库结构或日常数据根。
- 用户/维护者体验：在 GitHub Actions 页面点击一次「Run workflow」并填入版本号，即可得到经逐文件校验与 `--selftest` 冒烟的 Release 草稿（含 ZIP、`.sha256` 与双哈希清单）；本机也可直接运行同一归档脚本生成完全一致的分发包。
- 明确验收边界：本机可完整实测归档脚本、双哈希生成、往返解压 + `test_windows_release.ps1` 与 YAML 契约检查；GitHub 云端 runner 实际执行依赖远端仓库推送与 GitHub Actions 环境，不在本机离线验收中宣称已完成云端实跑。
- 适合优先通过 AliasAgent `1.8.2` 开发群（`dev-owner` + `dev-coder` + `dev-reviewer`）完成脚本编写、工作流起草与只读安全/契约审查，再由外部主 Agent 完成本机端到端实测与独立复审。
