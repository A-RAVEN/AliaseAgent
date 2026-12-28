# Stage J3 (`add-github-releases-workflow`) 执行与验收记录

> 仅修改脚本、工作流与文档，不触碰运行时二进制或用户数据根；所有实测均针对只读源发布目录 `AliasAgent-1.8.2-win-x64` 并以目录指纹校验零改动。

## 1. 实施前审查与修订
- 独立前审子 Agent `b42891cc` 提出 5 项修订意见（补齐 CI `tools/rg.exe` 真实 SHA-256 预装、`VCPKG_ROOT` + `curl[schannel]`/`zlib`、`defaults.run.shell: pwsh`、真实 lockfile 路径、同步等待 `--selftest`、`gh release create` 目标提交/标题/说明与 fail-closed 草稿、双禁止 `${{ github.event.inputs.* }}` 与 `${{ inputs.* }}` 插值、PS 5.1 UTF-8 无 BOM + 正斜杠 ZIP + 原子落盘 + `test_windows_release.ps1` 双哈希参数复用、文档目标明确为 `Docs/user-guide/desktop-shell.md` 与 `README.md`），全部修订后复核 **`VERDICT: PASS`**。

## 2. AliasAgent 开发群实施与外审补齐
- 经唯一开发版外部调用者 `92476551-7d34-473d-af25-a3423fda9f28` 打开开发群 `实战·阶段J3 GitHub Releases 归档流`（`5a664ab8-7ece-4aa8-81c1-49b831a46a4e`，套用 `dev-owner` / `dev-coder` / `dev-reviewer` 预设），由 `开发群主` 拆解派工 `Wf4f0b522-2a15-4e85-a006-386a0bf3d7f2`、`开发编码员` 编写完成 `scripts/package_windows_release_zip.ps1` 与 `.github/workflows/windows-release.yml`（达 480 秒等待上限后优雅关闭开发版，`ALERTS=0`）。
- 外部主 Agent 审计并修复 2 处实际缺陷，随后补齐任务 `2.3` 与 `2.4`：
  1. `scripts/package_windows_release_zip.ps1`：补入 `release-manifest.json` 自身至 ZIP（572 清单文件 + `release-manifest.json` = 573 条目，防止 `-VerifyRoundTrip` 缺清单失败）；静音 `test_windows_release.ps1` 门禁标准输出以保证脚本输出纯 JSON；修复 Windows PowerShell 5.1 下 `ZipArchiveMode::Create` 访问 `.Entries.Count` 触发 `PropertyNotFoundStrict` 的缺陷（改用写入计数并在关档后只读复核 `OpenRead().Entries.Count`）；
  2. `.github/workflows/windows-release.yml`：使用真实核验过的官方 `BurntSushi/ripgrep` 14.1.1 Windows x64 归档与 SHA-256（`d0f534024c42afd6cb4d38907c25cd2b249b79bbe6cc1dbee8e3e37c2b6e25a1`），将 vcpkg 缓存路径绑定 `${{ env.VCPKG_ROOT }}\installed`、ffmpeg 缓存键绑定 `hashFiles('scripts/windows_decoder.json')`；
  3. 新增 `scripts/test_windows_release_packaging.ps1`（O(N) 逐行 YAML 扫描器 + 负例 + 只读正例 + 源目录指纹比对）；
  4. 同步更新 `Docs/user-guide/desktop-shell.md`（`### 构建完整版本目录`）与 `README.md`。

## 3. 本机端到端验收（`3.1`）
- 在本机 Windows PowerShell 5.1（本机未装 `pwsh.exe`）对真实已安装只读目录 `%LOCALAPPDATA%\Programs\AliasAgent\AliasAgent-1.8.2-win-x64`（572 文件）运行 `scripts/test_windows_release_packaging.ps1`：
  - `[PASS]` YAML 契约检查通过（另经 Python `yaml.safe_load` 语法校验通过，仅 `workflow_dispatch`、`draft=true`、`defaults.run.shell: pwsh`、`run:` 内零 `inputs`/`github.event.inputs` 直接插值、含 `tools/rg.exe` 真实 SHA-256、`VCPKG_ROOT`/`curl[schannel]:x64-windows`、`Start-Process --selftest -Wait`、`build_windows_release.ps1`、`package_windows_release_zip.ps1 -VerifyRoundTrip`、`gh release create --draft`）；
  - `[PASS]` 负例 A：输出目录位于源目录内被拒且未创建目录；
  - `[PASS]` 负例 B：损坏发布目录副本在门禁即被拒绝且输出目录零残余；
  - `[PASS]` 正例：成功产出规范化 573 条全正斜杠条目 ZIP、UTF-8 无 BOM 且 LF 的 `.sha256` 与 `-hashes.json`（双哈希与源目录一致），`-VerifyRoundTrip` 解压并经 `test_windows_release.ps1 -ExpectedManifestSha256 ... -ExpectedCliSha256 ...` 逐文件复核通过；
  - `[PASS]` 负例 C：未传 `-Force` 拒绝覆盖已有产物且保持原文件内容不变；
  - `[PASS]` 源发布目录前后指纹完全一致（`71a7760d165414cff072e9ede68899f2c35bd61527dcae1fed070b41ab5abd71`），临时目录已清理。
- 静态检查全通过：`openspec validate add-github-releases-workflow --strict`、`python scripts/sync_regression_cases.py --check`（2,922）、`python scripts/check_native_sources.py`（4,704 文件）。
- **客观验证边界（如实记录）**：GitHub Actions 云端 `windows-latest` runner 实际构建、冷缓存下载与 `gh release create` 须待用户推送远端仓库并在 GitHub Actions 页面手动触发 `workflow_dispatch` 后方可实跑验证，本机测试不替代云端首跑结果。

## 4. 独立后审（`3.2`）
- 独立后审子 Agent `b711bcc8` 逐行核查 `scripts/package_windows_release_zip.ps1`、`.github/workflows/windows-release.yml`（Python `yaml.safe_load` 解析与全 18 步 `run:` 零 `${{ ... }}` 插值核查）、`scripts/test_windows_release_packaging.ps1`、`Docs/user-guide/desktop-shell.md` 与 `README.md`（零断链），亲跑不带 `-ProgramRoot` 的 `scripts/test_windows_release_packaging.ps1`（自动探测只读 `AliasAgent-1.8.2-win-x64`，全部 7 项 `[PASS]`，源目录指纹 `71a7760d...` 零变化）及全部静态校验，返回 **`VERDICT: PASS`**。
