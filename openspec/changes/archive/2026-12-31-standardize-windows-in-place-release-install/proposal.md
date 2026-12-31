## Why

当前 Windows 正式版没有统一安装脚本，每次发版都会在 `%LOCALAPPDATA%\Programs\AliasAgent\` 下新建一个 `AliasAgent-<version>-win-x64\` 目录，导致：
1. **旧版目录越堆越多**：本机曾堆积 13 个带版本号目录（3.05 GB，现仍留 `AliasAgent-1.7.0-win-x64` 与 `AliasAgent-1.8.8-win-x64`）。
2. **快捷方式与 PATH 长期指向旧版**：开始菜单和任务栏的中文快捷方式 `AliasAgent 正式版.lnk` 未更新，且 PowerShell 5.1 中 `WScript.Shell.CreateShortcut()` 对中文文件名会损坏；用户 `PATH` 中没有固定 CLI 入口，外部 Agent 找不到最新 `aliasagent.exe`。
3. **仓库构建产物与旧备份堆积**：`build\windows-release\`（6 个旧目录，1.45 GB）、`build\release-packages\`（5 个旧 ZIP，492 MB）和 `%USERPROFILE%\.aliasagent\backups\`（11 份 `pre-*`）无清理机制。

## What Changes

1. **统一本机正式版固定安装目录**：改为 `%LOCALAPPDATA%\Programs\AliasAgent\app\`（`app\AliasAgent.Desktop.exe`、`app\aliasagent.exe`）。仓库 `build\windows-release\` 和对外分发的 ZIP 归档仍保留带版本号目录，不受影响。
2. **新增本机安装脚本 `scripts/install_windows_release.ps1`**：
   - 先验源包完整性（`test_windows_release.ps1`），确认非运行中或安全关闭日常正式版（绝不碰开发版 `16706` / `shell\dist`）；
   - 切换前自动备份日常 `aliasagent.db` 与 `config.json` 到 `%USERPROFILE%\.aliasagent\backups\pre-<version>-<yyyyMMdd>-<HHmmss>\`；
   - 复制到 `app.staging` 跑 `test_windows_release.ps1` 和独立数据根 `--selftest` 通过后，原子切换 `app` → `app.old`、`app.staging` → `app`（失败自动还原 `app.old`）；
   - 切换成功后清理 `app.old` 及 `%LOCALAPPDATA%\Programs\AliasAgent\` 下旧 `AliasAgent-<ver>-win-x64` 目录；
   - 正确更新桌面 / 开始菜单 / 任务栏固定快捷方式（通过纯 ASCII 临时 `.lnk` 写完再 `Move-Item` 重命名为目标中文名，兼容 PowerShell 5.1 不乱码，删重复的 `AliasAgent.Desktop.lnk`，绝不碰开发版快捷方式）；
   - 可选维护用户 `HKCU\Environment\Path`（只移除旧 `AliasAgent-*` 并加入 `app`，其余条目原样不动，广播 `WM_SETTINGCHANGE`）；
   - 可选清理旧 `build\windows-release\`（仅留当前版）、旧 `build\release-packages\`（保留当前 + 上一版 ZIP 供回退）和旧 `backups\pre-*`（默认保留最近 2 份，绝不碰 `v15-*`/`v20-*`）。
3. **新增隔离自测脚本 `scripts/test_windows_release_install.ps1`**：在临时目录与临时注册表键测试安装、升级、失败回滚、中文快捷方式、PATH 维护与旧目录清理，零碰真实 C 盘。
4. **修复 `scripts/test_windows_release_packaging.ps1`**：无参查找改为只扫描仓库 `build\windows-release\` 下最新版，不再回退读 C 盘旧目录。
5. **更新文档并给出本机 `1.8.8` 逐字切换清单**：所有涉及 C 盘、快捷方式、注册表和清理的命令行全部逐字写在 `tasks.md` 中，供用户审阅确认后再执行。

## Capabilities

### New Capabilities
- 无新增独立能力域。

### Modified Capabilities
- `windows-release-directory`：补充本机 Windows 正式版固定目录原地安装、安全停机热备、staging 校验原子切换与失败回滚、中文快捷方式与用户 PATH 维护，以及旧版安装/构建/归档/备份清理规范。

## Impact

- 新增：`scripts/install_windows_release.ps1`、`scripts/test_windows_release_install.ps1`
- 修改：`scripts/test_windows_release_packaging.ps1`、`Docs/user-guide/desktop-shell.md`、`Docs/user-guide/external-dev-workflow.md`、`Docs/Regression/ui.md`
- 本机 C 盘 / 注册表 / 快捷方式变动：全部逐字列明在 `tasks.md` 第 3 节，经用户审阅同意后执行；日常用户数据（`%USERPROFILE%\.aliasagent\`）及开发版（`E:\Projects\AliasAgent\shell\dist\`、`%USERPROFILE%\.aliasagent-dev\`、端口 `16706`）不受影响。
