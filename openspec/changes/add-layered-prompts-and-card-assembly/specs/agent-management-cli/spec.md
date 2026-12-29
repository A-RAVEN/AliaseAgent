## ADDED Requirements

### Requirement: 纯 CLI 支持分层提示词诊断、群级片段绑定、工作区规则开关与素材库实窗直达

管理 CLI 与受限参与者通道 SHALL 保持纯 CLI 入口（不引入 `mcp-server`）：新增公开只读方法 `prompt.layers.inspect` 并在 `methods.json` 与 `public_extensions_v1.json` 登记（保持与既有冻结公共契约插值顺序一致）；`dev-group open` SHALL 支持可选重复参数 `--group-fragment <sceneId>:<itemId>:<revision>`（校验三段非空与正整数修订号）与 `--no-workspace-instructions`（拒绝重复传入）；`group.create` / `group.update` 支持可选 `sharedFragments` 与 `loadWorkspaceInstructions`；`participant create` 的严格字段白名单支持可选布尔 `loadWorkspaceInstructions`；`workspace.show` / `workspace.inspect` SHALL 支持 `target = "promptLibrary"`，使纯 CLI 可直接驱动桌面实窗打开场景素材库。

#### Scenario: 通过纯 CLI 建群绑定共享片段并直达实窗核查

- **WHEN** 外部 Agent 运行 `aliasagent --profile dev dev-group open --group-fragment shared:<id>:1 ...`，并随后调用 `prompt.layers.inspect` 与 `workspace.show {"target":"promptLibrary"}`
- **THEN** 建群成功绑定该共享片段，`prompt.layers.inspect` 与 `group.view` 均返回对应的 L0–L4 分层元数据与 `promptLayersHash`，桌面实窗直接切换到场景素材库视图。
