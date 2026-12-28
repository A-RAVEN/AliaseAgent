## Why

经对照 `Docs/known-bugs.md` 与阶段 J2/J3 真实执行与复审记录，当前代码库中留存五处边界清晰、确定性高的小缺陷与工程毛刺：

1. **`grep_file` 结果顺序非确定性**：`sidecar/src/tools.cpp:2076-2093` 构造 `rg --json` 参数未传 `--sort path`，多线程遍历导致同查询在不同时刻返回的文件块顺序飘忽，既干扰模型对比定位也让排查与回归难以稳定复现。
2. **群成员连续快速添加存在前端陈旧名单竞态**：`web/src/group/GroupView.tsx:2328-2331` 给 `AddMemberDialog` 传入 `onSaved={() => void onReload()}`（未 `await`），且 `GroupEditors.tsx:158` 仅在挂载时初始化一次建议名 `suggestName(template, existingNames)`；在异步 `onReload()` 完成前立即再次打开「添加成员」弹窗时，默认名称与刚加入的第 1 名成员撞名触发重名报错（相邻的 `AnnouncementEditor` 已正确 `await onReload()`）。
3. **工具卡未区分外部原生命令与内置工作区命令及执行目录**：`web/src/chat/toolResult.ts:22-31, 95-113` 与 `web/src/components/ToolCard.tsx` 将受工作区约束的内置 `run_command`（参数键 `workdir`）、应用桥 `mcp:aliasagent/run_command`（嵌套参数 `arguments.workdir`）与不受工作区边界限制的 Codex 原生 `command`（参数键 `cwd`）同等展示，用户无法从工具卡直接看出实际执行后端与执行目录。
4. **截图脚本在 Windows PowerShell 5.1 下编译报错**：`scripts/capture_windows_release_window.ps1` 的内嵌 C# 使用 `public static IntPtr Main(uint pid)` 与 C# 7 `out var`，在 Windows PowerShell 5.1（`/warnaserror` + C# 5）下必然编译失败（阶段 J2 验收亲踩）。
5. **CI 发布的 Rust Cargo 缓存目录未命中**：`.github/workflows/windows-release.yml` 缓存 `rust/target` 但调用 `build_windows_release.ps1` 时未传入 `-CargoTargetDirectory`（阶段 J3 独立后审 `b711bcc8` 提示）。

## What Changes

- **侧车 `grep_file` 确定性排序**：在 `sidecar/src/tools.cpp` 的 `grep_file` `rg` 参数列表追加 `--sort` / `path`，并在 `sidecar/test/search_tools_test.cpp` 新增多文件顺序确定性单测；同步重新编译开发版 Release `sidecar.dll`。
- **修复 Web 群成员连续添加刷新竞态**：将 `web/src/group/GroupEditors.tsx` 的 `onSaved` 类型改为 `() => void | Promise<void>` 并在 `add()` 中 `await onSaved()`，`web/src/group/GroupView.tsx` 传入带错误处理（写成功后重拉失败走组级错误横幅而不把已成功写入报成失败）的异步 `onSaved`；同时在 `AddMemberDialog` 中使用提交保护标记与 `dirty` 同步，在未手改名称且未提交时随最新建议名字符串刷新默认名称，并补充 Vitest 回归测试。
- **Web 命令工具卡后端与工作目录标注**：在 `web/src/chat/toolResult.ts` 与 `web/src/components/ToolCard.tsx` 为命令类工具卡增加明确的只读后端来源标注（`内置命令 · 工作区范围` / `应用桥命令 · 工作区范围` vs `Codex 原生命令 · 不受工作区限制`）与可见执行目录行（兼容读取顶层 `cwd`/`workdir` 及嵌套 `arguments.cwd`/`arguments.workdir`，100% 兼容历史对话原件），并补充 Vitest 组件/单测。
- **修补脚本与工作流两处实测毛刺**：
  - 修复 `scripts/capture_windows_release_window.ps1`（改 `FindMain(uint pid)` 并显式声明 `out` 变量，兼容 Windows PowerShell 5.1 与 `pwsh`）；
  - 在 `.github/workflows/windows-release.yml` 为 `build_windows_release.ps1` 补传 `-CargoTargetDirectory (Join-Path $env:GITHUB_WORKSPACE 'rust/target')`，复跑 `scripts/test_windows_release_packaging.ps1` 校验零回归；
  - 同步更新 `Docs/known-bugs.md` 关闭已修复条目。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `file-search`：明确 `grep_file` 按 `rg --sort path` 确定性顺序输出多文件匹配结果。
- `tool-call-result-display`：明确命令类工具卡向用户清晰标注实际执行后端归属（内置工作区受限 vs 外部原生命令）及执行目录（兼容 `workdir`、`arguments.workdir` 与 `cwd`）。
- `web-management-ui`：明确群成员添加成功后等待最新成员列表同步完成再关闭弹窗，且未手动编辑时随最新名单更新建议名，避免连续添加撞名。

## Impact

- 涉及 `sidecar/src/tools.cpp`、`sidecar/test/search_tools_test.cpp`、`web/src/group/{GroupView.tsx,GroupEditors.tsx}`、`web/src/chat/toolResult.ts`、`web/src/components/ToolCard.tsx` 及对应 Vitest 单测、`scripts/capture_windows_release_window.ps1`、`.github/workflows/windows-release.yml` 与 `Docs/known-bugs.md`；不改 SQLite schema，不改动既有历史消息存储格式。与 K3 共享 `GroupEditors.tsx`/`GroupView.tsx`/`Docs/known-bugs.md`，按序在 K3 之前串行实施。
- 用户体验：文件搜索结果顺序稳定；连续添加群成员不再撞名报错；在聊天里一眼分清哪条命令是工作区内置执行、哪条是 Codex 原生执行及实际执行目录；Windows PowerShell 5.1 截图取证脚本直接可用。
- 适合优先通过 AliasAgent `1.8.3` 开发群完成跨 C++ + Web + 脚本修改与单测审查，再由外部主 Agent 完成 Catch2/Vitest/包装脚本验证、唯一开发版实窗 GUI 验收与独立复审。
