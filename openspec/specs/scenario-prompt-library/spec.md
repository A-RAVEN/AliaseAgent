# scenario-prompt-library Specification

## Purpose
按使用场景管理角色卡和提示词的版本，规定共享资料与私有资料的可见范围，并为每个会话或群成员保存可恢复的提示词快照。
## Requirements
### Requirement: 场景库支持版本化的角色卡与提示词片段

系统 SHALL 在当前运行环境内提供场景的创建、列举与选择，支持按场景创建、修订、归档角色卡和提示词片段。条目 SHALL 有稳定 ID、不可变修订、名称、用途摘要、标签和 Markdown 正文。角色卡 SHALL 支持职责、交付和能力需求。新选择默认只搜索当前场景的有效条目，按名称、用途、标签返回摘要，显式读取版本时才返回正文。系统 SHALL 支持显式发布到共享库并按指定版本选用。

#### Scenario: 同名角色属于不同场景

- **WHEN** 开发和跑团场景各有一张名为“主持人”的卡，用户在跑团中按名称或标签搜索
- **THEN** 默认只看到跑团卡的摘要，查看该版本时取得跑团卡的正文。显式打开共享目录并选入“轮流发言”后，组合保留该共享片段的 ID 和修订。

#### Scenario: 修改、归档和并发保存

- **WHEN** 两名作者基于同一修订保存不同更新，之后管理者归档该条目
- **THEN** 第一笔成功产生新修订，过期更新返回冲突；默认候选移除归档条目，已引用修订仍可准确读取。

### Requirement: 针对会话与接收者限定资料范围

系统 SHALL 将可复用场景素材、本次会话共用说明及指定成员专属资料分别保存。面向模型的搜索、枚举、按 ID 读取、预览与写入 SHALL 使用宿主绑定的场景、会话、成员及工具授权校验范围。越界请求 SHALL 不返回正文、标题、摘要或可判断指定私有记录是否存在的信息。成员专属资料 SHALL 仅用于指定实例的应用供给内容。

#### Scenario: 两场战役复用同一城主卡

- **WHEN** 两场战役使用同一场景和城主卡，第一场为城主、玩家和 NPC 各写一个独有标记
- **THEN** 第一场每位成员只收到公共约定和自己的标记，第二场所有成员的预览和输入均不含第一场标记。

#### Scenario: 玩家尝试直接读取城主资料

- **WHEN** 玩家 Agent 用库工具搜索城主底稿标题、用已知底稿 ID 读取、或把预览目标改为城主
- **THEN** 搜索不返回该记录，直接请求与请求不可用目标一样处理，玩家无法得知底稿标题、摘要或正文。

### Requirement: 保留可恢复的逐实例提示词快照

系统 SHALL 在采用组合的实例首次被调度前保存接收者、来源版本、顺序与渲染正文，失败时不得调度半配置实例。普通网关和 Codex 的新建与恢复 SHALL 分别使用与该接收者预览一致的应用组装正文。群成员的原始快照 SHALL 保留建成员时的群共用说明。每轮生效的群公告、群身份和名单 SHALL 由实际会话提供。

#### Scenario: 改版后恢复旧实例

- **WHEN** 创建网关成员与 Codex 成员后修改模板和片段，重启应用并恢复原会话
- **THEN** 网关实际请求及 Codex 恢复后的 turn 各自使用原快照中的角色、片段顺序和私有说明，并接收当前群公告。首次请求的内容与当时预览一致。显式选择新版本创建的实例使用新内容。

#### Scenario: 读取不到所选版本

- **WHEN** 实例创建遇到当前环境缺失的版本或快照写入失败
- **THEN** 返回可操作错误且无模型请求发出，修正引用或恢复存储后可重新创建。

### Requirement: 群级共享提示词片段绑定与五层统一预览

系统 SHALL 复用现有场景提示词库（`prompt_items` / `prompt_revisions`）支持为群会话绑定有序的共享提示词片段列表（`sharedFragments`，仅允许 `kind = 'fragment'`、同一群内禁止重复 `item_id`、且引用可读场景或 `shared` 场景的指定未归档有效修订，落盘规范 `prompt_items.scene_id`），在群成员加载系统提示词时位于工作区规则（L1）之后、模板/成员快照与群公告（L3）之前统一生效。`prompts::bind()` 写入的逐实例不可变快照 SHALL 仅包含实例级 L3 与建成员时刻的 `common_notes` 历史，绝不固化 L0/L1/L2 内容或造成重复注入。`prompt.preview` 与 `prompt.layers.inspect` SHALL 通过单一事实源返回完整的五层有序分解（L0 全局文件、L1 工作区项目文件、L2 群共享片段、L3 模板/成员快照与群公告/私有备注/追加、L4 运行时协议）及每层状态元数据，且对配对移动端拒绝草稿模式自由探测主机 `workspace` 路径并剥离全部本机绝对路径（含截断提示文本内路径）。

#### Scenario: 群挂载共享片段并被全部成员继承且拒绝角色卡或重复条目

- **WHEN** 管理者通过 `group.create` 或 `group.update` 为活跃群绑定两条不同 `item_id` 的有效 `fragment` 修订，群内包含群主与编码员两名成员
- **THEN** 两名成员的实际系统提示词在 L2 群共享层按绑定顺序包含这两条片段正文且逐字节一致，`group.list` 与 `group.view` 均读回对应 `sharedFragments`；尝试绑定 `kind = 'role'` 角色卡、重复 `item_id`、已归档或不存在修订、或对已归档群修改 `sharedFragments` 均被服务端拒绝。

#### Scenario: 只读检查各层来源与移动端路径剥离

- **WHEN** 本机调用 `prompt.layers.inspect` 检查已绑定工作区与共享片段的群成员，以及配对移动端调用 `prompt.layers.inspect` / `prompt.preview`
- **THEN** 本机调用返回有序的 `layers` 清单与 `promptLayersHash`（含 `layer`、`source`、`status`、`path` 或 `(sceneId, id, revision)`、`sha256` 与估算体积）；移动端按已存在会话查询时剥离所有本机绝对路径（仅保留相对路径/文件名），自由传入草稿 `workspace` 路径探测主机磁盘时被拒绝。

### Requirement: 已回收或缺失工作区下的五层诊断优雅降级

当已保存群会话的工作区目录已被回收（`group_workspaces.state = "reclaimed"`）或本地目录已不存在时，只读诊断接口 `prompt.layers.inspect` 与 `group.view` 的层摘要路径 MUST NOT 因目录不存在抛出 `-32602: 工作路径不可用` 错误或将整份 `promptLayers` 清空为空数组；系统 SHALL 优雅降级，保留 L0、L2、L3、L4 的完整层分解与元数据，并保留既有 L1 原因优先级（外部执行器保持 `external_harness_native_discovery`、关闭工作区规则的群保持原关闭原因，内部成员且开启工作区规则时 L1 标为 `status: "skipped"`、`reason: "workspace_unavailable"`），同时真实聊天发送与模型执行路径继续严格校验工作区目录可用性。

#### Scenario: 回收 Worktree 后调用 prompt.layers.inspect 与 group.view 保持可读

- **WHEN** 群级隔离工作区通过 `group.workspace.reclaim` 回收（或目录被外部删除）后，分别调用 `prompt.layers.inspect` 与 `group.view` 检查该群开启工作区规则的内部成员
- **THEN** 两者均成功返回（不报 `-32602`），结果中 L0、L2、L3、L4 保持完整准确，L1 返回 `status: "skipped"` 且 `reason: "workspace_unavailable"`，且 `group.view` 与历史消息读取零报错、零 `desktop.alert`。

