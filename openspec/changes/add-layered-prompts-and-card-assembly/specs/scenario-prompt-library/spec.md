## ADDED Requirements

### Requirement: 群级共享提示词片段绑定与五层统一预览

系统 SHALL 复用现有场景提示词库（`prompt_items` / `prompt_revisions`）支持为群会话绑定有序的共享提示词片段列表（`sharedFragments`，仅允许 `kind = 'fragment'`、同一群内禁止重复 `item_id`、且引用可读场景或 `shared` 场景的指定未归档有效修订，落盘规范 `prompt_items.scene_id`），在群成员加载系统提示词时位于工作区规则（L1）之后、模板/成员快照与群公告（L3）之前统一生效。`prompts::bind()` 写入的逐实例不可变快照 SHALL 仅包含实例级 L3 与建成员时刻的 `common_notes` 历史，绝不固化 L0/L1/L2 内容或造成重复注入。`prompt.preview` 与 `prompt.layers.inspect` SHALL 通过单一事实源返回完整的五层有序分解（L0 全局文件、L1 工作区项目文件、L2 群共享片段、L3 模板/成员快照与群公告/私有备注/追加、L4 运行时协议）及每层状态元数据，且对配对移动端拒绝草稿模式自由探测主机 `workspace` 路径并剥离全部本机绝对路径（含截断提示文本内路径）。

#### Scenario: 群挂载共享片段并被全部成员继承且拒绝角色卡或重复条目

- **WHEN** 管理者通过 `group.create` 或 `group.update` 为活跃群绑定两条不同 `item_id` 的有效 `fragment` 修订，群内包含群主与编码员两名成员
- **THEN** 两名成员的实际系统提示词在 L2 群共享层按绑定顺序包含这两条片段正文且逐字节一致，`group.list` 与 `group.view` 均读回对应 `sharedFragments`；尝试绑定 `kind = 'role'` 角色卡、重复 `item_id`、已归档或不存在修订、或对已归档群修改 `sharedFragments` 均被服务端拒绝。

#### Scenario: 只读检查各层来源与移动端路径剥离

- **WHEN** 本机调用 `prompt.layers.inspect` 检查已绑定工作区与共享片段的群成员，以及配对移动端调用 `prompt.layers.inspect` / `prompt.preview`
- **THEN** 本机调用返回有序的 `layers` 清单与 `promptLayersHash`（含 `layer`、`source`、`status`、`path` 或 `(sceneId, id, revision)`、`sha256` 与估算体积）；移动端按已存在会话查询时剥离所有本机绝对路径（仅保留相对路径/文件名），自由传入草稿 `workspace` 路径探测主机磁盘时被拒绝。
