## ADDED Requirements

### Requirement: 纯 CLI 支持模板与成员同伴协作备注及只读草稿查询

纯 CLI 管理入口（`aliasagent call` 及对应模板/成员管理方法）SHALL 与核心管理 RPC 保持完全等价，并同步登记至 `methods.json` 路由契约：
- `template.save`、`template.patch`、`template.derive` 支持四态 `peerNotes` 参数；
- `template.list` 与 `config.get` 返回模板的非空 `peer_notes`，`template.list` 另返回 `fields.peerNotes` 说明；
- `group.member.add`、`group.member.update` 支持 `overrides.peerNotes`，`group.list` 返回成员的 `overrides`；
- `template.peerNotes.draft` 可通过纯 CLI 只读调用获取基于本地既有持久化记录的统计摘要与可编辑草稿，且不产生任何配置或数据库写入。

#### Scenario: 通过纯 CLI 读取草稿并写入模板与成员同伴备注

- **WHEN** 开发者执行 `aliasagent call template.peerNotes.draft` 获取草稿后，人工审定并通过 `aliasagent call template.patch` 写入模板 `peerNotes`，或通过 `aliasagent call group.member.update` 设置成员 `overrides.peerNotes`
- **THEN** 草稿查询返回只读统计与建议文本且不落盘；保存后 `template.list` 与 `group.list` 返回对应生效值，传入空串可清除
