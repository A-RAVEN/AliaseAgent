## 1. 实施前审查与准备

- [ ] 1.1 启动独立只读子 Agent 对本 change（`proposal.md`、`design.md`、`specs/`、`tasks.md`）对照 `scripts/build_windows_release.ps1`、`scripts/test_windows_release.ps1` 与 `windows-release-directory` 主规格执行前审，核实安全边界（防命令注入、默认草稿、不改写源目录）并修订工件。

## 2. 归档脚本、工作流与文档实现（优先交由 AliasAgent 开发群执行）

- [ ] 2.1 编写 `scripts/package_windows_release_zip.ps1`（兼容 Windows PowerShell 5.1）：先运行 `test_windows_release.ps1` 门禁，校验目录名/清单版本号与 semver 正则，打包保留顶层 `AliasAgent-<version>-win-x64/` 的 ZIP、`.sha256` 与 `-hashes.json`（含 `manifestSha256` / `cliSha256` / `zipSha256`），实现 `-VerifyRoundTrip` 临时目录解压与复核，不修改源发布目录。
- [ ] 2.2 编写 `.github/workflows/windows-release.yml`：仅 `workflow_dispatch` 触发（`version`、`draft=true`、`prerelease=false`），最小权限 `contents: write`，全部用户输入经 `env:` 传递并做 semver 校验，串联 `build_windows_release.ps1`、`test_windows_release.ps1`、`AliasAgent.Desktop.exe --selftest`、`aliasagent.exe --help`、`package_windows_release_zip.ps1 -VerifyRoundTrip` 与 `gh release create` 上传三件归档产物。
- [ ] 2.3 编写本机验证脚本 `scripts/test_windows_release_packaging.ps1`，自动检查工作流 YAML 契约（触发器、默认草稿、防直接 inputs 插值、脚本串联）、负例（损坏发布目录副本拒打 ZIP 且零残余输出）与正例（对真实只读已校验发布目录执行 `-VerifyRoundTrip` 打包、双哈希比对与清理）。
- [ ] 2.4 同步更新发布说明文档（`Docs/user-guide/` 对应文档与 `README.md` 索引），写明本机归档命令、GitHub Actions 手动触发步骤与草稿发布核对项。

## 3. 本机端到端验收与独立复审

- [ ] 3.1 在本机对真实已安装且经校验的只读 Windows 发布目录（如 `%LOCALAPPDATA%\Programs\AliasAgent\AliasAgent-1.8.2-win-x64`，不修改源目录）运行 `scripts/test_windows_release_packaging.ps1`，核实正例（ZIP + `.sha256` + `-hashes.json` + 往返解压 `test_windows_release.ps1` 全部通过）、负例（损坏副本非零退出无残余 ZIP）与 YAML 契约检查全绿，并如实记录「GitHub 云端 runner 实际执行须待用户推送远端后手动触发」的客观边界。
- [ ] 3.2 核对文档中命令路径、参数名与脚本实际一致；同步回归手册（`python scripts/sync_regression_cases.py --check`）、源码检查（`python scripts/check_native_sources.py`）与 `openspec validate add-github-releases-workflow --strict`，由未参与实施的独立子 Agent 完成交付复审并获 `VERDICT: PASS`。
