## ADDED Requirements

### Requirement: 发布目录标准化 ZIP 归档与双哈希校验清单

发布工具链 SHALL 提供独立归档脚本，仅在目标 Windows x64 发布目录通过逐文件清单校验后，才将其封装为保留顶层版本目录结构的 ZIP 归档、对应 `.sha256` 文件与结构化哈希清单（至少记录版本号、`release-manifest.json` SHA-256、`aliasagent.exe` SHA-256 与 ZIP SHA-256），且 MUST NOT 写入或修改源发布目录。支持往返解压并复核逐文件校验。

#### Scenario: 已校验发布目录无损归档与往返复核

- **WHEN** 对一个通过 `test_windows_release.ps1` 的只读 Windows 发布目录运行归档脚本并启用往返校验
- **THEN** 输出目录 SHALL 生成 `AliasAgent-<version>-win-x64.zip`、对应 `.sha256` 与 `-hashes.json`，源发布目录保持零改动；解压归档后顶层目录名与版本一致、逐文件清单校验通过，且清单与 CLI 的 SHA-256 与源目录完全一致

#### Scenario: 损坏或篡改目录被拒绝归档

- **WHEN** 对缺失必需文件或哈希不匹配的发布目录副本运行归档脚本
- **THEN** 脚本 SHALL 以非零退出码拒绝打包并指出校验失败，且 SHALL NOT 在输出目录留下对应的 ZIP 或哈希文件

### Requirement: 仅手动触发的 GitHub Releases 草稿发布工作流

仓库 SHALL 提供仅通过 `workflow_dispatch` 手动触发的 Windows Release GitHub Actions 工作流：严格按 semver 校验版本号输入、经环境变量传递用户输入防止命令注入、依次执行标准发布构建、逐文件清单校验、无窗口 `--selftest`、CLI 帮助校验与带往返复核的 ZIP 归档，并默认以草稿（`draft: true`）形式上传至 GitHub Releases。

#### Scenario: 工作流契约满足手动触发、草稿默认与防注入边界

- **WHEN** 静态核查 `.github/workflows/windows-release.yml`
- **THEN** 工作流 SHALL 仅声明 `workflow_dispatch` 触发、默认 `draft: true`、通过 `env:` 而非直接 `${{ github.event.inputs.* }}` 命令行插值消费用户输入，并串联标准构建、清单校验、自检与 ZIP 归档脚本
