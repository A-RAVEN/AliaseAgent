## 1. 统筹群快捷建群与桌面侧栏按父群折叠已归档子群（纯 Web，零 Rust 修改）

- [ ] 1.1 `[委派 AliasAgent 开发群]` 更新 `web/src/protocol.ts`（`TemplateListResult.rolePresets`）、`web/src/App.tsx`（保存并透传 `rolePresets`、`remote={remoteMobile}`、`listWorkspaceDirs`，且 `remoteMobile` 下不传 `GroupView.onRestore`）与 `web/src/components/PromptLibrary.tsx`（`ConfiguredCreation`）：仅 `!remote` 渲染默认关闭的「开启统筹群模式」开关、复用 `FolderPickerDialog` 选择 `workspace`、提交 `workspaceIsolationEnabled: true` 与按 `preset.tools ∩ template.tools` 组装的 `overrides.{toolsSubset, systemPromptAppend, writablePaths}`；补充 Vitest 单测。
- [ ] 1.2 `[委派 AliasAgent 开发群]` 更新 `web/src/components/SessionList.tsx` 与 `web/src/App.tsx`：桌面端在 `archivedCount > 0` 时复用 `session.list({ archivedOnly: true })` 按 `parentGroupId` 归组，在活跃父群虚拟行子列表末尾渲染默认折叠的「已归档子群 (N)」与展开只读回看/恢复项（独立归档群留在底部区，不污染活跃未读红点，为 `archived-restore` 补 `{onRestoreArchived && ...}` 条件，移动端保持零归档查询与零恢复按钮）；补充 `SessionList.test.tsx` 单测。

## 2. 真实用户路径验收与收尾

- [ ] 2.1 `[主 Agent 直做]` 先同步 `Docs/Regression/`（`python scripts/sync_regression_cases.py`），再运行 Web 离线门禁（`tsc --noEmit`、`vite build`、`vitest run`）、`openspec validate --strict`、`sync_regression_cases.py --check`、`check_native_sources.py`，确认 Rust 零改动。
- [ ] 2.2 `[主 Agent 直做]` 原地重建唯一开发版 Web 静态资源并启动唯一开发版（`16706`、`%USERPROFILE%\.aliasagent-dev`）完成真实 GUI 验收并留存双端只读截图：
  - 桌面端实窗截图验证新建群表单勾选「开启统筹群模式」选择工作区并套用预设成功创建统筹群，以及侧栏父群下「已归档子群 (N)」折叠/展开及点击只读回看原群历史；
  - 拉起本机 `rustmobile` Android 15 模拟器连接 `16706`，交付只读截图核实移动端保持活跃列表边界（不发起归档查询、不展示归档区/恢复按钮与统筹群建群控件）。
- [ ] 2.3 `[主 Agent 直做]` 派未参与实施的子 Agent 独立复审最终交付后归档。
