## ADDED Requirements

### Requirement: 已回收或缺失工作区下的五层诊断优雅降级

当已保存群会话的工作区目录已被回收（`group_workspaces.state = "reclaimed"`）或本地目录已不存在时，只读诊断接口 `prompt.layers.inspect` 与 `group.view` 的层摘要路径 MUST NOT 因目录不存在抛出 `-32602: 工作路径不可用` 错误或将整份 `promptLayers` 清空为空数组；系统 SHALL 优雅降级，保留 L0、L2、L3、L4 的完整层分解与元数据，并保留既有 L1 原因优先级（外部执行器保持 `external_harness_native_discovery`、关闭工作区规则的群保持原关闭原因，内部成员且开启工作区规则时 L1 标为 `status: "skipped"`、`reason: "workspace_unavailable"`），同时真实聊天发送与模型执行路径继续严格校验工作区目录可用性。

#### Scenario: 回收 Worktree 后调用 prompt.layers.inspect 与 group.view 保持可读

- **WHEN** 群级隔离工作区通过 `group.workspace.reclaim` 回收（或目录被外部删除）后，分别调用 `prompt.layers.inspect` 与 `group.view` 检查该群开启工作区规则的内部成员
- **THEN** 两者均成功返回（不报 `-32602`），结果中 L0、L2、L3、L4 保持完整准确，L1 返回 `status: "skipped"` 且 `reason: "workspace_unavailable"`，且 `group.view` 与历史消息读取零报错、零 `desktop.alert`。
