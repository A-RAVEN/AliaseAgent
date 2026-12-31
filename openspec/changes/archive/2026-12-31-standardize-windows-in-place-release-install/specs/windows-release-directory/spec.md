## ADDED Requirements

### Requirement: Windows 本机正式版采用固定单目录原地安装与安全升级
Windows 本机正式版安装脚本 `scripts/install_windows_release.ps1` SHALL 将校验通过的发布包安装到固定目录 `%LOCALAPPDATA%\Programs\AliasAgent\app\`，通过 staging 校验与原子替换完成升级，并在替换成功后清理旧版本目录；仓库构建目录 `build\windows-release\` 与对外分发 ZIP 归档 SHALL 保持带版本号结构不变。

#### Scenario: 首次安装与原地升级清理旧版
- **WHEN** 对通过 `test_windows_release.ps1` 校验的新版本目录运行 `scripts/install_windows_release.ps1`
- **THEN** 脚本先备份日常 `aliasagent.db` 与 `config.json`、复制到 `app.staging` 完成包校验与独立数据根 `--selftest` 后原子替换为 `app\`，替换成功后删除 `app.old` 及 `%LOCALAPPDATA%\Programs\AliasAgent\` 下的旧 `AliasAgent-<version>-win-x64` 目录；开发版（`shell\dist`、端口 `16706`、`.aliasagent-dev`）不受任何影响

#### Scenario: 切换或校验失败时自动回滚
- **WHEN** `app.staging` 校验失败或目录重命名切换失败
- **THEN** 原 `app\` 目录保持完整可用（若已移为 `app.old` 则立即还原），不删除任何既有旧版目录或构建产物，并向调用方返回非零退出码与明确原因

#### Scenario: 快捷方式与用户 PATH 同步维护
- **WHEN** 安装成功并启用快捷方式及 `-UpdateUserPath` 维护
- **THEN** 正确更新中文/英文正式版快捷方式指向 `app\AliasAgent.Desktop.exe`（在 Windows PowerShell 5.1 下亦不产生中文文件名乱码）并删除重复的 `AliasAgent.Desktop.lnk`（不改动开发版快捷方式）；用户 `HKCU\Environment\Path` 移除旧 `AliasAgent-*` 条目并保留唯一一条 `%LOCALAPPDATA%\Programs\AliasAgent\app`，其余非 AliasAgent 条目原样不变

#### Scenario: 仓库构建产物与旧备份按保留策略清理
- **WHEN** 启用 `-PruneBuildOutputs` 或 `-PruneBackupsKeep <N>`
- **THEN** `build\windows-release\` 仅保留当前版目录，`build\release-packages\` 保留当前版与上一版完整 ZIP 套件供回退，`backups\` 仅清理超出最近 `N` 份的 `pre-*` 目录且保留 `v15-*`、`v20-*` 等非 `pre-*` 备份

## MODIFIED Requirements

### Requirement: 正式发布沿用实际验收的候选目录
发布流程 SHALL 对同一份带版本号的候选产物完成独立运行和真实群聊验收，记录清单文件及 CLI 的 SHA-256。本机发布安装时 SHALL 以经校验的候选目录为源，核对清单及 CLI 哈希后原地安装至固定目录 `%LOCALAPPDATA%\Programs\AliasAgent\app\`，并保留上一版归档 ZIP 维持可回退性。更换或重新构建候选后 SHALL 对新产物重新验收。

#### Scenario: 验收后原样安装至固定目录
- **WHEN** 候选包已完成清单与 CLI 双哈希核验并执行 `scripts/install_windows_release.ps1`
- **THEN** `%LOCALAPPDATA%\Programs\AliasAgent\app\` 内清单及 CLI 哈希与验收记录一致，旧的带版本号安装目录被清理，仓库 `build\release-packages\` 保留当前版与上一版 ZIP 归档

#### Scenario: 交付内容与已验收的内容不同
- **WHEN** 候选副本中的文件被篡改或哈希与传入的预期清单/CLI 哈希不符
- **THEN** `scripts/install_windows_release.ps1` 在写入目标安装目录前即校验失败并中止，原安装目录保持不变
