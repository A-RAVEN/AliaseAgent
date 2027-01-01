## 1. `isolated_dir` 后端核心、非 Git 统筹群与受控推广（Rust）

- [ ] 1.1 `[委派 AliasAgent 开发群]` 在 `rust/core-host/src/native/{store.rs,store/database.rs,store/workspace_isolation.rs,store/sessions.rs,store/cross.rs}` 泛化 `PreparedWorkspace`（可空 `branch`/`base_ref`）、幂等补充 `group_workspaces.promoted_at`、放宽 `workspaceIsolationEnabled` 至任意有效绝对目录（`git_worktree` 子群再校验 Git 仓库），实现 `mode = "isolated_dir"` 创建/回滚、`status`（含 `artifacts[]`、`conflictsWithSource`、`promotedAt` 与兼容空 `dirtyFiles`）、防逃逸 `promote`（冲突返回 `Ok({ promoted: false, conflicted: true, conflictFiles, bytesCopied: 0 })`）与已推广可无 `force` 回收语义，并更新既有旧断言单测。
- [ ] 1.2 `[委派 AliasAgent 开发群]` 在 `rust/core-host/src/native/{rpc.rs,tool_definitions.json,store/templates.rs,store/template_fields.json,chat/cross.rs,chat/model.rs,chat/work/surface.rs}` 接入：桌面独占 RPC `group.workspace.promote`（不入 `check_mobile` 白名单返回 `-32601`）、`verify_workspace_manage_auth` 按 `mode` 分发、`group_create_child(workspaceMode: "isolated_dir")` 及显式 `templateName` 无 `rolePreset` 工具继承、`group_workspace_promote` 工具与 `coordinator-owner` 预设、活跃 `isolated_dir` 群 L4 只读 `sourceRoot` 说明及 `model.rs` 默认 `check_writable_path(&cfg.workspace, ..., &["**"])` 防写穿守卫。
- [ ] 1.3 `[委派 AliasAgent 开发群]` 在 `rust/core-host/src/bin/aliasagent/{dev_group.rs,usage.txt,methods.json}` 与 `rust/core-host/tests/fixtures/public_extensions_v1.json` 扩展 `dev-group open --isolate isolated-dir`（拒传 `--base-ref`/`--branch`）与 `dev-group workspace-promote [--file ...] [--overwrite]`。
- [ ] 1.4 `[委派 AliasAgent 开发群]` 补齐 Rust 单元与集成测试：非 Git 统筹群开启、拉起 `isolated_dir` 子群、写穿 `source_root` 拦截、状态扫描、`..`/symlink 逃逸拦截、同名冲突结构化返回零写入、显式覆盖推广、未推广非空目录拒回收、推广后无 `force` 回收成功保留聊天、跨模式报错与移动端 `-32601`/路径脱敏。

## 2. 最小 Web 兼容适配

- [ ] 2.1 `[委派 AliasAgent 开发群]` 更新 `web/src/protocol.ts`、`web/src/group/{GroupEditors.tsx,ChildWorktreeBadges.tsx,GroupView.tsx}` 与 `web/src/components/SessionList.tsx`：`GroupWorkspaceSettings` 按 `mode === 'isolated_dir'` 展示产物与冲突并隐藏「删除已合并分支」（消除 `dirtyFiles.length` 崩溃），徽标/侧栏兼容展示 `隔离目录` / `已回收` 并同步 Vitest 单测。

## 3. 真实用户路径验收与收尾

- [ ] 3.1 `[主 Agent 直做]` 先同步 `Docs/user-guide/workflow-onboarding.md` 与 `Docs/Regression/`（`python scripts/sync_regression_cases.py`），再运行全量离线门禁（Rust `-D warnings`、Web `tsc && vite build && vitest`、`openspec validate --strict`、`sync_regression_cases.py --check`、`check_native_sources.py`）。
- [ ] 3.2 `[主 Agent 直做]` 在唯一开发版（`16706`、`%USERPROFILE%\.aliasagent-dev`）用临时非 Git 资产目录完成真实用户路径验收并留存同根桌面截图与 `rustmobile` Android 15 模拟器只读截图：
  - 验证非 Git 目录下 `dev-group open --isolate isolated-dir` 与统筹群创建 `isolated_dir` 子群、写入产物后源目录零变动、`workspace-status` 准确列出产物；
  - 验证同名冲突默认 `workspace-promote` 返回 `conflicted: true` 且源文件未变，传 `--overwrite` 推广成功后无 `--force` `workspace-reclaim` 回收成功且聊天历史完整可见，桌面设置页查看状态无报错；
  - 拉起 `rustmobile` 连接 `16706` 交付只读截图，核实移动端路径脱敏且 `group.workspace.promote` 返回 `-32601`。
- [ ] 3.3 `[主 Agent 直做]` 派未参与实施的子 Agent 独立复审最终交付后归档。
