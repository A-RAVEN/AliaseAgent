## Context

1. `openspec/specs/windows-release-directory/spec.md` 已规定 Windows x64 独立发布目录的完整校验体系（`release-manifest.json` 逐文件 SHA-256、同时交付 `aliasagent.exe`、发布时记录并核对清单文件及 CLI 的 SHA-256）。
2. `scripts/build_windows_release.ps1` 经前审核实依赖以下真实构建前置：
   - `tools/rg.exe`（在 `.gitignore` 中被忽略、未入库，构建脚本无条件拷贝至发布目录 `tools/rg.exe`）；
   - `$env:VCPKG_ROOT`（GitHub `windows-latest` 默认仅提供 `VCPKG_INSTALLATION_ROOT`）及 classic 模式下的 `curl[schannel]:x64-windows` 与 `zlib:x64-windows`；
   - `pwsh`（PowerShell 7+，`scripts/prepare_video_decoder.ps1` 调用无 `-UseBasicParsing` 的 `Invoke-WebRequest`，在无 IE 初始化的无头 Windows Server 上须走 `pwsh`）；
   - `.NET` 按 `global.json` 钉住 `11.0.100`、`Rust >= 1.85`（`edition = "2024"`，`x86_64-pc-windows-msvc`）、`Node 22`（`web/package-lock.json`）、VS 2022/CMake（`vswhere.exe` 自动探测）。
3. `AliasAgent.Desktop.csproj` 为 `<OutputType>WinExe</OutputType>`，在 PowerShell 中直接 `& $exe --selftest` 不会阻塞等待退出码，必须使用同步等待调用（`Start-Process -Wait -PassThru -NoNewWindow` 并检查 `$proc.ExitCode`）。

## Goals / Non-Goals

- **Goals**：
  - 将“打包归档 + 双哈希清单 + 往返校验”抽离到独立、兼容 PS 5.1 与 `pwsh` 的 `scripts/package_windows_release_zip.ps1`；
  - 提供最小权限、仅手动触发（`workflow_dispatch`）、默认草稿（`draft: true`）、补齐全部真实 runner 前置与防注入约束的 `.github/workflows/windows-release.yml`；
  - 提供本机自动化验证脚本 `scripts/test_windows_release_packaging.ps1`，同时验证 YAML 安全/前置契约和真实只读发布目录的端到端 ZIP 打包与往返还原校验；
  - 同步更新 `Docs/user-guide/desktop-shell.md` 与 `README.md`。
- **Non-Goals**：
  - 不开启 `push` / `tag` 自动发布，不自动执行 `git push` 或修改远端仓库；
  - 不改变 `scripts/build_windows_release.ps1` 已有的目录布局与 `release-manifest.json` 契约；
  - 不在无 GitHub Actions 环境的本机伪造云端 runner 通过结果。

## Decisions

1. **本机归档脚本（`scripts/package_windows_release_zip.ps1`）**：
   - 参数：`-ProgramRoot`（必填）、`-OutputDirectory`（必填）、`-VerifyRoundTrip`（开关）、`-Force`（开关，默认存在目标文件时拒绝覆盖、绝不留残缺产物）。
   - **源目录隔离检查**：用规范化完整路径加尾 `\` 校验（`$outFull -eq $rootFull -or $outFull.StartsWith($rootFull + '\', [StringComparison]::OrdinalIgnoreCase)`），禁止 `-OutputDirectory` 等于或位于 `-ProgramRoot` 内部，同时不误拒同级目录如 `AliasAgent-1.8.2-win-x64-out`。
   - **前置门禁**：先执行 `scripts/test_windows_release.ps1 -ProgramRoot $ProgramRoot`，非零退出立即中止，不产出任何 ZIP 或哈希文件。
   - **版本与清单核对**：从 `release-manifest.json` 读取 `version`（校验 semver 正则与源目录名 `AliasAgent-<version>-win-x64` 一致），计算小写 64 位 `manifestSha256`、`cliSha256` 及 `fileCount = @($manifest.files).Count`。
   - **规范化 ZIP 与原子落盘**：使用 `[System.IO.Compression.ZipFile]::Open` + `CreateEntryFromFile` 按排序后的相对路径写入统一正斜杠（`/`）条目 `AliasAgent-<version>-win-x64/<relPath>`；先写入输出目录内的临时文件，待打包（及可选 `-VerifyRoundTrip`）全部通过后再原子移动为最终三件制品（失败时清理临时文件）：
     - `AliasAgent-<version>-win-x64.zip`
     - `AliasAgent-<version>-win-x64.zip.sha256`（UTF-8 无 BOM：`[System.IO.File]::WriteAllText(..., [System.Text.UTF8Encoding]::new($false))`，格式 `<64位小写hex>  AliasAgent-<version>-win-x64.zip` + `\n`）
     - `AliasAgent-<version>-win-x64-hashes.json`（UTF-8 无 BOM，含 `version`、`directoryName`、`zipFile`、`zipSha256`、`manifestSha256`、`cliSha256`、`fileCount`）
   - **往返解压核验（`-VerifyRoundTrip`）**：在独立临时目录解压 ZIP，核实顶层目录 `AliasAgent-<version>-win-x64` 存在，直接调用 `scripts/test_windows_release.ps1 -ProgramRoot $extractedDir -ExpectedManifestSha256 $manifestSha256 -ExpectedCliSha256 $cliSha256`（复用其既有 `Accepted` 参数集），最后清理临时解压目录。
2. **GitHub Actions 手动草稿工作流（`.github/workflows/windows-release.yml`）**：
   - 仅触发 `on: workflow_dispatch`，输入 `version`（required string）、`draft`（boolean，default `true`）、`prerelease`（boolean，default `false`）；最小权限 `permissions: { contents: write }`；`defaults.run.shell: pwsh`。
   - **防注入约束**：所有 `inputs` 与 `github.sha` 均经 `env:` 传入步骤，**禁止**在 `run:` 内直接出现 `${{ github.event.inputs.* }}` 或 `${{ inputs.* }}`；首步校验 `version` 匹配 `\A[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z]+(?:[.-][0-9A-Za-z]+)*)?\z`、`draft` 与 `prerelease` 匹配 `\A(true|false)\z`。
   - **完整 runner 前置**：
     - `actions/checkout`；
     - `actions/setup-dotnet`（`global-json-file: global.json`）；
     - `actions/setup-node`（Node 22 + cache `web/package-lock.json`）；
     - Rust stable toolchain（`>= 1.85`，`x86_64-pc-windows-msvc` + cache `rust/Cargo.lock`）；
     - 配置 `$env:VCPKG_ROOT = $env:VCPKG_INSTALLATION_ROOT` 并安装 `curl[schannel]:x64-windows`、`zlib:x64-windows`（配缓存）；
     - 下载官方固定版本 `BurntSushi/ripgrep` Windows x64 归档、按钉死 SHA-256 校验后提取至 `tools/rg.exe`；
     - 缓存 `build/ffmpeg-win64.zip` 供 `prepare_video_decoder.ps1` 复用。
   - **构建、自检、归档与草稿发布**：
     - 调用 `scripts/build_windows_release.ps1 -Version $env:RELEASE_VERSION -OutputRoot ...`；
     - 用 `Start-Process -FilePath ... -ArgumentList '--selftest' -Wait -PassThru -NoNewWindow` 同步等待并校验 `ExitCode -eq 0`；
     - 调用 `aliasagent.exe --help` 校验退出码 0；
     - 调用 `scripts/package_windows_release_zip.ps1 -ProgramRoot ... -OutputDirectory ... -VerifyRoundTrip`；
     - 用 `GH_TOKEN: ${{ secrets.GITHUB_TOKEN }}` 调用 `gh release create "v$env:RELEASE_VERSION" --target "$env:RELEASE_TARGET" --title "AliasAgent v$env:RELEASE_VERSION" --notes-file ...`（默认附加 `--draft`，仅当 `$env:RELEASE_DRAFT -eq 'false'` 时不加；`$env:RELEASE_PRERELEASE -eq 'true'` 时附加 `--prerelease`），notes 文件包含版本号、提交 SHA、`manifestSha256`、`cliSha256`、`zipSha256` 及“CI 草稿须经独立验收后方可对外发布”的提示，并上传三件产物。
3. **本机自动化验证（`scripts/test_windows_release_packaging.ps1`）**：
   - 校验 `.github/workflows/windows-release.yml` 契约：① 仅 `workflow_dispatch` 触发；② `draft` 默认 `true`、`defaults.run.shell: pwsh`；③ 禁止 `run:` 内直接出现 `${{ github.event.inputs.* }}` 或 `${{ inputs.* }}`；④ 含 `tools/rg.exe` 与 `VCPKG_ROOT` / `curl[schannel]:x64-windows` 准备、`Start-Process` 同步 `--selftest`、`gh release create`、`build_windows_release.ps1`、`package_windows_release_zip.ps1`。
   - 负例验证：复制损坏/篡改清单的临时发布目录副本，确认 `package_windows_release_zip.ps1` 非零退出且输出目录零残余 ZIP/哈希文件；并验证不带 `-Force` 时拒绝覆盖已有产物、`-OutputDirectory` 在 `-ProgramRoot` 内时被拒。
   - 正例验证：对本机已校验只读发布目录（默认探测最新已安装版本如 `AliasAgent-1.8.2-win-x64` 或由 `-ProgramRoot` 传入，绝不改源目录）在临时目录运行 `package_windows_release_zip.ps1 -VerifyRoundTrip`，验证三件产物均 UTF-8 无 BOM、ZIP 条目全为正斜杠、`.sha256` 吻合、`-hashes.json` 双哈希与源目录一致、往返解压通过 `test_windows_release.ps1`，结束清理临时目录。

## Risks / Trade-offs

- **云端 Runner 首次冷构建耗时**：`vcpkg install` 与 Rust/Catch2 首次编译在无缓存时较慢，工作流配置了锁定依赖缓存并明确云端首跑由用户推送远端后手动触发 `workflow_dispatch` 验证。
- **固定 `rg.exe` 版本与哈希维护**：采用钉死版本与 SHA-256 校验防止供应链漂移；后续升级 `ripgrep` 版本时同步更新工作流中的版本号与 SHA-256 常量即可。

## Acceptance & User Path

- **用户看到什么**：本机运行 `package_windows_release_zip.ps1` 可一键把已校验发布目录打成规范化 ZIP + `.sha256` + `-hashes.json`；推到 GitHub 后在 Actions 页面手动输入版本号即可生成待审核的 Release 草稿（默认不对外公开）。
- **失败判据**：损坏目录被成功打包、ZIP 条目含反斜杠或往返校验失败、输出文件带 UTF-8 BOM、工作流允许 `push` 自动发布或存在 `${{ github.event.inputs.* }}`/`${{ inputs.* }}` 直接 `run:` 插值或缺少 `tools/rg.exe`/`VCPKG_ROOT`/同步 `--selftest`，均判整体失败。
