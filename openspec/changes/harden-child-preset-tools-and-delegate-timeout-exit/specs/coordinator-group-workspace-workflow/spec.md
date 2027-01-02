## ADDED Requirements

### Requirement: `group_create_child` 对 `git_worktree` 子群开发预设执行必需工具硬校验并提示候选模板名

`group_create_child` 在 `workspaceMode == "git_worktree"` 下为子群成员应用合法开发角色预设（`dev-coder`、`dev-owner`、`dev-reviewer`；无论 `templateName` 为显式传入还是省略继承自调用者底层模板）时，SHALL 在完成 `template_tools ∩ preset.tools` 求交之后、实际建群之前校验是否包含该预设已注册的全部必需核心工具（`dev-coder` 必需 `write_file`、`edit_file`、`run_command`；`dev-owner` 与 `dev-reviewer` 必需 `run_command`；普通 `default`/`shared` 分支保持既有 `name`-only 与继承语义）：
1. 若缺失任一必需核心工具，核心 MUST 拒绝创建子群（不创建子群或工作树），并在错误信息中明确指出成员名、预设名、当前模板名与缺失工具列表；
2. 拒绝信息 SHALL 复用同一 `store::resolved_tools` 筛选当前配置中满足该预设全部必需工具的候选模板名称列表（仅模板名，不按 provider 豁免或排除，绝不暴露 provider、model 或凭据），便于统筹群主直接改传 `templateName` 重试；
3. `group_create_child` 工具定义与 `coordinator-owner` 预设说明 SHALL 明确提示 `git_worktree` 下省略 `templateName` 会继承调用者底层模板，为需要写/执行权限的子群成员应显式传合法开发模板名。

#### Scenario: 只读统筹群主省略 templateName 建 dev-coder 子群被硬拒绝并获得候选可写模板名

- **WHEN** 使用只读底层模板（不含 `write_file`/`edit_file`/`run_command`）的统筹群主调用 `group_create_child(workspaceMode="git_worktree")` 创建含 `rolePreset: "dev-coder"` 成员的子群且省略 `templateName`（或显式传入只读模板）
- **THEN** 核心在建群前拒绝请求，不创建任何子群或工作树，错误信息点名缺失 `write_file`/`edit_file`/`run_command` 并列出配置中具备这些工具的候选模板名；统筹群主改传合法可写 `templateName`（网关或具备对应工具的 `@local/codex` 模板）后建群成功且成员生效工具集包含全部必需工具
