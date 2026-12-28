## Context

1. `sidecar/src/tools.cpp:2076-2093` 构造 `rg --json -n --no-require-git ...` 未带 `--sort path`；ripgrep 14.1.1（CI）与 15.2.0（本机）均原生支持 `--sort path`（按每层目录项名升序的确定性深度优先遍历）。
2. `web/src/group/GroupView.tsx:2328-2331` 对 `AddMemberDialog` 传入 `onSaved={() => void onReload()}`，与紧邻的 `AnnouncementEditor`（`await onReload()`）不一致；`GroupEditors.tsx:86, 263` 在 `onSave()` 返回后立即关窗，而 `AddMemberDialog` 仅在挂载时（`:158`）初始化一次 `suggestName(template, existingNames)`。
3. 命令类工具调用的后端参数键因后端而异：
   - 内置 `run_command`（`tool_definitions.json:764-782`、`tools.rs:99-100`、`command_tool.cpp:183`）：参数键为顶层 `workdir`（可选）；
   - 应用桥 `mcp:aliasagent/run_command`（`external/events.rs:117`、`acp_events.rs:92-95`）：落库为嵌套对象 `{"arguments": {"command": "...", "workdir": "..."}}`；
   - Codex 原生 `command`（`external/events.rs:51-55`）：落库为顶层 `{"command": "...", "cwd": "..."}`。
   前端 `web/src/chat/toolResult.ts:22-31, 95-113` 与 `web/src/components/ToolCard.tsx` 当前未区分三者后端归属，也未直接展示执行目录。
4. `scripts/capture_windows_release_window.ps1` 在 Windows PowerShell 5.1 下因 `ReleaseWindow.Main(uint)` 被 `/warnaserror` 拦截且 `out var` 不兼容 C# 5；`.github/workflows/windows-release.yml` 已缓存 `rust/target` 但第 169 行调用 `build_windows_release.ps1` 时未传 `-CargoTargetDirectory`。

## Goals / Non-Goals

- **Goals**：
  - `grep_file` 输出跨多文件时按 `rg --sort path` 路径序确定一致；
  - 群成员连续添加等待 `onReload()` 完成（重拉失败走组级错误横幅而不把已成功写入报成失败）并安全同步建议名，消除连续快速添加撞名竞态；
  - 命令工具卡清晰区分内置工作区命令、应用桥命令与 Codex 原生命令，并显式展示执行目录（兼容顶层 `cwd`/`workdir` 与嵌套 `arguments.cwd`/`arguments.workdir`），不破坏历史消息兼容性；
  - 修复 `capture_windows_release_window.ps1` 的 PS 5.1 兼容性与 `windows-release.yml` 的 Cargo 缓存目录绑定，更新 `Docs/known-bugs.md`。
- **Non-Goals**：
  - 不改动 `glob_file` 既有规格（避免范围蔓延；`grep_file` 为 `known-bugs.md` 登记项）；
  - 不改动 Codex 原生命令后端的沙箱/权限模型本身（仅清晰标注事实与执行目录，符合第一原则）；
  - 不改动 `scripts/package_windows_release_zip.ps1` 或 `test_windows_release.ps1` 契约。

## Decisions

1. **`sidecar/src/tools.cpp`（`grep_file` `--sort path`）**：
   - 在 `argv` 构造处（`--no-require-git` 后）插入 `"--sort"`, `"path"`。
   - 在 `sidecar/test/search_tools_test.cpp` 构造含至少 6 个逆序/乱序子目录与文件（如 `z_last.txt`、`m_mid/b.txt`、`a_first/1.txt`、`a_first/2.txt`、`b_dir/x.txt`、`c_file.txt`）的临时工作区，连续调用 `grep_file` 多次，对照明确的 `rg --sort path` 预期路径顺序数组断言结果逐项一致（注意 `rg --sort path` 按每层目录项名升序深度优先遍历，而非扁平全路径 ASCII 序）。
2. **`web/src/group/GroupEditors.tsx` & `GroupView.tsx`（连续添加成员竞态修复）**：
   - `AddMemberDialogProps.onSaved` 改为 `() => void | Promise<void>`；`add()` 内在 `group.member.add` 成功后先置 `submitted.current = true`（阻止刷新期间建议名闪烁），再 `if (active.current) await onSaved()` 后返回成功，使 `Editor.submit` 在刷新完成后才关闭弹窗。
   - `GroupView.tsx:2331` 参照同文件 `applyWorkspace`（`:489-495`）传 `onSaved={async () => { try { await onReload(); } catch (err) { onError(...); } }}`，确保已成功入库的写操作绝不因重拉失败而在弹窗内报错诱导重复点击撞名。
   - `AddMemberDialog` 内计算纯字符串 `const suggested = suggestName(template, existingNames)`；`useEffect` 仅依赖 `[suggested, named]`：仅当 `!named && !submitted.current` 且 `name !== suggested` 时同时更新 `setName(suggested)` 与 `initial.current.name = suggested`（避免误判 `dirty=true` 破坏 `Editor` 关闭守卫，也避免因每次渲染新数组引用无谓触发 effect）。
   - 在 `web/src/group/` 现有 Vitest 测试中新增回归用例：模拟缓慢 `onReload()`，验证第 1 次添加等待 `onReload()` 完成后关闭、期间不闪烁、未动输入框 `data-dirty="false"`、紧接着第 2 次打开弹窗立即获得去重后的新建议名；另覆盖 `onReload()` 失败时仍关闭弹窗且不诱导重复提交。
3. **`web/src/chat/toolResult.ts` & `web/src/components/ToolCard.tsx`（命令后端与执行目录标注）**：
   - 新增纯辅助函数 `commandBackendMeta(toolName, input)`，兼容读取 `extractCommandDir(input)`：依次检查顶层 `input.cwd`、`input.workdir`，以及嵌套对象 `input.arguments.cwd`、`input.arguments.workdir`（去首尾空白，空串视为无目录）：
     - `run_command` → `{ backendLabel: '内置命令 · 工作区范围', isExternalNative: false, directory }`
     - `mcp:aliasagent/run_command` → `{ backendLabel: '应用桥命令 · 工作区范围', isExternalNative: false, directory }`
     - `command` → `{ backendLabel: 'Codex 原生命令 · 不受工作区限制', isExternalNative: true, directory }`
   - 在 `ToolCard.tsx` 渲染命令类工具卡时，展示简洁的后端标签（原生命令采用醒目提示样式）并在 `directory` 非空时展示 `目录：<directory>`，同时保留原始 `input` / 输出折叠细节不变。
   - 在 Vitest 补充单测覆盖三类真实 `input` 形状（`run_command` 带/不带 `workdir`、`mcp:aliasagent/run_command` 嵌套 `arguments.workdir`、Codex 原生 `command` 带 `cwd`）及历史旧消息兼容。
4. **脚本与工作流小修补**：
   - `scripts/capture_windows_release_window.ps1`：将 `ReleaseWindow.Main(uint pid)` 改为 `FindMain(uint pid)`（含第 42 行调用），将 `out var owner` / `out var r` 改为 C# 5 显式声明 `uint owner = 0; Rect r = new Rect();`（实测 Windows PowerShell 5.1 截窗通过）。
   - `.github/workflows/windows-release.yml`：构建步骤追加 `-CargoTargetDirectory (Join-Path $env:GITHUB_WORKSPACE 'rust/target')`，并用 `scripts/test_windows_release_packaging.ps1` 回归 YAML 契约（零破坏）。
   - `Docs/known-bugs.md`：清理已解决的 3 项（`grep_file --sort path`、群成员连续添加竞态、命令工具卡后端与目录标注），保持文档与源码一致。

## Risks / Trade-offs

- **ripgrep `--sort path` 性能**：ripgrep 启用 `--sort path` 时退回单线程遍历，对本项目及常见代码仓工作区（数千文件）开销可忽略，换取完全确定性顺序与可复现定位，收益明确。
- **与 K3 共享文件**：本 change 与 K3 均触及 `GroupEditors.tsx`、`GroupView.tsx`、`Docs/known-bugs.md`，须按 K2 → K3 串行实施。

## Acceptance & User Path

- **用户看到什么**：
  1. `grep_file` 命中多个文件时每次顺序稳定一致；
  2. 在群聊侧栏连续快速点击「添加成员」添加两名同模板成员，第 2 次不会因陈旧名单撞重名；
  3. 聊天工具卡上命令执行直观显示「内置命令 · 工作区范围」/「应用桥命令 · 工作区范围」或「Codex 原生命令 · 不受工作区限制」以及实际执行目录（`workdir`/`cwd`）。
- **验证路径与清晰边界（遵循 `AGENTS.md` 不设不可完成验收条件）**：
  - **工程与组件回归**：C++ Catch2 `~[live]`（含多文件确定性排序）、Web Vitest（含 `ToolCard` 三类命令后端与 `workdir`/`arguments.workdir`/`cwd` 展开渲染、`AddMemberDialog` 连续添加与 `onReload` 异常回归）、`scripts/test_windows_release_packaging.ps1` 全绿；
  - **唯一开发版实窗真实路径（Task `4.1`）**：原地同步开发版 Release `sidecar.dll` 与 `web/dist` 并重建唯一开发版（`E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe`，`%USERPROFILE%/.aliasagent-dev`，`ALERTS=0`）：① 在隔离开发版群经真实网关模型执行多文件 `grep_file` 与**显式传入 `workdir` 的 `run_command`**，经 `group.view` + `message.query --privateMemberId` 核对真实上下文原件中的确定性有序结果与 `workdir` 参数；② **直接运行修好的 `scripts/capture_windows_release_window.ps1` 在 Windows PowerShell 5.1 下截存实窗 GUI 截图**（同时证明 PS 5.1 截图脚本可用与同根真实界面正常渲染）；③ 如实记录 CLI 覆盖边界：`ToolTurnGroup` 默认折叠且无 CLI 展开/弹窗入口、无人值守环境 Codex 未登录，故 `ToolCard` 展开态（含 Codex 原生 `command`）与 `AddMemberDialog` 交互由 Vitest 组件测试独立证明；保留全部原群聊天不删。
- **失败判据**：`grep_file` 多文件返回仍乱序、Catch2/Vitest 任一失败、命令工具卡漏读 `workdir` 或 `arguments.workdir`、`AddMemberDialog` 出现 `dirty` 误判或 `onReload` 失败诱导重提、`capture_windows_release_window.ps1` 在 PS 5.1 下仍编译报错、或 `test_windows_release_packaging.ps1` 回归失败，均判整体失败。
