## 1. 实施前审查与准备

- [x] 1.1 启动独立只读子 Agent（`bdfb4ab6`）对本 change 执行前审并逐项修订工件（已补齐 `run_command` 顶层 `workdir`、应用桥嵌套 `arguments.workdir` 与 Codex 原生 `cwd` 三种目录提取、补齐 `AddMemberDialog` `dirty`/防闪烁/`onReload` 失败走横幅三处保护、移去多余 `model.ts` 引用、明确 `rg --sort path` 遍历序、拆清 CLI/实窗与 Vitest 各自验证边界并补齐回归手册同步步骤，已交回 `bdfb4ab6` 复核并获 `VERDICT: PASS`）。

## 2. 侧车、Web 与脚本实现（优先交由 AliasAgent `1.8.3` 开发群执行；按序在 K3 之前串行实施）

- [x] 2.1 在 `sidecar/src/tools.cpp`（`grep_file`）为 `rg --json` 参数追加 `--sort` / `path`，并在 `sidecar/test/search_tools_test.cpp` 新增多文件确定性 `rg --sort path` 顺序与多次调用一致性测试；重新编译 Release `sidecar.dll` 并通过 Catch2 全量 `~[live]` 测试。
- [x] 2.2 修复 `web/src/group/GroupEditors.tsx` 与 `web/src/group/GroupView.tsx` 中 `AddMemberDialog` 的 `onSaved` 异步刷新等待（`GroupView` 内捕获重拉异常走组级错误横幅，绝不把已成功写入报成失败）、提交防闪烁标记、`initial.current.name` 同步防 `dirty` 误判及按计算字符串 `suggested` 触发 effect，补充连续快速添加成员与重拉异常的 Vitest 回归测试。
- [x] 2.3 在 `web/src/chat/toolResult.ts` 与 `web/src/components/ToolCard.tsx` 增加命令类工具卡后端归属（`内置命令 · 工作区范围` / `应用桥命令 · 工作区范围` / `Codex 原生命令 · 不受工作区限制`）与执行目录标注（兼容顶层 `cwd`/`workdir` 与嵌套 `arguments.cwd`/`arguments.workdir`），补充三类真实形状与历史消息兼容的 Vitest 单测。
- [x] 2.4 修复 `scripts/capture_windows_release_window.ps1` 的 Windows PowerShell 5.1 兼容性（`FindMain` + 显式 `out` 变量声明）；在 `.github/workflows/windows-release.yml` 为 `build_windows_release.ps1` 补传 `-CargoTargetDirectory (Join-Path $env:GITHUB_WORKSPACE 'rust/target')`；同步更新 `Docs/known-bugs.md` 清理已解决的 3 个条目。

## 3. 全量工程回归

- [x] 3.1 运行 C++ Catch2 `~[live]` 全量测试、Web `tsc --noEmit && npm run build && npm test` 全量测试、以及 `scripts/test_windows_release_packaging.ps1`（确认 YAML 契约与归档测试全绿）。

## 4. 唯一开发版真实路径验收与独立复审

- [x] 4.1 原地同步开发版 Release `sidecar.dll` 与 `web/dist` 并构建唯一开发版（`E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe`），在 `%USERPROFILE%/.aliasagent-dev` 下持续监控 stderr `desktop.alert`（须 `ALERTS=0`）：① 在隔离开发版群经真实网关模型执行多文件 `grep_file` 与显式传 `workdir` 的 `run_command`，经 `group.view` + `message.query --privateMemberId` 核对真实上下文原件中的确定性有序结果与 `workdir` 参数；② 直接在 Windows PowerShell 5.1 下运行修好的 `scripts/capture_windows_release_window.ps1` 截存同根实窗 GUI 截图；③ 如实记录 CLI 边界（`ToolTurnGroup` 默认折叠无 CLI 展开入口、Codex 未登录，展开态工具卡与添加成员弹窗交互由 Vitest 组件测试覆盖）；④ 保留所有原群聊天不删并干净释放端口 `16706`。
- [x] 4.2 运行 `python scripts/sync_regression_cases.py` 同步回归手册并核对新增场景，再运行 `python scripts/sync_regression_cases.py --check`、`python scripts/check_native_sources.py` 与 `openspec validate fix-sidecar-determinism-and-tooling-gaps --strict`，由未参与实施的独立子 Agent 完成交付复审并获 `VERDICT: PASS`。
