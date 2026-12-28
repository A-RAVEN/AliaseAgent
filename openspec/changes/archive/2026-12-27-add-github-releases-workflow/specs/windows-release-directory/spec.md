## ADDED Requirements

### Requirement: 发布目录标准化 ZIP 归档与双哈希校验清单

发布工具链 SHALL 提供独立归档脚本，仅在目标 Windows x64 发布目录通过逐文件清单校验后，才将其封装为保留顶层版本目录结构、条目路径统一使用正斜杠的 ZIP 归档、UTF-8 无 BOM 的 `.sha256` 文件与结构化哈希清单（至少记录版本号、目录名、`release-manifest.json` 小写 SHA-256、`aliasagent.exe` 小写 SHA-256、ZIP 小写 SHA-256 与文件数），且 MUST NOT 写入或修改源发布目录。支持往返解压并复用 `test_windows_release.ps1` 核对双哈希与逐文件清单。

#### Scenario: 已校验发布目录无损归档与往返复核

- **WHEN** 对一个通过 `test_windows_release.ps1` 的只读 Windows 发布目录运行归档脚本并启用往返校验
- **THEN** 输出目录 SHALL 生成 `AliasAgent-<version>-win-x64.zip`、UTF-8 无 BOM 的 `.sha256` 与 `-hashes.json`，源发布目录保持零改动；ZIP 条目路径均为正斜杠，解压后顶层目录名与版本一致、经 `test_windows_release.ps1` 核对逐文件清单及清单/CLI 双哈希全部吻合

#### Scenario: 损坏目录、目录包含冲突或未授权覆盖均被拒绝

- **WHEN** 对缺失/篡改文件的发布目录副本、将输出目录指向源发布目录内部、或在未传 `-Force` 时重复写入已存在归档路径运行归档脚本
- **THEN** 脚本 SHALL 以非零退出码拒绝打包并指出具体原因，且 SHALL NOT 留下残缺 ZIP 或破坏既有文件

### Requirement: 仅手动触发的 GitHub Releases 草稿发布工作流

仓库 SHALL 提供仅通过 `workflow_dispatch` 手动触发的 Windows Release GitHub Actions 工作流：严格校验 `version`（semver）及 `draft`/`prerelease`（布尔值）、全部用户输入经 `env:` 传递并禁止在 `run:` 内直接插值 `${{ github.event.inputs.* }}` 或 `${{ inputs.* }}`、完整准备 `build_windows_release.ps1` 所需构建前置（含固定 SHA-256 校验的 `tools/rg.exe`、`VCPKG_ROOT` 与 `curl[schannel]`/`zlib`、`pwsh`、`global.json` .NET、Rust 与 Node）、依次执行标准发布构建、逐文件清单校验、同步等待的无窗口 `--selftest`、CLI 帮助校验与带往返复核的 ZIP 归档，并默认以草稿（`draft: true`）形式绑定目标提交 SHA 上传至 GitHub Releases。

#### Scenario: 工作流契约满足手动触发、草稿默认、完整前置与防注入边界

- **WHEN** 静态核查 `.github/workflows/windows-release.yml`
- **THEN** 工作流 SHALL 仅声明 `workflow_dispatch` 触发、默认 `draft: true`、配置 `pwsh` 与 `tools/rg.exe` / `VCPKG_ROOT` 准备步骤、禁止 `run:` 内直接插值 `${{ github.event.inputs.* }}` 或 `${{ inputs.* }}`，并串联标准构建、同步等待的 `--selftest`、往返 ZIP 归档与 `gh release create`
