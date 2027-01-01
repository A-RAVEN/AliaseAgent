## ADDED Requirements

### Requirement: `dev-group` 按工作区与目标群确定性自动解析专属调用者，`participant listen` 支持 `--takeover`

管理 CLI SHALL 消除外部 Agent 手工从 `caller.list` 误借其他项目调用者的路径：
1. `dev-group open` 未显式传 `--caller-id` 且未设 `ALIASAGENT_CALLER` 时，若传入了 `--workspace <目录>`，SHALL 先完成 `group.create`，再以返回群的 `workspaceIsolation.sourceRoot`（非隔离群回退 `--workspace`）调用 `caller.ensure { workspace }` 获取该工作区专属 `callerId` 并完成 `group.participant.grant`，返回非空 `callerId`、`participantId` 与 `callerEnsured: true`；
2. `dev-group delegate-wait` / `wait` / `resume` 未显式传 `--caller-id` 且未设 `ALIASAGENT_CALLER` 时，SHALL 从目标群的活跃外部委托方中确定性解析唯一 `callerId`（`dev-group wait` 在默认列表未命中时回退 `includeArchived: true`；若目标群有多位活跃外部委托方，同步调用 `caller.list` 取 `boundWorkspace` 并与目标群 `workspaceIsolation.sourceRoot` 及 `workspace` 做路径包含比对，仅唯一命中时选用）；若目标群无外部委托方或存在多位无唯一工作区匹配的歧义，MUST 以退出码 `2` 明确报错并列出候选 `callerId` 要求显式指定；
3. `participant listen` SHALL 支持 `--takeover` 布尔选项（不可重复传入），将其作为 `takeover: true` 传给核心以显式接管冲突旧监听，并在收到 `4008` 关闭帧时向 stderr 输出明确接管退出提示；
4. `external.guide` / `guide external-agent`、`usage.txt`、`methods.json` 与 `public_extensions_v1.json` SHALL 同步登记 `caller.ensure`、`dev-group` 工作区自动身份绑定与 `participant listen --takeover`。

#### Scenario: `dev-group open --workspace` 与后续 `delegate-wait` 不传 `--caller-id` 自动绑定专属身份

- **WHEN** 外部 Agent 在未设置 `ALIASAGENT_CALLER` 且未传 `--caller-id` 时，先后对 `RepoA` 执行 `dev-group open --workspace <RepoA>` 与 `dev-group delegate-wait --group <gid>`
- **THEN** `open` 自动调用 `caller.ensure` 为 `RepoA` 绑定专属 `callerId` 并授权入群（不再建出 `callerId: null` 的群），随后 `delegate-wait` 自动解析同一 `callerId` 成功委托；若另一项目传入 `RepoA` 的 `callerId` 去开 `RepoB` 的群，服务端在授权阶段即返回 `caller_workspace_mismatch`
