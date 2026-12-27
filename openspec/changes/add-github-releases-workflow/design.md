## Context

1. `openspec/specs/windows-release-directory/spec.md` 已规定 Windows x64 独立发布目录的完整校验体系（`release-manifest.json` 逐文件 SHA-256、同时交付 `aliasagent.exe`、发布时记录并核对清单文件及 CLI 的 SHA-256）。
2. `scripts/build_windows_release.ps1` 已通过阶段 E 的 `vswhere.exe` 与 PowerShell 5.1 兼容加固，可在干净 Windows x64 环境构建并由 `scripts/test_windows_release.ps1` 逐文件核验。
3. 目前仓库尚无 `.github/workflows/` 目录，也没有把发布目录封装为带 `.sha256` 与双哈希元数据 ZIP 归档的标准脚本。

## Goals / Non-Goals

- **Goals**：
  - 将“打包归档 + 哈希清单 + 往返校验”抽离到独立、可本机复现的 PowerShell 脚本 `scripts/package_windows_release_zip.ps1`，避免把复杂逻辑塞进无法本机执行的 YAML 行内脚本；
  - 提供最小权限、仅手动触发（`workflow_dispatch`）、默认创建草稿（`draft: true`）的 `.github/workflows/windows-release.yml`；
  - 提供本机自动化验证脚本 `scripts/test_windows_release_packaging.ps1`，同时验证 YAML 安全/参数契约和真实发布目录的端到端 ZIP 打包与往返还原校验；
  - 同步更新发布文档，明确本机归档命令与 GitHub Releases 手动触发步骤。
- **Non-Goals**：
  - 不开启 `push` / `tag` 自动发布，不自动执行 `git push` 或修改远端仓库；
  - 不改变 `scripts/build_windows_release.ps1` 已有的目录布局与 `release-manifest.json` 契约；
  - 不在无 GitHub Actions 环境的本机伪造云端 runner 通过结果。

## Decisions

1. **本机脚本优先原则（`scripts/package_windows_release_zip.ps1`）**：
   - 参数：`-ProgramRoot`（必填，指向 `AliasAgent-<version>-win-x64` 目录）、`-OutputDirectory`（必填，输出目录，必须与 `-ProgramRoot` 隔离且不写脏发布目录）、`-VerifyRoundTrip`（开关，默认关闭或由工作流与测试显式开启）。
   - 前置门禁：先调用 `scripts/test_windows_release.ps1 -ProgramRoot $ProgramRoot`，校验不通过直接非零退出，不生成半成品 ZIP。
   - 从 `release-manifest.json` 读取 `version`（校验与目录名 `AliasAgent-<version>-win-x64` 及 semver 正则一致，防止错标版本）。
   - 使用 `.NET` `System.IO.Compression.ZipFile`（兼容 Windows PowerShell 5.1 与 PowerShell 7+，且保留顶层 `AliasAgent-<version>-win-x64/` 根目录，避免解压散落满目录）生成 `AliasAgent-<version>-win-x64.zip`。
   - 输出三件脱敏制品：
     - `AliasAgent-<version>-win-x64.zip`
     - `AliasAgent-<version>-win-x64.zip.sha256`（标准 `<64位小写SHA256>  AliasAgent-<version>-win-x64.zip` 格式，UTF-8 无 BOM）
     - `AliasAgent-<version>-win-x64-hashes.json`（含 `version`、`directoryName`、`zipFile`、`zipSha256`、`manifestSha256`、`cliSha256`、`fileCount`）
   - 启用 `-VerifyRoundTrip` 时，在临时目录解压 ZIP，核对解压后存在 `AliasAgent-<version>-win-x64`，再对该解压目录执行 `scripts/test_windows_release.ps1` 与 `manifestSha256`/`cliSha256` 逐字节复核，清理临时解压目录后才宣布成功。
2. **GitHub Actions 手动草稿工作流（`.github/workflows/windows-release.yml`）**：
   - 仅触发 `on: workflow_dispatch`，输入：
     - `version`（required string，首步脚本按 `build_windows_release.ps1` 同一正则校验，防注入）；
     - `draft`（boolean，default `true`）；
     - `prerelease`（boolean，default `false`）。
   - 最小权限：`permissions: { contents: write }`（仅发布 Release 所需）。
   - 运行环境：`runs-on: windows-latest`，配置 .NET（遵循 `global.json`）、Node.js、Rust、CMake/vcpkg（按项目构建前置），调用 `scripts/build_windows_release.ps1 -Version ...` → `AliasAgent.Desktop.exe --selftest` → `aliasagent.exe --help` → `scripts/package_windows_release_zip.ps1 -VerifyRoundTrip` → 使用 `gh release create "v$version"`（仅传环境变量，绝不把 `github.event.inputs.*` 直接插值进 shell 命令行以防命令注入）上传三件归档产物与哈希说明。
3. **本机自动化验证（`scripts/test_windows_release_packaging.ps1`）**：
   - 解析并校验 `.github/workflows/windows-release.yml`：① 仅 `workflow_dispatch` 触发；② `draft` 默认 `true`；③ 无未转义的 `${{ github.event.inputs.* }}` 直接拼接在 `run:` 命令内（全部经 `env:` 传递）；④ 引用了 `build_windows_release.ps1`、`test_windows_release.ps1`、`--selftest`、`package_windows_release_zip.ps1`。
   - 负例验证：对一个缺失/篡改清单的临时副本调用 `package_windows_release_zip.ps1`，确认返回非零退出码且不产出 ZIP。
   - 正例验证：对本机已校验的只读 Windows 发布目录（默认探测最新已安装版本或由参数 `-ProgramRoot` 传入，绝不修改源目录）在临时目录运行 `package_windows_release_zip.ps1 -VerifyRoundTrip`，验证生成三件制品、`.sha256` 校验吻合、`-hashes.json` 中的 `manifestSha256` / `cliSha256` 与源目录完全一致、往返解压通过 `test_windows_release.ps1`，测试结束清理临时输出目录。

## Risks / Trade-offs

- **云端 Runner 依赖与缓存耗时**：Windows runner 首次安装 vcpkg/Catch2 依赖可能较慢，工作流应配置合理缓存键（`Cargo.lock` / `package-lock.json` / vcpkg cache）并如实标注首次云端实跑需由用户在 GitHub 仓库推送后手动触发一次 `workflow_dispatch` 确认。
- **脚本注入防护**：`version` 输入在传入任何构建或 `gh` 命令前必须经环境变量传递并严格匹配 semver 正则 `\A[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z]+(?:[.-][0-9A-Za-z]+)*)?\z`。

## Acceptance & User Path

- **用户看到什么**：本机运行 `package_windows_release_zip.ps1` 可一键把已校验发布目录打成带顶层目录的 ZIP + `.sha256` + `-hashes.json`；推到 GitHub 后在 Actions 页面手动输入版本号即可生成待审核的 Release 草稿（默认不直接对外公开）。
- **失败判据**：未通过 `test_windows_release.ps1` 的损坏目录被成功打包、ZIP 解压散落或往返校验失败、工作流允许 `push` 自动发布或存在 `${{ github.event.inputs.* }}` 直接 shell 插值漏洞，均判整体失败。
